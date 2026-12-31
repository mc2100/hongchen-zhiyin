# 红尘之音原生插件（`.jplug`）

原生插件（`.jplug`）是运行在红尘之音内置 Rust 解释器中的音源插件（无需 QuickJS）。A native plugin is a music source that runs inside the app's Rust interpreter
instead of a QuickJS worker. Its `plugin.json` is the same as any other
plugin's — the only difference is that `main` points to a `.jplug` file
(JSON). Nothing is compiled at load time, no JS engine is started, and every
call stays in-process, so a native plugin starts instantly and costs a few
kilobytes of memory.

```json
{
  "id": "apple-previews",
  "name": "Apple Previews",
  "version": "1.0.0",
  "main": "main.jplug",
  "playback": "stream",
  "permissions": { "network": ["itunes.apple.com"] }
}
```

A complete, working example lives in `examples/apple-previews`. Copy that
folder into `%APPDATA%\jiyin\plugins\apple-previews`, write `true` into
`granted.json` there to allow its network host, restart the app and pick it
from the source menu.

## File shape

```json
{
  "format": 1,
  "consts": { "api": "https://itunes.apple.com" },
  "actions": {
    "search": { "let": {}, "steps": [], "return": {} }
  }
}
```

* `format` is `1` (or `"jiyin-native/1"`).
* `consts` are plain JSON values available to every action.
* `actions` maps an export name (`search`, `stream`, `home`, `playlists`,
  `playlist`, `album`, `artist`, `liked`, `recent`, `browse`, `isLiked`, `like`,
  `lyrics`, `comments`, …) to an action object. Only the actions you write are
  exported, exactly like `export const methods` in a JS plugin.
* Action fields: `let` (a map of names to expressions, evaluated first),
  `steps` (run in order), `return` (a template returned as JSON).

### Request parameters

The call's JSON parameters are available as variables by name — `query`,
`kind`, `offset`, `id`, `ids`, `on`, `page`, `quality`, `trackId` — and as the
whole object under `params`. A `null` / missing parameter is `null`.

### Steps

| step | what it does |
| --- | --- |
| `http` | Sends a request. Fields: `method` (default `GET`), `url`, `query` (object appended as query string), `headers`, `json` (body), `form` (form body), `body` (raw text), `bearer` (adds `Authorization: Bearer …`), `expect` (`"json"` or `"text"`, default `json`), `save` (variable name for the result), `timeout` (seconds, 1–600). Non-2xx responses fail the call. |
| `let` / `set` | Evaluates every value and binds them as variables. |
| `if` | `{ "if": cond, "then": [steps], "else": [steps] }`. |
| `foreach` | `{ "foreach": { "of": expr, "as": "name", "steps": [...] } }`; the current index is `__index`. |
| `store` | Saves values in the plugin's persistent storage (`data_dir/storage.json`): `{ "store": { "key": expr } }`. |
| `fail` | Fails the call with a message. |
| `return` | Returns a template immediately. |

### Templates

Any JSON value in `return`, `let`, `set`, `http` and other step fields is a
template:

* A string containing `{{ expr }}` is interpolated.
* A string that is **only** `{{ expr }}` evaluates to the raw value (number,
  array, object…), not a string.
* Arrays and plain objects are walked recursively.
* `{ "$expr": expr }` yields the raw value of an expression.
* `{ "$map": { "of": expr, "as": "name", "to": template } }` maps an array.
* `{ "$join": { "of": expr, "sep": "," } }`
* `{ "$if": [cond, then, else] }`
* `{ "$concat": [a, b, …] }`, `{ "$len": expr }`, `{ "$first": expr }`,
  `{ "$last": expr }`, `{ "$default": [value, fallback] }`

### Expressions

Literals `true`, `false`, `null`, numbers, single- or double-quoted strings;
variables; `a.b`, `a[0]`, `a.length`; operators `??`, `||`, `&&`,
`== != < <= > >=`, `+ - * / %`, unary `!` and `-`; grouping with `( )`.
`+` adds numbers and concatenates strings.

Functions: `len string number bool lower upper trim urlencode base64 replace
join contains first last slice get coalesce default keys setting t fail`.

* `setting(key)` reads the plugin's setting.
* `t(text)` translates through the plugin's `locales/<lang>.json` using the
  app's current language.

## Returning data

`return` values are the same JSON shapes as a JS plugin's exports: a `Track`,
a `SearchResult` (`{ "tracks": [...], "more": false }`), a `Browse` page, a
`Stream` (`{ "url": "…", "type": "m4a" }`), etc. See `crates/jiyin-core/src/model.rs`.