//! A plugin's QuickJS runtime, its `host` global, and the calls in and out.
//!
//! The runtime lives on a thread of its own, as a plugin's code is free to
//! block, and the app may not. Calls go in through a channel and answers come
//! back through another, with a timeout: a plugin that never answers is left
//! behind and started again on the next call.
//!
//! Host calls are synchronous under QuickJS and hand back settled promises.
//! That keeps `await` semantics for plugins while avoiding an event loop that
//! would have to cross the language boundary. `fetch`, the timers, `URL` and
//! `crypto` cover the surface MyGo's plugins use.

use crate::headers::{headers_for, KIND_AUDIO};
use crate::lang;
use crate::manifest::{Manifest, Programs};
use crate::plugin::Shared;
use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use jiyin_core::{SignInPrompt, SourceError};
use rquickjs::function::Opt;
use rquickjs::{
    Context, Ctx, FromJs, Function, Module, Object, Persistent, Promise, Runtime, Value,
};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MEMORY_LIMIT: usize = 256 << 20;

#[derive(Clone)]
pub(crate) struct Worker {
    inner: Arc<WorkerInner>,
}

struct WorkerInner {
    tx: mpsc::Sender<Job>,
    interrupt: Arc<AtomicBool>,
}

impl WorkerInner {
    /// Raises the interrupt flag: the QuickJS interpreter sees it and bails
    /// out of whatever script it is running, instead of blocking this thread
    /// forever.
    fn interrupt(&self) {
        self.interrupt.store(true, Ordering::SeqCst);
    }
}

impl Drop for WorkerInner {
    fn drop(&mut self) {
        // The last clone of the worker going away takes the runtime with it:
        // interrupt whatever the script is doing so the worker thread exits.
        self.interrupt.store(true, Ordering::SeqCst);
    }
}

struct Job {
    method: String,
    params: Option<String>,
    /// How long the call may wait for its promise: signing in can take
    /// minutes, everything else answers quickly.
    timeout: Duration,
    reply: mpsc::Sender<CallOutcome>,
}

enum CallOutcome {
    Json(String),
    Failed(SourceError),
}

impl Worker {
    pub(crate) fn spawn(
        manifest: Manifest,
        dir: PathBuf,
        data: PathBuf,
        shared: Arc<Mutex<Shared>>,
        exports: Arc<std::collections::BTreeSet<String>>,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<Job>();
        let interrupt = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let worker_interrupt = interrupt.clone();
        std::thread::Builder::new()
            .name(format!("plugin-{}", manifest.info.id))
            .spawn(move || match RuntimeState::new(manifest, dir, data, shared, worker_interrupt) {
                Ok(mut state) => {
                    let _ = ready_tx.send(Ok(()));
                    while let Ok(job) = rx.recv() {
                        let outcome = if exports.contains(&job.method) {
                            match state.execute(&job.method, job.params.as_deref(), job.timeout) {
                                Ok(json) => CallOutcome::Json(json),
                                Err(err) => CallOutcome::Failed(err),
                            }
                        } else {
                            CallOutcome::Failed(SourceError::unsupported(job.method.clone()))
                        };
                        let _ = job.reply.send(outcome);
                    }
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                }
            })
            .map_err(|e| e.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(20)) {
            Ok(Ok(())) => Ok(Self {
                inner: Arc::new(WorkerInner { tx, interrupt }),
            }),
            Ok(Err(err)) => {
                // The worker thread may still be stuck in module evaluation;
                // raise the flag so the interrupt handler / pump / native
                // waiting paths can unwind it instead of leaking the thread.
                interrupt.store(true, Ordering::SeqCst);
                Err(err)
            }
            Err(_) => {
                interrupt.store(true, Ordering::SeqCst);
                Err("starting the plugin took too long".into())
            }
        }
    }

    /// Raises the interrupt flag so the worker thread can leave whatever
    /// blocking script it is stuck in.
    pub(crate) fn interrupt(&self) {
        self.inner.interrupt();
    }

    pub(crate) fn call(
        &self,
        method: &str,
        params: Option<String>,
        timeout: Duration,
    ) -> Result<String, SourceError> {
        let (reply, got) = mpsc::channel();
        self.inner
            .tx
            .send(Job {
                method: method.to_string(),
                params,
                timeout,
                reply,
            })
            .map_err(|_| SourceError::message("the plugin stopped; try again"))?;
        match got.recv_timeout(timeout) {
            Ok(CallOutcome::Json(json)) => Ok(json),
            Ok(CallOutcome::Failed(err)) => Err(err),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // The script never answered: interrupt it before giving up so
                // the worker thread does not stay stuck inside QuickJS.
                self.interrupt();
                Err(SourceError::message(format!(
                    "the plugin didn't answer {method} in time"
                )))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(SourceError::message("the plugin stopped; try again"))
            }
        }
    }
}

struct RuntimeState {
    // Dropped in this order: the namespace before the context, and the context
    // before the runtime that owns them.
    ns: Persistent<Object<'static>>,
    ctx: Context,
    _rt: Runtime,
    programs: Arc<Mutex<Vec<Arc<Mutex<Child>>>>>,
    _interrupt: Arc<AtomicBool>,
}

impl Drop for RuntimeState {
    fn drop(&mut self) {
        for child in self
            .programs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl RuntimeState {
    fn new(
        manifest: Manifest,
        dir: PathBuf,
        data: PathBuf,
        shared: Arc<Mutex<Shared>>,
        interrupt: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let rt = Runtime::new().map_err(|e| e.to_string())?;
        rt.set_memory_limit(MEMORY_LIMIT);
        let handler_flag = interrupt.clone();
        rt.set_interrupt_handler(Some(Box::new(move || {
            handler_flag.load(Ordering::Relaxed)
        })));
        let ctx = Context::full(&rt).map_err(|e| e.to_string())?;
        let programs = Arc::new(Mutex::new(Vec::new()));
        let ns = ctx.with(|ctx| {
            install_host(
                &ctx,
                &manifest,
                &dir,
                &data,
                &shared,
                &programs,
                &interrupt,
            )?;
            ctx.eval::<(), _>(PRELUDE).map_err(|e| e.to_string())?;
            let path = dir.join(&manifest.main);
            let source = std::fs::read_to_string(&path)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let source = crate::typescript::to_javascript(&path, &source)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let name = path.to_string_lossy().to_string();
            let module =
                Module::declare(ctx.clone(), name, source).map_err(|e| e.to_string())?;
            let (module, promise) = module.eval().map_err(|e| e.to_string())?;
            pump(&ctx, &promise, Duration::from_secs(10), &interrupt)?;
            let namespace = module.namespace().map_err(|e| e.to_string())?;
            Ok::<_, String>(Persistent::save(&ctx, namespace))
        })?;
        Ok(Self {
            ns,
            ctx,
            _rt: rt,
            programs,
            _interrupt: interrupt,
        })
    }

    fn execute(
        &mut self,
        method: &str,
        params: Option<&str>,
        timeout: Duration,
    ) -> Result<String, SourceError> {
        // A previous timed-out call may have left the interrupt flag raised.
        // This worker is being handed a fresh job, so clear it up front: a
        // normal plugin's later calls must not be hit by a stale flag. The
        // flag is only ever raised from the caller's side while a job is
        // running, and the worker thread processes one job at a time.
        self._interrupt.swap(false, Ordering::SeqCst);
        self.ctx.with(|ctx| {
            let ns = self.ns.clone().restore(&ctx).map_err(qerr)?;
            let function: Function = ns.get(method).map_err(qerr)?;
            let arg = match params {
                Some(json) => ctx.json_parse(json).map_err(qerr)?,
                None => Value::new_undefined(ctx.clone()),
            };
            let host_call: Function = ctx.globals().get("__hostCall").map_err(qerr)?;
            let promise: Promise = host_call.call((function, arg)).map_err(qerr)?;
            let settled = pump(&ctx, &promise, timeout, &self._interrupt)
                .map_err(SourceError::message)?;
            let envelope = settled.into_object().ok_or_else(|| {
                SourceError::message("the plugin answered what isn't an object")
            })?;
            let ok: bool = envelope.get("ok").map_err(qerr)?;
            if ok {
                let value: Value = envelope.get("value").map_err(qerr)?;
                let json = match ctx.json_stringify(value).map_err(qerr)? {
                    Some(text) => text.to_string().map_err(qerr)?,
                    None => "null".to_string(),
                };
                Ok(json)
            } else {
                let code: String = envelope.get("code").unwrap_or_default();
                let message: String = envelope.get("message").unwrap_or_default();
                Err(as_source_error(&code, &message))
            }
        })
    }
}

fn qerr(error: rquickjs::Error) -> SourceError {
    SourceError::message(error.to_string())
}

fn as_source_error(code: &str, message: &str) -> SourceError {
    match code {
        "signIn" => SourceError::sign_in(message),
        "setup" => SourceError::setup(message),
        "unavailable" => SourceError::unavailable(message),
        "unsupported" => SourceError::unsupported(message),
        _ if message.is_empty() => SourceError::message("the plugin failed"),
        _ => SourceError::message(message),
    }
}

/// Runs jobs and timers until `promise` settles, or `timeout` passes.
fn pump<'js>(
    ctx: &Ctx<'js>,
    promise: &Promise<'js>,
    timeout: Duration,
    interrupt: &AtomicBool,
) -> Result<Value<'js>, String> {
    let start = Instant::now();
    loop {
        if interrupt.load(Ordering::Relaxed) {
            return Err("the plugin didn't answer in time".into());
        }
        if let Some(result) = promise.result::<Value>() {
            return result.map_err(|e| e.to_string());
        }
        ctx.drain_jobs().map_err(|e| e.to_string())?;
        if let Some(result) = promise.result::<Value>() {
            return result.map_err(|e| e.to_string());
        }
        let _ = ctx.eval::<(), _>("__runTimers()");
        if let Some(result) = promise.result::<Value>() {
            return result.map_err(|e| e.to_string());
        }
        if start.elapsed() > timeout {
            return Err("the plugin didn't answer in time".into());
        }
        let delay: f64 = ctx
            .eval("__nextTimerDelay()")
            .unwrap_or(f64::INFINITY);
        let wait = if delay.is_finite() && delay > 0.0 {
            delay.min(25.0)
        } else {
            2.0
        };
        std::thread::sleep(Duration::from_millis(wait as u64));
    }
}

fn install_host<'js>(
    ctx: &Ctx<'js>,
    manifest: &Manifest,
    dir: &Path,
    data: &Path,
    shared: &Arc<Mutex<Shared>>,
    programs: &Arc<Mutex<Vec<Arc<Mutex<Child>>>>>,
    interrupt: &Arc<AtomicBool>,
) -> Result<(), String> {
    let log_id = manifest.info.id.clone();
    ctx.globals()
        .set(
            "__host_console",
            Function::new(ctx.clone(), move |level: String, text: String| {
                eprintln!("plugin {log_id}: [{level}] {text}");
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    let host = Object::new(ctx.clone()).map_err(|e| e.to_string())?;
    host.set("platform", platform())
        .map_err(|e| e.to_string())?;
    host.set("arch", arch()).map_err(|e| e.to_string())?;
    host.set("dir", dir.to_string_lossy().to_string())
        .map_err(|e| e.to_string())?;
    host.set("dataDir", data.to_string_lossy().to_string())
        .map_err(|e| e.to_string())?;

    let storage = Object::new(ctx.clone()).map_err(|e| e.to_string())?;
    let shared_get = shared.clone();
    storage.set(
        "get",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, key: String| -> Result<Value<'js>, rquickjs::Error> {
            let value = shared_get.lock().unwrap_or_else(|e| e.into_inner()).storage.get(&key).cloned();
            match value {
                Some(value) => ctx
                    .json_parse(serde_json::to_vec(&value).unwrap_or_default()),
                None => Ok(Value::new_undefined(ctx.clone())),
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_set = shared.clone();
    storage.set(
        "set",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, key: String, value: Value<'js>| -> Result<(), rquickjs::Error> {
            let text = match ctx.json_stringify(value)? {
                Some(text) => text.to_string()?,
                None => "null".to_string(),
            };
            let parsed: serde_json::Value =
                serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            let mut shared = shared_set.lock().unwrap_or_else(|e| e.into_inner());
            shared.storage.insert(key, parsed);
            let snapshot = shared.storage.clone();
            let data = shared.data_dir.clone();
            drop(shared);
            persist_json(&data, "storage.json", &snapshot)
                .map_err(|e| rquickjs::Error::new_from_js_message("host", "storage", e))?;
            Ok(())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_remove = shared.clone();
    storage.set(
        "remove",
        Function::new(ctx.clone(), move |key: String| -> Result<(), rquickjs::Error> {
            let mut shared = shared_remove.lock().unwrap_or_else(|e| e.into_inner());
            shared.storage.remove(&key);
            let snapshot = shared.storage.clone();
            let data = shared.data_dir.clone();
            drop(shared);
            persist_json(&data, "storage.json", &snapshot)
                .map_err(|e| rquickjs::Error::new_from_js_message("host", "storage", e))?;
            Ok(())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    host.set("storage", storage).map_err(|e| e.to_string())?;

    host.set(
        "language",
        Function::new(ctx.clone(), || lang::language()).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_t = shared.clone();
    host.set(
        "t",
        Function::new(ctx.clone(), move |text: String| -> String {
            let shared = shared_t.lock().unwrap_or_else(|e| e.into_inner());
            let language = lang::language();
            shared
                .locales
                .get(&language)
                .and_then(|texts| texts.get(&text))
                .filter(|tr| !tr.is_empty())
                .cloned()
                .unwrap_or(text)
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let shared_setting = shared.clone();
    host.set(
        "setting",
        Function::new(ctx.clone(), move |key: String| -> String {
            let shared = shared_setting.lock().unwrap_or_else(|e| e.into_inner());
            shared
                .settings
                .get(&key)
                .cloned()
                .unwrap_or_default()
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "openURL",
        Function::new(ctx.clone(), move |url: String| -> Result<(), rquickjs::Error> {
            match url::Url::parse(&url) {
                Ok(u) if u.scheme() == "https" || u.scheme() == "http" => {}
                _ => {
                    return Err(rquickjs::Error::new_from_js_message(
                        "host",
                        "openURL",
                        format!("not a web address: {url}"),
                    ))
                }
            }
            let open = crate::plugin::OPEN_URL.read().unwrap_or_else(|e| e.into_inner()).clone();
            match open {
                Some(open) => open(url)
                    .map_err(|e| rquickjs::Error::new_from_js_message("host", "openURL", e)),
                None => Err(rquickjs::Error::new_from_js_message(
                    "host",
                    "openURL",
                    "can't open pages here",
                )),
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let shared_prompt = shared.clone();
    host.set(
        "signInPrompt",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, value: Value<'js>| {
            let text = match ctx.json_stringify(value) {
                Ok(Some(text)) => text.to_string().unwrap_or_default(),
                _ => String::new(),
            };
            if let Ok(prompt) = serde_json::from_str::<SignInPrompt>(&text) {
                let show = shared_prompt.lock().unwrap_or_else(|e| e.into_inner()).prompt.clone();
                if let Some(show) = show {
                    show(prompt);
                }
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let crypto = Object::new(ctx.clone()).map_err(|e| e.to_string())?;
    crypto
        .set(
            "md5",
            Function::new(ctx.clone(), |text: String| -> String {
                use md5::{Digest, Md5};
                let mut hasher = Md5::new();
                hasher.update(text.as_bytes());
                hex::encode(hasher.finalize())
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    crypto
        .set(
            "aesEcbEncrypt",
            Function::new(ctx.clone(), |key: String, text: String| -> Result<String, rquickjs::Error> {
                let out = aes_ecb(key.as_bytes(), text.as_bytes()).map_err(|e| {
                    rquickjs::Error::new_from_js_message("host", "aesEcbEncrypt", e)
                })?;
                Ok(hex::encode(out))
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    host.set("crypto", crypto).map_err(|e| e.to_string())?;

    let data_owned = data.to_path_buf();
    host.set(
        "removeDataDir",
        Function::new(ctx.clone(), move |name: String| -> Result<(), rquickjs::Error> {
            let path = Path::new(&name);
            let local = !path.is_absolute()
                && path
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir))
                && path
                    .components()
                    .any(|c| matches!(c, std::path::Component::Normal(_)));
            if !local {
                return Err(rquickjs::Error::new_from_js_message(
                    "host",
                    "removeDataDir",
                    format!("not a folder of the plugin's data: {name}"),
                ));
            }
            std::fs::remove_dir_all(data_owned.join(name))
                .map_err(|e| {
                    rquickjs::Error::new_from_js_message(
                        "host",
                        "removeDataDir",
                        e.to_string(),
                    )
                })
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let permissions = manifest.permissions.clone();
    let redirect_interrupt = interrupt.clone();
    host.set(
        "waitForRedirect",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, options: Value<'js>| -> Result<Value<'js>, rquickjs::Error> {
            if permissions.network.is_empty() {
                return Err(rquickjs::Error::new_from_js_message(
                    "host",
                    "waitForRedirect",
                    "waitForRedirect needs the network permission",
                ));
            }
            let text = json_text(&ctx, options)?;
            let options: RedirectOptions = serde_json::from_str(&text).unwrap_or_default();
            let query = await_redirect(&options, &redirect_interrupt)
                .map_err(|e| rquickjs::Error::new_from_js_message("host", "waitForRedirect", e))?;
            let obj = Object::new(ctx.clone())?;
            for (key, value) in query {
                obj.set(key, value)?;
            }
            Ok(obj.into_value())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let web_plugin = manifest.info.id.clone();
    let web_name = manifest.info.name.clone();
    host.set(
        "webSignIn",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, options: Value<'js>| -> Result<Value<'js>, rquickjs::Error> {
            let text = json_text(&ctx, options)?;
            let request: WebSignInRequest = serde_json::from_str(&text).unwrap_or_default();
            let show = crate::plugin::WEB_SIGN_IN.read().unwrap_or_else(|e| e.into_inner()).clone();
            let show = show.ok_or_else(|| {
                rquickjs::Error::new_from_js_message(
                    "host",
                    "webSignIn",
                    "can't show a sign-in page here",
                )
            })?;
            let cookie = show(crate::plugin::WebSignIn {
                plugin: web_plugin.clone(),
                name: web_name.clone(),
                url: request.url,
                cookies_of: request.cookies_of,
                until: request.until,
                user_agent: request.user_agent,
            })
            .map_err(|e| rquickjs::Error::new_from_js_message("host", "webSignIn", e))?;
            let obj = Object::new(ctx.clone())?;
            obj.set("cookie", cookie)?;
            Ok(obj.into_value())
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let spawn_host = SpawnHost {
        manifest: manifest.clone(),
        dir: dir.to_path_buf(),
        shared: shared.clone(),
        programs: programs.clone(),
        interrupt: interrupt.clone(),
    };
    host.set(
        "spawn",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, command: String, args: Opt<Value<'js>>| {
            spawn_host.spawn(&ctx, command, args.0)
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    ctx.globals()
        .set("host", host)
        .map_err(|e| e.to_string())?;

    let shared_fetch = shared.clone();
    let fetch_interrupt = interrupt.clone();
    ctx.globals()
        .set(
            "__native_fetch",
            Function::new(
                ctx.clone(),
                move |ctx: Ctx<'js>,
                      method: String,
                      url: String,
                      headers: Value<'js>,
                      body: Value<'js>|
                      -> Result<Value<'js>, rquickjs::Error> {
                    let body = if body.is_undefined() || body.is_null() {
                        None
                    } else {
                        Some(String::from_js(&ctx, body).unwrap_or_default())
                    };
                    let text = json_text(&ctx, headers)?;
                    let text = if text.is_empty() { "{}".to_string() } else { text };
                    let headers: BTreeMap<String, String> =
                        serde_json::from_str(&text).unwrap_or_default();
                    let granted = shared_fetch.lock().unwrap_or_else(|e| e.into_inner()).granted;
                    // The worker thread can't be woken from inside a blocking
                    // ureq socket read; the overall timeout below still bounds
                    // the block, and the chunked read loop checks the interrupt
                    // flag between reads.
                    let result = native_fetch(
                        &shared_fetch,
                        &method,
                        &url,
                        &headers,
                        body.as_deref(),
                        granted,
                        Duration::from_secs(60),
                        Some(&fetch_interrupt),
                    );
                    match result {
                        Ok(response) => response_object(&ctx, response),
                        Err(err) => {
                            let obj = Object::new(ctx.clone())?;
                            obj.set("error", err)?;
                            Ok(obj.into_value())
                        }
                    }
                },
            )
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    ctx.globals()
        .set(
            "__native_url",
            Function::new(ctx.clone(), |ctx: Ctx<'js>, input: String, base: Opt<String>| {
                url_object(&ctx, &input, base.0.as_deref().unwrap_or_default())
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn json_text<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Result<String, rquickjs::Error> {
    match ctx.json_stringify(value)? {
        Some(text) => text.to_string(),
        None => Ok(String::new()),
    }
}

fn persist_json<T: serde::Serialize>(dir: &Path, name: &str, value: &T) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, text).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &path).map_err(|e| e.to_string())
}

fn platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "darwin",
        _ => "linux",
    }
}

fn arch() -> &'static str {
    std::env::consts::ARCH
}

fn aes_ecb(key: &[u8], text: &[u8]) -> Result<Vec<u8>, String> {
    let pad = 16 - text.len() % 16;
    let mut out = Vec::with_capacity(text.len() + pad);
    out.extend_from_slice(text);
    out.extend(std::iter::repeat_n(pad as u8, pad));
    match key.len() {
        16 => encrypt_blocks::<aes::Aes128>(key, &mut out),
        24 => encrypt_blocks::<aes::Aes192>(key, &mut out),
        32 => encrypt_blocks::<aes::Aes256>(key, &mut out),
        _ => return Err("the key has to be 16, 24 or 32 bytes".into()),
    }
    Ok(out)
}

fn encrypt_blocks<C>(key: &[u8], text: &mut [u8])
where
    C: BlockEncrypt + KeyInit,
{
    let cipher = C::new_from_slice(key).expect("key length was checked");
    for block in text.chunks_mut(16) {
        let block = GenericArray::from_mut_slice(block);
        cipher.encrypt_block(block);
    }
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RedirectOptions {
    #[serde(default)]
    port: u16,
    #[serde(default)]
    path: String,
    #[serde(default)]
    timeout: i64,
    #[serde(default)]
    page: String,
}

fn await_redirect(
    options: &RedirectOptions,
    interrupt: &Arc<AtomicBool>,
) -> Result<HashMap<String, String>, String> {
    let page = if options.page.is_empty() {
        "You're signed in. You can close this page."
    } else {
        options.page.as_str()
    };
    let wait = if options.timeout > 0 {
        Duration::from_millis(options.timeout as u64)
    } else {
        Duration::from_secs(300)
    };
    let listener = TcpListener::bind(("127.0.0.1", options.port))
        .map_err(|e| format!("can't listen for the sign-in: {e}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + wait;
    loop {
        if interrupt.load(Ordering::Relaxed) {
            return Err("the plugin was interrupted".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                if let Some(query) = handle_redirect(&mut stream, &options.path, page)? {
                    return Ok(query);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err("timed out waiting for the sign-in to come back".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(err) => return Err(err.to_string()),
        }
    }
}

fn handle_redirect(
    stream: &mut TcpStream,
    path: &str,
    page: &str,
) -> Result<Option<HashMap<String, String>>, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .ok();
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .map_err(|e| e.to_string())?;
    let target = request_line.split_whitespace().nth(1).unwrap_or("/");
    let (request_path, query) = target.split_once('?').unwrap_or((target, ""));
    if !path.is_empty() && request_path != path {
        let body = "Not found";
        let response = format!(
            "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
        return Ok(None);
    }
    let mut pairs = HashMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        pairs.insert(percent_decode(key), percent_decode(value));
    }
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        page.len(),
        page
    );
    let _ = stream.write_all(response.as_bytes());
    Ok(Some(pairs))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                if let Ok(value) =
                    u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
                {
                    out.push(value);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebSignInRequest {
    #[serde(default)]
    url: String,
    #[serde(default)]
    cookies_of: String,
    #[serde(default)]
    until: Vec<String>,
    #[serde(default)]
    user_agent: Option<String>,
}

struct SpawnHost {
    manifest: Manifest,
    dir: PathBuf,
    shared: Arc<Mutex<Shared>>,
    programs: Arc<Mutex<Vec<Arc<Mutex<Child>>>>>,
    interrupt: Arc<AtomicBool>,
}

impl SpawnHost {
    fn spawn<'js>(
        &self,
        ctx: &Ctx<'js>,
        command_name: String,
        args: Option<Value<'js>>,
    ) -> Result<Value<'js>, rquickjs::Error> {
        let programs: Programs = self.manifest.permissions.process.clone();
        if programs.is_empty() {
            return Err(js_err("spawn needs the process permission"));
        }
        if !self.shared.lock().unwrap_or_else(|e| e.into_inner()).granted {
            return Err(js_err(
                "the listener hasn't allowed this plugin to start programs",
            ));
        }
        let mut command_args: Vec<String> = Vec::new();
        if let Some(args) = args {
            if let Some(array) = args.as_array() {
                for value in array.iter().flatten() {
                    command_args.push(String::from_js(ctx, value).unwrap_or_default());
                }
            }
        }
        let mut command = command_name.clone();
        if !Path::new(&command).is_absolute() && command.contains(['/', '\\']) {
            command = self
                .dir
                .join(&command)
                .to_string_lossy()
                .to_string();
        }
        if !programs.allows(&self.dir, &command) {
            return Err(js_err(format!(
                "{} isn't one of the programs in the plugin's process permission",
                command_name
            )));
        }
        let mut process = Command::new(&command);
        process
            .args(&command_args)
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_console(&mut process);
        let mut child = process.spawn().map_err(|e| js_err(e.to_string()))?;
        let pid = child.id();
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (line_tx, line_rx) = mpsc::channel::<Option<String>>();
        // These reader threads block on the child's stdout/stderr and cannot be
        // woken by the interrupt flag. On teardown the child is killed by the
        // `wait` closure or `RuntimeState::drop`, which closes the pipes and
        // lets these readers finish.
        if let Some(stdout) = stdout {
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if line_tx.send(Some(line)).is_err() {
                        return;
                    }
                }
                let _ = line_tx.send(None);
            });
        } else {
            let _ = line_tx.send(None);
        }
        let tail = Arc::new(Mutex::new(String::new()));
        if let Some(stderr) = stderr {
            let tail = tail.clone();
            let id = self.manifest.info.id.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    eprintln!("plugin {id}: {line}");
                    let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
                    tail.push_str(&line);
                    tail.push('\n');
                    if tail.len() > 8 << 10 {
                        let start = tail.len() - (8 << 10);
                        *tail = tail[start..].to_string();
                    }
                }
            });
        }
        let child = Arc::new(Mutex::new(child));
        self.programs.lock().unwrap_or_else(|e| e.into_inner()).push(child.clone());

        let object = Object::new(ctx.clone())?;
        object.set("pid", pid)?;
        let tail_out = tail.clone();
        object.set(
            "errorOutput",
            Function::new(ctx.clone(), move || tail_out.lock().unwrap_or_else(|e| e.into_inner()).clone())?,
        )?;
        let stdin_write = stdin.clone();
        object.set(
            "write",
            Function::new(ctx.clone(), move |text: String| -> Result<(), rquickjs::Error> {
                let mut stdin = stdin_write.lock().unwrap_or_else(|e| e.into_inner());
                match stdin.as_mut() {
                    Some(stdin) => stdin
                        .write_all(text.as_bytes())
                        .map_err(|e| js_err(e.to_string())),
                    None => Err(js_err("the program's input is closed")),
                }
            })?,
        )?;
        let stdin_close = stdin.clone();
        object.set(
            "closeStdin",
            Function::new(ctx.clone(), move || -> Result<(), rquickjs::Error> {
                stdin_close.lock().unwrap_or_else(|e| e.into_inner()).take();
                Ok(())
            })?,
        )?;
        let child_kill = child.clone();
        object.set(
            "kill",
            Function::new(ctx.clone(), move || -> Result<(), rquickjs::Error> {
                let mut child = child_kill.lock().unwrap_or_else(|e| e.into_inner());
                child.kill().map_err(|e| js_err(e.to_string()))
            })?,
        )?;
        let lines = Arc::new(Mutex::new(line_rx));
        object.set(
            "readLine",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>| {
                let (promise, resolve, _) = ctx.promise()?;
                let line = lines.lock().unwrap_or_else(|e| e.into_inner()).recv().ok().flatten();
                match line {
                    Some(line) => resolve.call::<_, ()>((line,))?,
                    None => resolve.call::<_, ()>((Value::new_null(ctx.clone()),))?,
                }
                Ok::<_, rquickjs::Error>(promise)
            })?,
        )?;
        let child_wait = child.clone();
        let interrupt_wait = self.interrupt.clone();
        object.set(
            "wait",
            Function::new(ctx.clone(), move |ctx: Ctx<'js>| {
                let (promise, resolve, _) = ctx.promise()?;
                let code = loop {
                    if interrupt_wait.load(Ordering::Relaxed) {
                        // The plugin is being torn down: stop the child instead
                        // of waiting for it to exit on its own.
                        let mut child = child_wait.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = child.kill();
                        break 1;
                    }
                    match child_wait.lock().unwrap_or_else(|e| e.into_inner()).try_wait() {
                        Ok(Some(status)) => break status.code().unwrap_or(0),
                        Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                        Err(_) => break 1,
                    }
                };
                resolve.call::<_, ()>((code,))?;
                Ok::<_, rquickjs::Error>(promise)
            })?,
        )?;
        Ok(object.into_value())
    }
}

fn js_err(message: impl Into<String>) -> rquickjs::Error {
    rquickjs::Error::new_from_js_message("host", "call", message.into())
}

fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

struct FetchResponse {
    status: u16,
    status_text: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
    /// The answer as it came off the wire, so binary bodies (`arrayBuffer()`)
    /// reach the plugin byte for byte instead of being flattened to text.
    bytes: Vec<u8>,
}

fn native_fetch(
    shared: &Arc<Mutex<Shared>>,
    method: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
    granted: bool,
    timeout: Duration,
    interrupt: Option<&Arc<AtomicBool>>,
) -> Result<FetchResponse, String> {
    let interrupted = |flag: Option<&Arc<AtomicBool>>| {
        flag.is_some_and(|f| f.load(Ordering::Relaxed))
    };
    if interrupted(interrupt) {
        return Err("the plugin was interrupted".into());
    }
    let parsed = url::Url::parse(url).map_err(|e| format!("not a web address: {e}"))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(format!("not a web address: {url}"));
    }
    let host = parsed.host_str().unwrap_or("");
    let (permissions, plugin_rules, settings, storage) = {
        let shared = shared.lock().unwrap_or_else(|e| e.into_inner());
        (
            shared.permissions.clone(),
            shared.request_headers.clone(),
            shared.settings.clone(),
            shared.storage.clone(),
        )
    };
    let local_allowed = granted && !permissions.process.is_empty();
    let allowed = permissions.reaches(host)
        || (local_allowed && (host == "127.0.0.1" || host == "localhost"));
    if !allowed {
        return Err(format!("the plugin can't reach {host}"));
    }
    let mut request_headers = headers.clone();
    if let Some(extra) = headers_for(
        &plugin_rules,
        &permissions,
        &settings,
        &storage,
        &parsed,
        KIND_AUDIO,
    ) {
        for (name, value) in extra {
            request_headers.entry(name).or_insert(value);
        }
    }
    // One shared client keeps its connection pool and TLS sessions alive
    // across the whole app (plugins, community, catalogs, updates): every
    // request still carries its own overall timeout.
    let mut request = jiyin_net::agent().request(method, url).timeout(timeout);
    for (name, value) in &request_headers {
        request = request.set(name, value);
    }
    let result = match body {
        Some(body) => request.send_bytes(body.as_bytes()),
        None => request.call(),
    };
    let response = match result {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(err) => return Err(err.to_string()),
    };
    let status = response.status();
    let status_text = response.status_text().to_string();
    let final_url = response.get_url().to_string();
    let mut out_headers = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for name in response.headers_names() {
        // A header may come more than once: `Set-Cookie` always does when the
        // server sets several cookies, and each line matters on its own.
        // `headers_names` lists a repeated name each time, so take it once.
        if !seen.insert(name.clone()) {
            continue;
        }
        for value in response.all(&name) {
            out_headers.push((name.clone(), value.to_string()));
        }
    }
    // 插件 HTTP 答复必须有硬上限：此前直接 read_to_end 无上限，恶意或异常
    // 插件源返回超大响应会把宿主内存直接吃满。32 MiB 足够普通 API 使用。
    const MAX_PLUGIN_FETCH_BYTES: u64 = 32 * 1024 * 1024;
    if interrupted(interrupt) {
        return Err("the plugin was interrupted".into());
    }
    let mut reader = response
        .into_reader()
        .take(MAX_PLUGIN_FETCH_BYTES.saturating_add(1));
    let mut bytes = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        if interrupted(interrupt) {
            return Err("the plugin was interrupted".into());
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                bytes.extend_from_slice(&buf[..n]);
                if bytes.len() as u64 > MAX_PLUGIN_FETCH_BYTES {
                    return Err(format!(
                        "the answer exceeded the {MAX_PLUGIN_FETCH_BYTES} byte limit"
                    ));
                }
            }
            Err(err) => return Err(format!("reading the answer failed: {err}")),
        }
    }
    let body = String::from_utf8_lossy(&bytes).into_owned();
    Ok(FetchResponse {
        status,
        status_text,
        url: final_url,
        headers: out_headers,
        body,
        bytes,
    })
}

/// One request for a native (`.jplug`) plugin: the same permission rules,
/// header rules and agent as the JavaScript host's `fetch`, with a shorter
/// timeout since a native action runs on the caller's thread.
pub(crate) fn fetch_for_native(
    shared: &Arc<Mutex<Shared>>,
    method: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let granted = shared.lock().unwrap_or_else(|e| e.into_inner()).granted;
    let response = native_fetch(
        shared,
        method,
        url,
        headers,
        body,
        granted,
        timeout,
        None,
    )?;
    Ok((response.status, response.body))
}

fn response_object<'js>(
    ctx: &Ctx<'js>,
    response: FetchResponse,
) -> Result<Value<'js>, rquickjs::Error> {
    let object = Object::new(ctx.clone())?;
    object.set("status", response.status)?;
    object.set("statusText", response.status_text)?;
    object.set("url", response.url)?;
    let headers = Object::new(ctx.clone())?;
    // One value stays a string, as it always did; several become an array so
    // the script side can tell `getSetCookie()` about every line.
    let mut grouped: Vec<(String, Vec<String>)> = Vec::new();
    for (name, value) in response.headers {
        match grouped.iter_mut().find(|(seen, _)| *seen == name) {
            Some((_, values)) => values.push(value),
            None => grouped.push((name, vec![value])),
        }
    }
    for (name, values) in grouped {
        if values.len() == 1 {
            headers.set(name, values.into_iter().next().unwrap_or_default())?;
        } else {
            headers.set(name, values)?;
        }
    }
    object.set("headers", headers)?;
    object.set("body", response.body)?;
    object.set(
        "bytes",
        rquickjs::ArrayBuffer::new(ctx.clone(), response.bytes)?,
    )?;
    Ok(object.into_value())
}

fn url_object<'js>(
    ctx: &Ctx<'js>,
    input: &str,
    base: &str,
) -> Result<Value<'js>, rquickjs::Error> {
    let parsed = if base.is_empty() {
        url::Url::parse(input)
    } else {
        url::Url::parse(base).and_then(|base| base.join(input))
    };
    let parsed = parsed.map_err(|e| js_err(format!("invalid URL: {e}")))?;
    let object = Object::new(ctx.clone())?;
    let port = parsed.port().map(|p| p.to_string()).unwrap_or_default();
    let host = match parsed.port() {
        Some(port) => format!("{}:{port}", parsed.host_str().unwrap_or("")),
        None => parsed.host_str().unwrap_or("").to_string(),
    };
    object.set("href", parsed.as_str())?;
    object.set("protocol", format!("{}:", parsed.scheme()))?;
    object.set("host", host)?;
    object.set("hostname", parsed.host_str().unwrap_or(""))?;
    object.set("port", port)?;
    object.set("pathname", parsed.path())?;
    object.set(
        "search",
        parsed
            .query()
            .map(|q| format!("?{q}"))
            .unwrap_or_default(),
    )?;
    object.set(
        "hash",
        parsed
            .fragment()
            .map(|f| format!("#{f}"))
            .unwrap_or_default(),
    )?;
    object.set("username", parsed.username())?;
    object.set("password", parsed.password().unwrap_or(""))?;
    object.set(
        "origin",
        parsed.origin().ascii_serialization(),
    )?;
    Ok(object.into_value())
}

const PRELUDE: &str = r#"
(function () {
  const g = globalThis;
  g.global = g;
  g.console = {
    log: (...a) => __host_console("log", a.map(x => typeof x === "string" ? x : String(x)).join(" ")),
    info: (...a) => __host_console("info", a.map(x => typeof x === "string" ? x : String(x)).join(" ")),
    warn: (...a) => __host_console("warn", a.map(x => typeof x === "string" ? x : String(x)).join(" ")),
    error: (...a) => __host_console("error", a.map(x => typeof x === "string" ? x : String(x)).join(" "))
  };

  let timerSeq = 0;
  const timers = new Map();
  g.setTimeout = function (fn, ms, ...args) {
    const id = ++timerSeq;
    timers.set(id, { fn, args, at: Date.now() + Math.max(0, ms | 0), every: 0 });
    return id;
  };
  g.setInterval = function (fn, ms, ...args) {
    const id = ++timerSeq;
    const every = Math.max(1, ms | 0);
    timers.set(id, { fn, args, at: Date.now() + every, every });
    return id;
  };
  g.clearTimeout = g.clearInterval = function (id) { timers.delete(id); };
  g.queueMicrotask = function (fn) { Promise.resolve().then(fn); };

  // UTF-8 bridges the plugins expect from the browser. QuickJS has none, so
  // they are written out here once and shared by TextEncoder/TextDecoder and
  // Response.text().
  function __utf8Encode(input) {
    const str = String(input);
    const out = [];
    for (let i = 0; i < str.length; i++) {
      let c = str.charCodeAt(i);
      if (c >= 0xd800 && c <= 0xdbff && i + 1 < str.length) {
        const d = str.charCodeAt(i + 1);
        if (d >= 0xdc00 && d <= 0xdfff) {
          c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00);
          i++;
        } else c = 0xfffd;
      } else if (c >= 0xdc00 && c <= 0xdfff) c = 0xfffd;
      if (c < 0x80) out.push(c);
      else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
      else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
      else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    }
    return new Uint8Array(out);
  }
  function __utf8Decode(bytes, fatal) {
    let out = "";
    let chunk = [];
    const flush = () => {
      if (chunk.length) { out += String.fromCharCode.apply(null, chunk); chunk = []; }
    };
    for (let i = 0; i < bytes.length;) {
      const b0 = bytes[i];
      let cp = 0, extra = 0, ok = true;
      if (b0 < 0x80) cp = b0;
      else if ((b0 & 0xe0) === 0xc0) { cp = b0 & 31; extra = 1; if (cp < 2) ok = false; }
      else if ((b0 & 0xf0) === 0xe0) { cp = b0 & 15; extra = 2; }
      else if ((b0 & 0xf8) === 0xf0) { cp = b0 & 7; extra = 3; if (cp < 1) ok = false; }
      else ok = false;
      if (ok && extra > 0) {
        if (i + extra >= bytes.length) ok = false;
        else {
          for (let j = 1; j <= extra; j++) {
            const b = bytes[i + j];
            if ((b & 0xc0) !== 0x80) { ok = false; break; }
            cp = (cp << 6) | (b & 63);
          }
          if (ok && ((cp > 0x10ffff) || (cp >= 0xd800 && cp <= 0xdfff)
              || (extra === 2 && cp < 0x800) || (extra === 3 && cp < 0x10000))) ok = false;
        }
      }
      if (!ok) {
        if (fatal) throw new TypeError("The encoded data was not valid utf-8");
        cp = 0xfffd;
        extra = 0;
      }
      i += 1 + (ok ? extra : 0);
      if (cp < 0x10000) chunk.push(cp);
      else {
        const n = cp - 0x10000;
        chunk.push(0xd800 + (n >> 10), 0xdc00 + (n & 1023));
      }
      if (chunk.length > 8192) flush();
    }
    flush();
    return out;
  }
  class TextEncoder {
    constructor() { this.encoding = "utf-8"; }
    encode(input) { return __utf8Encode(input === undefined ? "" : input); }
    encodeInto(input, dest) {
      const bytes = __utf8Encode(input === undefined ? "" : input);
      const n = Math.min(bytes.length, dest.length);
      dest.set(bytes.subarray(0, n));
      return { read: String(input).length, written: n };
    }
  }
  class TextDecoder {
    constructor(label, options) {
      this.encoding = String(label || "utf-8").trim().toLowerCase();
      this.fatal = Boolean(options && options.fatal);
      this.ignoreBOM = Boolean(options && options.ignoreBOM);
    }
    decode(input) {
      if (input === undefined || input === null) return "";
      let bytes;
      if (input instanceof ArrayBuffer) bytes = new Uint8Array(input);
      else if (ArrayBuffer.isView(input)) bytes = new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
      else bytes = new Uint8Array(input);
      const enc = this.encoding;
      if (enc === "latin1" || enc === "iso-8859-1" || enc === "windows-1252" || enc === "ascii") {
        const win = enc === "windows-1252";
        const high = [0x20ac,0x81,0x201a,0x0192,0x201e,0x2026,0x2020,0x2021,0x02c6,0x2030,0x0160,0x2039,0x0152,0x8d,0x017d,0x8f,0x90,0x2018,0x2019,0x201c,0x201d,0x2022,0x2013,0x2014,0x02dc,0x2122,0x0161,0x203a,0x0153,0x9d,0x017e,0x0178];
        let out = "";
        for (let i = 0; i < bytes.length; i++) {
          const b = bytes[i];
          out += String.fromCharCode(win && b >= 0x80 && b <= 0x9f ? high[b - 0x80] : b);
        }
        return out;
      }
      return __utf8Decode(bytes, this.fatal);
    }
  }
  g.TextEncoder = TextEncoder;
  g.TextDecoder = TextDecoder;

  g.atob = function (input) {
    const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let clean = String(input == null ? "" : input).replace(/[\t\n\f\r ]/g, "");
    if (clean.length % 4 === 1) throw new TypeError("Invalid character");
    let out = "";
    let buffer = 0, bits = 0;
    for (let i = 0; i < clean.length; i++) {
      const ch = clean[i];
      if (ch === "=") break;
      const v = alphabet.indexOf(ch);
      if (v < 0) throw new TypeError("Invalid character");
      buffer = (buffer << 6) | v;
      bits += 6;
      if (bits >= 8) { bits -= 8; out += String.fromCharCode((buffer >> bits) & 255); }
    }
    return out;
  };
  g.btoa = function (input) {
    const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const s = String(input == null ? "" : input);
    let out = "";
    for (let i = 0; i < s.length; i += 3) {
      const a = s.charCodeAt(i), b = i + 1 < s.length ? s.charCodeAt(i + 1) : 0, c = i + 2 < s.length ? s.charCodeAt(i + 2) : 0;
      if (a > 255 || b > 255 || c > 255) throw new TypeError("Invalid character");
      const n = (a << 16) | (b << 8) | c;
      out += alphabet[(n >> 18) & 63] + alphabet[(n >> 12) & 63];
      out += i + 1 < s.length ? alphabet[(n >> 6) & 63] : "=";
      out += i + 2 < s.length ? alphabet[n & 63] : "=";
    }
    return out;
  };

  g.__runTimers = function () {
    const now = Date.now();
    for (const [id, t] of Array.from(timers)) {
      if (t.at <= now) {
        try { t.fn(...t.args); } catch (e) { console.error(e); }
        if (t.every) t.at = now + t.every; else timers.delete(id);
      }
    }
  };
  g.__nextTimerDelay = function () {
    let delay = Infinity;
    const now = Date.now();
    for (const t of timers.values()) delay = Math.min(delay, Math.max(0, t.at - now));
    return delay;
  };

  class URLSearchParams {
    constructor(init) {
      this._pairs = [];
      if (typeof init === "string") {
        const text = init.startsWith("?") ? init.slice(1) : init;
        for (const part of text.split("&")) {
          if (!part) continue;
          const i = part.indexOf("=");
          if (i < 0) this._pairs.push([dec(part), ""]);
          else this._pairs.push([dec(part.slice(0, i)), dec(part.slice(i + 1))]);
        }
      } else if (Array.isArray(init)) {
        for (const [k, v] of init) this._pairs.push([String(k), String(v)]);
      } else if (init && typeof init === "object") {
        for (const k of Object.keys(init)) this._pairs.push([k, String(init[k])]);
      }
    }
    append(k, v) { this._pairs.push([String(k), String(v)]); }
    set(k, v) {
      k = String(k);
      this._pairs = this._pairs.filter(p => p[0] !== k);
      this._pairs.push([k, String(v)]);
    }
    get(k) { const p = this._pairs.find(p => p[0] === String(k)); return p ? p[1] : null; }
    getAll(k) { return this._pairs.filter(p => p[0] === String(k)).map(p => p[1]); }
    has(k) { return this._pairs.some(p => p[0] === String(k)); }
    delete(k) { this._pairs = this._pairs.filter(p => p[0] !== String(k)); }
    forEach(cb, thisArg) { for (const [k, v] of this._pairs) cb.call(thisArg, v, k, this); }
    entries() { return this._pairs[Symbol.iterator](); }
    keys() { return this._pairs.map(p => p[0])[Symbol.iterator](); }
    values() { return this._pairs.map(p => p[1])[Symbol.iterator](); }
    [Symbol.iterator]() { return this.entries(); }
    toString() { return this._pairs.map(([k, v]) => enc(k) + "=" + enc(v)).join("&"); }
  }

  class URL {
    constructor(input, base) {
      const p = __native_url(String(input), base ? String(base) : "");
      this._origin = p.origin;
      this._pathname = p.pathname;
      this.protocol = p.protocol;
      this.host = p.host;
      this.hostname = p.hostname;
      this.port = p.port;
      this.username = p.username;
      this.password = p.password;
      this.hash = p.hash;
      this.searchParams = new URLSearchParams(p.search);
      Object.defineProperty(this, "href", { get: () => this.toString(), enumerable: true });
      Object.defineProperty(this, "search", {
        get: () => { const q = this.searchParams.toString(); return q ? "?" + q : ""; },
        enumerable: true
      });
    }
    get pathname() { return this._pathname; }
    set pathname(v) { this._pathname = String(v); }
    get origin() { return this._origin; }
    toString() {
      const auth = this.username ? this.username + (this.password ? ":" + this.password : "") + "@" : "";
      return this.protocol + "//" + auth + this.host + this.pathname + this.search + this.hash;
    }
    toJSON() { return this.toString(); }
  }
  g.URL = URL;
  g.URLSearchParams = URLSearchParams;
  function enc(s) { return encodeURIComponent(s).replace(/%20/g, "+"); }
  function dec(s) { try { return decodeURIComponent(s.replace(/\+/g, " ")); } catch (e) { return s; } }

  class Headers {
    constructor(init) {
      this._map = {};
      if (init && typeof init.forEach === "function" && !Array.isArray(init)) {
        init.forEach((v, k) => this.append(k, v));
      } else if (init && Array.isArray(init)) {
        for (const [k, v] of init) this.append(k, v);
      } else if (init) {
        for (const k of Object.keys(init)) {
          const v = init[k];
          if (Array.isArray(v)) for (const one of v) this.append(k, one);
          else this.append(k, v);
        }
      }
    }
    _lines(k) {
      const key = String(k).toLowerCase();
      return Object.prototype.hasOwnProperty.call(this._map, key) ? this._map[key] : null;
    }
    set(k, v) { this._map[String(k).toLowerCase()] = [String(v)]; }
    append(k, v) {
      const key = String(k).toLowerCase();
      if (!Object.prototype.hasOwnProperty.call(this._map, key)) this._map[key] = [];
      this._map[key].push(String(v));
    }
    get(k) { const lines = this._lines(k); return lines ? lines.join(", ") : null; }
    getSetCookie() { const lines = this._lines("set-cookie"); return lines ? lines.slice() : []; }
    has(k) { return this._lines(k) !== null; }
    delete(k) { delete this._map[String(k).toLowerCase()]; }
    forEach(cb, thisArg) { for (const k of Object.keys(this._map)) cb.call(thisArg, this._map[k].join(", "), k, this); }
    entries() { return Object.keys(this._map).map(k => [k, this._map[k].join(", ")])[Symbol.iterator](); }
    keys() { return Object.keys(this._map)[Symbol.iterator](); }
    values() { return Object.keys(this._map).map(k => this._map[k].join(", "))[Symbol.iterator](); }
    [Symbol.iterator]() { return this.entries(); }
    toObject() {
      const out = {};
      for (const k of Object.keys(this._map)) {
        out[k] = k === "set-cookie" ? this._map[k].slice() : this._map[k].join(", ");
      }
      return out;
    }
  }
  g.Headers = Headers;

  class AbortSignal {
    constructor() {
      this.aborted = false;
      this.reason = undefined;
      this.onabort = null;
      this._listeners = [];
    }
    addEventListener(type, fn) {
      if (type === "abort" && typeof fn === "function") this._listeners.push(fn);
    }
    removeEventListener(type, fn) {
      if (type === "abort") this._listeners = this._listeners.filter(f => f !== fn);
    }
    throwIfAborted() {
      if (this.aborted) throw this.reason || abortError();
    }
    _fire() {
      const event = { type: "abort", target: this, currentTarget: this };
      if (typeof this.onabort === "function") {
        try { this.onabort(event); } catch (e) { console.error(e); }
      }
      for (const fn of this._listeners.slice()) {
        try { fn(event); } catch (e) { console.error(e); }
      }
    }
  }
  function abortError() {
    const err = new Error("The operation was aborted");
    err.name = "AbortError";
    return err;
  }
  class AbortController {
    constructor() { this.signal = new AbortSignal(); }
    abort(reason) {
      if (this.signal.aborted) return;
      this.signal.aborted = true;
      this.signal.reason = reason === undefined ? abortError() : reason;
      this.signal._fire();
    }
  }
  g.AbortSignal = AbortSignal;
  g.AbortController = AbortController;

  class Response {
    constructor(r) {
      this.status = r.status;
      this.statusText = r.statusText || "";
      this.ok = r.status >= 200 && r.status < 300;
      this.url = r.url || "";
      this.redirected = false;
      this.headers = new Headers(r.headers || {});
      this._raw = r.bytes || null;
      this._body = r.body == null ? "" : String(r.body);
    }
    _bytes() {
      if (this._raw) return new Uint8Array(this._raw);
      const text = this._body;
      const out = new Uint8Array(text.length);
      for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i) & 255;
      return out;
    }
    _text() {
      if (this._raw) return __utf8Decode(new Uint8Array(this._raw), false);
      return this._body;
    }
    text() { return Promise.resolve(this._text()); }
    json() { return new Promise((ok, bad) => { try { ok(JSON.parse(this._text())); } catch (e) { bad(e); } }); }
    arrayBuffer() {
      const bytes = this._bytes();
      return Promise.resolve(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
    }
    blob() {
      const raw = this._bytes().slice();
      return Promise.resolve({
        size: raw.length,
        type: this.headers.get("content-type") || "",
        arrayBuffer: () => Promise.resolve(raw.buffer),
        text: () => Promise.resolve(__utf8Decode(raw, false)),
      });
    }
    clone() {
      return new Response({
        status: this.status,
        statusText: this.statusText,
        url: this.url,
        headers: this.headers.toObject(),
        body: this._body,
        bytes: this._raw ? this._raw.slice(0) : undefined,
      });
    }
  }
  g.Response = Response;

  g.fetch = function (input, init) {
    init = init || {};
    return new Promise((ok, bad) => {
      try {
        if (init.signal && init.signal.aborted) {
          bad(init.signal.reason || abortError());
          return;
        }
        const url = typeof input === "string" ? input : String(input);
        const headers = {};
        if (init.headers && typeof init.headers.forEach === "function") init.headers.forEach((v, k) => headers[k] = String(v));
        else if (init.headers) Object.assign(headers, init.headers);
        const body = init.body == null ? undefined : String(init.body);
        const r = __native_fetch(String(init.method || "GET").toUpperCase(), url, headers, body);
        if (r && r.error) bad(new Error(r.error));
        else ok(new Response(r));
      } catch (e) { bad(e); }
    });
  };

  g.__hostCall = function (fn, arg) {
    return Promise.resolve().then(() => fn(arg)).then(
      (value) => ({ ok: true, value: value === undefined ? null : value }),
      (e) => ({ ok: false, code: (e && typeof e === "object" && e.code) || "", message: (e && typeof e === "object" && e.message) || String(e) })
    );
  };
})();
"#;
