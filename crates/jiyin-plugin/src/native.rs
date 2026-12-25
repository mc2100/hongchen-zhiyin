//! Jiyin Native Plugin (`.jplug`): a small declarative language for music
//! sources that runs in Rust instead of a JavaScript engine.
//!
//! A plugin folder is the same as any other (`plugin.json`, permissions,
//! locales, icon, `minAppVersion`); only `main` names a `.jplug` file. The
//! file is JSON:
//!
//! ```json
//! {
//!   "format": 1,
//!   "consts": { "api": "https://api.example.com" },
//!   "actions": {
//!     "search": {
//!       "let": { "term": "{{ urlencode(query) }}" },
//!       "steps": [
//!         { "http": { "url": "{{ api }}/search", "query": { "q": "{{ term }}" }, "save": "res" } }
//!       ],
//!       "return": {
//!         "tracks": {
//!           "$map": {
//!             "of": "res.songs",
//!             "as": "s",
//!             "to": {
//!               "id": "{{ s.id }}",
//!               "name": "{{ s.name }}",
//!               "artists": [{ "id": "{{ s.artistId ?? '' }}", "name": "{{ s.artist ?? 'Unknown' }}" }],
//!               "album": { "id": "{{ s.albumId ?? '' }}", "name": "{{ s.album ?? '' }}" }
//!             }
//!           }
//!         }
//!       }
//!     }
//!   }
//! }
//! ```
//!
//! `{{ ... }}` interpolates an expression (the whole string being one
//! `{{ ... }}` returns the raw value, not text). Expressions see the action's
//! parameters by name (`query`, `id`, `offset`, …), `consts`, `let` variables
//! and the values saved by `http` steps, plus functions such as `urlencode`,
//! `get`, `len`, `join`, `setting` and `t`. Objects can be built with `$map`
//! (`of`, `as`, `to`), `$expr`, `$join` and `$if`.
//!
//! Steps run in order: `http` (method, url, query, headers, json/form body,
//! save), `let`/`set`, `if`/`then`/`else`, `foreach` (`of`, `as`, `steps`),
//! `store` (write a stored value), `fail`, and `return`. An action's `return`
//! runs after its steps unless a step returned first.
//!
//! Compared with a JavaScript plugin the same work is parsed once into JSON
//! values and evaluated by this small interpreter: no QuickJS isolate, no
//! script compilation, no marshalling bridge, and a request costs one call
//! into the shared HTTP client.

use crate::plugin::Shared;
use jiyin_core::SourceError;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Whether `main` names a native plugin.
pub fn is_native_main(main: &str) -> bool {
    let lower = main.to_ascii_lowercase();
    lower.ends_with(".jplug") || lower.ends_with(".jplug.json") || lower.ends_with(".jiplug")
}

/// A compiled native plugin: its actions and constants, ready to run.
pub struct NativePlugin {
    dir: PathBuf,
    shared: Arc<Mutex<Shared>>,
    consts: Map<String, Value>,
    actions: BTreeMap<String, Value>,
}

impl NativePlugin {
    pub fn parse(source: &str, dir: &Path, shared: Arc<Mutex<Shared>>) -> Result<Self, String> {
        let def: Value =
            serde_json::from_str(source).map_err(|e| format!("not valid JSON: {e}"))?;
        let object = def
            .as_object()
            .ok_or_else(|| "a native plugin is a JSON object".to_string())?;
        if let Some(format) = object.get("format") {
            let ok = format.as_i64() == Some(1)
                || format.as_str() == Some("jiyin-native/1")
                || format.as_str() == Some("1");
            if !ok {
                return Err(format!("unsupported native plugin format {format}"));
            }
        }
        let actions = object
            .get("actions")
            .and_then(Value::as_object)
            .ok_or_else(|| "a native plugin needs an \"actions\" object".to_string())?;
        if actions.is_empty() {
            return Err("a native plugin needs at least one action".to_string());
        }
        let mut compiled = BTreeMap::new();
        for (name, action) in actions {
            if !action.is_object() {
                return Err(format!("action {name:?} must be an object"));
            }
            compiled.insert(name.clone(), action.clone());
        }
        let consts = object
            .get("consts")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        Ok(Self {
            dir: dir.to_path_buf(),
            shared,
            consts,
            actions: compiled,
        })
    }

    pub fn exports(&self) -> BTreeSet<String> {
        self.actions.keys().cloned().collect()
    }

    /// Runs one action and answers the JSON text for the host method.
    pub fn call(&self, method: &str, params: Option<Value>) -> Result<String, SourceError> {
        let action = self
            .actions
            .get(method)
            .ok_or_else(|| SourceError::unsupported(method))?;
        let mut ctx = Ctx {
            scopes: vec![Map::new()],
            shared: self.shared.clone(),
            dir: self.dir.clone(),
        };
        for (key, value) in &self.consts {
            ctx.scopes[0].insert(key.clone(), value.clone());
        }
        let params = params.unwrap_or(Value::Null);
        ctx.scopes[0].insert("params".to_string(), params.clone());
        if let Some(map) = params.as_object() {
            for (key, value) in map {
                ctx.scopes[0].insert(key.clone(), value.clone());
            }
        }
        let out = ctx
            .run_action(action)
            .map_err(|e| SourceError::message(format!("{method}: {e}")))?;
        Ok(serde_json::to_string(&out).unwrap_or_else(|_| "null".to_string()))
    }
}

struct Ctx {
    scopes: Vec<Map<String, Value>>,
    shared: Arc<Mutex<Shared>>,
    dir: PathBuf,
}

impl Ctx {
    fn get(&self, name: &str) -> Value {
        for scope in self.scopes.iter().rev() {
            if let Some(value) = scope.get(name) {
                return value.clone();
            }
        }
        Value::Null
    }

    fn insert(&mut self, name: &str, value: Value) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), value);
        }
    }

    fn run_action(&mut self, action: &Value) -> Result<Value, String> {
        let object = action
            .as_object()
            .ok_or_else(|| "an action is an object".to_string())?;
        if let Some(defs) = object.get("let").and_then(Value::as_object) {
            for (name, value) in defs {
                let value = self.eval(value)?;
                self.insert(name, value);
            }
        }
        if let Some(steps) = object.get("steps").and_then(Value::as_array) {
            for step in steps {
                if let Some(out) = self.run_step(step)? {
                    return Ok(out);
                }
            }
        }
        match object.get("return") {
            Some(ret) => self.eval(ret),
            None => Err("the action has no return".to_string()),
        }
    }

    /// Runs a list of steps; returns `Some` when one returned.
    fn run_steps(&mut self, steps: &[Value]) -> Result<Option<Value>, String> {
        for step in steps {
            if let Some(out) = self.run_step(step)? {
                return Ok(Some(out));
            }
        }
        Ok(None)
    }

    fn run_step(&mut self, step: &Value) -> Result<Option<Value>, String> {
        let object = step
            .as_object()
            .ok_or_else(|| "a step is an object".to_string())?;
        if let Some(http) = object.get("http") {
            self.run_http(http)?;
            return Ok(None);
        }
        if let Some(defs) = object.get("let").or_else(|| object.get("set")) {
            let defs = defs
                .as_object()
                .ok_or_else(|| "let takes an object of names".to_string())?;
            for (name, value) in defs {
                let value = self.eval(value)?;
                self.insert(name, value);
            }
            return Ok(None);
        }
        if let Some(branch) = object.get("if") {
            let cond = self.eval_condition(branch)?;
            if cond {
                if let Some(then) = object.get("then") {
                    return self.run_branch(then);
                }
            } else if let Some(otherwise) = object.get("else") {
                return self.run_branch(otherwise);
            }
            return Ok(None);
        }
        if let Some(each) = object.get("foreach") {
            let each = each
                .as_object()
                .ok_or_else(|| "foreach takes an object".to_string())?;
            let of = each
                .get("of")
                .ok_or_else(|| "foreach needs \"of\"".to_string())?;
            let items = self.eval_operand(of)?;
            let name = each
                .get("as")
                .and_then(Value::as_str)
                .ok_or_else(|| "foreach needs \"as\"".to_string())?
                .to_string();
            let steps = each
                .get("steps")
                .and_then(Value::as_array)
                .ok_or_else(|| "foreach needs \"steps\"".to_string())?
                .clone();
            let list = items
                .as_array()
                .cloned()
                .ok_or_else(|| "foreach over what is not a list".to_string())?;
            for (index, item) in list.into_iter().enumerate() {
                let mut scope = Map::new();
                scope.insert(name.clone(), item);
                scope.insert("__index".to_string(), Value::from(index));
                self.scopes.push(scope);
                let out = self.run_steps(&steps);
                self.scopes.pop();
                if let Some(out) = out? {
                    return Ok(Some(out));
                }
            }
            return Ok(None);
        }
        if let Some(store) = object.get("store") {
            let entries = store
                .as_object()
                .ok_or_else(|| "store takes an object".to_string())?;
            let mut pairs = Vec::with_capacity(entries.len());
            for (key, value) in entries {
                pairs.push((key.clone(), self.eval(value)?));
            }
            let mut shared = self.shared.lock().unwrap();
            for (key, value) in pairs {
                shared.storage.insert(key, value);
            }
            let data = shared.data_dir.clone();
            let snapshot = shared.storage.clone();
            drop(shared);
            let text = serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
            std::fs::write(data.join("storage.json"), text).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        if let Some(message) = object.get("fail") {
            let message = self.eval_string(message)?;
            return Err(message);
        }
        if let Some(ret) = object.get("return") {
            return Ok(Some(self.eval(ret)?));
        }
        Err(format!(
            "unknown step {:?}",
            object.keys().next().unwrap_or(&String::new())
        ))
    }

    fn run_branch(&mut self, branch: &Value) -> Result<Option<Value>, String> {
        if let Some(steps) = branch.as_array() {
            self.run_steps(steps)
        } else {
            self.run_step(branch)
        }
    }

    fn run_http(&mut self, http: &Value) -> Result<(), String> {
        let object = http
            .as_object()
            .ok_or_else(|| "http takes an object".to_string())?;
        let method = match object.get("method") {
            Some(value) => self.eval_string(value)?.to_ascii_uppercase(),
            None => "GET".to_string(),
        };
        let mut url = match object.get("url") {
            Some(value) => self.eval_string(value)?,
            None => return Err("http needs a url".to_string()),
        };
        if let Some(query) = object.get("query").and_then(Value::as_object) {
            let mut pairs = Vec::new();
            for (key, value) in query {
                let value = self.eval(value)?;
                let text = stringify(&value);
                pairs.push(format!("{}={}", urlencode(key), urlencode(&text)));
            }
            if !pairs.is_empty() {
                url.push(if url.contains('?') { '&' } else { '?' });
                url.push_str(&pairs.join("&"));
            }
        }
        let mut headers = BTreeMap::new();
        if let Some(map) = object.get("headers").and_then(Value::as_object) {
            for (key, value) in map {
                headers.insert(key.clone(), self.eval_string(value)?);
            }
        }
        headers
            .entry("Accept".to_string())
            .or_insert_with(|| "application/json".to_string());
        let mut body: Option<String> = None;
        if let Some(json) = object.get("json") {
            let value = self.eval(json)?;
            body = Some(serde_json::to_string(&value).map_err(|e| e.to_string())?);
            headers
                .entry("Content-Type".to_string())
                .or_insert_with(|| "application/json".to_string());
        } else if let Some(form) = object.get("form").and_then(Value::as_object) {
            let mut pairs = Vec::new();
            for (key, value) in form {
                let value = self.eval(value)?;
                pairs.push(format!("{}={}", urlencode(key), urlencode(&stringify(&value))));
            }
            body = Some(pairs.join("&"));
            headers
                .entry("Content-Type".to_string())
                .or_insert_with(|| "application/x-www-form-urlencoded".to_string());
        } else if let Some(text) = object.get("body") {
            body = Some(self.eval_string(text)?);
        }
        if let Some(token) = object.get("bearer") {
            let token = self.eval_string(token)?;
            if !token.is_empty() {
                headers.insert("Authorization".to_string(), format!("Bearer {token}"));
            }
        }
        let timeout = object
            .get("timeout")
            .and_then(Value::as_f64)
            .unwrap_or(30.)
            .clamp(1., 600.);
        let (status, text) =
            crate::runtime::fetch_for_native(&self.shared, &method, &url, &headers, body.as_deref(), Duration::from_secs_f64(timeout))
                .map_err(|e| format!("{method} {url}: {e}"))?;
        if let Some(expect) = object.get("expect") {
            let expect = self.eval(expect)?;
            let ok = match &expect {
                Value::Number(n) => n.as_u64() == Some(u64::from(status)),
                Value::Array(list) => list
                    .iter()
                    .any(|v| v.as_u64() == Some(u64::from(status))),
                _ => (200..300).contains(&status),
            };
            if !ok {
                let snippet: String = text.chars().take(200).collect();
                return Err(format!("HTTP {status}: {snippet}"));
            }
        } else if !(200..300).contains(&status) {
            let snippet: String = text.chars().take(200).collect();
            return Err(format!("HTTP {status}: {snippet}"));
        }
        if let Some(name) = object.get("save") {
            let name = self.eval_string(name)?;
            let trimmed = text.trim_start();
            let value = if trimmed.starts_with('{') || trimmed.starts_with('[') {
                serde_json::from_str(&text).unwrap_or(Value::String(text.clone()))
            } else {
                Value::String(text.clone())
            };
            self.insert(&name, value);
        }
        Ok(())
    }

    fn eval_condition(&mut self, value: &Value) -> Result<bool, String> {
        Ok(truthy(&self.eval_operand(value)?))
    }

    /// A value in a template: strings interpolate `{{ ... }}`, arrays and
    /// objects are rebuilt, `$…` forms compute.
    fn eval(&mut self, value: &Value) -> Result<Value, String> {
        match value {
            Value::String(text) => self.eval_template(text),
            Value::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval(item)?);
                }
                Ok(Value::Array(out))
            }
            Value::Object(map) => self.eval_object(map),
            other => Ok(other.clone()),
        }
    }

    fn eval_object(&mut self, map: &Map<String, Value>) -> Result<Value, String> {
        if let Some(expr) = map.get("$expr") {
            return self.eval_operand(expr);
        }
        if let Some(spec) = map.get("$map") {
            let spec = spec
                .as_object()
                .ok_or_else(|| "$map takes an object".to_string())?;
            let of = spec
                .get("of")
                .ok_or_else(|| "$map needs \"of\"".to_string())?;
            let items = self.eval_operand(of)?;
            let list = items.as_array().cloned().unwrap_or_default();
            let name = spec
                .get("as")
                .and_then(Value::as_str)
                .unwrap_or("item")
                .to_string();
            let to = spec
                .get("to")
                .ok_or_else(|| "$map needs \"to\"".to_string())?
                .clone();
            let mut out = Vec::with_capacity(list.len());
            for (index, item) in list.into_iter().enumerate() {
                let mut scope = Map::new();
                scope.insert(name.clone(), item);
                scope.insert("__index".to_string(), Value::from(index));
                self.scopes.push(scope);
                let result = self.eval(&to);
                self.scopes.pop();
                out.push(result?);
            }
            return Ok(Value::Array(out));
        }
        if let Some(spec) = map.get("$join") {
            let spec = spec
                .as_object()
                .ok_or_else(|| "$join takes an object".to_string())?;
            let of = spec
                .get("of")
                .ok_or_else(|| "$join needs \"of\"".to_string())?;
            let items = self.eval_operand(of)?;
            let sep = match spec.get("sep") {
                Some(sep) => self.eval_string(sep)?,
                None => ",".to_string(),
            };
            let parts: Vec<String> = items
                .as_array()
                .map(|list| list.iter().map(stringify).collect())
                .unwrap_or_default();
            return Ok(Value::String(parts.join(&sep)));
        }
        if let Some(spec) = map.get("$if") {
            let list = spec
                .as_array()
                .ok_or_else(|| "$if takes [condition, then, else]".to_string())?;
            let cond = list
                .first()
                .map(|c| self.eval_condition(c))
                .transpose()?
                .unwrap_or(false);
            let picked = if cond {
                list.get(1)
            } else {
                list.get(2)
            };
            return match picked {
                Some(value) => self.eval(value),
                None => Ok(Value::Null),
            };
        }
        if let Some(spec) = map.get("$concat") {
            let items = self.eval_operand(spec)?;
            let parts: Vec<String> = items
                .as_array()
                .map(|list| list.iter().map(stringify).collect())
                .unwrap_or_default();
            return Ok(Value::String(parts.concat()));
        }
        if map.len() == 1 {
            if let Some(spec) = map.get("$len") {
                let value = self.eval_operand(spec)?;
                return Ok(Value::from(value_len(&value)));
            }
            if let Some(spec) = map.get("$first") {
                let value = self.eval_operand(spec)?;
                return Ok(value
                    .as_array()
                    .and_then(|list| list.first().cloned())
                    .unwrap_or(Value::Null));
            }
            if let Some(spec) = map.get("$last") {
                let value = self.eval_operand(spec)?;
                return Ok(value
                    .as_array()
                    .and_then(|list| list.last().cloned())
                    .unwrap_or(Value::Null));
            }
            if let Some(spec) = map.get("$default") {
                let list = spec
                    .as_array()
                    .ok_or_else(|| "$default takes [value, fallback]".to_string())?;
                let first = list
                    .first()
                    .map(|v| self.eval_operand(v))
                    .transpose()?
                    .unwrap_or(Value::Null);
                if !first.is_null() {
                    return Ok(first);
                }
                return match list.get(1) {
                    Some(fallback) => self.eval(fallback),
                    None => Ok(Value::Null),
                };
            }
        }
        let mut out = Map::new();
        for (key, value) in map {
            out.insert(key.clone(), self.eval(value)?);
        }
        Ok(Value::Object(out))
    }

    /// A value used as a computation: a string is an expression, anything
    /// else is evaluated as a template.
    fn eval_operand(&mut self, value: &Value) -> Result<Value, String> {
        match value {
            Value::String(text) => self.eval_expr(text),
            other => self.eval(other),
        }
    }

    fn eval_string(&mut self, value: &Value) -> Result<String, String> {
        let value = self.eval(value)?;
        Ok(stringify(&value))
    }

    fn eval_template(&self, text: &str) -> Result<Value, String> {
        let trimmed = text.trim();
        if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
            let inner = &trimmed[2..trimmed.len() - 2];
            if !inner.contains("{{") && !inner.contains("}}") {
                return self.eval_expr(inner);
            }
        }
        if !text.contains("{{") {
            return Ok(Value::String(text.to_string()));
        }
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else {
                out.push_str(&rest[start..]);
                return Ok(Value::String(out));
            };
            let expr = &after[..end];
            let value = self.eval_expr(expr)?;
            out.push_str(&stringify(&value));
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        Ok(Value::String(out))
    }

    fn eval_expr(&self, source: &str) -> Result<Value, String> {
        let tokens = lex(source)?;
        let mut parser = Parser {
            tokens: &tokens,
            pos: 0,
            ctx: self,
        };
        let value = parser.parse_or()?;
        if !matches!(parser.peek(), Tok::End) {
            return Err(format!(
                "unexpected {:?} in expression {:?}",
                parser.peek(),
                source
            ));
        }
        Ok(value)
    }

    fn call_function(&self, name: &str, args: &[Value]) -> Result<Value, String> {
        let arg = |index: usize| -> Value { args.get(index).cloned().unwrap_or(Value::Null) };
        Ok(match name {
            "len" => Value::from(value_len(&arg(0))),
            "string" => Value::String(stringify(&arg(0))),
            "number" => {
                let value = arg(0);
                Value::from(match value {
                    Value::Number(n) => n.as_f64().unwrap_or(0.),
                    Value::String(s) => s.trim().parse::<f64>().unwrap_or(0.),
                    Value::Bool(b) => {
                        if b {
                            1.
                        } else {
                            0.
                        }
                    }
                    _ => 0.,
                })
            }
            "bool" => Value::Bool(truthy(&arg(0))),
            "lower" => Value::String(stringify(&arg(0)).to_lowercase()),
            "upper" => Value::String(stringify(&arg(0)).to_uppercase()),
            "trim" => Value::String(stringify(&arg(0)).trim().to_string()),
            "urlencode" => Value::String(urlencode(&stringify(&arg(0)))),
            "base64" => Value::String(base64_encode(stringify(&arg(0)).as_bytes())),
            "replace" => Value::String(
                stringify(&arg(0)).replace(&stringify(&arg(1)), &stringify(&arg(2))),
            ),
            "join" => {
                let sep = stringify(&arg(1));
                let parts: Vec<String> = arg(0)
                    .as_array()
                    .map(|list| list.iter().map(stringify).collect())
                    .unwrap_or_default();
                Value::String(parts.join(&sep))
            }
            "contains" => {
                let hay = arg(0);
                let needle = stringify(&arg(1));
                let found = match &hay {
                    Value::String(s) => s.contains(&needle),
                    Value::Array(list) => list.iter().any(|v| stringify(v) == needle),
                    _ => false,
                };
                Value::Bool(found)
            }
            "first" => arg(0)
                .as_array()
                .and_then(|list| list.first().cloned())
                .unwrap_or(Value::Null),
            "last" => arg(0)
                .as_array()
                .and_then(|list| list.last().cloned())
                .unwrap_or(Value::Null),
            "slice" => {
                let value = arg(0);
                let start = arg(1).as_i64().unwrap_or(0);
                let end = arg(2).as_i64();
                slice_value(&value, start, end)
            }
            "get" => get_path(&arg(0), &stringify(&arg(1)), &arg(2)),
            "coalesce" | "default" => args
                .iter()
                .find(|value| !value.is_null())
                .cloned()
                .unwrap_or(Value::Null),
            "keys" => Value::Array(
                arg(0)
                    .as_object()
                    .map(|map| map.keys().map(|k| Value::String(k.clone())).collect())
                    .unwrap_or_default(),
            ),
            "setting" => {
                let key = stringify(&arg(0));
                let shared = self.shared.lock().unwrap();
                Value::String(shared.settings.get(&key).cloned().unwrap_or_default())
            }
            "t" => {
                let text = stringify(&arg(0));
                Value::String(translate(self, &text))
            }
            "fail" => return Err(stringify(&arg(0))),
            other => return Err(format!("unknown function {other:?}")),
        })
    }
}

fn translate(ctx: &Ctx, text: &str) -> String {
    let shared = ctx.shared.lock().unwrap();
    let language = crate::lang::language();
    shared
        .locales
        .get(&language)
        .and_then(|entries| entries.get(text))
        .cloned()
        .unwrap_or_else(|| text.to_string())
}

fn stringify(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else {
                let f = n.as_f64().unwrap_or(0.);
                if f.fract() == 0. && f.abs() < 1e15 {
                    format!("{}", f as i64)
                } else {
                    format!("{f}")
                }
            }
        }
        other => other.to_string(),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0. && !f.is_nan()).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn value_len(value: &Value) -> usize {
    match value {
        Value::String(s) => s.chars().count(),
        Value::Array(list) => list.len(),
        Value::Object(map) => map.len(),
        _ => 0,
    }
}

fn slice_value(value: &Value, start: i64, end: Option<i64>) -> Value {
    let clamp = |len: i64| -> (usize, usize) {
        let s = if start < 0 {
            (len + start).max(0)
        } else {
            start.min(len)
        } as usize;
        let e = match end {
            Some(e) if e < 0 => (len + e).max(0),
            Some(e) => e.min(len),
            None => len,
        } as usize;
        (s, e.max(s))
    };
    match value {
        Value::Array(list) => {
            let (s, e) = clamp(list.len() as i64);
            Value::Array(list[s..e].to_vec())
        }
        Value::String(text) => {
            let chars: Vec<char> = text.chars().collect();
            let (s, e) = clamp(chars.len() as i64);
            Value::String(chars[s..e].iter().collect())
        }
        other => other.clone(),
    }
}

fn get_path(value: &Value, path: &str, fallback: &Value) -> Value {
    let mut current = value.clone();
    for part in path.split('.') {
        if part.is_empty() {
            continue;
        }
        let mut pieces = part.split('[');
        let key = pieces.next().unwrap_or("");
        if !key.is_empty() {
            match &current {
                Value::Object(map) => match map.get(key) {
                    Some(next) => current = next.clone(),
                    None => return fallback.clone(),
                },
                _ => return fallback.clone(),
            }
        }
        for piece in pieces {
            let index: usize = piece.trim_end_matches(']').parse().unwrap_or(usize::MAX);
            match &current {
                Value::Array(list) => match list.get(index) {
                    Some(next) => current = next.clone(),
                    None => return fallback.clone(),
                },
                _ => return fallback.clone(),
            }
        }
    }
    current
}

fn urlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        let c = byte as char;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 63) as usize] as char);
        out.push(TABLE[((triple >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

// --- expressions ---------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ident(String),
    Dot,
    LBrack,
    RBrack,
    LParen,
    RParen,
    Comma,
    QuestionQuestion,
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    End,
}

fn lex(source: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let number: f64 = text.parse().map_err(|_| format!("bad number {text:?}"))?;
            out.push(Tok::Num(number));
            continue;
        }
        if c == '\'' || c == '"' {
            let quote = c;
            i += 1;
            let mut text = String::new();
            while i < chars.len() && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    text.push(match chars[i] {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                } else {
                    text.push(chars[i]);
                }
                i += 1;
            }
            if i >= chars.len() {
                return Err("an expression has an unclosed string".to_string());
            }
            i += 1;
            out.push(Tok::Str(text));
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            out.push(Tok::Ident(chars[start..i].iter().collect()));
            continue;
        }
        let next = chars.get(i + 1).copied();
        match (c, next) {
            ('?', Some('?')) => {
                out.push(Tok::QuestionQuestion);
                i += 2;
            }
            ('|', Some('|')) => {
                out.push(Tok::Or);
                i += 2;
            }
            ('&', Some('&')) => {
                out.push(Tok::And);
                i += 2;
            }
            ('=', Some('=')) => {
                out.push(Tok::Eq);
                i += 2;
            }
            ('!', Some('=')) => {
                out.push(Tok::Ne);
                i += 2;
            }
            ('<', Some('=')) => {
                out.push(Tok::Le);
                i += 2;
            }
            ('>', Some('=')) => {
                out.push(Tok::Ge);
                i += 2;
            }
            _ => {
                out.push(match c {
                    '.' => Tok::Dot,
                    '[' => Tok::LBrack,
                    ']' => Tok::RBrack,
                    '(' => Tok::LParen,
                    ')' => Tok::RParen,
                    ',' => Tok::Comma,
                    '<' => Tok::Lt,
                    '>' => Tok::Gt,
                    '+' => Tok::Plus,
                    '-' => Tok::Minus,
                    '*' => Tok::Star,
                    '/' => Tok::Slash,
                    '%' => Tok::Percent,
                    '!' => Tok::Bang,
                    other => return Err(format!("unexpected {other:?} in an expression")),
                });
                i += 1;
            }
        }
    }
    out.push(Tok::End);
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [Tok],
    pos: usize,
    ctx: &'a Ctx,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Tok {
        self.tokens.get(self.pos).unwrap_or(&Tok::End)
    }

    fn next(&mut self) -> Tok {
        let token = self.peek().clone();
        self.pos += 1;
        token
    }

    fn eat(&mut self, want: &Tok) -> bool {
        if self.peek() == want {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn parse_or(&mut self) -> Result<Value, String> {
        let mut left = self.parse_and()?;
        while self.eat(&Tok::Or) {
            let right = self.parse_and()?;
            left = if truthy(&left) { left } else { right };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Value, String> {
        let mut left = self.parse_coalesce()?;
        while self.eat(&Tok::And) {
            let right = self.parse_coalesce()?;
            left = if truthy(&left) { right } else { left };
        }
        Ok(left)
    }

    fn parse_coalesce(&mut self) -> Result<Value, String> {
        let mut left = self.parse_cmp()?;
        while self.eat(&Tok::QuestionQuestion) {
            let right = self.parse_cmp()?;
            if left.is_null() {
                left = right;
            }
        }
        Ok(left)
    }

    fn parse_cmp(&mut self) -> Result<Value, String> {
        let mut left = self.parse_add()?;
        loop {
            let op = self.peek().clone();
            if !matches!(
                op,
                Tok::Eq | Tok::Ne | Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge
            ) {
                break;
            }
            self.pos += 1;
            let right = self.parse_add()?;
            left = Value::Bool(compare(&op, &left, &right));
        }
        Ok(left)
    }

    fn parse_add(&mut self) -> Result<Value, String> {
        let mut left = self.parse_mul()?;
        loop {
            if self.eat(&Tok::Plus) {
                let right = self.parse_mul()?;
                left = add_values(&left, &right);
            } else if self.eat(&Tok::Minus) {
                let right = self.parse_mul()?;
                left = Value::from(number_of(&left) - number_of(&right));
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_mul(&mut self) -> Result<Value, String> {
        let mut left = self.parse_unary()?;
        loop {
            if self.eat(&Tok::Star) {
                let right = self.parse_unary()?;
                left = Value::from(number_of(&left) * number_of(&right));
            } else if self.eat(&Tok::Slash) {
                let right = self.parse_unary()?;
                let divisor = number_of(&right);
                left = Value::from(if divisor == 0. {
                    0.
                } else {
                    number_of(&left) / divisor
                });
            } else if self.eat(&Tok::Percent) {
                let right = self.parse_unary()?;
                let divisor = number_of(&right);
                left = Value::from(if divisor == 0. {
                    0.
                } else {
                    number_of(&left) % divisor
                });
            } else {
                break;
            }
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Value, String> {
        if self.eat(&Tok::Bang) {
            let value = self.parse_unary()?;
            return Ok(Value::Bool(!truthy(&value)));
        }
        if self.eat(&Tok::Minus) {
            let value = self.parse_unary()?;
            return Ok(Value::from(-number_of(&value)));
        }
        if self.eat(&Tok::Plus) {
            let value = self.parse_unary()?;
            return Ok(Value::from(number_of(&value)));
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> Result<Value, String> {
        let mut value = self.parse_primary()?;
        loop {
            if self.eat(&Tok::Dot) {
                let key = match self.next() {
                    Tok::Ident(key) => key,
                    other => return Err(format!("a name is needed after '.' not {other:?}")),
                };
                value = property(&value, &key);
            } else if self.eat(&Tok::LBrack) {
                let index = self.parse_or()?;
                if !self.eat(&Tok::RBrack) {
                    return Err("a ']' is missing".to_string());
                }
                value = index_value(&value, &index);
            } else {
                break;
            }
        }
        Ok(value)
    }

    fn parse_primary(&mut self) -> Result<Value, String> {
        match self.next() {
            Tok::Num(n) => Ok(Value::from(n)),
            Tok::Str(s) => Ok(Value::String(s)),
            Tok::Ident(name) => {
                if name == "null" || name == "nil" {
                    return Ok(Value::Null);
                }
                if name == "true" {
                    return Ok(Value::Bool(true));
                }
                if name == "false" {
                    return Ok(Value::Bool(false));
                }
                if self.eat(&Tok::LParen) {
                    let mut args = Vec::new();
                    if !self.eat(&Tok::RParen) {
                        loop {
                            args.push(self.parse_or()?);
                            if self.eat(&Tok::Comma) {
                                continue;
                            }
                            if self.eat(&Tok::RParen) {
                                break;
                            }
                            return Err("a ',' or ')' is needed in a call".to_string());
                        }
                    }
                    return self.ctx.call_function(&name, &args);
                }
                Ok(self.ctx.get(&name))
            }
            Tok::LParen => {
                let value = self.parse_or()?;
                if !self.eat(&Tok::RParen) {
                    return Err("a ')' is missing".to_string());
                }
                Ok(value)
            }
            other => Err(format!("unexpected {other:?} in an expression")),
        }
    }
}

fn property(value: &Value, key: &str) -> Value {
    match value {
        Value::Object(map) => map.get(key).cloned().unwrap_or(Value::Null),
        Value::Array(list) if key == "length" => Value::from(list.len()),
        Value::String(text) if key == "length" => Value::from(text.chars().count()),
        _ => Value::Null,
    }
}

fn index_value(value: &Value, index: &Value) -> Value {
    match value {
        Value::Array(list) => {
            let at = index
                .as_i64()
                .or_else(|| index.as_f64().map(|n| n as i64))
                .unwrap_or(-1);
            let at = if at < 0 {
                (list.len() as i64 + at) as usize
            } else {
                at as usize
            };
            list.get(at).cloned().unwrap_or(Value::Null)
        }
        Value::Object(map) => map
            .get(&stringify(index))
            .cloned()
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn number_of(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap_or(0.),
        Value::String(s) => s.trim().parse().unwrap_or(0.),
        Value::Bool(b) => {
            if *b {
                1.
            } else {
                0.
            }
        }
        _ => 0.,
    }
}

fn add_values(left: &Value, right: &Value) -> Value {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => {
            Value::from(a.as_f64().unwrap_or(0.) + b.as_f64().unwrap_or(0.))
        }
        _ => Value::String(format!("{}{}", stringify(left), stringify(right))),
    }
}

fn compare(op: &Tok, left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(0.), b.as_f64().unwrap_or(0.));
            match op {
                Tok::Eq => a == b,
                Tok::Ne => a != b,
                Tok::Lt => a < b,
                Tok::Le => a <= b,
                Tok::Gt => a > b,
                Tok::Ge => a >= b,
                _ => false,
            }
        }
        (Value::String(a), Value::String(b)) => match op {
            Tok::Eq => a == b,
            Tok::Ne => a != b,
            Tok::Lt => a < b,
            Tok::Le => a <= b,
            Tok::Gt => a > b,
            Tok::Ge => a >= b,
            _ => false,
        },
        _ => match op {
            Tok::Eq => left == right,
            Tok::Ne => left != right,
            _ => false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Permissions;
    use std::sync::Mutex;

    fn ctx_with(consts: Value) -> Ctx {
        let mut shared = Shared {
            data_dir: std::env::temp_dir().join("jiyin-native-tests"),
            permissions: Permissions::default(),
            request_headers: Vec::new(),
            settings: BTreeMap::new(),
            storage: BTreeMap::new(),
            granted: false,
            locales: Arc::new(std::collections::HashMap::new()),
            prompt: None,
        };
        shared.settings.insert("token".into(), "abc".into());
        let mut ctx = Ctx {
            scopes: vec![Map::new()],
            shared: Arc::new(Mutex::new(shared)),
            dir: std::env::temp_dir(),
        };
        if let Some(map) = consts.as_object() {
            for (k, v) in map {
                ctx.scopes[0].insert(k.clone(), v.clone());
            }
        }
        ctx
    }

    #[test]
    fn evaluates_expression_language() {
        let mut ctx = ctx_with(serde_json::json!({"api": "https://x.test"}));
        ctx.insert("res", serde_json::json!({"list": [{"name": "A", "n": 3}, {"name": "B", "n": 5}]}));
        ctx.insert("query", Value::String("a b/c".into()));
        assert_eq!(ctx.eval_expr("res.list[1].name").unwrap(), Value::String("B".into()));
        assert_eq!(ctx.eval_expr("res.missing ?? 'fallback'").unwrap(), Value::String("fallback".into()));
        assert_eq!(ctx.eval_expr("len(res.list)").unwrap(), Value::from(2));
        assert_eq!(ctx.eval_expr("urlencode(query)").unwrap(), Value::String("a%20b%2Fc".into()));
        assert_eq!(ctx.eval_expr("res.list[0].n + 2").unwrap(), Value::from(5.0));
        assert_eq!(ctx.eval_expr("res.list[0].n < 5 && res.list[1].n > 4").unwrap(), Value::Bool(true));
        assert_eq!(ctx.eval_expr("setting('token')").unwrap(), Value::String("abc".into()));
        assert_eq!(ctx.eval_expr("join(keys(res), ',')").unwrap(), Value::String("list".into()));
        assert_eq!(ctx.eval_expr("api + '/songs'").unwrap(), Value::String("https://x.test/songs".into()));
    }

    #[test]
    fn evaluates_templates_and_maps() {
        let mut ctx = ctx_with(serde_json::json!({}));
        ctx.insert("songs", serde_json::json!([{"id": 1, "name": "One"}, {"id": 2, "name": "Two"}]));
        let template = serde_json::json!({
            "tracks": {
                "$map": {
                    "of": "songs",
                    "as": "s",
                    "to": {
                        "id": "{{ s.id }}",
                        "name": "{{ s.name }}",
                        "label": "track-{{ s.id }}",
                        "artists": [{ "id": "", "name": "{{ s.artist ?? 'Unknown' }}" }],
                        "number": "{{ __index }}"
                    }
                }
            },
            "count": "{{ len(songs) }}"
        });
        let value = ctx.eval(&template).unwrap();
        let tracks = value["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0]["id"], Value::from(1));
        assert_eq!(tracks[1]["name"], Value::String("Two".into()));
        assert_eq!(tracks[1]["label"], Value::String("track-2".into()));
        assert_eq!(tracks[1]["artists"][0]["name"], Value::String("Unknown".into()));
        assert_eq!(tracks[1]["number"], Value::from(1));
        assert_eq!(value["count"], Value::from(2)); // raw value from whole-string {{ }}
    }

    #[test]
    fn runs_actions_without_network() {
        let shared = Arc::new(Mutex::new(Shared {
            data_dir: std::env::temp_dir().join("jiyin-native-actions"),
            permissions: Permissions::default(),
            request_headers: Vec::new(),
            settings: BTreeMap::new(),
            storage: BTreeMap::new(),
            granted: false,
            locales: Arc::new(std::collections::HashMap::new()),
            prompt: None,
        }));
        let source = r#"{
            "format": 1,
            "consts": {"base": "https://api.example"},
            "actions": {
                "search": {
                    "let": {"upper": "{{ upper(query) }}"},
                    "steps": [
                        {"if": "kind == 'tracks'", "then": [{"let": {"kindName": "songs"}}], "else": [{"let": {"kindName": "other"}}]}
                    ],
                    "return": {"kind": "{{ kindName }}", "echo": "{{ upper }}", "base": "{{ base }}"}
                }
            }
        }"#;
        let plugin = NativePlugin::parse(source, Path::new("."), shared).unwrap();
        assert!(plugin.exports().contains("search"));
        let out = plugin
            .call("search", Some(serde_json::json!({"query": "abc", "kind": "tracks"})))
            .unwrap();
        let value: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["kind"], Value::String("songs".into()));
        assert_eq!(value["echo"], Value::String("ABC".into()));
        assert_eq!(value["base"], Value::String("https://api.example".into()));
    }

    #[test]
    fn loads_the_example_native_plugin() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/apple-previews");
        let data = std::env::temp_dir().join("jiyin-native-example");
        let plugin = crate::plugin::Plugin::load(&dir, &data).expect("example plugin loads");
        assert!(plugin.exports().contains("home"));
        assert!(plugin.exports().contains("search"));
        assert!(plugin.exports().contains("stream"));
        assert_eq!(plugin.manifest().info.id, "apple-previews");
        assert!(plugin.permissions().network.contains(&"itunes.apple.com".to_string()));
    }
}