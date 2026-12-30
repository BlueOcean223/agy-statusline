//! Draws the statusline inside the Antigravity window over the Chrome DevTools Protocol,
//! injects optional Chinese UI (including Swarm panel iframes and temporary English toggle),
//! and auto-reloads stuck `"plugin unavailable"` side-panel iframes after sidecar restarts.
//!
//! CDP is used for painting and i18n only. The page script (`web/bar.js`) has no data logic:
//! it mounts a bar above every chat input, exposes which conversation each input belongs to
//! (`__agyBar.panes()`, polled every second, and reported at once through the `__agyBarPanes`
//! binding when that set changes), and renders whatever JSON the engine pushes.
//!
//! Antigravity 2.33+ only opens the debugging port when launched with `--remote-debugging-port`;
//! the port is then written to `<userData>/DevToolsActivePort`.
//!
//! Only Antigravity's own windows are injected (see [`classify`]): pages opened in the
//! built-in browser, including local dev servers on `http://127.0.0.1:<port>/`, are left alone.

use crate::config::SeasonTheme;
use crate::http;
use crate::live::{SharedRef, wake};
use crate::official_i18n::Official;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

const BAR_JS: &str = include_str!("../web/bar.js");
const SEASON_JS: &str = include_str!("../web/season.js");
// Chinese UI from agy-zh-pack (MIT, see i18n/LICENSE): translator v17 with detached-node guard,
// scoped context overrides, sentence fallback, temporary English toggle, per-frame options, indexed
// rules from Antigravity's own Chinese pack (main windows only, see `official_i18n`), and a mode
// that follows the UI language (`<html lang>`): full in English, only what the official text left in
// English in Chinese, nothing in other languages. `frame` opts Swarm out of that: always full.
const I18N_TRANSLATOR: &str = include_str!("../i18n/translator.js");
const I18N_DICT: &str = include_str!("../i18n/zh-CN.json");
const I18N_RULES: &str = include_str!("../i18n/zh-CN.rules.json");

const MAIN_I18N_OPTS: &str = r#"{"noMissing":true}"#;
const SWARM_I18N_OPTS: &str = r##"{"noMissing":true,"frame":true,"exclude":["[data-testid=\"swarm-message\"]","[data-testid=\"swarm-running-activity\"]","[data-testid=\"swarm-member-chip\"]",".o2-runt",".o2-thg",".o2-thn",".msg-body","#swarm-title","#raw"],"allow":["[data-testid=\"swarm-message-more\"]",".o2-thn > span","[data-testid=\"swarm-filters\"] option","[data-testid=\"swarm-channel-filter\"] option"],"rules":[["^From (\\S+)$","来自 $1"],["^To (@?\\S+)$","发给 $1"]]}"##;

const ASK_BINDING: &str = "__agyZhAsk";
/// The bar calls `window.__agyBarPanes(json)` as soon as the set of conversations on screen
/// changes, so a conversation switch does not wait for the next [`POLL_EVERY`] poll.
const PANES_BINDING: &str = "__agyBarPanes";
const POLL_EVERY: Duration = Duration::from_millis(1000);
const PANEL_CHECK_SECS: u64 = 30;
const PANEL_MAX_TRIES: u32 = 6;
const FRAME_RETRY_COOLDOWN: Duration = Duration::from_secs(60);
/// `Runtime.enable` (needed for `Runtime.addBinding`) makes V8 retain every `console.*` argument
/// and thrown exception for the life of the session; releasing them periodically bounds that.
const DISCARD_CONSOLE_EVERY: Duration = Duration::from_secs(60);
/// Bounds the WebSocket handshake and writes so a stalled target cannot hang its thread forever.
const WS_IO_TIMEOUT: Duration = Duration::from_secs(10);
/// High-volume events delivered because of `Runtime.enable` that we never act on.
const IGNORED_EVENTS: [&str; 2] = ["\"method\":\"Runtime.consoleAPICalled\"", "\"method\":\"Runtime.exceptionThrown\""];

/// Cheaply recognizes ignored CDP events without JSON-parsing them. Chromium serializes `method`
/// first in event messages, so only the head is scanned; anything else falls through to parsing.
fn is_ignored_event(text: &str) -> bool {
    let head = &text.as_bytes()[..text.len().min(64)];
    IGNORED_EVENTS.iter().any(|m| head.windows(m.len()).any(|w| w == m.as_bytes()))
}

/// Opens a CDP WebSocket with read/write timeouts already applied to the handshake.
fn connect_ws(ws_url: &str, read_timeout: Duration) -> Result<WebSocket<TcpStream>, String> {
    let host = ws_url.strip_prefix("ws://").and_then(|r| r.split('/').next()).ok_or("bad websocket url")?;
    let stream = TcpStream::connect(host).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(WS_IO_TIMEOUT)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(WS_IO_TIMEOUT)).map_err(|e| e.to_string())?;
    let (ws, _) = tungstenite::client(ws_url, stream).map_err(|e| e.to_string())?;
    ws.get_ref().set_read_timeout(Some(read_timeout)).map_err(|e| e.to_string())?;
    Ok(ws)
}

fn i18n_source(dict: Option<&str>, rules: Option<&str>, opts: &str) -> String {
    let d = dict.unwrap_or(I18N_DICT);
    let r = rules.unwrap_or(I18N_RULES);
    format!("try {{ ({I18N_TRANSLATOR})({d}, {r}, {opts}); }} catch (e) {{ console.warn('agy i18n', e); }}")
}

/// The main-window translator source: ours (bundled or online), then the plugin marketplace
/// translations, then the official Chinese pack, each when loaded and turned on. Swarm frames
/// only get ours.
fn main_i18n_source(
    dict: Option<&str>,
    rules: Option<&str>,
    market: Option<&BTreeMap<String, String>>,
    official: Option<&Official>,
) -> String {
    if market.is_some() || official.is_some() {
        match crate::official_i18n::merge(dict.unwrap_or(I18N_DICT), rules.unwrap_or(I18N_RULES), market, official) {
            Ok((d, r)) => return i18n_source(Some(&d), Some(&r), MAIN_I18N_OPTS),
            Err(e) => eprintln!("[agy-statusline] marketplace and official translations not merged: {e}"),
        }
    }
    i18n_source(dict, rules, MAIN_I18N_OPTS)
}

/// A page's claim on reading the official packs (see `official_i18n::try_claim`), given back
/// when the page goes away before it answers.
struct OfficialClaim(bool);

impl Drop for OfficialClaim {
    fn drop(&mut self) {
        if self.0 {
            crate::official_i18n::release();
        }
    }
}

fn disable_i18n_expr() -> &'static str {
    "if (window.__agyI18n) { try { if (window.__agyI18n.restore) window.__agyI18n.restore(); else if (window.__agyI18n.setPaused) window.__agyI18n.setPaused(true, true); else window.__agyI18n.update({}, []); } catch (e) {} window.__agyI18n.disable(); }"
}

fn pause_i18n_expr(paused: bool, quiet: bool) -> String {
    format!(
        "if (window.__agyI18n && window.__agyI18n.setPaused) {{ try {{ window.__agyI18n.setPaused({paused}, {quiet}); }} catch (e) {{}} }}"
    )
}

fn season_source(cfg: &SeasonTheme) -> String {
    let json = serde_json::to_string(cfg).unwrap_or_else(|_| r#"{"theme":"off","intensity":"normal"}"#.into());
    format!(
        "{SEASON_JS}\ntry {{ window.__agySeason && window.__agySeason.configure({json}); }} catch (e) {{ console.warn('agy season', e); }}"
    )
}

fn configure_season_expr(cfg: &SeasonTheme) -> String {
    let json = serde_json::to_string(cfg).unwrap_or_else(|_| r#"{"theme":"off","intensity":"normal"}"#.into());
    format!("if (window.__agySeason) {{ try {{ window.__agySeason.configure({json}); }} catch (e) {{}} }}")
}

fn destroy_season_expr() -> &'static str {
    "if (window.__agySeason) { try { window.__agySeason.destroy(); } catch (e) {} }"
}

/// Shows `text` at the bottom of the page for 6 seconds; evaluates to `false` (showing nothing)
/// while the window is hidden, so the notice waits for a window someone can see.
fn toast_expr(text: &str) -> String {
    let t: String = text.chars().take(120).collect();
    let arg = serde_json::to_string(&t).unwrap_or_else(|_| "\"\"".into());
    format!(
        "((text) => {{ if (document.hidden || !document.body) return false; \
         const e = document.createElement('div'); e.setAttribute('data-agy-no-i18n', ''); \
         e.style.cssText = 'position:fixed;left:50%;bottom:72px;transform:translateX(-50%);z-index:2147483646;padding:6px 14px;border-radius:8px;' + \
         'font:13px/1.5 system-ui,-apple-system,\"Segoe UI\",\"Microsoft YaHei\",sans-serif;color:#fff;background:rgba(30,30,30,.86);pointer-events:none;transition:opacity .3s'; \
         e.textContent = text; document.body.append(e); \
         setTimeout(() => {{ e.style.opacity = '0'; setTimeout(() => e.remove(), 350); }}, 6000); return true; }})({arg})"
    )
}

/// How long a page may hold the notice (see `Shared::toast_claim`) before another page tries.
const TOAST_CLAIM_FOR: Duration = Duration::from_secs(10);
/// How often one page tries again while its window is hidden.
const TOAST_RETRY_EVERY: Duration = Duration::from_secs(5);

fn devtools_port_file() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AGY_DEVTOOLS_PORT_FILE") {
        return Some(PathBuf::from(p));
    }
    Some(crate::config::find_user_data_dir()?.join("DevToolsActivePort"))
}

fn devtools_port() -> Option<u16> {
    let text = std::fs::read_to_string(devtools_port_file()?).ok()?;
    text.lines().next()?.trim().parse().ok()
}

/// The language_server's ports: the windows of Antigravity are served on them.
#[derive(Default)]
struct HubPorts {
    /// From `ANTIGRAVITY_LS_ADDRESS` (the sidecar's own language_server).
    env: Option<u16>,
    /// `httpPort` of each `<app data>/daemon/hub_*.json`, and the port in each file name.
    http: Vec<u16>,
    /// `httpsPort` of each discovery file (2.35+).
    https: Vec<u16>,
}

impl HubPorts {
    fn read() -> Self {
        let env = std::env::var("ANTIGRAVITY_LS_ADDRESS")
            .ok()
            .and_then(|a| a.rsplit_once(':').and_then(|(_, p)| p.trim().parse::<u16>().ok()));
        let daemon = crate::config::find_app_data_dir().join("daemon");
        let mut out = Self { env, ..Self::default() };
        for (http, https) in crate::ls::daemon_ports(&daemon) {
            out.http.push(http);
            out.https.extend(https);
        }
        let names = std::fs::read_dir(&daemon).into_iter().flatten().flatten();
        for e in names {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(port) =
                name.strip_prefix("hub_").and_then(|r| r.strip_suffix(".json")).and_then(|p| p.parse().ok())
            {
                out.http.push(port);
            }
        }
        out
    }

    fn has(&self, port: u16) -> bool {
        self.env == Some(port) || self.http.contains(&port) || self.https.contains(&port)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Window {
    /// An Antigravity window: inject.
    Main,
    /// `https://127.0.0.1` on a port that is not the language_server's: an SSH remote window, or a
    /// local HTTPS dev page in the built-in browser. Injected only if the page says it is an SSH
    /// window (see [`SSH_WINDOW_PROBE`]).
    Probe,
    /// Anything else (built-in browser pages, DevTools…): left alone.
    No,
}

/// The main window is served by the local language_server: `https://127.0.0.1:<HTTPS port>/` up to
/// Antigravity 2.39, `http://127.0.0.1:<HTTP port>/` since 2.40.0. Built-in browser pages can be
/// `http(s)://127.0.0.1:<port>/` too, so the port must be the language_server's. Two exceptions:
/// - SSH remote windows are https on a port we cannot predict: probed first ([`Window::Probe`]);
/// - with no `httpsPort` known (language_servers before 2.35 write no discovery file), any https
///   loopback page is taken, as before.
fn classify(kind: &str, url: &str, hub: &HubPorts) -> Window {
    if kind != "page" {
        return Window::No;
    }
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://127.0.0.1:") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://127.0.0.1:") {
        (false, r)
    } else {
        return Window::No;
    };
    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let Ok(port) = rest[..digits].parse::<u16>() else { return Window::No };
    if !rest[digits..].is_empty() && !rest[digits..].starts_with('/') {
        return Window::No;
    }
    if hub.has(port) {
        Window::Main
    } else if !secure {
        Window::No
    } else if hub.https.is_empty() {
        Window::Main
    } else {
        Window::Probe
    }
}

/// Read-only check run in a [`Window::Probe`] page before anything is injected: Antigravity 2.38+
/// SSH remote windows expose `window.sshRemote.kind === 'ssh'` from their preload.
const SSH_WINDOW_PROBE: &str = "!!(window.sshRemote && window.sshRemote.kind === 'ssh')";
/// A page that failed the probe is not probed again for this long.
const PROBE_AGAIN_AFTER: Duration = Duration::from_secs(60);

fn is_ssh_window(ws_url: &str) -> Result<bool, String> {
    let mut ws = connect_ws(ws_url, Duration::from_millis(200))?;
    let req = json!({ "id": 1, "method": "Runtime.evaluate", "params": { "expression": SSH_WINDOW_PROBE, "returnByValue": true } });
    ws.send(Message::text(req.to_string())).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut answer = Ok(false);
    while Instant::now() < deadline {
        match ws.read() {
            Ok(Message::Text(t)) => {
                let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                if v["id"].as_u64() == Some(1) {
                    answer = Ok(v["result"]["result"]["value"] == true);
                    break;
                }
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => {
                answer = Err(e.to_string());
                break;
            }
        }
    }
    let _ = ws.close(None);
    answer
}

/// What the debug port's other pages are, for the one-time "no main window" log line: the origin
/// of loopback pages, only the scheme of anything else (no browsing history in the log).
fn describe_pages(targets: &[Value]) -> String {
    let list: Vec<String> = targets
        .iter()
        .filter(|t| t["type"].as_str() == Some("page"))
        .map(|t| {
            let url = t["url"].as_str().unwrap_or("");
            let (scheme, rest) = url.split_once("://").unwrap_or((url, ""));
            let host = rest.split('/').next().unwrap_or("");
            let name = host.rsplit_once(':').map_or(host, |(h, _)| h);
            if matches!(name, "127.0.0.1" | "localhost") { format!("{scheme}://{host}") } else { format!("{scheme}:") }
        })
        .collect();
    if list.is_empty() { "none".into() } else { list.join(", ") }
}

/// The debug port answers but no main window was recognized for this long: most likely
/// Antigravity changed its window address again, which the status line has to say.
const NO_WINDOW_AFTER: Duration = Duration::from_secs(60);

fn list_pages(port: u16) -> Option<Vec<Value>> {
    // 4s timeout avoids false port-down readings when the machine is temporarily busy.
    let res =
        http::request(&format!("127.0.0.1:{port}"), "GET", "/json/list", &[], &[], Duration::from_millis(4000)).ok()?;
    let v: Value = serde_json::from_slice(&res.body).ok()?;
    Some(v.as_array()?.clone())
}

/// Extracts the sidecar HTTP port from an Antigravity plugin panel iframe URL,
/// e.g. `plugin://agy-statusline--core-19847/` → `Some(19847)`.
pub(crate) fn panel_iframe_port(url: &str) -> Option<u16> {
    let rest = url.strip_prefix("plugin://agy-statusline--")?;
    let host = rest.split('/').next()?;
    let (_, port_str) = host.rsplit_once('-')?;
    port_str.parse::<u16>().ok()
}

#[derive(Default)]
struct PanelCheck {
    at: Option<Instant>,
    tries: u32,
    failed: bool,
}

impl PanelCheck {
    fn wait_duration(&self) -> Duration {
        if self.tries > 0 {
            let secs = 10u64.saturating_mul(1u64 << (self.tries - 1).min(5)).min(160);
            Duration::from_secs(secs)
        } else if self.failed {
            Duration::from_secs(10)
        } else if self.at.is_some() {
            Duration::from_secs(PANEL_CHECK_SECS)
        } else {
            Duration::ZERO
        }
    }
}

/// Connects briefly to a CDP target, evaluates one expression, and optionally reloads it.
fn check_and_reload_panel(ws_url: &str, check: &mut PanelCheck) {
    let Some(host) = ws_url.strip_prefix("ws://").and_then(|r| r.split('/').next()) else {
        check.failed = true;
        return;
    };
    let Ok(stream) = TcpStream::connect(host) else {
        check.failed = true;
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let Ok((mut ws, _)) = tungstenite::client(ws_url, stream) else {
        check.failed = true;
        return;
    };

    let expr = "JSON.stringify({ ok: !!document.getElementById('panel-overview'), ready: document.readyState })";
    let msg = json!({
        "id": 1,
        "method": "Runtime.evaluate",
        "params": { "expression": expr, "returnByValue": true }
    })
    .to_string();
    if ws.send(Message::text(msg)).is_err() {
        check.failed = true;
        return;
    }

    let mut status_json: Option<Value> = None;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        match ws.read() {
            Ok(Message::Text(t)) => {
                if let Ok(v) = serde_json::from_str::<Value>(t.as_str())
                    && v["id"].as_u64() == Some(1)
                {
                    if let Some(s) = v["result"]["result"]["value"].as_str() {
                        status_json = serde_json::from_str(s).ok();
                    }
                    break;
                }
            }
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }

    let Some(s) = status_json else {
        check.failed = true;
        return;
    };
    if s["ok"].as_bool() == Some(true) {
        check.tries = 0;
        check.failed = false;
        let _ = ws.close(None);
        return;
    }
    if s["ready"].as_str() == Some("loading") {
        check.failed = true;
        let _ = ws.close(None);
        return;
    }
    if check.tries >= PANEL_MAX_TRIES {
        let _ = ws.close(None);
        return;
    }

    check.tries += 1;
    check.failed = false;
    eprintln!(
        "[agy-statusline] panel iframe appears stuck (plugin unavailable), reloading ({}/{})",
        check.tries, PANEL_MAX_TRIES
    );
    let reload = json!({ "id": 2, "method": "Page.reload", "params": { "ignoreCache": true } }).to_string();
    let _ = ws.send(Message::text(reload));
    let fallback =
        json!({ "id": 3, "method": "Runtime.evaluate", "params": { "expression": "location.reload()" } }).to_string();
    let _ = ws.send(Message::text(fallback));
    let _ = ws.close(None);
}

pub fn run(shared: SharedRef) {
    let connected: Arc<Mutex<HashSet<String>>> = Arc::default();
    let connected_frames: Arc<Mutex<HashSet<String>>> = Arc::default();
    let frame_fail_at: Arc<Mutex<HashMap<String, Instant>>> = Arc::default();
    let mut panel_checks: HashMap<String, PanelCheck> = HashMap::new();
    // `Window::Probe` pages that are not SSH windows (local HTTPS dev pages), with when they were
    // probed; the probe threads report them through `probe_rejects`.
    let mut not_ssh: HashMap<String, Instant> = HashMap::new();
    let probe_rejects: Arc<Mutex<Vec<String>>> = Arc::default();
    // Since when the port answered without any main window attached (`None` while one is).
    let mut no_window_since: Option<Instant> = None;
    let mut no_window_logged = false;

    loop {
        let panel_port = shared.0.lock().map(|s| s.panel_port).unwrap_or(0);
        if let Ok(mut r) = probe_rejects.lock() {
            for id in r.drain(..) {
                not_ssh.insert(id, Instant::now());
            }
        }
        not_ssh.retain(|_, at| at.elapsed() < PROBE_AGAIN_AFTER);
        let (port_ok, status) = match devtools_port() {
            None => (false, "no debugging port: launch Antigravity with --remote-debugging-port=0".to_string()),
            Some(port) => match list_pages(port) {
                None => (false, format!("debugging port {port} not answering (stale DevToolsActivePort?)")),
                Some(targets) => {
                    let hub = HubPorts::read();
                    let mut seen_panels: HashSet<String> = HashSet::new();
                    for t in &targets {
                        let kind = t["type"].as_str().unwrap_or("");
                        let url = t["url"].as_str().unwrap_or("");
                        let id = t["id"].as_str().unwrap_or("").to_string();
                        let ws = t["webSocketDebuggerUrl"].as_str().unwrap_or("").to_string();
                        if id.is_empty() || ws.is_empty() {
                            continue;
                        }

                        // 1. Main Antigravity windows: statusline + i18n
                        let window = classify(kind, url, &hub);
                        if window != Window::No {
                            let rejected = window == Window::Probe
                                && not_ssh.get(&id).is_some_and(|at| at.elapsed() < PROBE_AGAIN_AFTER);
                            if rejected || !connected.lock().map(|mut c| c.insert(id.clone())).unwrap_or(false) {
                                continue;
                            }
                            let (shared, connected, url) = (shared.clone(), connected.clone(), url.to_string());
                            let rejects = probe_rejects.clone();
                            thread::spawn(move || {
                                let go = window == Window::Main || is_ssh_window(&ws).unwrap_or(false);
                                if !go {
                                    if let Ok(mut r) = rejects.lock() {
                                        r.push(id.clone());
                                    }
                                } else if let Err(e) = run_page(&id, &url, &ws, &shared) {
                                    eprintln!("[agy-statusline] cdp page {}: {e}", &id[..id.len().min(8)]);
                                }
                                if let Ok(mut s) = shared.0.lock() {
                                    s.panes.remove(&id);
                                    s.pages.remove(&id);
                                    s.page_hidden.remove(&id);
                                    s.page_ui.remove(&id);
                                }
                                if let Ok(mut c) = connected.lock() {
                                    c.remove(&id);
                                }
                            });
                            continue;
                        }

                        // 2. Swarm panel iframes (`plugin://swarm--...`): optional Chinese UI
                        if kind == "iframe" && url.starts_with("plugin://swarm--") {
                            let in_cooldown = frame_fail_at
                                .lock()
                                .ok()
                                .and_then(|m| m.get(&id).copied())
                                .is_some_and(|at| at.elapsed() < FRAME_RETRY_COOLDOWN);
                            if in_cooldown
                                || !connected_frames.lock().map(|mut c| c.insert(id.clone())).unwrap_or(false)
                            {
                                continue;
                            }
                            let (shared, connected_frames, frame_fail_at) =
                                (shared.clone(), connected_frames.clone(), frame_fail_at.clone());
                            thread::spawn(move || {
                                if let Err(e) = run_swarm_frame(&id, &ws, &shared) {
                                    eprintln!("[agy-statusline] swarm frame {}: {e}", &id[..id.len().min(8)]);
                                    if let Ok(mut m) = frame_fail_at.lock() {
                                        m.insert(id.clone(), Instant::now());
                                    }
                                }
                                if let Ok(mut s) = shared.0.lock() {
                                    s.swarm_frames.remove(&id);
                                }
                                if let Ok(mut c) = connected_frames.lock() {
                                    c.remove(&id);
                                }
                            });
                            continue;
                        }

                        // 3. Our own side-panel iframe: auto-reload if stuck on "plugin unavailable"
                        if kind == "iframe" && panel_port > 0 && panel_iframe_port(url) == Some(panel_port) {
                            seen_panels.insert(id.clone());
                            let entry = panel_checks.entry(id).or_default();
                            if entry.at.is_none_or(|t| t.elapsed() >= entry.wait_duration()) {
                                entry.at = Some(Instant::now());
                                check_and_reload_panel(&ws, entry);
                            }
                        }
                    }
                    panel_checks.retain(|id, _| seen_panels.contains(id));
                    if let Ok(mut m) = frame_fail_at.lock() {
                        m.retain(|_, at| at.elapsed() < FRAME_RETRY_COOLDOWN);
                    }

                    let n = connected.lock().map(|c| c.len()).unwrap_or(0);
                    if n > 0 {
                        no_window_since = None;
                        no_window_logged = false;
                        (true, format!("port {port}, {n} page(s) attached"))
                    } else {
                        let since = *no_window_since.get_or_insert_with(Instant::now);
                        if since.elapsed() >= NO_WINDOW_AFTER {
                            if !no_window_logged {
                                no_window_logged = true;
                                eprintln!(
                                    "[agy-statusline] debug port {port} is up but no Antigravity main window was recognized; pages: {}",
                                    describe_pages(&targets)
                                );
                            }
                            (true, format!("port {port}, no Antigravity main window recognized"))
                        } else {
                            (true, format!("port {port}, 0 page(s) attached"))
                        }
                    }
                }
            },
        };
        if !port_ok {
            // Count the 60s from when the port answers, not from when the sidecar started.
            no_window_since = None;
            no_window_logged = false;
        }
        if let Ok(mut s) = shared.0.lock() {
            s.cdp_status = status;
            if s.cdp_port_ok != Some(port_ok) {
                s.cdp_port_ok = Some(port_ok);
                s.cdp_port_since = Some(Instant::now());
            }
        }
        thread::sleep(Duration::from_secs(3));
    }
}

struct Page {
    ws: WebSocket<TcpStream>,
    seq: u64,
}

impl Page {
    fn send(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.seq += 1;
        let msg = json!({ "id": self.seq, "method": method, "params": params }).to_string();
        self.ws.send(Message::text(msg)).map_err(|e| format!("{method}: {e}"))
    }

    fn push(&mut self, payload: &str) -> Result<(), String> {
        let expr = format!("window.__agyBar && window.__agyBar.update({payload})");
        self.send("Runtime.evaluate", json!({ "expression": expr }))
    }
}

/// Records the conversation ids page `id` shows; wakes the live loop when they changed.
fn set_page_panes(id: &str, panes: Vec<String>, shared: &SharedRef) {
    let changed = shared
        .0
        .lock()
        .map(|mut s| s.panes.insert(id.to_string(), panes.clone()).as_ref() != Some(&panes))
        .unwrap_or(false);
    if changed {
        wake(shared);
    }
}

fn pane_ids(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

/// Handles `window.__agyZhAsk(...)` calls from the translator (e.g. Ctrl+Alt+E temporary English toggle).
fn handle_ask_binding(origin_id: &str, payload: &str, shared: &SharedRef) {
    let Ok(v) = serde_json::from_str::<Value>(payload) else { return };
    if v["t"].as_str() == Some("english") {
        let on = v["on"].as_bool().unwrap_or(false);
        if let Ok(mut s) = shared.0.lock() {
            s.ui_zh_paused = on;
            s.ui_zh_pause_rev += 1;
            s.ui_zh_pause_origin = Some(origin_id.to_string());
            s.ui_zh_pause_quiet = true;
        }
        wake(shared);
    }
}

fn run_page(id: &str, url: &str, ws_url: &str, shared: &SharedRef) -> Result<(), String> {
    let ws = connect_ws(ws_url, Duration::from_millis(200))?;
    let mut page = Page { ws, seq: 0 };

    page.send("Page.enable", json!({}))?;
    let _ = page.send("Runtime.enable", json!({}));
    let _ = page.send("Runtime.addBinding", json!({ "name": ASK_BINDING }));
    let _ = page.send("Runtime.addBinding", json!({ "name": PANES_BINDING }));
    // Survives reloads and navigations; the evaluate below covers the already-loaded document.
    page.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": BAR_JS }))?;
    page.send("Runtime.evaluate", json!({ "expression": BAR_JS }))?;
    if let Ok(mut s) = shared.0.lock() {
        s.pages.insert(id.to_string(), url.to_string());
    }

    let mut pushed_rev = 0u64;
    let mut is_remote = false;
    let mut poll_id: Option<u64> = None;
    let mut zh_applied: Option<bool> = None;
    let mut zh_rev = u64::MAX;
    // `official_rev` of the official pack in the injected translator (`None`: without it).
    let mut zh_off: Option<u64> = None;
    let mut zh_pause_rev = 0u64;
    let mut zh_add_id: Option<u64> = None;
    let mut zh_script: Option<String> = None;
    let mut zh_old_script: Option<String> = None;
    // Reading the official packs: once per connection, after the first poll that shows a local
    // window (an SSH window's packs are the same front end's).
    let mut off_id: Option<u64> = None;
    let mut off_checked = false;
    let mut off_claim = OfficialClaim(false);
    let mut season_applied: Option<SeasonTheme> = None;
    let mut season_add_id: Option<u64> = None;
    let mut season_script: Option<String> = None;
    let mut season_old_script: Option<String> = None;
    // `None` = never polled, so the first loop polls. Not `Instant::now() - POLL_EVERY`: on
    // Windows an Instant cannot predate boot, and that subtraction panics right after boot.
    let mut polled_at: Option<Instant> = None;
    let mut discarded_at = Instant::now();
    let mut toast_id: Option<u64> = None;
    let mut toast_tried: Option<Instant> = None;
    loop {
        if discarded_at.elapsed() >= DISCARD_CONSOLE_EVERY {
            discarded_at = Instant::now();
            page.send("Runtime.discardConsoleEntries", json!({}))?;
        }
        if poll_id.is_none() && polled_at.is_none_or(|t| t.elapsed() >= POLL_EVERY) {
            polled_at = Some(Instant::now());
            page.send(
                "Runtime.evaluate",
                json!({
                    "expression": "(() => { const p = window.__agyBar ? window.__agyBar.panes() : null; if (p) { p.seasonOk = !!(window.__agySeason && window.__agySeason.configured && window.__agySeason.configured()); p.hid = document.visibilityState === 'hidden'; p.ui = (window.__agyI18n && window.__agyI18n.mode) || ''; } return p; })()",
                    "returnByValue": true
                }),
            )?;
            poll_id = Some(page.seq);
        }

        match page.ws.read() {
            // Falls through (no `continue`) so a console flood cannot starve the work below.
            Ok(Message::Text(t)) if is_ignored_event(t.as_str()) => {}
            Ok(Message::Text(t)) => {
                let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                if v["method"].as_str() == Some("Runtime.bindingCalled")
                    && v["params"]["name"].as_str() == Some(ASK_BINDING)
                    && let Some(payload) = v["params"]["payload"].as_str()
                {
                    handle_ask_binding(id, payload, shared);
                    continue;
                }
                if v["method"].as_str() == Some("Runtime.bindingCalled")
                    && v["params"]["name"].as_str() == Some(PANES_BINDING)
                    && let Some(payload) = v["params"]["payload"].as_str()
                {
                    // SSH remote windows never call it (their bar is a stub), but stay consistent
                    // with the poll, which owns the remote flag.
                    if !is_remote && let Ok(p) = serde_json::from_str::<Value>(payload) {
                        set_page_panes(id, pane_ids(&p["panes"]), shared);
                    }
                    continue;
                }
                if zh_add_id.is_some() && v["id"].as_u64() == zh_add_id {
                    zh_add_id = None;
                    zh_script = v["result"]["identifier"].as_str().map(str::to_string);
                    if let Some(old) = zh_old_script.take() {
                        let _ = page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": old }));
                    }
                }
                if season_add_id.is_some() && v["id"].as_u64() == season_add_id {
                    season_add_id = None;
                    season_script = v["result"]["identifier"].as_str().map(str::to_string);
                    if let Some(old) = season_old_script.take() {
                        let _ = page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": old }));
                    }
                }
                if off_id.is_some() && v["id"].as_u64() == off_id {
                    off_id = None;
                    off_claim.0 = false;
                    match crate::official_i18n::finish(&v["result"]["result"]["value"]) {
                        Ok(Some(o)) => {
                            off_checked = true;
                            if let Ok(mut s) = shared.0.lock() {
                                s.official = Some(Arc::new(o));
                                s.official_rev += 1;
                            }
                        }
                        Ok(None) => off_checked = true,
                        Err(_) => {}
                    }
                }
                if toast_id.is_some() && v["id"].as_u64() == toast_id {
                    toast_id = None;
                    let shown = v["result"]["result"]["value"] == true;
                    if let Ok(mut s) = shared.0.lock() {
                        s.toast_claim = None;
                        if shown {
                            s.toast = None;
                        }
                    }
                    if shown {
                        crate::updater::mark_auto_update_told();
                    }
                }
                if poll_id.is_some() && v["id"].as_u64() == poll_id {
                    poll_id = None;
                    let r = &v["result"]["result"]["value"];
                    if let Some(hid) = r["hid"].as_bool()
                        && let Ok(mut s) = shared.0.lock()
                    {
                        s.page_hidden.insert(id.to_string(), hid);
                    }
                    if let Some(ui) = r["ui"].as_str()
                        && let Ok(mut s) = shared.0.lock()
                    {
                        s.set_page_ui(id, ui);
                    }
                    if r["seasonOk"] == false && season_applied.as_ref().is_some_and(SeasonTheme::is_active) {
                        season_applied = None;
                    }
                    if r["seasonOk"] == true && season_applied.as_ref().is_some_and(|s| !s.is_active()) {
                        let _ = page.send("Runtime.evaluate", json!({ "expression": destroy_season_expr() }));
                    }
                    if r["remote"] == true {
                        is_remote = true;
                        let removed = shared.0.lock().ok().and_then(|mut s| s.panes.remove(id)).is_some();
                        if removed {
                            wake(shared);
                        }
                    } else {
                        is_remote = false;
                        set_page_panes(id, pane_ids(&r["panes"]), shared);
                        // A reloaded page (or one not injected yet) has no data: push again.
                        if r["hasData"] != true {
                            pushed_rev = 0;
                        }
                        let (want_off, have) = shared
                            .0
                            .lock()
                            .map(|s| (s.ui_zh && s.official_on, s.official.as_ref().map(|o| o.v.clone())))
                            .unwrap_or((false, None));
                        if want_off
                            && r.is_object()
                            && !off_checked
                            && off_id.is_none()
                            && crate::official_i18n::try_claim()
                        {
                            off_claim.0 = true;
                            page.send(
                                "Runtime.evaluate",
                                json!({
                                    "expression": crate::official_i18n::catalog_expr(have.as_deref()),
                                    "awaitPromise": true,
                                    "returnByValue": true
                                }),
                            )?;
                            off_id = Some(page.seq);
                        }
                    }
                }
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }

        let (
            rev,
            payload,
            want_zh,
            i18n_rev,
            want_off,
            official,
            market,
            i18n_dict,
            i18n_rules,
            pause_rev,
            paused,
            pause_origin,
            pause_quiet,
            want_season,
        ) = match shared.0.lock() {
            Ok(s) => {
                let want_off = if s.official_on { s.official.as_ref().map(|_| s.official_rev) } else { None };
                let need_zh_src = s.ui_zh && (zh_applied != Some(true) || zh_rev != s.i18n_rev || zh_off != want_off);
                (
                    s.rev,
                    if s.rev != pushed_rev { s.payload.clone() } else { String::new() },
                    s.ui_zh,
                    s.i18n_rev,
                    want_off,
                    if need_zh_src && want_off.is_some() { s.official.clone() } else { None },
                    if need_zh_src { s.market.clone() } else { None },
                    if need_zh_src { s.i18n_dict.clone() } else { None },
                    if need_zh_src { s.i18n_rules.clone() } else { None },
                    s.ui_zh_pause_rev,
                    s.ui_zh_paused,
                    s.ui_zh_pause_origin.clone(),
                    s.ui_zh_pause_quiet,
                    s.season.clone(),
                )
            }
            Err(_) => return Err("state poisoned".into()),
        };
        if zh_add_id.is_none()
            && (zh_applied != Some(want_zh) || (want_zh && (zh_rev != i18n_rev || zh_off != want_off)))
        {
            if want_zh {
                let src = main_i18n_source(
                    i18n_dict.as_deref(),
                    i18n_rules.as_deref(),
                    market.as_deref(),
                    official.as_deref(),
                );
                zh_off = want_off;
                // Register new script first, then remove old once its identifier arrives (zero-gap).
                zh_old_script = zh_script.take();
                page.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": src }))?;
                zh_add_id = Some(page.seq);
                page.send("Runtime.evaluate", json!({ "expression": src }))?;
                zh_rev = i18n_rev;
                if paused {
                    page.send("Runtime.evaluate", json!({ "expression": pause_i18n_expr(true, true) }))?;
                }
                zh_pause_rev = pause_rev;
            } else {
                if let Some(sid) = zh_script.take() {
                    page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": sid }))?;
                }
                if let Some(old) = zh_old_script.take() {
                    page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": old }))?;
                }
                // The translator remembers original English strings in WeakMaps: updating with
                // empty dict/rules restores all translated text immediately before disconnecting.
                page.send("Runtime.evaluate", json!({ "expression": disable_i18n_expr() }))?;
                zh_pause_rev = pause_rev;
            }
            zh_applied = Some(want_zh);
        } else if want_zh && zh_applied == Some(true) && zh_pause_rev != pause_rev {
            zh_pause_rev = pause_rev;
            if pause_origin.as_deref() != Some(id) {
                page.send("Runtime.evaluate", json!({ "expression": pause_i18n_expr(paused, pause_quiet) }))?;
            }
        }
        if season_add_id.is_none() && season_applied.as_ref() != Some(&want_season) {
            let was_active = season_applied.as_ref().is_some_and(SeasonTheme::is_active);
            if want_season.is_active() {
                let src = season_source(&want_season);
                season_old_script = season_script.take();
                page.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": src }))?;
                season_add_id = Some(page.seq);
                if was_active {
                    page.send("Runtime.evaluate", json!({ "expression": configure_season_expr(&want_season) }))?;
                } else {
                    page.send("Runtime.evaluate", json!({ "expression": src }))?;
                }
            } else {
                if let Some(sid) = season_script.take() {
                    page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": sid }))?;
                }
                if let Some(old) = season_old_script.take() {
                    page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": old }))?;
                }
                // Always run destroy (no-op if not injected) so restarting the sidecar with theme=off
                // also clears any seasonal overlay left over from a previous sidecar process.
                page.send("Runtime.evaluate", json!({ "expression": destroy_season_expr() }))?;
            }
            season_applied = Some(want_season);
        }
        if !is_remote && rev != pushed_rev && !payload.is_empty() {
            page.push(&payload)?;
            pushed_rev = rev;
        }
        if toast_id.is_none() && !is_remote && toast_tried.is_none_or(|t| t.elapsed() >= TOAST_RETRY_EVERY) {
            let text = shared.0.lock().ok().and_then(|mut s| {
                let free = s.toast_claim.is_none_or(|t| t.elapsed() >= TOAST_CLAIM_FOR);
                let text = s.toast.clone().filter(|_| free)?;
                s.toast_claim = Some(Instant::now());
                Some(text)
            });
            if let Some(text) = text {
                toast_tried = Some(Instant::now());
                page.send("Runtime.evaluate", json!({ "expression": toast_expr(&text), "returnByValue": true }))?;
                toast_id = Some(page.seq);
            }
        }
    }
}

/// Injects the translator with Swarm-specific exclude/allow/rules into `plugin://swarm--` iframes.
fn run_swarm_frame(id: &str, ws_url: &str, shared: &SharedRef) -> Result<(), String> {
    let ws = connect_ws(ws_url, Duration::from_millis(300))?;
    let mut page = Page { ws, seq: 0 };

    let _ = page.send("Page.enable", json!({}));
    let _ = page.send("Runtime.enable", json!({}));
    let _ = page.send("Runtime.addBinding", json!({ "name": ASK_BINDING }));
    if let Ok(mut s) = shared.0.lock() {
        s.swarm_frames.insert(id.to_string());
    }

    let mut zh_applied: Option<bool> = None;
    let mut zh_rev = u64::MAX;
    let mut zh_pause_rev = 0u64;
    let mut zh_add_id: Option<u64> = None;
    let mut zh_script: Option<String> = None;
    let mut zh_old_script: Option<String> = None;
    let mut discarded_at = Instant::now();

    loop {
        if discarded_at.elapsed() >= DISCARD_CONSOLE_EVERY {
            discarded_at = Instant::now();
            page.send("Runtime.discardConsoleEntries", json!({}))?;
        }
        match page.ws.read() {
            // Falls through (no `continue`) so a console flood cannot starve the work below.
            Ok(Message::Text(t)) if is_ignored_event(t.as_str()) => {}
            Ok(Message::Text(t)) => {
                let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                if v["method"].as_str() == Some("Runtime.bindingCalled")
                    && v["params"]["name"].as_str() == Some(ASK_BINDING)
                    && let Some(payload) = v["params"]["payload"].as_str()
                {
                    handle_ask_binding(id, payload, shared);
                    continue;
                }
                if zh_add_id.is_some() && v["id"].as_u64() == zh_add_id {
                    zh_add_id = None;
                    zh_script = v["result"]["identifier"].as_str().map(str::to_string);
                    if let Some(old) = zh_old_script.take() {
                        let _ = page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": old }));
                    }
                }
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }

        let (want_zh, i18n_rev, i18n_dict, i18n_rules, pause_rev, paused, pause_origin) = match shared.0.lock() {
            Ok(s) => {
                let need_zh_src = s.ui_zh && (zh_applied != Some(true) || zh_rev != s.i18n_rev);
                (
                    s.ui_zh,
                    s.i18n_rev,
                    if need_zh_src { s.i18n_dict.clone() } else { None },
                    if need_zh_src { s.i18n_rules.clone() } else { None },
                    s.ui_zh_pause_rev,
                    s.ui_zh_paused,
                    s.ui_zh_pause_origin.clone(),
                )
            }
            Err(_) => return Err("state poisoned".into()),
        };

        if zh_add_id.is_none() && (zh_applied != Some(want_zh) || (want_zh && zh_rev != i18n_rev)) {
            if want_zh {
                let src = i18n_source(i18n_dict.as_deref(), i18n_rules.as_deref(), SWARM_I18N_OPTS);
                zh_old_script = zh_script.take();
                if page.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": src })).is_ok() {
                    zh_add_id = Some(page.seq);
                }
                page.send("Runtime.evaluate", json!({ "expression": src }))?;
                zh_rev = i18n_rev;
                if paused {
                    page.send("Runtime.evaluate", json!({ "expression": pause_i18n_expr(true, true) }))?;
                }
                zh_pause_rev = pause_rev;
            } else {
                if let Some(sid) = zh_script.take() {
                    let _ = page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": sid }));
                }
                if let Some(old) = zh_old_script.take() {
                    let _ = page.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": old }));
                }
                page.send("Runtime.evaluate", json!({ "expression": disable_i18n_expr() }))?;
                zh_pause_rev = pause_rev;
            }
            zh_applied = Some(want_zh);
        } else if want_zh && zh_applied == Some(true) && zh_pause_rev != pause_rev {
            zh_pause_rev = pause_rev;
            if pause_origin.as_deref() != Some(id) {
                page.send("Runtime.evaluate", json!({ "expression": pause_i18n_expr(paused, true) }))?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_panel_iframe_port_urls() {
        assert_eq!(panel_iframe_port("plugin://agy-statusline--core-19847/"), Some(19847));
        assert_eq!(panel_iframe_port("plugin://agy-statusline--statusline-54321/index.html"), Some(54321));
        assert_eq!(panel_iframe_port("plugin://swarm--core-19847/"), None);
        assert_eq!(panel_iframe_port("plugin://agy-zh-pack--core-19847/"), None);
    }

    #[test]
    fn recognizes_main_windows_but_not_built_in_browser_pages() {
        let hub = HubPorts { env: None, http: vec![51742], https: vec![51741] };
        let c = |url: &str| classify("page", url, &hub);
        // ≤ 2.39: https on the language_server's HTTPS port; 2.40.0: http on its HTTP port.
        assert_eq!(c("https://127.0.0.1:51741/"), Window::Main);
        assert_eq!(c("https://127.0.0.1:51741/c/2b5d?x=1"), Window::Main);
        assert_eq!(c("http://127.0.0.1:51742/"), Window::Main);
        assert_eq!(c("http://127.0.0.1:51742"), Window::Main);
        // https on another port: an SSH remote window or a local HTTPS dev page, probed first.
        assert_eq!(c("https://127.0.0.1:5173/"), Window::Probe);
        // Built-in browser: local http dev servers and any other site.
        assert_eq!(c("http://127.0.0.1:5173/"), Window::No);
        assert_eq!(c("http://localhost:51742/"), Window::No);
        assert_eq!(c("https://example.com/"), Window::No);
        assert_eq!(c("http://127.0.0.1:51742.evil.test/"), Window::No);
        assert_eq!(c("devtools://devtools/bundled/inspector.html"), Window::No);
        assert_eq!(c("about:blank"), Window::No);
        assert_eq!(classify("iframe", "http://127.0.0.1:51742/", &hub), Window::No);
        assert_eq!(classify("webview", "https://127.0.0.1:51741/", &hub), Window::No);
        // The sidecar's own language_server address counts too.
        let env = HubPorts { env: Some(40000), http: vec![], https: vec![51741] };
        assert_eq!(classify("page", "http://127.0.0.1:40000/", &env), Window::Main);
        // No HTTPS port known (language_servers before 2.35): any https loopback page, as before.
        let old = HubPorts { env: Some(40000), http: vec![], https: vec![] };
        assert_eq!(classify("page", "https://127.0.0.1:5173/", &old), Window::Main);
        assert_eq!(classify("page", "http://127.0.0.1:5173/", &old), Window::No);
    }

    #[test]
    fn describes_pages_without_leaking_remote_urls() {
        let t = vec![
            json!({ "type": "page", "url": "http://127.0.0.1:5173/admin?token=x" }),
            json!({ "type": "page", "url": "https://mail.example.com/inbox/42" }),
            json!({ "type": "iframe", "url": "plugin://swarm--core-1/" }),
        ];
        assert_eq!(describe_pages(&t), "http://127.0.0.1:5173, https:");
        assert_eq!(describe_pages(&[]), "none");
    }

    #[test]
    fn recognizes_ignored_runtime_events() {
        assert!(is_ignored_event(r#"{"method":"Runtime.consoleAPICalled","params":{"type":"log","args":[]}}"#));
        assert!(is_ignored_event(r#"{"method":"Runtime.exceptionThrown","params":{"timestamp":1}}"#));
        assert!(!is_ignored_event(r#"{"method":"Runtime.bindingCalled","params":{"name":"__agyZhAsk"}}"#));
        assert!(!is_ignored_event(r#"{"id":3,"result":{"result":{"value":"Runtime.consoleAPICalled"}}}"#));
        assert!(!is_ignored_event(""));
    }

    #[test]
    fn swarm_i18n_opts_is_valid_json() {
        let v: Value = serde_json::from_str(SWARM_I18N_OPTS).expect("valid Swarm opts JSON");
        assert_eq!(v["noMissing"], true);
        assert_eq!(v["frame"], true, "the Swarm panel is translated in full whatever the UI language is");
        let main: Value = serde_json::from_str(MAIN_I18N_OPTS).expect("valid main-window opts JSON");
        assert!(main.get("frame").is_none(), "main windows follow the UI language");
        assert!(v["exclude"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(v["allow"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(v["rules"].as_array().is_some_and(|a| a.len() == 2));
    }

    #[test]
    fn season_expressions_embed_valid_config_json() {
        let cfg = SeasonTheme { theme: "autumn".into(), intensity: "vivid".into(), ..Default::default() };
        let src = season_source(&cfg);
        assert!(src.contains("window.__agySeason"));
        assert!(src.contains(r#""theme":"autumn""#));
        assert!(src.contains(r#""native_effects":"auto""#));
        assert!(src.contains(r#""idle_corners":true"#));
        let upd = configure_season_expr(&cfg);
        assert!(upd.contains("window.__agySeason.configure("));
        assert!(upd.contains(r#""intensity":"vivid""#));
    }

    #[test]
    fn toast_expression_quotes_and_clips_the_text() {
        let e = toast_expr("agy-statusline 已自动更新到 v0.5.9 \"'</div>");
        assert!(e.contains(r#"("agy-statusline 已自动更新到 v0.5.9 \"'</div>")"#));
        assert!(e.contains("document.hidden"), "hidden windows show nothing and report false");
        assert!(e.contains("data-agy-no-i18n"), "the translator leaves the notice alone");
        let long = toast_expr(&"x".repeat(500));
        assert!(long.contains(&format!("\"{}\"", "x".repeat(120))));
        assert!(!long.contains(&"x".repeat(121)));
    }
}
