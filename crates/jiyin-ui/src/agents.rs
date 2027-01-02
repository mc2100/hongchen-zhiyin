//! Coding agents over MCP: the server the app runs on a socket only the
//! listener can reach, the bridge `<app> mcp` gives an agent on stdio, and the
//! tools agents use to see and drive what plays, after `agents.go` and
//! `agent_calls.go` in MyGo Music.

use gpui_kit::*;
use jiyin_core::{Album, AlbumPage, Artist, ArtistPage, Playlist, SearchKind, Show, Source, Station, Track};
use jiyin_player::{Player, Repeat};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const SERVER_NAME: &str = "jiyin-music";
const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const ACTIVITY_KEPT: usize = 5;
const TRACKS_KEPT: usize = 5000;

/// Longest single request line we accept; a pathological line is dropped
/// instead of being buffered into memory.
const MAX_LINE_BYTES: usize = 1 << 20;
/// Looped-back agent sessions we keep alive at once; extra connections are
/// closed right away.
const MAX_SESSIONS: usize = 16;
/// Idle timeout on a session socket: after this much read/write inactivity
/// the thread is reclaimed.
const SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Accept loop poll period while the listener is non-blocking.
const ACCEPT_POLL_MS: u64 = 20;

/// In-memory mirror of the `agents` setting; `settings.rs` writes it back
/// through `set_enabled`, the socket reads it instead of parsing settings.json
/// on every tool call.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Weak handle to the live host so `set_enabled` can start/stop its listener
/// without a crate-wide handle.
static HOST: OnceLock<Mutex<Option<Weak<AgentHost>>>> = OnceLock::new();
/// Live session count, bounded by `MAX_SESSIONS`.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
/// Mixed into the token so two listeners in one process differ.
static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Something an agent did, for the settings page and its toast.
#[derive(Clone)]
pub struct AgentActivity {
    pub who: String,
    pub what: String,
    pub at: SystemTime,
    pub stamp: u64,
}

/// What the app keeps of coding agents, shared by the socket threads, the
/// ticker and the settings page.
pub struct AgentState {
    sessions: Mutex<Vec<(u64, String)>>,
    activity: Mutex<VecDeque<AgentActivity>>,
    tracks: Mutex<HashMap<String, Track>>,
    rev: AtomicU64,
}

impl AgentState {
    fn new() -> Self {
        Self {
            sessions: Mutex::new(Vec::new()),
            activity: Mutex::new(VecDeque::new()),
            tracks: Mutex::new(HashMap::new()),
            rev: AtomicU64::new(1),
        }
    }

    pub fn rev(&self) -> u64 {
        self.rev.load(Ordering::Relaxed)
    }

    fn bumped(&self) {
        self.rev.fetch_add(1, Ordering::Relaxed);
    }

    fn set_session(&self, id: u64, name: Option<String>) {
        if let Ok(mut sessions) = self.sessions.lock() {
            if let Some(name) = name {
                if let Some(entry) = sessions.iter_mut().find(|(at, _)| *at == id) {
                    entry.1 = name;
                } else {
                    sessions.push((id, name));
                }
                self.bumped();
            } else {
                sessions.retain(|(at, _)| *at != id);
                self.bumped();
            }
        }
    }

    /// The names of the agents connected, each once, in the order they came.
    pub fn connected(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(sessions) = self.sessions.lock() {
            for (_, name) in sessions.iter() {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
        }
        out
    }

    pub fn is_connected(&self, name: &str) -> bool {
        self.connected().iter().any(|n| n == name)
    }

    pub fn activity(&self) -> Vec<AgentActivity> {
        self.activity
            .lock()
            .map(|list| list.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn log(&self, who: &str, what: impl Into<String>) {
        let stamp = self.rev.fetch_add(1, Ordering::Relaxed) + 1;
        if let Ok(mut list) = self.activity.lock() {
            list.push_front(AgentActivity {
                who: who.to_string(),
                what: what.into(),
                at: SystemTime::now(),
                stamp,
            });
            while list.len() > ACTIVITY_KEPT {
                list.pop_back();
            }
        }
    }

    fn remember(&self, tracks: &[Track], sources: &[Arc<dyn Source>]) {
        if let Ok(mut map) = self.tracks.lock() {
            for track in tracks {
                let source = track
                    .source
                    .clone()
                    .or_else(|| {
                        sources
                            .iter()
                            .find(|s| s.info().id == source_of(track))
                            .map(|s| s.info().id)
                    })
                    .unwrap_or_else(|| "local".into());
                let key = format!("track:{source}:{}", track.id);
                if map.len() >= TRACKS_KEPT && !map.contains_key(&key) {
                    if let Some(old) = map.keys().next().cloned() {
                        map.remove(&old);
                    }
                }
                map.insert(key, track.clone());
            }
        }
    }

    fn track(&self, key: &str) -> Option<Track> {
        self.tracks.lock().ok().and_then(|map| map.get(key).cloned())
    }
}

fn source_of(track: &Track) -> String {
    track.source.clone().unwrap_or_else(|| "local".into())
}

/// A call the agent bridge asks the UI thread to do.
pub enum AgentUiCall {
    Show {
        view: String,
        reply: mpsc::Sender<Result<String, String>>,
    },
    Volume(f32),
    Liked {
        source: String,
        id: String,
        reply: mpsc::Sender<Option<bool>>,
    },
    /// Tunes the player to a station of a source.
    PlayStation {
        source: String,
        station: Station,
        reply: mpsc::Sender<Result<(), String>>,
    },
    /// A playlist was made or changed at a source: the app's lists and open
    /// playlist page are asked for anew.
    LibraryChanged {
        source: String,
        playlist: Option<String>,
    },
    /// A song was liked or unliked at a source.
    LikedSet {
        source: String,
        id: String,
        liked: bool,
    },
}

/// Player/sources/ui handles handed to every session thread; the host keeps
/// an `Arc` so later enable/disable cycles can reuse them.
struct ServeCtx {
    player: Player,
    sources: Vec<Arc<dyn Source>>,
    ui_tx: mpsc::Sender<AgentUiCall>,
    next_id: Mutex<u64>,
}

impl ServeCtx {
    fn next_id(&self) -> u64 {
        let Ok(mut g) = self.next_id.lock() else { return 0 };
        let id = *g;
        *g += 1;
        id
    }
}

/// Where agents reach the app: the listener's port file and the shared state.
/// The listener only exists while agents are enabled; the port and token in
/// the port file belong to the current binding.
pub struct AgentHost {
    pub state: Arc<AgentState>,
    listener: Mutex<Option<TcpListener>>,
    port: Mutex<u16>,
    token: Mutex<String>,
    running: AtomicBool,
    ctx: Arc<ServeCtx>,
    data_dir: PathBuf,
}

/// Whether coding agents may use the app over MCP, mirrored in memory.
pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Starts or stops the agent listener to match the `agents` setting. The
/// settings layer calls this after persisting the new value; with no host
/// registered yet (early startup) it only updates the atomic flag.
pub(crate) fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
    let weak = HOST
        .get()
        .and_then(|g| g.lock().ok())
        .and_then(|g| g.as_ref().cloned());
    if let Some(weak) = weak {
        if let Some(host) = weak.upgrade() {
            if on {
                let _ = host.bind_listener();
            } else {
                host.stop_listener();
            }
        }
    }
}

/// Reads the `agents` boolean from settings.json, used once at startup to set
/// the initial flag; absent or unreadable means off.
fn read_initial_enabled(data_dir: &Path) -> bool {
    let path = data_dir.join("settings.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.get("agents").and_then(|b| b.as_bool()))
        .unwrap_or(false)
}

/// Starts the agent host. It only binds and writes `agents.port` when agents
/// are enabled in settings; otherwise the loopback port is left closed and
/// any stale port file is removed. Re-enabling later goes through
/// `set_enabled(true)`.
pub fn start(
    player: Player,
    sources: Vec<Arc<dyn Source>>,
    data_dir: PathBuf,
    ui_tx: mpsc::Sender<AgentUiCall>,
) -> Option<Arc<AgentHost>> {
    let initial = read_initial_enabled(&data_dir);
    ENABLED.store(initial, Ordering::Relaxed);
    let host = Arc::new(AgentHost {
        state: Arc::new(AgentState::new()),
        listener: Mutex::new(None),
        port: Mutex::new(0),
        token: Mutex::new(String::new()),
        running: AtomicBool::new(false),
        ctx: Arc::new(ServeCtx {
            player,
            sources,
            ui_tx,
            next_id: Mutex::new(1),
        }),
        data_dir: data_dir.clone(),
    });
    HOST.get_or_init(|| Mutex::new(Some(Arc::downgrade(&host))));
    if initial {
        let _ = host.bind_listener();
    } else {
        let _ = std::fs::remove_file(port_path(&data_dir));
    }
    Some(host)
}

impl AgentHost {
    fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn token(&self) -> String {
        self.token.lock().ok().map(|g| g.clone()).unwrap_or_default()
    }

    /// Binds a fresh loopback listener, writes the port file with a fresh
    /// token, and starts the accept thread. No-op when already listening.
    fn bind_listener(self: &Arc<AgentHost>) -> Result<(), String> {
        if self.running.load(Ordering::Relaxed) {
            return Ok(());
        }
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|e| format!("bind failed: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| e.to_string())?
            .port();
        let _ = listener.set_nonblocking(true);
        let token = generate_token();
        let text = encode_port_file(port, &token);
        std::fs::write(port_path(&self.data_dir), text.as_bytes())
            .map_err(|e| format!("write agents.port: {e}"))?;
        if let Ok(mut g) = self.listener.lock() {
            *g = Some(listener);
        }
        if let Ok(mut g) = self.port.lock() {
            *g = port;
        }
        if let Ok(mut g) = self.token.lock() {
            *g = token;
        }
        self.running.store(true, Ordering::Relaxed);
        self.spawn_accept();
        Ok(())
    }

    /// Closes the listener, drops the port file and lets the accept thread
    /// exit; existing sessions finish on their own.
    fn stop_listener(&self) {
        self.running.store(false, Ordering::Relaxed);
        if let Ok(mut g) = self.listener.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.port.lock() {
            *g = 0;
        }
        if let Ok(mut g) = self.token.lock() {
            *g = String::new();
        }
        let _ = std::fs::remove_file(port_path(&self.data_dir));
    }

    fn spawn_accept(self: &Arc<AgentHost>) {
        // The accept thread owns a strong clone of the host; it drops out of
        // the loop once the listener is removed or the running flag clears.
        let host = self.clone();
        let _ = std::thread::Builder::new()
            .name("jiyin-agents".into())
            .spawn(move || accept_loop(host));
    }

    /// Takes the listener clone for one accept attempt, if any.
    fn listener_clone(&self) -> Option<TcpListener> {
        self.listener
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(|l| l.try_clone().ok()))
    }
}

fn accept_loop(host: Arc<AgentHost>) {
    loop {
        if !host.running.load(Ordering::Relaxed) {
            break;
        }
        let Some(listener) = host.listener_clone() else {
            break;
        };
        match listener.accept() {
            Ok((stream, _)) => {
                let active = ACTIVE.fetch_add(1, Ordering::Relaxed);
                if active >= MAX_SESSIONS {
                    ACTIVE.fetch_sub(1, Ordering::Relaxed);
                    let _ = stream.shutdown(Shutdown::Both);
                    continue;
                }
                let id = host.ctx.next_id();
                let host2 = host.clone();
                let ctx = host.ctx.clone();
                let spawned = std::thread::Builder::new()
                    .name("jiyin-agent-session".into())
                    .spawn(move || {
                        serve_connection(&host2, &ctx, id, stream);
                        ACTIVE.fetch_sub(1, Ordering::Relaxed);
                    });
                if let Err(_) = spawned {
                    // Thread didn't start: the ACTIVE reservation never reaches a
                    // session thread, so release it here; the `stream` was moved
                    // into the closure above, and on spawn failure the closure is
                    // dropped, which closes the socket. Otherwise the counter
                    // would leak until MAX_SESSIONS blocks every later connection.
                    ACTIVE.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(ACCEPT_POLL_MS));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(ACCEPT_POLL_MS));
            }
        }
    }
}

/// Generates a 32-char hex token: nanoseconds, pid, a process-local counter
/// and two salt rounds through `DefaultHasher`.
///
/// This is **not** a CSPRNG: there is no system random source available here
/// (no `rand` dependency, `/dev/urandom` doesn't apply on Windows). The token
/// is a non-fixed, non-port-only handshake secret for the 127.0.0.1 loopback
/// socket only; it guards against a local unrelated process connecting to the
/// agent port, not against a network attacker.
fn generate_token() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let counter = TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut h = DefaultHasher::new();
    h.write_u64(now);
    h.write_u64(pid);
    h.write_u64(counter);
    h.write(b"jiyin-agents-salt-1");
    let a = h.finish();
    h.write_u64(a);
    h.write(b"jiyin-agents-salt-2");
    let b = h.finish();
    format!("{a:016x}{b:016x}")
}

/// Serializes the port file: `{"port":u16,"token":String}`.
fn encode_port_file(port: u16, token: &str) -> String {
    json!({ "port": port, "token": token }).to_string()
}

/// Parses the port file. The current form is JSON with `port` and `token`;
/// the old plain-number form is accepted with an empty token (such a bridge
/// can never pass the hello check).
fn parse_port_file(text: &str) -> Option<(u16, String)> {
    let text = text.trim();
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        // A JSON document that isn't an object with a port (a bare number,
        // say) falls through to the plain-number form below.
        if let Some(port) = value
            .get("port")
            .and_then(|p| p.as_u64())
            .and_then(|p| u16::try_from(p).ok())
        {
            let token = value
                .get("token")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            return Some((port, token));
        }
    }
    let port = text.parse::<u16>().ok()?;
    Some((port, String::new()))
}

/// Hello token check: a non-empty expected token must match the one the
/// bridge sent.
fn token_ok(expected: &str, got: Option<&str>) -> bool {
    let Some(got) = got else { return false };
    !expected.is_empty() && expected == got
}

/// One bounded request line from a session socket, or why the read stopped.
#[derive(Debug)]
enum BoundedLine {
    /// A non-empty, trimmed request line.
    Line(String),
    /// Clean EOF or a read error: stop the session.
    Closed,
    /// The pending line crossed MAX_LINE_BYTES before any newline arrived.
    TooLong,
}

/// Reads one newline-terminated line without ever buffering past
/// `MAX_LINE_BYTES`: each freshly read chunk is checked against the limit
/// before it is appended, so a peer that never sends a newline can't grow the
/// memory until the idle timeout.
fn read_bounded_line(reader: &mut impl BufRead) -> BoundedLine {
    let mut buf = Vec::new();
    loop {
        let available = match reader.fill_buf() {
            Ok(chunk) if chunk.is_empty() => return closed_or_line(&buf),
            Ok(chunk) => chunk,
            Err(_) => return closed_or_line(&buf),
        };
        let newline = available.iter().position(|&b| b == b'\n');
        // Include the newline itself in the consumed slice.
        let take = newline.map(|i| i + 1).unwrap_or(available.len());
        if buf.len() + take > MAX_LINE_BYTES {
            return BoundedLine::TooLong;
        }
        buf.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            return BoundedLine::Line(String::from_utf8_lossy(&buf).trim().to_string());
        }
    }
}

fn closed_or_line(buf: &[u8]) -> BoundedLine {
    if buf.is_empty() {
        BoundedLine::Closed
    } else {
        BoundedLine::Line(String::from_utf8_lossy(buf).trim().to_string())
    }
}

fn serve_connection(host: &Arc<AgentHost>, ctx: &Arc<ServeCtx>, id: u64, stream: TcpStream) {
    // Reclaim idle sessions rather than holding a socket open forever.
    let _ = stream.set_read_timeout(Some(SESSION_IDLE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SESSION_IDLE_TIMEOUT));
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let mut writer = writer_stream;
    let mut reader = BufReader::with_capacity(64 * 1024, stream);
    let mut who: Option<String> = None;
    let mut hello_seen = false;
    let mut authenticated = false;
    let expected_token = host.token();
    let player = &ctx.player;
    let sources = &ctx.sources;
    let ui_tx = &ctx.ui_tx;

    loop {
        let line = match read_bounded_line(&mut reader) {
            BoundedLine::Closed => break,
            BoundedLine::TooLong => {
                let _ = writeln!(
                    writer,
                    "{}",
                    json!({ "id": Value::Null, "error": "line too long: agent message exceeds 1MB" })
                );
                let _ = writer.flush();
                break;
            }
            BoundedLine::Line(line) => line,
        };
        if line.is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let req_id = message.get("id").cloned().unwrap_or(Value::Null);
        let method = message
            .get("method")
            .and_then(|m| m.as_str())
            .unwrap_or_default()
            .to_string();
        let params = message.get("params").cloned().unwrap_or(json!({}));
        match method.as_str() {
            "agent/hello" => {
                let got_token = params.get("token").and_then(|t| t.as_str());
                if !token_ok(&expected_token, got_token) {
                    let _ = writeln!(
                        writer,
                        "{}",
                        json!({ "id": req_id, "error": "unauthorized: agent/hello needs the token from agents.port" })
                    );
                    let _ = writer.flush();
                    break;
                }
                authenticated = true;
                let name = client_name(&params);
                note_hello(&mut hello_seen, host, id, &mut who, name);
                let _ = writeln!(writer, "{}", json!({ "id": req_id, "result": {} }));
                let _ = writer.flush();
            }
            "ping" => {
                if !authenticated {
                    let _ = writeln!(
                        writer,
                        "{}",
                        json!({ "id": req_id, "error": "agent/hello with the token is required" })
                    );
                    let _ = writer.flush();
                    continue;
                }
                let _ = writeln!(writer, "{}", json!({ "id": req_id, "result": {} }));
                let _ = writer.flush();
            }
            "tools/call" => {
                if !authenticated {
                    let _ = writeln!(
                        writer,
                        "{}",
                        json!({ "id": req_id, "error": "agent/hello with the token is required" })
                    );
                    let _ = writer.flush();
                    continue;
                }
                let name = params
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or_default()
                    .to_string();
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let result = if enabled() {
                    let who_name = who.clone().unwrap_or_else(|| "An agent".into());
                    call_tool(&who_name, &name, &args, host, player, sources, ui_tx)
                } else {
                    Err("Coding agents are turned off in Hongchen Zhiyin. The user can turn them on in Settings, under Coding Agents.".to_string())
                };
                let answer = match result {
                    Ok(value) => {
                        let text = match value {
                            Value::String(text) => text,
                            other => serde_json::to_string(&other).unwrap_or_default(),
                        };
                        json!({ "content": [{ "type": "text", "text": text }] })
                    }
                    Err(err) => json!({
                        "content": [{ "type": "text", "text": err }],
                        "isError": true
                    }),
                };
                let _ = writeln!(writer, "{}", json!({ "id": req_id, "result": answer }));
                let _ = writer.flush();
            }
            _ => {
                if !authenticated {
                    let _ = writeln!(
                        writer,
                        "{}",
                        json!({ "id": req_id, "error": "agent/hello with the token is required" })
                    );
                    let _ = writer.flush();
                    continue;
                }
                let _ = writeln!(
                    writer,
                    "{}",
                    json!({ "id": req_id, "error": format!("Method not found: {method}") })
                );
                let _ = writer.flush();
            }
        }
    }
    host.state.set_session(id, None);
}

fn note_hello(
    hello_seen: &mut bool,
    host: &Arc<AgentHost>,
    id: u64,
    who: &mut Option<String>,
    name: Option<String>,
) {
    if name.is_some() {
        *hello_seen = true;
        *who = name.clone();
        host.state.set_session(id, name);
    } else if !*hello_seen {
        host.state.set_session(id, Some("An agent".into()));
    }
}

/// The friendly name an agent is known by, as `agentName` in `agents.go`.
fn client_name(params: &Value) -> Option<String> {
    let client = params.get("client")?;
    let name = client.get("name").and_then(|v| v.as_str()).unwrap_or_default();
    let title = client.get("title").and_then(|v| v.as_str()).unwrap_or_default();
    let n = format!("{name} {title}").to_lowercase();
    for (needle, known) in [
        ("claude-code", "Claude Code"),
        ("claude code", "Claude Code"),
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("cursor", "Cursor"),
        ("visual studio code", "VS Code"),
        ("vscode", "VS Code"),
        ("gemini", "Gemini CLI"),
        ("windsurf", "Windsurf"),
        ("zed", "Zed"),
        ("opencode", "opencode"),
        ("goose", "Goose"),
        ("cline", "Cline"),
        ("amp", "Amp"),
    ] {
        if n.contains(needle) {
            return Some(known.into());
        }
    }
    if !title.is_empty() {
        return Some(title.into());
    }
    if !name.is_empty() {
        return Some(name.into());
    }
    None
}

// ---------------------------------------------------------------------------
// What agents see: instructions, tools and prompts (`agent_tools.go`).

const INSTRUCTIONS: &str = "Hongchen Zhiyin (MyGo Music compatible) is the music player on this computer: the user's local files, and whatever services their plugins add. These tools see and change what it plays.

- Results come with refs, such as \"track:local:42\" or \"playlist:netease:123\". Pass them back as they are to play, get_details, like or the playlist tools.
- To play something by name, search and pick the best match, or give play a query to play the top song found. For a mood or a genre, a playlist or an album usually fits better than one song.
- play replaces the queue unless mode says \"next\" (after the song playing) or \"last\" (the end of the queue).
- Only change what's playing when the user asks. Keep what you say about music short.";

fn annotations(title: &str, read_only: bool, destructive: bool, idempotent: bool, open_world: bool) -> Value {
    json!({
        "title": title,
        "readOnlyHint": read_only,
        "destructiveHint": destructive,
        "idempotentHint": idempotent,
        "openWorldHint": open_world
    })
}

fn tool(name: &str, title: &str, ann: Value, description: &str, schema: Value) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": schema,
        "annotations": ann
    })
}

fn tool_defs() -> Vec<Value> {
    vec![
        tool("get_now_playing", "Now Playing", annotations("Now Playing", true, false, true, false),
            "What the music player is playing: the song, whether it's playing or paused, how far in, the line of lyrics being sung, the volume, shuffle and repeat, and the next few songs.",
            json!({"type":"object","properties":{}})),
        tool("control_playback", "Control Playback", annotations("Control Playback", false, false, false, false),
            "Play, pause, skip, go back, seek, set the volume, shuffle or repeat. Give any of the fields; they apply in this order: action, seek, volume, shuffle, repeat. Answers what's playing after.",
            json!({"type":"object","properties":{
                "action":{"type":"string","enum":["play","pause","toggle","next","previous"],"description":"play resumes, toggle plays or pauses, next and previous skip"},
                "seek":{"type":"number","minimum":0,"description":"Seconds into the song to go to"},
                "volume":{"type":"integer","minimum":0,"maximum":100,"description":"Volume in percent"},
                "shuffle":{"type":"boolean"},
                "repeat":{"type":"string","enum":["off","all","one"]}
            }})),
        tool("search", "Search Music", annotations("Search Music", true, false, true, true),
            "Search the user's music sources (local files and plugins) for songs, albums, artists, playlists or podcasts. Each result has a ref to pass to play, get_details, like or the playlist tools. Without a source, searches every source that can.",
            json!({"type":"object","properties":{
                "query":{"type":"string","description":"What to look for: a title, an artist, or both"},
                "type":{"type":"string","enum":["tracks","albums","artists","playlists","shows"],"default":"tracks","description":"What kind of results; shows are podcasts"},
                "source":{"type":"string","description":"The id of a source to search, from list_sources"},
                "limit":{"type":"integer","minimum":1,"maximum":50,"default":10,"description":"Results per source"}
            },"required":["query"]})),
        tool("play", "Play", annotations("Play", false, false, false, true),
            "Play songs, an album, a playlist, an artist's top songs or a podcast's episodes: now, after the song playing, or at the end of the queue. Give refs (from search, get_queue, get_now_playing), or a query to play the best matching song.",
            json!({"type":"object","properties":{
                "refs":{"type":"array","items":{"type":"string"},"description":"Refs of songs to play in this order, or of one album, playlist, artist or show"},
                "query":{"type":"string","description":"Instead of refs: a song to search for and play, such as \"Bohemian Rhapsody Queen\""},
                "source":{"type":"string","description":"With query: the id of the source to search"},
                "mode":{"type":"string","enum":["now","next","last"],"default":"now","description":"now replaces the queue; next plays after the song playing; last adds to the end of the queue"},
                "shuffle":{"type":"boolean","description":"With mode now: play in a random order"}
            }})),
        tool("get_queue", "Get the Queue", annotations("Get the Queue", true, false, true, false),
            "The queue in play order around the song playing: the two before it, it, and what's next. Positions are for edit_queue.",
            json!({"type":"object","properties":{
                "limit":{"type":"integer","minimum":1,"maximum":200,"default":20,"description":"How many songs after the one playing"}
            }})),
        tool("edit_queue", "Edit the Queue", annotations("Edit the Queue", false, true, true, false),
            "Change the queue: jump to the song at a position, remove the songs at positions, or clear every song after the one playing. Positions are get_queue's.",
            json!({"type":"object","properties":{
                "action":{"type":"string","enum":["jump","remove","clear"]},
                "positions":{"type":"array","items":{"type":"integer","minimum":1},"description":"For jump, one position; for remove, any"}
            },"required":["action"]})),
        tool("get_lyrics", "Get Lyrics", annotations("Get Lyrics", true, false, true, true),
            "The lyrics of the song playing, or of a song by ref, with their times. The line being sung is marked with ▶.",
            json!({"type":"object","properties":{
                "ref":{"type":"string","description":"A song's ref; the song playing if left out"}
            }})),
        tool("like", "Like a Song", annotations("Like a Song", false, false, true, true),
            "Like or unlike a song or an episode, at its source: the song playing, or one by ref.",
            json!({"type":"object","properties":{
                "ref":{"type":"string","description":"A song's ref; the song playing if left out"},
                "liked":{"type":"boolean","default":true,"description":"false unlikes it"}
            }})),
        tool("get_library", "Get the Library", annotations("Get the Library", true, false, true, true),
            "The user's own music at a source: their playlists, liked songs, saved albums, stations, subscribed podcasts or the songs they played lately.",
            json!({"type":"object","properties":{
                "section":{"type":"string","enum":["playlists","liked","albums","stations","shows","recent"]},
                "source":{"type":"string","description":"The id of a source, from list_sources; the one open in the app if left out"},
                "offset":{"type":"integer","minimum":0,"default":0,"description":"For liked and albums: how many to skip"},
                "limit":{"type":"integer","minimum":1,"maximum":200,"default":50}
            },"required":["section"]})),
        tool("get_details", "Get Details", annotations("Get Details", true, false, true, true),
            "Open an album, a playlist, an artist or a podcast by ref: what it is, and its songs or episodes, each with a ref. An artist's has their top songs and albums.",
            json!({"type":"object","properties":{
                "ref":{"type":"string"},
                "limit":{"type":"integer","minimum":1,"maximum":500,"default":100,"description":"How many songs or episodes"}
            },"required":["ref"]})),
        tool("create_playlist", "Create a Playlist", annotations("Create a Playlist", false, false, false, true),
            "Make a playlist in the user's library, with songs if given: refs of songs, or of albums and playlists for all of their songs. It's made at the source of the songs, or else the one open in the app.",
            json!({"type":"object","properties":{
                "name":{"type":"string"},
                "tracks":{"type":"array","items":{"type":"string"},"description":"Refs of songs, albums or playlists, all of one source"},
                "source":{"type":"string","description":"The id of the source to make it at, from list_sources"}
            },"required":["name"]})),
        tool("edit_playlist", "Edit a Playlist", annotations("Edit a Playlist", false, true, true, true),
            "Change one of the user's own playlists: add songs, remove songs, or rename it.",
            json!({"type":"object","properties":{
                "playlist":{"type":"string","description":"The playlist's ref"},
                "add":{"type":"array","items":{"type":"string"},"description":"Refs of songs, albums or playlists to add"},
                "remove":{"type":"array","items":{"type":"string"},"description":"Refs of songs to take out"},
                "name":{"type":"string","description":"A new name"}
            },"required":["playlist"]})),
        tool("list_sources", "List Sources", annotations("List Sources", true, false, true, false),
            "The sources music comes from, the user's local files and plugins: who's signed in, and what each can do.",
            json!({"type":"object","properties":{}})),
        tool("show_app", "Show the Player", annotations("Show the Player", false, false, true, true),
            "Bring the music player's window to the front, opening Now Playing on its lyrics or queue if asked.",
            json!({"type":"object","properties":{
                "view":{"type":"string","enum":["main","now_playing","lyrics","queue"],"default":"main"}
            }})),
    ]
}

fn prompt_defs() -> Vec<Value> {
    vec![
        json!({
            "name": "vibe", "title": "Music for the Task",
            "description": "Put on music that suits what you're working on",
            "arguments": [{"name":"mood","description":"How you want it to feel, such as calm, upbeat or focused"}]
        }),
        json!({
            "name": "make_playlist", "title": "Make a Playlist",
            "description": "Build a playlist in the music player around a theme",
            "arguments": [
                {"name":"theme","description":"What it's for, such as late-night debugging or 90s Britpop","required":true},
                {"name":"songs","description":"About how many songs, 20 if left out"}
            ]
        }),
        json!({
            "name": "whats_playing", "title": "What's Playing?",
            "description": "Hear about the song playing and its lyrics"
        }),
    ]
}

fn fill_prompt(name: &str, args: &Value) -> Result<Value, String> {
    let arg = |key: &str| {
        args.get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let text = match name {
        "vibe" => {
            let mood = arg("mood");
            let mood = if mood.is_empty() {
                String::new()
            } else {
                format!(" The mood I want: {mood}.")
            };
            format!("Put on music in Hongchen Zhiyin that suits what we're doing in this session.{mood} First check get_now_playing: if something is playing that I may have chosen, ask before replacing it. Then find a playlist, an album or songs that fit, with search, and play it. Answer in one short line: what's on, and why it fits.")
        }
        "make_playlist" => {
            let theme = arg("theme");
            if theme.is_empty() {
                return Err("theme is required".into());
            }
            let n = arg("songs")
                .parse::<i64>()
                .ok()
                .filter(|v| *v > 0)
                .unwrap_or(20)
                .min(200);
            format!("Make a playlist in Hongchen Zhiyin: {theme}. Find about {n} songs that fit, with several searches (artists, genres, moods), keeping only songs the results really have. Then list them for me briefly, and ask whether to play it.")
        }
        "whats_playing" => "What's playing in Hongchen Zhiyin? Use get_now_playing and get_lyrics, then in a few lines tell me what the song is, who made it, and something worth knowing about it or its lyrics.".to_string(),
        _ => return Err(format!("unknown prompt: {name}")),
    };
    Ok(json!({
        "messages": [{ "role": "user", "content": { "type": "text", "text": text } }]
    }))
}

// ---------------------------------------------------------------------------
// Tools, run on the connection's thread (`agent_calls.go`).

fn clock(ms: i64) -> String {
    let total = (ms / 1000).max(0);
    format!("{}:{:02}", total / 60, total % 60)
}

fn track_ref(track: &Track) -> String {
    format!("track:{}:{}", source_of(track), track.id)
}

fn track_info(track: &Track) -> Value {
    let mut out = json!({
        "ref": track_ref(track),
        "title": track.name,
    });
    let artists = track.artist_names();
    if !artists.is_empty() {
        out["artists"] = json!(artists);
    }
    if !track.album.name.is_empty() {
        out["album"] = json!(track.album.name);
    }
    if track.duration > 0 {
        out["duration"] = json!(clock(track.duration));
    }
    if let Some(published) = &track.published {
        if !published.is_empty() {
            out["published"] = json!(published);
        }
    }
    if track.show_id.is_some() {
        out["episode"] = json!(true);
    }
    if track.unavailable {
        out["unavailable"] = json!(true);
    }
    out
}

fn repeat_name(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    }
}

/// 智能体桥接备用时间戳，供后续 agent 状态/上报命令使用，当前命令集尚未调用。
#[allow(dead_code)]
fn uptime_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn now_out(
    player: &Player,
    state: &AgentState,
    sources: &[Arc<dyn Source>],
    ui_tx: Option<&mpsc::Sender<AgentUiCall>>,
) -> Value {
    let snapshot = player.snapshot();
    let mut out = json!({
        "state": if snapshot.track.is_none() { "stopped" } else if snapshot.loading { "loading" } else if snapshot.playing { "playing" } else { "paused" },
        "volume": (snapshot.volume * 100.0).round() as i64,
        "shuffle": snapshot.shuffle,
        "repeat": repeat_name(snapshot.repeat),
    });
    let Some(track) = snapshot.track.as_ref().map(|t| t.as_ref().clone()) else {
        return out;
    };
    let info = track_info(&track);
    state.remember(&[track.clone()], sources);
    let source_name = track
        .source
        .as_deref()
        .and_then(|id| sources.iter().find(|s| s.info().id == id).map(|s| s.info().name))
        .unwrap_or_default();
    if !source_name.is_empty() {
        out["source"] = json!(source_name);
    }
    out["track"] = info;
    if let Some(tx) = ui_tx {
        let (reply, answer) = mpsc::channel();
        if tx
            .send(AgentUiCall::Liked {
                source: source_of(&track),
                id: track.id.clone(),
                reply,
            })
            .is_ok()
        {
            if let Ok(Some(liked)) = answer.recv_timeout(Duration::from_millis(800)) {
                out["liked"] = json!(liked);
            }
        }
    }
    let pos = snapshot.position.as_millis() as i64;
    let dur = snapshot.duration.as_millis() as i64;
    out["positionSeconds"] = json!(pos / 1000);
    out["progress"] = json!(format!("{} / {}", clock(pos), clock(dur)));
    if dur > 0 {
        out["durationSeconds"] = json!(dur / 1000);
    }
    if let Some(lines) = snapshot.lyrics.clone() {
        if !lines.is_empty() {
            let at = jiyin_lyrics::index(&lines, snapshot.position);
            if at >= 0 {
                let line = &lines[at as usize];
                if !jiyin_lyrics::is_credit(&line.text) {
                    out["lyric"] = json!(line.text);
                }
            }
            let mut next = at.max(0) as usize
                + if at >= 0 { 1 } else { 0 };
            while next < lines.len() {
                let text = &lines[next].text;
                if !text.trim().is_empty() && !jiyin_lyrics::is_credit(text) {
                    out["nextLyric"] = json!(text);
                    break;
                }
                next += 1;
            }
        }
    }
    if !snapshot.radio.is_empty() {
        out["station"] = json!(radio_label(&snapshot.radio));
    }
    if !snapshot.error.is_empty() {
        out["problem"] = json!(snapshot.error);
    }
    let mut up = Vec::new();
    let order = &snapshot.order;
    let queue = &snapshot.queue;
    let at = snapshot.at;
    if at >= 0 {
        for k in (at as usize + 1)..order.len() {
            if up.len() >= 3 {
                break;
            }
            if let Some(t) = queue.get(order[k]) {
                up.push(t.clone());
            }
        }
    }
    state.remember(&up, sources);
    if !up.is_empty() {
        out["upNext"] = Value::Array(up.iter().map(track_info).collect());
    }
    out
}

fn resolve_source<'a>(
    sources: &'a [Arc<dyn Source>],
    id: &str,
) -> Result<&'a Arc<dyn Source>, String> {
    let wanted = id.trim();
    if let Some(found) = sources.iter().find(|s| s.info().id == wanted) {
        return Ok(found);
    }
    let lower = wanted.to_lowercase();
    if let Some(found) = sources.iter().find(|s| {
        let info = s.info();
        info.id.to_lowercase() == lower || info.name.to_lowercase() == lower
    }) {
        return Ok(found);
    }
    let ids: Vec<String> = sources.iter().map(|s| s.info().id).collect();
    Err(format!(
        "no source {wanted:?} is on in the music player; there are: {}",
        ids.join(", ")
    ))
}

fn resolve_source_index(sources: &[Arc<dyn Source>], id: &str) -> Result<usize, String> {
    let wanted = id.trim();
    if let Some(index) = sources.iter().position(|s| s.info().id == wanted) {
        return Ok(index);
    }
    let lower = wanted.to_lowercase();
    if let Some(index) = sources.iter().position(|s| {
        let info = s.info();
        info.id.to_lowercase() == lower || info.name.to_lowercase() == lower
    }) {
        return Ok(index);
    }
    let ids: Vec<String> = sources.iter().map(|s| s.info().id).collect();
    Err(format!(
        "no source {wanted:?} is on in the music player; there are: {}",
        ids.join(", ")
    ))
}

/// The source open in the app, as `settings.json` remembers it; the first
/// one when none is named or the named one is gone.
fn open_source_index(sources: &[Arc<dyn Source>], data_dir: &Path) -> usize {
    let open = std::fs::read_to_string(data_dir.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| v.get("source").and_then(|s| s.as_str()).map(|s| s.to_string()));
    if let Some(open) = open {
        if let Some(index) = sources.iter().position(|s| s.info().id == open) {
            return index;
        }
    }
    0
}

/// Checks that a source does `what` and has whom it needs signed in, as
/// `able` in MyGo's `agent_calls.go` does.
fn able(source: &Arc<dyn Source>, what: &str, does: &str) -> Result<(), String> {
    let info = source.info();
    if !source.can(what) {
        return Err(format!("{} can't {does}", info.name));
    }
    if source.can("signIn") && source.account().ok().flatten().is_none() {
        return Err(sign_in_error(&info.name));
    }
    Ok(())
}

fn sign_in_error(name: &str) -> String {
    format!(
        "{name} needs the user to sign in first, from the account menu at the top of Hongchen Zhiyin's sidebar"
    )
}

/// The name of a radio as the app shows it, not the `source\0station\0label`
/// string the player keeps.
fn radio_label(radio: &str) -> String {
    crate::radio_parts(radio)
        .map(|(_, _, label)| label.to_string())
        .unwrap_or_else(|| radio.to_string())
}

/// How many songs a call acts on: the one by name, or how many.
fn song_count(tracks: &[Track]) -> String {
    if tracks.len() == 1 {
        format!("{:?}", tracks[0].name)
    } else {
        format!("{} songs", tracks.len())
    }
}

fn station_info(source: &str, station: &Station) -> Value {
    let mut out = json!({
        "ref": format!("station:{source}:{}", station.id),
        "name": station.name,
    });
    if let Some(description) = &station.description {
        let briefed = brief(description);
        if !briefed.is_empty() {
            out["description"] = json!(briefed);
        }
    }
    out
}

/// Takes a ref apart into its kind, source and id.
fn parse_ref<'a>(text: &str, sources: &[Arc<dyn Source>]) -> Result<(String, String, String), String> {
    let s = text.trim();
    let (kind, rest) = s
        .split_once(':')
        .ok_or_else(|| format!("{s:?} isn't a ref: refs look like track:local:42, and come from search and the other tools"))?;
    if !["track", "album", "artist", "playlist", "show", "station"].contains(&kind) {
        return Err(format!("{s:?} isn't a ref: refs look like track:local:42, and come from search and the other tools"));
    }
    let mut best: Option<String> = None;
    for source in sources {
        let id = source.info().id;
        if rest.starts_with(&format!("{id}:")) && best.as_ref().map(|b| id.len() > b.len()).unwrap_or(true) {
            best = Some(id);
        }
    }
    let Some(source_id) = best else {
        let (sid, _) = rest
            .split_once(':')
            .ok_or_else(|| format!("{s:?} isn't a ref: refs look like track:local:42, and come from search and the other tools"))?;
        return Err(format!("no source {sid:?}: list_sources lists them"));
    };
    let id = rest[source_id.len() + 1..].to_string();
    Ok((kind.into(), source_id, id))
}

fn current_track(player: &Player) -> Option<Track> {
    player.snapshot().track.as_ref().map(|t| t.as_ref().clone())
}

fn resolve_track_arg(
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
    reference: &str,
) -> Result<Track, String> {
    let reference = reference.trim();
    if reference.is_empty() {
        return current_track(player)
            .ok_or_else(|| "nothing is playing: give a song's ref".to_string());
    }
    let (kind, sid, id) = parse_ref(reference, sources)?;
    if kind != "track" {
        return Err(format!("{} is a {kind}, not a song", reference.trim()));
    }
    let key = format!("track:{sid}:{id}");
    state
        .track(&key)
        .or_else(|| {
            let snap = player.snapshot();
            snap.queue
                .iter()
                .find(|t| source_of(t) == sid && t.id == id)
                .cloned()
                .or_else(|| {
                    snap.track
                        .as_ref()
                        .filter(|t| source_of(t.as_ref()) == sid && t.id == id)
                        .map(|t| t.as_ref().clone())
                })
        })
        .ok_or_else(|| {
            format!(
                "no song {} known: refs come from search, get_details, get_library and get_queue",
                reference.trim()
            )
        })
}

fn call_tool(
    who: &str,
    name: &str,
    args: &Value,
    host: &Arc<AgentHost>,
    player: &Player,
    sources: &[Arc<dyn Source>],
    ui_tx: &mpsc::Sender<AgentUiCall>,
) -> Result<Value, String> {
    let state = &host.state;
    match name {
        "get_now_playing" => {
            let out = now_out(player, state, sources, Some(ui_tx));
            if out["state"] == "stopped" {
                Ok(json!({
                    "state": "stopped",
                    "note": "Nothing is playing. Use search and play to put something on.",
                    "volume": out["volume"]
                }))
            } else {
                Ok(out)
            }
        }
        "control_playback" => control_playback(who, args, state, player, sources, ui_tx),
        "search" => search_tool(args, state, sources),
        "play" => play_tool(who, args, state, player, sources, ui_tx),
        "get_library" => get_library(args, state, sources, host.data_dir()),
        "get_details" => get_details(args, state, player, sources),
        "create_playlist" => {
            create_playlist(who, args, state, player, sources, host.data_dir(), ui_tx)
        }
        "edit_playlist" => edit_playlist(who, args, state, player, sources, ui_tx),
        "edit_queue" => edit_queue(who, args, state, player, sources, ui_tx),
        "get_queue" => {
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .filter(|v| *v > 0)
                .unwrap_or(20)
                .min(200) as usize;
            Ok(queue_out(player, state, sources, limit))
        }
        "get_lyrics" => {
            let reference = args
                .get("ref")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let track = resolve_track_arg(state, player, sources, reference)?;
            let snapshot = player.snapshot();
            let current = snapshot
                .track
                .as_ref()
                .map(|t| t.id == track.id && source_of(t.as_ref()) == source_of(&track))
                .unwrap_or(false);
            let mut lines: Option<Vec<jiyin_lyrics::Line>> = None;
            let mut position = Duration::ZERO;
            if current {
                position = snapshot.position;
                if snapshot.lyrics_loaded {
                    lines = Some(
                        snapshot
                            .lyrics
                            .as_ref()
                            .map(|l| l.as_ref().clone())
                            .unwrap_or_default(),
                    );
                }
            }
            let source = resolve_source(sources, &source_of(&track))?;
            if lines.is_none() {
                if !source.can("lyrics") {
                    return Ok(Value::String(format!(
                        "{} has no lyrics for songs.",
                        source.info().name
                    )));
                }
                let lyrics = source.lyrics(&track.id).map_err(|e| e.to_string())?;
                lines = Some(jiyin_lyrics::from_source(Some(&lyrics)));
            }
            let lines = lines.unwrap_or_default();
            let title = if track.artist_names().is_empty() {
                format!("{:?}", track.name)
            } else {
                format!("{:?} by {}", track.name, track.artist_names())
            };
            if lines.is_empty() {
                return Ok(Value::String(format!("No lyrics for {title}.")));
            }
            let at = if current {
                jiyin_lyrics::index(&lines, position)
            } else {
                -1
            };
            let mut body = String::new();
            body.push_str(&format!("Lyrics of {title}:\n"));
            for (i, line) in lines.iter().enumerate() {
                let text = line.text.trim();
                if text.is_empty() {
                    continue;
                }
                let mark = if i == at as usize { "▶ " } else { "  " };
                body.push_str(&format!(
                    "{mark}[{}] {text}",
                    clock(line.at.as_millis() as i64),
                ));
                let translation = line.translation.trim();
                if !translation.is_empty() {
                    body.push_str(&format!(" / {translation}"));
                }
                body.push('\n');
            }
            Ok(Value::String(body.trim_end_matches('\n').to_string()))
        }
        "like" => {
            let reference = args
                .get("ref")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let liked = args.get("liked").and_then(|v| v.as_bool()).unwrap_or(true);
            let track = resolve_track_arg(state, player, sources, reference)?;
            let source = resolve_source(sources, &source_of(&track))?;
            if !source.can("like") {
                return Err(format!("{} can't like that", source.info().name));
            }
            if source.can("signIn") && source.account().ok().flatten().is_none() {
                return Err(sign_in_error(&source.info().name));
            }
            if let Some(show) = &track.show_id {
                if !show.is_empty() {
                    source
                        .like_episode(&track.id, liked)
                        .map_err(|e| e.to_string())?;
                } else {
                    source.like(&track.id, liked).map_err(|e| e.to_string())?;
                }
            } else {
                source.like(&track.id, liked).map_err(|e| e.to_string())?;
            }
            let (what, done) = if liked {
                ("Liked", format!("Liked {:?}.", track.name))
            } else {
                ("Unliked", format!("Unliked {:?}.", track.name))
            };
            let _ = ui_tx.send(AgentUiCall::LikedSet {
                source: source.info().id,
                id: track.id.clone(),
                liked,
            });
            state.log(who, format!("{what} “{}”", track.name));
            Ok(Value::String(done))
        }
        "list_sources" => {
            let open = std::fs::read_to_string(host.data_dir().join("settings.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|v| v.get("source").and_then(|s| s.as_str()).map(|s| s.to_string()));
            let abilities = [
                ("search", "search"),
                ("playlists", "playlists"),
                ("liked", "liked songs"),
                ("like", "like"),
                ("savedAlbums", "saved albums"),
                ("stations", "stations"),
                ("shows", "podcasts"),
                ("recent", "recently played"),
                ("lyrics", "lyrics"),
                ("createPlaylist", "make playlists"),
                ("addToPlaylist", "edit playlists"),
            ];
            let mut out = Vec::new();
            for (index, source) in sources.iter().enumerate() {
                let info = source.info();
                let can: Vec<&str> = abilities
                    .iter()
                    .filter(|(cap, _)| source.can(cap))
                    .map(|(_, say)| *say)
                    .collect();
                let is_open = open
                    .as_deref()
                    .map(|id| id == info.id)
                    .unwrap_or(index == 0);
                let mut item = json!({
                    "id": info.id,
                    "name": info.name,
                    "plays": if info.playback == jiyin_core::Playback::Remote { "elsewhere, in its own app" } else { "in the app" },
                    "can": can,
                });
                if is_open {
                    item["open"] = json!(true);
                }
                let account = source.account().ok().flatten();
                if let Some(account) = &account {
                    item["account"] = json!(account.name);
                }
                if source.can("signIn") {
                    item["signedIn"] = json!(account.is_some());
                }
                out.push(item);
            }
            Ok(json!({ "sources": out }))
        }
        "show_app" => {
            let view = args
                .get("view")
                .and_then(|v| v.as_str())
                .unwrap_or("main")
                .to_string();
            if !["", "main", "now_playing", "lyrics", "queue"].contains(&view.as_str()) {
                return Err(format!(
                    "view is main, now_playing, lyrics or queue, not {view:?}"
                ));
            }
            let (reply, answer) = mpsc::channel();
            ui_tx
                .send(AgentUiCall::Show {
                    view: view.clone(),
                    reply,
                })
                .map_err(|_| "the app is closing".to_string())?;
            let done = answer
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| "the app didn't answer".to_string())??;
            Ok(Value::String(done))
        }
        _ => Err(format!("Unknown tool: {name}")),
    }
}

fn control_playback(
    who: &str,
    args: &Value,
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
    ui_tx: &mpsc::Sender<AgentUiCall>,
) -> Result<Value, String> {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or_default();
    let seek = args.get("seek").and_then(|v| v.as_f64());
    let volume = args.get("volume").and_then(|v| v.as_f64());
    let shuffle = args.get("shuffle").and_then(|v| v.as_bool());
    let repeat = args.get("repeat").and_then(|v| v.as_str()).unwrap_or_default();
    if action.is_empty() && seek.is_none() && volume.is_none() && shuffle.is_none() && repeat.is_empty() {
        return Err("give an action, seek, volume, shuffle or repeat".into());
    }
    let snapshot = player.snapshot();
    let empty = snapshot.track.is_none() && snapshot.order.is_empty();
    let mut did: Vec<String> = Vec::new();
    let mut skipped = false;
    match action {
        "" => {}
        "play" | "pause" | "toggle" => {
            if empty {
                return Err("nothing is queued: use play to put something on".into());
            }
            if action == "toggle" || snapshot.playing != (action == "play") {
                let before = snapshot.playing;
                player.toggle_play();
                let deadline = std::time::Instant::now() + Duration::from_millis(1200);
                loop {
                    let now = player.snapshot().playing;
                    let settled = match action {
                        "toggle" => now != before,
                        "play" => now,
                        _ => !now,
                    };
                    if settled || std::time::Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
            let playing = player.snapshot().playing;
            did.push(if playing { "Played" } else { "Paused" }.into());
        }
        "next" | "previous" => {
            if snapshot.order.is_empty() {
                return Err("nothing is queued".into());
            }
            if action == "next" {
                player.next();
                did.push("Skipped to the next song".into());
            } else {
                player.prev();
                did.push("Went back a song".into());
            }
            skipped = true;
        }
        other => return Err(format!("action is play, pause, toggle, next or previous, not {other:?}")),
    }
    if let Some(seconds) = seek {
        let snapshot = player.snapshot();
        if snapshot.track.is_none() {
            return Err("nothing is playing to seek in".into());
        }
        let mut to = Duration::from_secs_f64(seconds.max(0.0));
        if !snapshot.duration.is_zero() {
            to = to.min(snapshot.duration.saturating_sub(Duration::from_secs(1)));
        }
        player.seek(to);
        did.push(format!("Went to {}", clock(to.as_millis() as i64)));
    }
    if let Some(percent) = volume {
        let v = (percent.clamp(0.0, 100.0) / 100.0) as f32;
        player.set_volume(v);
        let _ = ui_tx.send(AgentUiCall::Volume(v));
        did.push(format!("Set the volume to {}%", (v * 100.0).round() as i64));
    }
    if let Some(want) = shuffle {
        if player.snapshot().shuffle != want {
            player.toggle_shuffle();
            did.push(if want { "Turned shuffle on" } else { "Turned shuffle off" }.into());
        }
    }
    if !repeat.is_empty() {
        let want = match repeat {
            "off" => Repeat::Off,
            "all" => Repeat::All,
            "one" => Repeat::One,
            other => return Err(format!("repeat is off, all or one, not {other:?}")),
        };
        let mut guard = 0;
        while player.snapshot().repeat != want && guard < 4 {
            player.cycle_repeat();
            guard += 1;
        }
        did.push("Changed repeat".into());
    }
    if !did.is_empty() {
        state.log(who, did.join(", "));
    }
    if skipped {
        let now = settle_now(player, state, sources, Some(ui_tx), None);
        return Ok(now);
    }
    let now = now_out(player, state, sources, Some(ui_tx));
    Ok(now)
}

fn brief(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > 160 {
        let mut out: String = flat.chars().take(159).collect();
        out.push('…');
        out
    } else {
        flat
    }
}

/// 智能体参数取值的辅助归一化，供后续 agent 工具参数解析使用，当前命令集尚未调用。
#[allow(dead_code)]
fn truthy(text: &Option<String>) -> String {
    text.as_deref().map(brief).unwrap_or_default()
}

fn search_tool(
    args: &Value,
    state: &AgentState,
    sources: &[Arc<dyn Source>],
) -> Result<Value, String> {
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if query.is_empty() {
        return Err("query is empty".into());
    }
    let kind_name = args.get("type").and_then(|v| v.as_str()).unwrap_or("tracks");
    let kind = match kind_name {
        "" | "tracks" => SearchKind::Tracks,
        "albums" => SearchKind::Albums,
        "artists" => SearchKind::Artists,
        "playlists" => SearchKind::Playlists,
        "shows" => SearchKind::Shows,
        other => {
            return Err(format!(
                "type is tracks, albums, artists, playlists or shows, not {other:?}"
            ))
        }
    };
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .filter(|v| *v > 0)
        .unwrap_or(10)
        .min(50) as usize;
    let chosen: Vec<&Arc<dyn Source>> = if let Some(id) = args.get("source").and_then(|v| v.as_str()) {
        let source = resolve_source(sources, id)?;
        if !source.can("search") {
            return Err(format!("{} can't search", source.info().name));
        }
        vec![source]
    } else {
        sources.iter().filter(|s| s.can("search")).collect()
    };
    if chosen.is_empty() {
        return Err("no source in Hongchen Zhiyin can search".into());
    }
    struct Found {
        id: String,
        name: String,
        results: Vec<Value>,
        more: bool,
        error: Option<String>,
    }
    let mut all: Vec<Found> = Vec::new();
    for source in chosen {
        let info = source.info();
        let mut results: Vec<Value> = Vec::new();
        let mut more = false;
        let mut error: Option<String> = None;
        let mut offset: i64 = 0;
        let mut remembered: Vec<Track> = Vec::new();
        for page in 0..3 {
            if results.len() >= limit {
                break;
            }
            let res = match source.search(&query, kind, offset) {
                Ok(res) => res,
                Err(err) => {
                    if page == 0 {
                        error = Some(err.to_string());
                    }
                    break;
                }
            };
            let before = results.len();
            match kind {
                SearchKind::Tracks => {
                    for mut track in res.tracks {
                        if track.source.is_none() {
                            track.source = Some(info.id.clone());
                        }
                        remembered.push(track.clone());
                        results.push(track_info(&track));
                    }
                }
                SearchKind::Albums => {
                    for album in &res.albums {
                        results.push(album_info(&info.id, album));
                    }
                }
                SearchKind::Artists => {
                    for artist in &res.artists {
                        results.push(artist_info(&info.id, artist));
                    }
                }
                SearchKind::Playlists => {
                    for playlist in &res.playlists {
                        // Whose a playlist found is, its source may not say right.
                        let mut item = playlist_info(&info.id, playlist);
                        if let Value::Object(map) = &mut item {
                            map.remove("yours");
                            map.remove("fixed");
                        }
                        results.push(item);
                    }
                }
                SearchKind::Shows => {
                    for show in &res.shows {
                        results.push(show_info(&info.id, show));
                    }
                }
            }
            let added = results.len() - before;
            offset += added as i64;
            more = res.more;
            if !res.more || added == 0 {
                break;
            }
        }
        state.remember(&remembered, sources);
        if results.len() > limit {
            results.truncate(limit);
            more = true;
        }
        all.push(Found {
            id: info.id,
            name: info.name,
            results,
            more,
            error,
        });
    }
    if all.len() == 1 {
        if let Some(err) = &all[0].error {
            return Err(err.clone());
        }
    }
    let mut some: Vec<Found> = Vec::new();
    let mut none: Vec<String> = Vec::new();
    for found in all {
        if !found.results.is_empty() || found.error.is_some() {
            some.push(found);
        } else {
            none.push(found.name);
        }
    }
    if some.is_empty() {
        return Ok(Value::String(format!(
            "Nothing found for {:?} in {}.",
            query,
            none.join(", ")
        )));
    }
    let sources_json: Vec<Value> = some
        .into_iter()
        .map(|found| {
            let mut item = json!({
                "source": found.id,
                "name": found.name,
                "results": found.results,
            });
            if found.more {
                item["more"] = json!(true);
            }
            if let Some(err) = found.error {
                item["error"] = json!(err);
            }
            item
        })
        .collect();
    let mut out = json!({
        "query": query,
        "type": kind_name,
        "sources": sources_json,
    });
    if !none.is_empty() {
        out["nothingFoundIn"] = json!(none);
    }
    Ok(out)
}

/// The queue around the song playing, as `agentQueue` in MyGo's
/// `agent_calls.go` shapes it.
fn queue_out(
    player: &Player,
    state: &AgentState,
    sources: &[Arc<dyn Source>],
    limit: usize,
) -> Value {
    let snapshot = player.snapshot();
    let order = &snapshot.order;
    let queue = &snapshot.queue;
    if snapshot.at < 0 || order.is_empty() {
        return json!({ "total": 0, "songs": [], "note": "The queue is empty." });
    }
    let at = snapshot.at as usize;
    let from = at.saturating_sub(2);
    let to = (at + 1 + limit).min(order.len());
    let mut seen = Vec::new();
    let mut songs = Vec::new();
    for k in from..to {
        let Some(track) = queue.get(order[k]) else {
            continue;
        };
        seen.push(track.clone());
        let mut item = track_info(track);
        if let Value::Object(map) = &mut item {
            map.insert("position".into(), json!(k + 1));
            if k == at {
                map.insert("playing".into(), json!(true));
            }
        }
        songs.push(item);
    }
    state.remember(&seen, sources);
    let mut out = json!({
        "total": order.len(),
        "playing": at + 1,
        "songs": songs,
    });
    let more = order.len().saturating_sub(to);
    if more > 0 {
        out["more"] = json!(more);
    }
    if !snapshot.radio.is_empty() {
        out["station"] = json!(radio_label(&snapshot.radio));
    }
    out
}

/// Reads a paged section from its start up to `offset + limit`: what it
/// holds there, and whether there's more after.
fn windowed<T>(
    mut fetch: impl FnMut(usize) -> Result<(Vec<T>, bool), String>,
    offset: usize,
    limit: usize,
) -> Result<(Vec<T>, bool), String> {
    let mut all: Vec<T> = Vec::new();
    let mut more = false;
    for _ in 0..100 {
        if all.len() >= offset + limit {
            break;
        }
        let at = all.len();
        let (items, next) = fetch(at)?;
        let got = items.len();
        all.extend(items);
        more = next && got > 0;
        if !more {
            break;
        }
    }
    if all.len() > offset + limit {
        more = true;
    }
    let from = offset.min(all.len());
    let to = (offset + limit).min(all.len());
    let out: Vec<T> = all.drain(from..to).collect();
    Ok((out, more))
}

/// get_library: the user's own music at a source.
fn get_library(
    args: &Value,
    state: &AgentState,
    sources: &[Arc<dyn Source>],
    data_dir: &Path,
) -> Result<Value, String> {
    let section = args.get("section").and_then(|v| v.as_str()).unwrap_or("");
    let source_arg = args
        .get("source")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if sources.is_empty() {
        return Err("no sources are on in the music player".into());
    }
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .filter(|v| *v > 0)
        .unwrap_or(50)
        .min(200) as usize;
    let offset = args
        .get("offset")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as usize;
    let need = match section {
        "playlists" => "playlists",
        "liked" => "liked",
        "albums" => "savedAlbums",
        "stations" => "stations",
        "shows" => "shows",
        "recent" => "recent",
        other => {
            return Err(format!(
                "section is playlists, liked, albums, stations, shows or recent, not {other:?}"
            ))
        }
    };
    let mut index = if source_arg.is_empty() {
        open_source_index(sources, data_dir)
    } else {
        resolve_source_index(sources, &source_arg)?
    };
    let mut others: Vec<usize> = (0..sources.len())
        .filter(|&i| i != index && sources[i].can(need))
        .collect();
    // Without a source named, the first other that has the section, when the
    // one open has none.
    if source_arg.is_empty() && !sources[index].can(need) && !others.is_empty() {
        index = others.remove(0);
        others.retain(|&i| i != index);
    }
    let source = &sources[index];
    let lib_id = source.info().id;
    let mut items: Vec<Value> = Vec::new();
    let mut more = false;
    match section {
        "playlists" => {
            able(source, "playlists", "list playlists")?;
            let list = source.playlists().map_err(|e| e.to_string())?;
            more = list.len() > limit;
            for pl in list.iter().take(limit) {
                items.push(playlist_info(&lib_id, pl));
            }
        }
        "liked" => {
            able(source, "liked", "list liked songs")?;
            let (mut tracks, m) = windowed(
                |at| {
                    let page = source.liked(at as i64).map_err(|e| e.to_string())?;
                    Ok((page.tracks, page.more))
                },
                offset,
                limit,
            )?;
            more = m;
            for track in tracks.iter_mut() {
                if track.source.is_none() {
                    track.source = Some(lib_id.clone());
                }
            }
            state.remember(&tracks, sources);
            for track in &tracks {
                items.push(track_info(track));
            }
        }
        "albums" => {
            able(source, "savedAlbums", "list saved albums")?;
            let (albums, m) = windowed(
                |at| {
                    let list = source.saved_albums(at as i64).map_err(|e| e.to_string())?;
                    Ok((list.albums, list.more))
                },
                offset,
                limit,
            )?;
            more = m;
            for album in &albums {
                items.push(album_info(&lib_id, album));
            }
        }
        "stations" => {
            able(source, "stations", "list stations")?;
            let list = source.stations().map_err(|e| e.to_string())?;
            more = list.len() > limit;
            for station in list.iter().take(limit) {
                items.push(station_info(&lib_id, station));
            }
        }
        "shows" => {
            able(source, "shows", "list podcasts")?;
            let list = source.shows().map_err(|e| e.to_string())?;
            more = list.len() > limit;
            for show in list.iter().take(limit) {
                items.push(show_info(&lib_id, show));
            }
        }
        _ => {
            able(source, "recent", "list songs played lately")?;
            let mut list = source.recent().map_err(|e| e.to_string())?;
            for track in list.iter_mut() {
                if track.source.is_none() {
                    track.source = Some(lib_id.clone());
                }
            }
            list.truncate(limit);
            state.remember(&list, sources);
            for track in &list {
                items.push(track_info(track));
            }
        }
    }
    let empty = items.is_empty();
    let mut out = json!({ "source": lib_id, "section": section, "items": items });
    if more {
        out["more"] = json!(true);
    }
    if empty && !others.is_empty() {
        let names: Vec<String> = others.iter().map(|&i| sources[i].info().id).collect();
        out["note"] = json!(format!(
            "Nothing here at {lib_id}; other sources have {section}: {}",
            names.join(", ")
        ));
    }
    Ok(out)
}

/// get_details: an album, a playlist, an artist or a podcast by ref.
fn get_details(
    args: &Value,
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
) -> Result<Value, String> {
    let reference = args.get("ref").and_then(|v| v.as_str()).unwrap_or("");
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .filter(|v| *v > 0)
        .unwrap_or(100)
        .min(500) as usize;
    let (kind, sid, id) = parse_ref(reference, sources)?;
    let index = resolve_source_index(sources, &sid)?;
    let source = &sources[index];
    let lib_id = source.info().id;
    let stamp = |tracks: &mut Vec<Track>| {
        for track in tracks.iter_mut() {
            if track.source.is_none() {
                track.source = Some(lib_id.clone());
            }
        }
        state.remember(tracks, sources);
    };
    let infos = |tracks: &[Track]| -> Vec<Value> {
        tracks.iter().take(limit).map(track_info).collect()
    };
    match kind.as_str() {
        "track" => {
            let track = resolve_track_arg(state, player, sources, reference)?;
            state.remember(&[track.clone()], sources);
            let mut out = json!({ "track": track_info(&track) });
            if !track.album.id.is_empty() {
                out["album"] = album_info(&lib_id, &track.album);
            }
            let artists: Vec<Value> = track
                .artists
                .iter()
                .filter(|a| !a.id.is_empty())
                .map(|a| artist_info(&lib_id, a))
                .collect();
            if !artists.is_empty() {
                out["artists"] = json!(artists);
            }
            if let Some(description) = &track.description {
                if !description.is_empty() {
                    out["description"] = json!(description);
                }
            }
            Ok(out)
        }
        "album" => {
            let page: AlbumPage = source.album(&id).map_err(|e| e.to_string())?;
            let mut tracks = page.tracks;
            stamp(&mut tracks);
            let total = tracks.len();
            let songs = infos(&tracks);
            Ok(json!({
                "album": album_info(&lib_id, &page.album),
                "total": total,
                "songs": songs,
            }))
        }
        "playlist" => {
            let pl: Playlist = source.playlist(&id).map_err(|e| e.to_string())?;
            let mut tracks = pl.tracks.clone();
            stamp(&mut tracks);
            let total = tracks.len();
            let songs = infos(&tracks);
            Ok(json!({
                "playlist": playlist_info(&lib_id, &pl),
                "total": total,
                "songs": songs,
            }))
        }
        "artist" => {
            let page: ArtistPage = source.artist(&id).map_err(|e| e.to_string())?;
            let mut tracks = page.tracks;
            stamp(&mut tracks);
            let albums: Vec<Value> = page
                .albums
                .iter()
                .take(limit)
                .map(|a| album_info(&lib_id, a))
                .collect();
            Ok(json!({
                "artist": artist_info(&lib_id, &page.artist),
                "topSongs": infos(&tracks),
                "albums": albums,
            }))
        }
        "show" => {
            let page = source.show(&id, 0).map_err(|e| e.to_string())?;
            let mut eps = page.episodes;
            stamp(&mut eps);
            let total = eps.len();
            let more = page.more || total > limit;
            let mut out = json!({
                "show": show_info(&lib_id, &page.show),
                "episodes": infos(&eps),
            });
            if more {
                out["more"] = json!(true);
            }
            Ok(out)
        }
        other => Err(format!("a {other} has no details: play it instead")),
    }
}

/// Finds the songs of `refs`, those of albums, playlists, artists and shows
/// with them, in order, and the source they're all of, if they are one, as
/// `tracks` in MyGo's `agent_calls.go` does.
fn resolve_tracks(
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
    refs: &[String],
) -> Result<(Vec<Track>, Option<usize>), String> {
    let mut out: Vec<Track> = Vec::new();
    let mut one: Option<usize> = None;
    let mut mixed = false;
    for text in refs {
        let (kind, sid, id) = parse_ref(text, sources)?;
        let index = resolve_source_index(sources, &sid)?;
        let info = sources[index].info();
        let source = &sources[index];
        let mut got: Vec<Track> = match kind.as_str() {
            "track" => vec![resolve_track_arg(state, player, sources, text)?],
            "album" => {
                let page = source.album(&id).map_err(|e| format!("{}: {e}", info.name))?;
                page.tracks
            }
            "playlist" => {
                let pl = source.playlist(&id).map_err(|e| format!("{}: {e}", info.name))?;
                pl.tracks
            }
            "artist" => {
                let page = source.artist(&id).map_err(|e| format!("{}: {e}", info.name))?;
                page.tracks
            }
            "show" => {
                let page = source.show(&id, 0).map_err(|e| format!("{}: {e}", info.name))?;
                page.episodes
            }
            "station" => return Err("a station plays by itself: give play its ref alone".into()),
            other => return Err(format!("can't play a {other} ref")),
        };
        for track in got.iter_mut() {
            if track.source.is_none() {
                track.source = Some(info.id.clone());
            }
        }
        if let Some(prev) = one {
            if prev != index {
                mixed = true;
            }
        }
        one = Some(index);
        out.extend(got);
        if out.len() >= 1000 {
            out.truncate(1000);
            break;
        }
    }
    state.remember(&out, sources);
    if mixed {
        one = None;
    }
    Ok((out, one))
}

/// create_playlist: a new playlist in the user's library.
fn create_playlist(
    who: &str,
    args: &Value,
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
    data_dir: &Path,
    ui_tx: &mpsc::Sender<AgentUiCall>,
) -> Result<Value, String> {
    let name = args
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return Err("name is empty".into());
    }
    let refs: Vec<String> = args
        .get("tracks")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let source_arg = args
        .get("source")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let (tracks, index) = if !refs.is_empty() {
        let (tracks, from) = resolve_tracks(state, player, sources, &refs)?;
        let Some(index) = from else {
            return Err("those songs are of several sources: a playlist holds the songs of one".into());
        };
        if !source_arg.is_empty() {
            let named = resolve_source_index(sources, &source_arg)?;
            if named != index {
                return Err(format!(
                    "those songs are of {}, not {}: a playlist holds its own source's songs",
                    sources[index].info().id,
                    sources[named].info().id
                ));
            }
        }
        (tracks, index)
    } else if source_arg.is_empty() {
        if sources.is_empty() {
            return Err("no sources are on in the music player".into());
        }
        (Vec::new(), open_source_index(sources, data_dir))
    } else {
        (Vec::new(), resolve_source_index(sources, &source_arg)?)
    };
    let source = &sources[index];
    let lib_id = source.info().id;
    able(source, "createPlaylist", "make playlists")?;
    if !tracks.is_empty() {
        able(source, "addToPlaylist", "add songs to playlists")?;
    }
    let pl = source
        .create_playlist(&name)
        .map_err(|e| e.to_string())?;
    let mut info = playlist_info(&lib_id, &pl);
    let mut added = 0usize;
    let mut add_err: Option<String> = None;
    if !tracks.is_empty() {
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        match source.add_to_playlist(&pl.id, &ids) {
            Ok(()) => added = ids.len(),
            Err(e) => add_err = Some(e.to_string()),
        }
    }
    state.log(who, format!("Made the playlist “{}”", pl.name));
    let _ = ui_tx.send(AgentUiCall::LibraryChanged {
        source: lib_id.clone(),
        playlist: Some(pl.id.clone()),
    });
    if let Value::Object(map) = &mut info {
        map.insert("songs".into(), json!(added));
        map.insert("yours".into(), json!(true));
    }
    let done = match add_err {
        Some(err) => format!("Made the playlist {:?}, but couldn't add its songs: {err}", pl.name),
        None => format!("Made the playlist {:?} with {added} songs", pl.name),
    };
    Ok(json!({ "done": done, "playlist": info }))
}

/// edit_playlist: add songs to, remove songs from, or rename a playlist.
fn edit_playlist(
    who: &str,
    args: &Value,
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
    ui_tx: &mpsc::Sender<AgentUiCall>,
) -> Result<Value, String> {
    let list = |key: &str| -> Vec<String> {
        args.get(key)
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let add = list("add");
    let remove = list("remove");
    let name = args
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if add.is_empty() && remove.is_empty() && name.is_empty() {
        return Err("give songs to add or remove, or a name".into());
    }
    let reference = args
        .get("playlist")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let (kind, sid, id) = parse_ref(reference, sources)?;
    if kind != "playlist" {
        return Err(format!("{} is a {kind}, not a playlist", reference.trim()));
    }
    let index = resolve_source_index(sources, &sid)?;
    let source = &sources[index];
    let lib_id = source.info().id;
    let lib_name = source.info().name;
    let fixed = source
        .playlists()
        .ok()
        .and_then(|list| list.into_iter().find(|p| p.id == id))
        .map(|p| p.fixed)
        .unwrap_or(false);
    if fixed {
        return Err(format!(
            "{lib_name} keeps that playlist itself, as the user's liked songs: use like instead"
        ));
    }
    let mut did: Vec<String> = Vec::new();
    let mut errs: Vec<String> = Vec::new();
    if !add.is_empty() {
        let (tracks, from) = resolve_tracks(state, player, sources, &add)?;
        if from != Some(index) {
            return Err(format!(
                "songs to add have to be of {lib_id}, the playlist's source"
            ));
        }
        able(source, "addToPlaylist", "add songs to playlists")?;
        let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
        match source.add_to_playlist(&id, &ids) {
            Ok(()) => did.push(format!("added {}", song_count(&tracks))),
            Err(e) => errs.push(format!("adding: {e}")),
        }
    }
    if !remove.is_empty() {
        able(source, "removeFromPlaylist", "remove songs from playlists")?;
        let mut ids: Vec<String> = Vec::new();
        for text in &remove {
            let (k, tsid, tid) = parse_ref(text, sources)?;
            if k != "track" || tsid != lib_id {
                return Err(format!("{} isn't a song of {lib_id}", text.trim()));
            }
            ids.push(tid);
        }
        match source.remove_from_playlist(&id, &ids) {
            Ok(()) => did.push(format!("removed {} songs", ids.len())),
            Err(e) => errs.push(format!("removing: {e}")),
        }
    }
    if !name.is_empty() {
        able(source, "renamePlaylist", "rename playlists")?;
        match source.rename_playlist(&id, &name) {
            Ok(()) => did.push(format!("renamed it {name:?}")),
            Err(e) => errs.push(format!("renaming: {e}")),
        }
    }
    if !did.is_empty() {
        state.log(who, "Changed a playlist");
        let _ = ui_tx.send(AgentUiCall::LibraryChanged {
            source: lib_id.clone(),
            playlist: Some(id.clone()),
        });
    }
    if did.is_empty() {
        return Err(errs.join("; "));
    }
    let mut done = format!("Done: {}", did.join(", "));
    if !errs.is_empty() {
        done.push_str(&format!(". But {}", errs.join("; ")));
    }
    done.push('.');
    Ok(Value::String(done))
}

/// edit_queue: jump to a position, remove songs at positions, or clear what
/// plays after the current song.
fn edit_queue(
    who: &str,
    args: &Value,
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
    ui_tx: &mpsc::Sender<AgentUiCall>,
) -> Result<Value, String> {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let positions: Vec<i64> = args
        .get("positions")
        .and_then(|v| v.as_array())
        .map(|list| list.iter().filter_map(|v| v.as_i64()).collect())
        .unwrap_or_default();
    let snapshot = player.snapshot();
    let order_len = snapshot.order.len();
    if snapshot.at < 0 || order_len == 0 {
        return Err("the queue is empty".into());
    }
    let at = snapshot.at as usize;
    match action {
        "jump" => {
            if positions.len() != 1 {
                return Err("jump takes one position".into());
            }
            let k = positions[0] - 1;
            if k < 0 || k >= order_len as i64 {
                return Err(format!("the queue has positions 1 to {order_len}"));
            }
            let queue_index = snapshot.order[k as usize];
            let Some(track) = snapshot.queue.get(queue_index).cloned() else {
                return Err(format!("the queue has positions 1 to {order_len}"));
            };
            player.jump(queue_index);
            state.log(who, format!("Played “{}”", track.name));
            let now = settle_now(player, state, sources, Some(ui_tx), Some(&track.id));
            Ok(json!({ "done": format!("Jumped to {:?}", track.name), "nowPlaying": now }))
        }
        "remove" => {
            let mut places: Vec<usize> = Vec::new();
            let mut kept = false;
            for pos in &positions {
                let k = *pos - 1;
                if k == at as i64 {
                    kept = true;
                } else if k >= 0 && k < order_len as i64 {
                    places.push(k as usize);
                }
            }
            if places.is_empty() {
                return Err(
                    "no song to remove at those positions; the song playing stays".into(),
                );
            }
            let count = places.len();
            player.remove_from_queue(places);
            let mut done = format!("Removed {count} songs from the queue");
            if kept {
                done.push_str("; the song playing stays");
            }
            state.log(who, "Changed the queue");
            // Let the engine apply the change before reading the queue back.
            let deadline = std::time::Instant::now() + Duration::from_millis(800);
            while player.snapshot().order.len() == order_len
                && std::time::Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(json!({ "done": done, "queue": queue_out(player, state, sources, 10) }))
        }
        "clear" => {
            let n = order_len.saturating_sub(at + 1);
            player.clear_upcoming();
            let done = format!("Cleared {n} songs after the one playing");
            state.log(who, "Cleared the queue");
            let deadline = std::time::Instant::now() + Duration::from_millis(800);
            while player.snapshot().order.len() > at + 1 && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(json!({ "done": done, "queue": queue_out(player, state, sources, 10) }))
        }
        other => Err(format!("action is jump, remove or clear, not {other:?}")),
    }
}

fn album_info(source: &str, album: &Album) -> Value {
    let artists = album
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = json!({
        "ref": format!("album:{source}:{}", album.id),
        "name": album.name,
    });
    if !artists.is_empty() {
        out["artists"] = json!(artists);
    }
    if let Some(released) = &album.released {
        if !released.is_empty() {
            out["released"] = json!(released);
        }
    }
    out
}

fn artist_info(source: &str, artist: &Artist) -> Value {
    let mut out = json!({
        "ref": format!("artist:{source}:{}", artist.id),
        "name": artist.name,
    });
    if artist.following {
        out["following"] = json!(true);
    }
    out
}

fn playlist_info(source: &str, playlist: &Playlist) -> Value {
    let count = if playlist.track_count == 0 {
        playlist.tracks.len() as i64
    } else {
        playlist.track_count
    };
    let mut out = json!({
        "ref": format!("playlist:{source}:{}", playlist.id),
        "name": playlist.name,
    });
    if let Some(owner) = &playlist.owner {
        if !owner.is_empty() {
            out["owner"] = json!(owner);
        }
    }
    if count > 0 {
        out["songs"] = json!(count);
    }
    if let Some(description) = &playlist.description {
        let briefed = brief(description);
        if !briefed.is_empty() {
            out["description"] = json!(briefed);
        }
    }
    if playlist.mine {
        out["yours"] = json!(true);
    }
    if playlist.fixed {
        out["fixed"] = json!(true);
    }
    out
}

fn show_info(source: &str, show: &Show) -> Value {
    let mut out = json!({
        "ref": format!("show:{source}:{}", show.id),
        "name": show.name,
    });
    if let Some(publisher) = &show.publisher {
        if !publisher.is_empty() {
            out["publisher"] = json!(publisher);
        }
    }
    if show.episode_count > 0 {
        out["episodes"] = json!(show.episode_count);
    }
    if let Some(description) = &show.description {
        let briefed = brief(description);
        if !briefed.is_empty() {
            out["description"] = json!(briefed);
        }
    }
    if show.subscribed {
        out["subscribed"] = json!(true);
    }
    out
}

fn settle_now(
    player: &Player,
    state: &AgentState,
    sources: &[Arc<dyn Source>],
    ui_tx: Option<&mpsc::Sender<AgentUiCall>>,
    want: Option<&str>,
) -> Value {
    // Give what's on its way a moment to load, so the answer is about it.
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        let snap = player.snapshot();
        let arrived = match want {
            Some(id) => snap.track.as_ref().map(|t| t.id == id).unwrap_or(false),
            None => true,
        };
        if (!snap.loading && arrived) || std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    now_out(player, state, sources, ui_tx)
}

fn top_track(
    query: &str,
    source: Option<&str>,
    state: &AgentState,
    sources: &[Arc<dyn Source>],
) -> Result<Track, String> {
    let chosen: Vec<&Arc<dyn Source>> = if let Some(id) = source {
        let source = resolve_source(sources, id)?;
        if !source.can("search") {
            return Err(format!("{} can't search", source.info().name));
        }
        vec![source]
    } else {
        sources.iter().filter(|s| s.can("search")).collect()
    };
    if chosen.is_empty() {
        return Err("no source in Hongchen Zhiyin can search".into());
    }
    let mut errors: Vec<String> = Vec::new();
    for source in chosen {
        let info = source.info();
        match source.search(query, SearchKind::Tracks, 0) {
            Ok(found) => {
                if let Some(mut track) = found.tracks.into_iter().find(|t| !t.unavailable) {
                    if track.source.is_none() {
                        track.source = Some(info.id);
                    }
                    state.remember(&[track.clone()], sources);
                    return Ok(track);
                }
            }
            Err(err) => errors.push(err.to_string()),
        }
    }
    if !errors.is_empty() {
        return Err(format!(
            "found no song for {query:?} ({})",
            errors.join("; ")
        ));
    }
    Err(format!("found no song for {query:?}"))
}

fn play_tool(
    who: &str,
    args: &Value,
    state: &AgentState,
    player: &Player,
    sources: &[Arc<dyn Source>],
    ui_tx: &mpsc::Sender<AgentUiCall>,
) -> Result<Value, String> {
    let raw_mode = args.get("mode").and_then(|v| v.as_str()).unwrap_or("");
    let mode = match raw_mode {
        "" | "now" => "now",
        "next" => "next",
        "last" => "last",
        other => return Err(format!("mode is now, next or last, not {other:?}")),
    };
    let shuffle = args.get("shuffle").and_then(|v| v.as_bool()).unwrap_or(false);
    let refs: Vec<String> = args
        .get("refs")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if refs.is_empty() && query.is_empty() {
        return Err("give refs to play, or a query".into());
    }
    let mut tracks: Vec<Track> = Vec::new();
    // Whether the listener explicitly picked one track (vs. a query or a
    // multi-entry ref); such an explicit pick keeps unavailable tracks in the
    // queue rather than filtering them out below. Assigned in both branches.
    let picked: bool;
    if refs.is_empty() {
        let source = args.get("source").and_then(|v| v.as_str());
        let track = top_track(&query, source, state, sources)?;
        tracks.push(track);
        picked = true;
    } else {
        if refs.len() == 1 {
            if let Ok((kind, sid, id)) = parse_ref(&refs[0], sources) {
                if kind == "station" {
                    if mode != "now" {
                        return Err("a station plays by itself, now: its mode can only be now".into());
                    }
                    let index = resolve_source_index(sources, &sid)?;
                    let source = &sources[index];
                    able(source, "stationNext", "play stations")?;
                    let stations = source.stations().map_err(|e| e.to_string())?;
                    let Some(station) = stations.into_iter().find(|s| s.id == id) else {
                        return Err(format!("{} has no station {id}", source.info().name));
                    };
                    let (reply, answer) = mpsc::channel();
                    ui_tx
                        .send(AgentUiCall::PlayStation {
                            source: sid.clone(),
                            station: station.clone(),
                            reply,
                        })
                        .map_err(|_| "the app is closing".to_string())?;
                    answer
                        .recv_timeout(Duration::from_secs(5))
                        .map_err(|_| "the app didn't answer".to_string())??;
                    let radio = crate::radio_name(&sid, &station.id, &station.name);
                    let deadline = std::time::Instant::now() + Duration::from_secs(4);
                    loop {
                        let snap = player.snapshot();
                        if (snap.radio == radio && !snap.loading)
                            || std::time::Instant::now() >= deadline
                        {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    state.log(who, format!("Played {}", station.name));
                    let now = settle_now(player, state, sources, Some(ui_tx), None);
                    return Ok(json!({
                        "done": format!("Playing the station {:?}", station.name),
                        "nowPlaying": now,
                    }));
                }
            }
        }
        for text in &refs {
            let (kind, sid, id) = parse_ref(text, sources)?;
            match kind.as_str() {
                "track" => tracks.push(resolve_track_arg(state, player, sources, text)?),
                "playlist" => {
                    let source = resolve_source(sources, &sid)?;
                    let playlist = source
                        .playlist(&id)
                        .map_err(|e| format!("{}: {e}", source.info().name))?;
                    for mut t in playlist.tracks {
                        if t.source.is_none() {
                            t.source = Some(sid.clone());
                        }
                        tracks.push(t);
                    }
                }
                "album" => {
                    let source = resolve_source(sources, &sid)?;
                    let page: AlbumPage = source
                        .album(&id)
                        .map_err(|e| format!("{}: {e}", source.info().name))?;
                    for mut t in page.tracks {
                        if t.source.is_none() {
                            t.source = Some(sid.clone());
                        }
                        tracks.push(t);
                    }
                }
                "artist" => {
                    let source = resolve_source(sources, &sid)?;
                    let page: ArtistPage = source
                        .artist(&id)
                        .map_err(|e| format!("{}: {e}", source.info().name))?;
                    for mut t in page.tracks {
                        if t.source.is_none() {
                            t.source = Some(sid.clone());
                        }
                        tracks.push(t);
                    }
                }
                "show" => {
                    let source = resolve_source(sources, &sid)?;
                    let page = source
                        .show(&id, 0)
                        .map_err(|e| format!("{}: {e}", source.info().name))?;
                    for mut t in page.episodes {
                        if t.source.is_none() {
                            t.source = Some(sid.clone());
                        }
                        tracks.push(t);
                    }
                }
                other => return Err(format!("can't play a {other} ref")),
            }
        }
        picked = tracks.len() == 1
            && refs.len() == 1
            && refs[0].trim().starts_with("track:");
    }
    if !picked {
        tracks.retain(|t| !t.unavailable);
    }
    if tracks.is_empty() {
        return Err("there's nothing there that can be played".into());
    }
    state.remember(&tracks, sources);
    let first = tracks[0].clone();
    let count = tracks.len();
    let mut mode_eff = mode;
    if mode_eff != "now" && player.snapshot().order.is_empty() {
        mode_eff = "now";
    }
    let done = match mode_eff {
        "now" => {
            let before = player
                .snapshot()
                .track
                .as_ref()
                .map(|track| (track.id.clone(), source_of(track.as_ref())));
            match (shuffle, picked) {
                (true, _) => player.play_shuffled(tracks.clone()),
                (false, true) => player.play_track(tracks.clone(), 0),
                (false, false) => player.play_queue(tracks.clone(), 0),
            }
            // The engine takes the command off its channel: give it a moment
            // to pick up the new song, so the answer names what plays.
            let deadline = std::time::Instant::now() + Duration::from_millis(1200);
            loop {
                let snap = player.snapshot();
                let changed = snap.loading
                    || snap
                        .track
                        .as_ref()
                        .map(|track| {
                            before.as_ref()
                                != Some(&(track.id.clone(), source_of(track.as_ref())))
                        })
                        .unwrap_or(before.is_some());
                if changed || std::time::Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let cur = player
                .snapshot()
                .track
                .as_ref()
                .map(|t| t.as_ref().clone())
                .unwrap_or_else(|| first.clone());
            state.log(who, format!("Played “{}”", cur.name));
            if count > 1 {
                format!("Playing {:?}, then {} more", cur.name, count - 1)
            } else {
                format!("Playing {:?}", cur.name)
            }
        }
        "next" => {
            player.play_next(tracks.clone());
            state.log(who, format!("Put “{}” next", first.name));
            if count == 1 {
                format!("Put {:?} after the song playing", first.name)
            } else {
                format!("Put {count} songs after the song playing")
            }
        }
        _ => {
            player.enqueue(tracks.clone());
            state.log(who, format!("Queued “{}”", first.name));
            if count == 1 {
                format!("Added {:?} to the end of the queue", first.name)
            } else {
                format!("Added {count} songs to the end of the queue")
            }
        }
    };
    let now = settle_now(player, state, sources, Some(ui_tx), Some(&first.id));
    Ok(json!({ "done": done, "nowPlaying": now }))
}

// ---------------------------------------------------------------------------
// The bridge `<app> mcp`: speaks MCP on stdin and stdout for an agent, and
// forwards tool calls to the app over the loopback port (`bridge.go`).

struct Upstream {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    next: u64,
}

impl Upstream {
    fn connect(port: u16, token: &str, client: &Value) -> std::io::Result<Self> {
        let stream = TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_millis(500),
        )?;
        let _ = stream.set_nodelay(true);
        let reader_stream = stream.try_clone()?;
        let mut up = Self {
            stream,
            reader: BufReader::new(reader_stream),
            next: 1,
        };
        let id = up.next;
        up.next += 1;
        let hello = json!({ "id": id, "method": "agent/hello", "params": { "client": client, "token": token } });
        up.write(&hello)?;
        let _ = up.read_response(id);
        Ok(up)
    }

    fn write(&mut self, value: &Value) -> std::io::Result<()> {
        self.stream.write_all(value.to_string().as_bytes())?;
        self.stream.write_all(b"\n")?;
        self.stream.flush()
    }

    fn read_response(&mut self, id: u64) -> std::io::Result<Value> {
        loop {
            let mut line = String::new();
            let n = self.reader.read_line(&mut line)?;
            if n == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "closed"));
            }
            let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if message.get("id").and_then(|v| v.as_u64()) == Some(id) {
                return Ok(message);
            }
        }
    }

    fn call(&mut self, name: &str, args: &Value) -> std::io::Result<Value> {
        let id = self.next;
        self.next += 1;
        let message = json!({
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        });
        self.write(&message)?;
        self.read_response(id)
    }
}

fn port_path(data_dir: &Path) -> PathBuf {
    data_dir.join("agents.port")
}

fn read_port(data_dir: &Path) -> Option<(u16, String)> {
    std::fs::read_to_string(port_path(data_dir))
        .ok()
        .and_then(|s| parse_port_file(&s))
}

fn launch_app() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        let _ = std::process::Command::new(exe)
            .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new(exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

/// Serves a coding agent on stdin and stdout, as `<app> mcp`: the agent's tool
/// calls go on to the app, which starts if it isn't running.
pub fn run_bridge(data_dir: &Path) -> i32 {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut upstream: Option<Upstream> = None;
    let mut client = json!({ "name": "coding-agent" });

    let send = |out: &mut std::io::StdoutLock, value: Value| {
        let _ = out.write_all(value.to_string().as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    };

    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            send(&mut out, json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}));
            continue;
        };
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(|v| v.as_str()).unwrap_or_default();
        let params = message.get("params").cloned().unwrap_or(json!({}));
        if id.is_none() {
            // Notifications, such as notifications/initialized or cancelled.
            continue;
        }
        let req_id = id.unwrap_or(Value::Null);
        let reply = |out: &mut std::io::StdoutLock, result: Value| {
            send(out, json!({ "jsonrpc": "2.0", "id": req_id, "result": result }));
        };
        match method {
            "initialize" => {
                let asked = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let version = PROTOCOL_VERSIONS
                    .iter()
                    .find(|v| **v == asked)
                    .copied()
                    .unwrap_or(PROTOCOL_VERSIONS[0]);
                if let Some(info) = params.get("clientInfo") {
                    client = info.clone();
                }
                // Already running, the app hears of the client at once.
                if let Some((port, token)) = read_port(data_dir) {
                    upstream = Upstream::connect(port, &token, &client).ok();
                }
                reply(&mut out, json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {}, "prompts": {} },
                    "serverInfo": { "name": SERVER_NAME, "title": "红尘之音 · Hongchen Zhiyin", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }));
            }
            "ping" => reply(&mut out, json!({})),
            "tools/list" => reply(&mut out, json!({ "tools": tool_defs() })),
            "prompts/list" => reply(&mut out, json!({ "prompts": prompt_defs() })),
            "prompts/get" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                match fill_prompt(name, &args) {
                    Ok(result) => reply(&mut out, result),
                    Err(err) => send(&mut out, json!({
                        "jsonrpc": "2.0", "id": req_id,
                        "error": { "code": -32602, "message": err }
                    })),
                }
            }
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let mut answer = None;
                for attempt in 0..2 {
                    if upstream.is_none() {
                        if let Some((port, token)) = read_port(data_dir) {
                            if let Ok(up) = Upstream::connect(port, &token, &client) {
                                upstream = Some(up);
                            }
                        }
                    }
                    if upstream.is_none() {
                        launch_app();
                        let deadline = std::time::Instant::now() + Duration::from_secs(30);
                        let mut delay = Duration::from_millis(50);
                        loop {
                            if let Some((port, token)) = read_port(data_dir) {
                                if let Ok(up) = Upstream::connect(port, &token, &client) {
                                    upstream = Some(up);
                                    break;
                                }
                            }
                            if std::time::Instant::now() >= deadline {
                                break;
                            }
                            std::thread::sleep(delay);
                            delay = (delay * 2).min(Duration::from_millis(500));
                        }
                    }
                    let Some(up) = upstream.as_mut() else {
                        answer = Some(Err("Couldn't reach Hongchen Zhiyin. Open it, and check that it's up to date.".to_string()));
                        break;
                    };
                    match up.call(&name, &args) {
                        Ok(response) => {
                            if let Some(result) = response.get("result") {
                                answer = Some(Ok(result.clone()));
                            } else {
                                let err = response
                                    .get("error")
                                    .map(|e| e.to_string())
                                    .unwrap_or_else(|| "the app refused the call".into());
                                answer = Some(Ok(json!({
                                    "content": [{ "type": "text", "text": err }],
                                    "isError": true
                                })));
                            }
                            break;
                        }
                        Err(_) if attempt == 0 => {
                            upstream = None;
                        }
                        Err(_) => {
                            answer = Some(Err("the app closed before it answered".to_string()));
                            break;
                        }
                    }
                }
                match answer.unwrap_or_else(|| Err("the app didn't answer".into())) {
                    Ok(result) => reply(&mut out, result),
                    Err(err) => reply(&mut out, json!({
                        "content": [{ "type": "text", "text": err }],
                        "isError": true
                    })),
                }
            }
            other => send(&mut out, json!({
                "jsonrpc": "2.0", "id": req_id,
                "error": { "code": -32601, "message": format!("Method not found: {other}") }
            })),
        }
    }
    0
}
// ---------------------------------------------------------------------------
// Adding the app to coding agents from the settings (`agents_install.go`).

/// How an agent stands with the app, as the settings show it.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct AgentSetup {
    pub known: bool,
    pub added: bool,
    pub stale: bool,
    pub working: bool,
}

/// A coding agent the settings can add the app to.
pub struct AgentApp {
    pub id: &'static str,
    pub name: &'static str,
    pub cli: &'static str,
    pub link: bool,
}

pub const AGENT_APPS: [AgentApp; 4] = [
    AgentApp { id: "claude-code", name: "Claude Code", cli: "claude", link: false },
    AgentApp { id: "codex", name: "Codex", cli: "codex", link: false },
    AgentApp { id: "cursor", name: "Cursor", cli: "cursor", link: true },
    AgentApp { id: "vscode", name: "VS Code", cli: "code", link: true },
];

/// The executable and the argument an agent starts the bridge with.
pub fn agent_command() -> (String, Vec<String>) {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::canonicalize(&p).ok().or(Some(p)))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "红尘之音.exe".into());
    // Strip the Windows verbatim prefix `\\?\` canonicalize adds, which some
    // agents' configs don't take.
    let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe).to_string();
    (exe, vec!["mcp".into()])
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn json_server(path: &Path, table: &str) -> (String, bool) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (String::new(), false);
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return (String::new(), false);
    };
    let Some(entry) = value.get(table).and_then(|t| t.get(SERVER_NAME)) else {
        return (String::new(), false);
    };
    let command = entry
        .get("command")
        .and_then(|c| c.as_str())
        .unwrap_or_default()
        .to_string();
    (command, true)
}

/// Finds the app's server in Codex's TOML configuration, and the command it
/// runs, reading as far as the command line in its table.
fn toml_server(path: &Path) -> (String, bool) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (String::new(), false);
    };
    let mut inside = false;
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if inside {
                return (String::new(), true);
            }
            let header = trimmed
                .split('#')
                .next()
                .unwrap_or("")
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim();
            let Some(rest) = header.strip_prefix("mcp_servers.") else {
                inside = false;
                continue;
            };
            let key = rest.trim().trim_matches('"').trim_matches('\'');
            inside = key == SERVER_NAME;
            continue;
        }
        if !inside {
            continue;
        }
        let Some(after) = trimmed.strip_prefix("command") else {
            continue;
        };
        let Some(value) = after.trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim();
        if let Some(inner) = value.strip_prefix('\'') {
            if let Some(end) = inner.find('\'') {
                return (inner[..end].to_string(), true);
            }
        } else if value.starts_with('"') {
            if let Ok(cmd) = serde_json::from_str::<String>(value) {
                return (cmd, true);
            }
            if let Some(inner) = value.strip_prefix('"') {
                if let Some(end) = inner.find('"') {
                    return (inner[..end].to_string(), true);
                }
            }
        }
    }
    (String::new(), inside)
}

fn vscode_user_file(home: &Path, file: &str) -> PathBuf {
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Code").join("User").join(file);
        }
    }
    if cfg!(target_os = "macos") {
        return home
            .join("Library")
            .join("Application Support")
            .join("Code")
            .join("User")
            .join(file);
    }
    home.join(".config").join("Code").join("User").join(file)
}

fn configured(id: &str, home: &Path) -> (String, bool) {
    match id {
        "claude-code" => {
            let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.to_path_buf());
            json_server(&dir.join(".claude.json"), "mcpServers")
        }
        "codex" => {
            let dir = std::env::var_os("CODEX_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex"));
            toml_server(&dir.join("config.toml"))
        }
        "cursor" => json_server(&home.join(".cursor").join("mcp.json"), "mcpServers"),
        "vscode" => json_server(&vscode_user_file(home, "mcp.json"), "servers"),
        _ => (String::new(), false),
    }
}

fn same_place(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let s = s.trim();
        #[cfg(windows)]
        {
            s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
        }
        #[cfg(not(windows))]
        {
            s.trim_end_matches('/').to_string()
        }
    };
    norm(a) == norm(b)
}

/// Reads which agents have the app, off the UI thread.
pub fn read_setups(exe: &str) -> HashMap<String, AgentSetup> {
    let home = home_dir();
    let mut out = HashMap::new();
    for app in AGENT_APPS.iter() {
        let mut setup = AgentSetup { known: true, ..Default::default() };
        if let Some(home) = home.as_deref() {
            let (command, added) = configured(app.id, home);
            setup.added = added;
            setup.stale = added && !command.is_empty() && !same_place(&command, exe);
        }
        out.insert(app.id.to_string(), setup);
    }
    out
}

fn find_cli(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = home_dir() {
        for d in [
            ".local/bin",
            ".claude/local",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".cargo/bin",
            "bin",
            ".local/share/mise/shims",
            ".asdf/shims",
            "Library/pnpm",
            ".local/share/pnpm",
            ".yarn/bin",
        ] {
            dirs.push(home.join(d));
        }
    }
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
    }
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{name}.exe"), format!("{name}.cmd"), format!("{name}.bat")]
    } else {
        vec![name.to_string()]
    };
    for dir in dirs {
        for n in &names {
            let path = dir.join(n);
            if let Ok(meta) = std::fs::metadata(&path) {
                if meta.is_file() {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn run_cli(path: &Path, args: &[String]) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut command;
    let is_script = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| matches!(e.to_ascii_lowercase().as_str(), "cmd" | "bat"))
        .unwrap_or(false);
    if cfg!(windows) && is_script {
        command = Command::new("cmd.exe");
        command.arg("/C").arg(path);
    } else {
        command = Command::new(path);
    }
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if err.is_empty() { text.clone() } else { err };
        if detail.is_empty() {
            return Err(format!("exited with {}", output.status));
        }
        return Err(detail);
    }
    if text.is_empty() {
        text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    }
    Ok(text)
}

fn cli_add_args(app: &AgentApp, exe: &str) -> Vec<String> {
    let mut args: Vec<String> = if app.id == "claude-code" {
        vec!["mcp".into(), "add".into(), "--scope".into(), "user".into(), SERVER_NAME.into(), "--".into(), exe.into()]
    } else {
        vec!["mcp".into(), "add".into(), SERVER_NAME.into(), "--".into(), exe.into()]
    };
    args.push("mcp".into());
    args
}

fn cli_remove_args(app: &AgentApp) -> Vec<String> {
    if app.id == "claude-code" {
        vec!["mcp".into(), "remove".into(), "--scope".into(), "user".into(), SERVER_NAME.into()]
    } else {
        vec!["mcp".into(), "remove".into(), SERVER_NAME.into()]
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Percent-encodes like Go's `url.QueryEscape`, which encodes spaces as `+`
/// and leaves `-_.~` alone.
fn query_escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn path_escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'$' | b'&' | b'+' | b',' | b'/' | b':' | b';' | b'=' | b'@' => out.push(byte as char),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn agent_link(app: &AgentApp, exe: &str, args: &[String]) -> String {
    if app.id == "cursor" {
        let config = json!({ "command": exe, "args": args }).to_string();
        format!(
            "cursor://anysphere.cursor-deeplink/mcp/install?name={SERVER_NAME}&config={}",
            query_escape(&base64_encode(config.as_bytes()))
        )
    } else {
        let config = json!({ "name": SERVER_NAME, "command": exe, "args": args }).to_string();
        format!("vscode:mcp/install?{}", path_escape(&config))
    }
}

/// What adding an agent came to, for the settings to say.
pub enum AddOutcome {
    /// Copied the command for the listener to run in a terminal.
    NoCli { command: String },
    /// The editor opens to ask the listener to confirm.
    Opening,
    /// Its command added the app.
    Added,
}

/// Adds the app to an agent, anew if it had it from elsewhere, off the UI
/// thread.
pub fn add_to_agent(app: &AgentApp, had: bool) -> Result<AddOutcome, String> {
    let (exe, args) = agent_command();
    if app.link {
        let link = agent_link(app, &exe, &args);
        jiyin_platform::open_url(&link).map_err(|e| e.to_string())?;
        return Ok(AddOutcome::Opening);
    }
    let Some(path) = find_cli(app.cli) else {
        return Ok(AddOutcome::NoCli {
            command: shell_quote(app.cli, &cli_add_args(app, &exe)),
        });
    };
    if had {
        let _ = run_cli(&path, &cli_remove_args(app));
    }
    run_cli(&path, &cli_add_args(app, &exe)).map(|_| AddOutcome::Added)
}

/// Writes a command for a shell to run: on Windows, in the double quotes its
/// shells take; elsewhere POSIX quoting.
pub fn shell_quote(exe: &str, args: &[String]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    for s in std::iter::once(exe.to_string()).chain(args.iter().cloned()) {
        let plain = !s.is_empty()
            && !s.chars().any(|c| " \t\n'\"\\$`!*?&;|<>(){}[]#~".contains(c));
        if plain {
            parts.push(s);
        } else if cfg!(windows) {
            parts.push(format!("\"{s}\""));
        } else {
            parts.push(format!("'{}'", s.replace('\'', "'\\''")));
        }
    }
    parts.join(" ")
}

/// The app's MCP server as JSON configurations have it.
pub fn agent_server_config() -> String {
    let (exe, args) = agent_command();
    serde_json::to_string_pretty(&json!({
        "mcpServers": {
            SERVER_NAME: { "command": exe, "args": args }
        }
    }))
    .unwrap_or_default()
}

/// The time an agent did something, in words, as `i18n.Ago` says it.
pub fn ago(at: SystemTime, now: SystemTime, lang: crate::settings::Language) -> String {
    let secs = now.duration_since(at).map(|d| d.as_secs()).unwrap_or(0);
    if secs < 60 {
        match lang {
            crate::settings::Language::Chinese => "刚刚".into(),
            _ => "just now".into(),
        }
    } else if secs < 3600 {
        let n = secs / 60;
        match lang {
            crate::settings::Language::Chinese => format!("{n}分钟前"),
            _ => format!("{n}m ago"),
        }
    } else if secs < 86400 {
        let n = secs / 3600;
        match lang {
            crate::settings::Language::Chinese => format!("{n}小时前"),
            _ => format!("{n}h ago"),
        }
    } else {
        let n = secs / 86400;
        match lang {
            crate::settings::Language::Chinese => format!("{n}天前"),
            _ => format!("{n}d ago"),
        }
    }
}

/// What an agent did, in Chinese, as MyGo Music's catalog translates the
/// activity lines; English stays as logged.
pub fn localize_activity(what: &str, zh: bool) -> String {
    if !zh {
        return what.to_string();
    }
    let inside = |prefix: &str, suffix: &str| -> Option<&str> {
        what.strip_prefix(prefix).and_then(|rest| rest.strip_suffix(suffix))
    };
    if let Some(name) = inside("Played “", "”") {
        return format!("播放了《{name}》");
    }
    // “X” in the middle of the line, as in Put “X” next.
    if let Some(rest) = what.strip_prefix("Put “") {
        if let Some(end) = rest.find('”') {
            if &rest[end + '”'.len_utf8()..] == " next" {
                return format!("已将《{}》设为下一首", &rest[..end]);
            }
        }
    }
    if let Some(name) = inside("Queued “", "”") {
        return format!("已将《{name}》加入播放队列");
    }
    if let Some(name) = inside("Liked “", "”") {
        return format!("喜欢了《{name}》");
    }
    if let Some(name) = inside("Unliked “", "”") {
        return format!("取消喜欢《{name}》");
    }
    if let Some(name) = inside("Made the playlist “", "”") {
        return format!("创建了歌单《{name}》");
    }
    if let Some(name) = what.strip_prefix("Played ") {
        return format!("播放了 {name}");
    }
    let simple = match what {
        "Changed the queue" => Some("调整了播放队列"),
        "Cleared the queue" => Some("清空了播放队列"),
        "Changed a playlist" => Some("修改了歌单"),
        _ => None,
    };
    if let Some(text) = simple {
        return text.to_string();
    }
    let parts: Vec<&str> = what.split(", ").collect();
    if !parts.is_empty() {
        let translated: Vec<Option<String>> = parts.iter().map(|part| control_zh(part)).collect();
        if translated.iter().all(|t| t.is_some()) {
            let joined: Vec<String> = translated.into_iter().flatten().collect();
            return joined.join("，");
        }
    }
    what.to_string()
}

fn control_zh(part: &str) -> Option<String> {
    match part {
        "Played" => Some("已播放".into()),
        "Paused" => Some("已暂停".into()),
        "Skipped to the next song" => Some("已切到下一首".into()),
        "Went back a song" => Some("已回到上一首".into()),
        "Turned shuffle on" => Some("已开启随机播放".into()),
        "Turned shuffle off" => Some("已关闭随机播放".into()),
        "Changed repeat" => Some("已更改循环模式".into()),
        _ => {
            if let Some(rest) = part.strip_prefix("Went to ") {
                return Some(format!("已跳到 {rest}"));
            }
            if let Some(rest) = part.strip_prefix("Set the volume to ") {
                return Some(format!("已把音量调到 {rest}"));
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        enabled, encode_port_file, parse_port_file, read_bounded_line, set_enabled, token_ok,
        BoundedLine, BufReader, MAX_LINE_BYTES, MAX_SESSIONS, Value,
    };
    use std::io::Cursor;

    #[test]
    fn token_ok_matches_only_a_nonempty_expectation() {
        let expected = "0123456789abcdef0123456789abcdef";
        assert!(token_ok(expected, Some(expected)));
        assert!(!token_ok(expected, Some("wrong")));
        assert!(!token_ok(expected, None));
        // An empty expected token can never pass, even with an empty offer.
        assert!(!token_ok("", Some("")));
        assert!(!token_ok("", None));
    }

    #[test]
    fn port_file_roundtrip_and_legacy_parse() {
        let text = encode_port_file(43210, "abcdef0123456789abcdef0123456789");
        // The encoded form must be valid JSON carrying both fields.
        let value: Value = serde_json::from_str(&text).expect("encoded port file is JSON");
        assert_eq!(value.get("port").and_then(|p| p.as_u64()), Some(43210));
        assert_eq!(
            value.get("token").and_then(|t| t.as_str()),
            Some("abcdef0123456789abcdef0123456789")
        );
        assert_eq!(
            parse_port_file(&text),
            Some((43210, "abcdef0123456789abcdef0123456789".to_string()))
        );
        // Legacy plain-number port file: parses, but the empty token can't
        // pass the hello check, matching the bridge behaviour.
        assert_eq!(parse_port_file("43210"), Some((43210, String::new())));
        assert_eq!(parse_port_file("  1234  "), Some((1234, String::new())));
        // Garbage and JSON without a port are rejected.
        assert_eq!(parse_port_file(""), None);
        assert_eq!(parse_port_file("not-a-port"), None);
        assert_eq!(parse_port_file("{\"token\":\"x\"}"), None);
    }

    #[test]
    fn line_limit_and_session_cap_constants() {
        assert_eq!(MAX_LINE_BYTES, 1 << 20);
        assert_eq!(MAX_SESSIONS, 16);
    }

    #[test]
    fn bounded_read_rejects_overlong_line_without_newline() {
        // One byte past the limit, with no newline anywhere: the reader must
        // bail out as TooLong rather than buffering the whole payload.
        let payload = vec![b'a'; MAX_LINE_BYTES + 1];
        let mut reader = BufReader::new(Cursor::new(payload));
        match read_bounded_line(&mut reader) {
            BoundedLine::TooLong => {}
            other => panic!("expected TooLong, got {other:?}"),
        }
    }

    #[test]
    fn bounded_read_yields_lines_then_eof() {
        let payload = b"{\"id\":1}\n{\"id\":2}\n".to_vec();
        let mut reader = BufReader::new(Cursor::new(payload));
        match read_bounded_line(&mut reader) {
            BoundedLine::Line(line) => assert_eq!(line, "{\"id\":1}"),
            other => panic!("expected a line, got {other:?}"),
        }
        match read_bounded_line(&mut reader) {
            BoundedLine::Line(line) => assert_eq!(line, "{\"id\":2}"),
            other => panic!("expected a line, got {other:?}"),
        }
        match read_bounded_line(&mut reader) {
            BoundedLine::Closed => {}
            other => panic!("expected Closed, got {other:?}"),
        }
    }

    #[test]
    fn bounded_read_empty_input_is_closed() {
        let mut reader = BufReader::new(Cursor::new(Vec::new()));
        match read_bounded_line(&mut reader) {
            BoundedLine::Closed => {}
            other => panic!("expected Closed, got {other:?}"),
        }
    }

    #[test]
    fn enabled_flag_toggles() {
        let original = enabled();
        // No host is registered in this test; set_enabled still flips the
        // in-memory flag without touching the listener.
        set_enabled(true);
        assert!(enabled());
        set_enabled(false);
        assert!(!enabled());
        // Restore the value the rest of the process had.
        set_enabled(original);
        assert_eq!(enabled(), original);
    }
}
