//! Live data engine for the in-page statusline and side panel.
//!
//! Data comes from the language_server's read-only API, not from scraping the page:
//! - `GetAllCascadeTrajectories`: every conversation's run status, step count, parent/root, subagent spec.
//! - `GetCascadeTrajectoryGeneratorMetadata`: one record per model call with token usage,
//!   time to first token, streaming duration, response model and context window usage.
//!   `generatorMetadataOffset = N` returns records N.. so calls are fetched incrementally.
//! - `GetCascadeTrajectorySteps`: incremental steps for active/recent subagents (waiting state,
//!   elapsed time, current action and recent timeline).
//! - `RetrieveUserQuotaSummary`: 5h / weekly quota buckets per model group.
//! - `GetUserStatus`: masked account identity and subscription tier for per-account quota history.
//!
//! Hooks only tell the engine *when* to look (UDP datagram, see `hook.rs`), so a turn's numbers
//! show up right after the call ends instead of on the next poll.

use crate::call::{Call, CtxBreakdown, CtxItem, DedupSet, ModelAgg, ModelId, Tokens};
use crate::cli_usage::{CliScanner, CliSnapshot, apply_cli_delta};
use crate::config::{
    Config, OnlinePrices, SeasonTheme, find_app_data_dir, find_cli_data_dir, find_plugin_data_dir, load_config,
    write_atomic,
};
use crate::convdb::{self, ConvMeta, DbSig, DirStamp};
use crate::day::LocalDay;
use crate::git::GitInfo;
use crate::ls::LsClient;
use crate::pricing::{Pricer, day_sum};
use crate::transcript::{
    Annotation, AnnotationsScanPlan, AnnotationsScanResult, BrainScanPlan, BrainScanResult, ReadPos, Transcript,
    TranscriptChunk,
};
use crate::usage::{
    AccountInfo, DayRecord, QuotaBucketSample, QuotaSamples, UsageHistory, account_from_user_status, disk_day_calls,
    load_history, load_samples, maybe_replay_samples, needs_backfill, price_recorded_day, quota_group_id, run_backfill,
    save_history, update_today, with_live_calls,
};
use chrono::DateTime;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SUB_DONE_SHOW_MS: i64 = 10_000;
const MAX_SUBS: usize = 4;
const SUB_STEPS_KEEP: usize = 30;

mod panel;
#[cfg(test)]
mod test_support;
mod tick;
mod view;
use view::TodayTotals;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

pub fn parse_ts(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis())
}

fn num(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        Value::String(s) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

/// Protobuf Duration in JSON form, e.g. "10.085751875s".
fn dur_ms(v: &Value) -> Option<f64> {
    let s = v.as_str()?;
    s.strip_suffix('s')?.parse::<f64>().ok().map(|x| x * 1000.0)
}

fn clip(s: &str, max_chars: usize) -> String {
    let compact: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = compact.chars().count();
    if count <= max_chars {
        compact
    } else {
        format!("{}…", compact.chars().take(max_chars.saturating_sub(1)).collect::<String>())
    }
}

fn file_base(p: &str) -> String {
    let stripped = p.trim_start_matches("file://");
    stripped.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("").to_string()
}

// ---------------------------------------------------------------- model calls

/// A call in a conversation the engine tracks, with what the engine learned about it.
#[derive(Clone, Debug, Default)]
pub struct LiveCall {
    pub call: Call,
    /// True once `at_ms` has been resolved from `transcript.jsonl`'s `created_at`.
    pub dated: bool,
    /// True when this call first appeared incrementally after the conversation was already loaded.
    pub live_seen: bool,
    /// From transcript.jsonl: what the model did with this response.
    pub label: Option<String>,
}

impl std::ops::Deref for LiveCall {
    type Target = Call;
    fn deref(&self) -> &Call {
        &self.call
    }
}

impl std::ops::DerefMut for LiveCall {
    fn deref_mut(&mut self) -> &mut Call {
        &mut self.call
    }
}

/// What the engine learned about a call's time and how it was seen, kept when the call is re-read.
#[derive(Clone, Copy)]
struct Dating {
    at_ms: i64,
    dated: bool,
    live_seen: bool,
}

impl LiveCall {
    fn dating(&self) -> Dating {
        Dating { at_ms: self.at_ms, dated: self.dated, live_seen: self.live_seen }
    }

    fn set_dating(&mut self, d: Dating) {
        self.at_ms = d.at_ms;
        self.dated = d.dated;
        self.live_seen = d.live_seen;
    }
}

impl From<Call> for LiveCall {
    fn from(call: Call) -> Self {
        Self { call, ..Default::default() }
    }
}

fn parse_token_breakdown_json(tb: &Value) -> Option<CtxBreakdown> {
    let groups = tb["groups"].as_array()?;
    let total = num(&tb["totalTokens"]);
    let raw = groups.iter().map(|g| {
        let kind = CtxBreakdown::kind_from_json(g["type"].as_str().unwrap_or(""));
        let tokens = num(&g["numTokens"]);
        let children = if kind == "chat" {
            Vec::new()
        } else {
            g["children"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| {
                            let name = c["name"].as_str()?.trim();
                            let tokens = num(&c["numTokens"]);
                            (!name.is_empty() && tokens > 0).then(|| CtxItem { name: name.to_string(), tokens })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        (kind, tokens, children)
    });
    CtxBreakdown::from_raw_groups(total, raw)
}

impl LiveCall {
    fn from_json(g: &Value, conv_id: &str, seen_at: i64, live_seen: bool) -> Self {
        let cm = &g["chatModel"];
        let usage = &cm["usage"];
        let ctx = &cm["chatStartMetadata"]["contextWindowMetadata"];
        let raw_out = num(&usage["outputTokens"]);
        let split_out = num(&usage["thinkingOutputTokens"]).saturating_add(num(&usage["responseOutputTokens"]));
        let call = Call {
            conv_id: conv_id.to_string(),
            source: crate::call::DESKTOP,
            model: ModelId::new(
                cm["responseModel"].as_str().unwrap_or(""),
                cm["modelDisplayName"].as_str().unwrap_or(""),
            ),
            tokens: Tokens {
                input: num(&usage["inputTokens"]),
                cache_read: num(&usage["cacheReadTokens"]),
                cache_write: num(&usage["cacheWriteTokens"]),
                output: raw_out.max(split_out),
            },
            ctx_used: num(&ctx["estimatedTokensUsed"]),
            ctx_max: num(&ctx["maxContextTokens"]),
            ctx_breakdown: parse_token_breakdown_json(&ctx["tokenBreakdown"]),
            checkpoint: cm["chatStartMetadata"]["checkpointIndex"].as_i64().unwrap_or(-1),
            ttft_ms: dur_ms(&cm["timeToFirstToken"]),
            stream_ms: dur_ms(&cm["streamingDuration"]),
            steps: g["stepIndices"].as_array().map(|a| a.iter().map(num).collect()).unwrap_or_default(),
            at_ms: if live_seen { seen_at } else { 0 },
            response_id: usage["responseId"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
            execution_id: g["executionId"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
        };
        Self { call, live_seen, ..Default::default() }
    }
}

// ---------------------------------------------------------------- conversations & subagent steps

/// Grace margin when comparing step timestamps against `Summary::created_ms`: SQLite `steps`
/// timestamps have 1-second resolution while `createdTime` has milliseconds.
const INHERIT_GRACE_MS: i64 = 2_000;

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub status: String,
    pub step_count: u64,
    pub created_ms: i64,
    pub modified_ms: i64,
    pub parent: Option<String>,
    pub root: Option<String>,
    /// True when the language_server marks this trajectory as a `/btw` side question or fork.
    pub is_copy: bool,
    pub sub_type: Option<String>,
    pub sub_role: Option<String>,
    pub workspace: Option<String>,
    pub branch: Option<String>,
    pub workspace_path: Option<String>,
}

impl From<ConvMeta> for Summary {
    fn from(m: ConvMeta) -> Self {
        Self {
            step_count: m.step_count,
            created_ms: m.created_ms,
            modified_ms: m.modified_ms,
            root: m.root,
            sub_type: m.sub_type,
            sub_role: m.sub_role,
            workspace: m.workspace,
            branch: m.branch,
            workspace_path: m.workspace_path,
            ..Default::default()
        }
    }
}

impl Summary {
    pub fn active(&self) -> bool {
        ["RUNNING", "BUSY", "CANCELING"].iter().any(|s| self.status.contains(s))
    }
}

#[derive(Default)]
pub struct Conv {
    pub calls: Vec<LiveCall>,
    loaded_steps: u64,
    loaded_once: bool,
    last_conv_mod: i64,
    transcript: Option<Transcript>,
    /// Step timestamps read from `<id>.db`'s `steps` table when `transcript.jsonl` lacked them
    /// (e.g. inherited prefix steps copied into a `/btw` side question or forked conversation).
    db_step_times: HashMap<u64, i64>,
    db_times_probed: bool,
    /// Set when `calls` came from the conversation database instead of the language_server.
    db_sig: Option<DbSig>,
    /// Last successful fetch, and last time it brought new or changed records.
    fetched_at: Option<Instant>,
    changed_at: Option<Instant>,
    /// Bumped whenever `calls` change (new records or re-dating); keys `today_cache`.
    rev: u64,
}

impl Conv {
    /// Calls with usage, starting from index `start`, in order.
    fn usage_calls_from(&self, start: usize) -> impl Iterator<Item = &LiveCall> {
        self.calls.get(start..).unwrap_or_default().iter().filter(|c| c.has_usage())
    }

    /// Calls with usage, in order.
    fn usage_calls(&self) -> impl Iterator<Item = &LiveCall> {
        self.usage_calls_from(0)
    }

    /// Calls with usage starting from index `start`, made at or after `since_ms`.
    fn calls_since_from(&self, start: usize, since_ms: i64) -> impl Iterator<Item = &LiveCall> {
        self.usage_calls_from(start).filter(move |c| c.at_ms >= since_ms)
    }
}

/// Cached cross-conversation deduplicated live today cost & tokens.
#[derive(Clone, Copy, Debug)]
struct LiveTodayCache {
    key: (u64, usize, u64, LocalDay, u64),
    cost: f64,
    tokens: u64,
}

/// Maps each `response_id` (and `execution_id` for non-subagents) to the earliest-created
/// conversation that contains it, so `/btw` side questions and forks recognize copied calls.
pub(super) struct CallOwners<'a> {
    by_resp: HashMap<&'a str, (&'a str, i64)>,
    by_exec: HashMap<&'a str, (&'a str, i64)>,
}

impl<'a> CallOwners<'a> {
    pub(super) fn build(eng: &'a Engine) -> Self {
        let mut by_resp: HashMap<&'a str, (&'a str, i64)> = HashMap::new();
        let mut by_exec: HashMap<&'a str, (&'a str, i64)> = HashMap::new();
        for (cid, conv) in &eng.convs {
            let Some(summary) = eng.summaries.get(cid) else { continue };
            let created = summary.created_ms;
            if created <= 0 {
                continue;
            }
            let is_sub = summary.root.is_some() || summary.sub_type.is_some();
            for c in conv.usage_calls() {
                if let Some(rid) = c.response_id.as_deref().filter(|s| !s.is_empty()) {
                    by_resp
                        .entry(rid)
                        .and_modify(|cur| {
                            if (created, cid.as_str()) < (cur.1, cur.0) {
                                *cur = (cid.as_str(), created);
                            }
                        })
                        .or_insert((cid.as_str(), created));
                }
                if !is_sub && let Some(eid) = c.execution_id.as_deref().filter(|s| !s.is_empty()) {
                    by_exec
                        .entry(eid)
                        .and_modify(|cur| {
                            if (created, cid.as_str()) < (cur.1, cur.0) {
                                *cur = (cid.as_str(), created);
                            }
                        })
                        .or_insert((cid.as_str(), created));
                }
            }
        }
        Self { by_resp, by_exec }
    }
}

/// Where a conversation's generator records are read from (see `fetch_conv`).
#[derive(Clone, Debug)]
pub(crate) enum ConvReq {
    /// From the language_server, re-reading from `offset` (the last known record) of `len`.
    /// `steps` is the summary's step count when planned: what the records will be current to.
    Ls { id: String, offset: usize, len: usize, steps: Option<u64> },
    /// From the conversation database; `have` is the signature already read, if any. A result
    /// planned against another signature than the one loaded when it is merged is stale.
    Db { id: String, have: Option<DbSig> },
}

impl ConvReq {
    pub(crate) fn id(&self) -> &str {
        match self {
            ConvReq::Ls { id, .. } | ConvReq::Db { id, .. } => id,
        }
    }
}

pub(crate) enum ConvData {
    Ls(Value),
    /// `None` when the database is unchanged since `have`.
    Db(Option<(DbSig, Vec<LiveCall>, Box<Summary>)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    Changed,
    Unchanged,
    /// The conversation changed while the data was being fetched; try again next tick.
    Stale,
}

/// Reads what `req` asks for; runs without the ENGINE lock.
fn fetch_conv(ls: &LsClient, app_data: &Path, req: &ConvReq) -> Result<ConvData, String> {
    match req {
        ConvReq::Ls { id, offset, .. } => ls
            .call(
                "GetCascadeTrajectoryGeneratorMetadata",
                &json!({ "cascadeId": id, "generatorMetadataOffset": offset }),
            )
            .map(ConvData::Ls),
        ConvReq::Db { id, have } => {
            let sig = convdb::signature(app_data, id)
                .ok_or_else(|| format!("{id}: not loaded by the language_server and has no database"))?;
            if *have == Some(sig) {
                return Ok(ConvData::Db(None));
            }
            convdb::read(app_data, id, sig).map(|(calls, meta)| {
                let calls = calls
                    .into_iter()
                    .map(|call| {
                        let dated = call.at_ms > 0;
                        LiveCall { call, dated, ..Default::default() }
                    })
                    .collect();
                ConvData::Db(Some((sig, calls, Box::new(Summary::from(meta)))))
            })
        }
    }
}

#[derive(Clone, Debug, Default)]
struct HookState {
    event: String,
    at_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SubStep {
    pub status: String,
    pub text: String,
    pub t0: i64,
    pub t1: i64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SubStepCache {
    pub next_offset: usize,
    pub total: usize,
    pub first_at: i64,
    pub steps: BTreeMap<usize, SubStep>,
    pub fetched_at: Option<Instant>,
    pub final_fetched: bool,
}

fn parse_sub_step(st: &Value) -> Option<SubStep> {
    let md = &st["metadata"];
    let raw_type = st["type"].as_str().unwrap_or("").trim_start_matches("CORTEX_STEP_TYPE_");
    if raw_type == "SYSTEM_MESSAGE" {
        return None;
    }
    let tc = &md["toolCall"];
    let tool_name = tc["name"].as_str().unwrap_or("");
    let kind = match (raw_type, tool_name) {
        ("GENERIC", "run_command") => "RUN_COMMAND",
        ("GENERIC", "read_file" | "view_file") => "VIEW_FILE",
        ("GENERIC", "edit_file" | "write_file") => "CODE_ACTION",
        ("GENERIC", "search_web") => "SEARCH_WEB",
        ("GENERIC", "invoke_subagent") => "INVOKE_SUBAGENT",
        (t, _) => t,
    };
    let status = st["status"].as_str().unwrap_or("").trim_start_matches("CORTEX_STEP_STATUS_").to_string();

    let args_val: Value = st["generic"]["args"]
        .as_object()
        .map(|o| Value::Object(o.clone()))
        .or_else(|| tc["argumentsJson"].as_str().and_then(|s| serde_json::from_str(s).ok()))
        .unwrap_or(Value::Null);
    let payload = if st["generic"]["result"]["payload"].is_object() { &st["generic"]["result"]["payload"] } else { st };

    let text = if let Some(s) = args_val["toolSummary"].as_str().filter(|s| !s.is_empty()) {
        clip(s, 64)
    } else {
        match kind {
            "RUN_COMMAND" => {
                let cmd = payload["runCommand"]["commandLine"]
                    .as_str()
                    .or_else(|| args_val["CommandLine"].as_str())
                    .unwrap_or("");
                if cmd.is_empty() { "run_command".into() } else { format!("run_command: {}", clip(cmd, 52)) }
            }
            "VIEW_FILE" => {
                let p =
                    payload["viewFile"]["absolutePathUri"].as_str().or_else(|| args_val["Path"].as_str()).unwrap_or("");
                let name = if tool_name.is_empty() { "read_file" } else { tool_name };
                let base = file_base(p);
                if base.is_empty() { name.into() } else { format!("{name}: {base}") }
            }
            "CODE_ACTION" => {
                let p = args_val["Path"]
                    .as_str()
                    .or_else(|| args_val["TargetFile"].as_str())
                    .or_else(|| args_val["path"].as_str())
                    .unwrap_or("");
                let name = if tool_name.is_empty() { "edit_file" } else { tool_name };
                let base = file_base(p);
                if base.is_empty() { name.into() } else { format!("{name}: {base}") }
            }
            "SEARCH_WEB" => {
                let q = payload["searchWeb"]["query"].as_str().or_else(|| args_val["query"].as_str()).unwrap_or("");
                if q.is_empty() { "search_web".into() } else { format!("search_web: {}", clip(q, 48)) }
            }
            "INVOKE_SUBAGENT" => {
                let r = args_val["Role"].as_str().or_else(|| args_val["TypeName"].as_str()).unwrap_or("");
                if r.is_empty() { "invoke_subagent".into() } else { format!("subagent: {}", clip(r, 44)) }
            }
            "PLANNER_RESPONSE" => {
                let writing = st["plannerResponse"]["response"].as_str().is_some_and(|s| !s.is_empty());
                if status == "GENERATING" {
                    if writing { "writing response".into() } else { "thinking".into() }
                } else {
                    "planner response".into()
                }
            }
            "USER_INPUT" => "prompt".into(),
            _ => {
                let desc = args_val["Description"]
                    .as_str()
                    .or_else(|| args_val["Task"].as_str())
                    .or_else(|| args_val["task"].as_str())
                    .unwrap_or("");
                let label = if !tool_name.is_empty() { tool_name.to_string() } else { kind.to_lowercase() };
                if desc.is_empty() { label } else { format!("{label}: {}", clip(desc, 48)) }
            }
        }
    };

    let t0 = md["startedAt"].as_str().or_else(|| md["createdAt"].as_str()).and_then(parse_ts).unwrap_or(0);
    let t1 = md["completedAt"].as_str().and_then(parse_ts).unwrap_or(0);
    Some(SubStep { status, text, t0, t1 })
}

// ---------------------------------------------------------------- shared state (engine ⇄ CDP / HTTP threads)

#[derive(Default)]
pub struct Shared {
    /// Conversation ids each connected page currently shows above an input box (page id → ids).
    pub panes: HashMap<String, Vec<String>>,
    /// Latest payload pushed to pages, and its revision.
    pub payload: String,
    pub rev: u64,
    /// Pages currently connected over CDP (page id → url), for the settings panel.
    pub pages: HashMap<String, String>,
    /// Whether each connected page's document is hidden (minimized or in the background); the
    /// quota is read less often while every window is (see `tick::quota_due`).
    pub page_hidden: HashMap<String, bool>,
    /// What the translator does in each connected page, following its UI language: `full`
    /// (English), `fill` (official Chinese) or `none` (another language); absent while it is off.
    pub page_ui: HashMap<String, String>,
    /// Swarm panel iframes currently connected over CDP for optional Chinese UI.
    pub swarm_frames: HashSet<String>,
    /// Bound HTTP port of this sidecar's UI panel (used to auto-reload stuck "plugin unavailable" iframes).
    pub panel_port: u16,
    pub cdp_status: String,
    /// CDP debugging port reachability & timestamp of last state transition (for relaunch guard).
    pub cdp_port_ok: Option<bool>,
    pub cdp_port_since: Option<Instant>,
    pub ls_status: String,
    /// Hook datagrams received since the engine last looked: (event, conversation id).
    pub hook_events: Vec<(String, String)>,
    /// Mirrors `config.ui_zh` for the CDP threads.
    pub ui_zh: bool,
    /// Mirrors `config.season` for the CDP threads (injected on demand when enabled).
    pub season: SeasonTheme,
    /// Temporary English override (Ctrl+Alt+E / Ctrl+Option+E or panel button), synced across pages & Swarm frames.
    pub ui_zh_paused: bool,
    pub ui_zh_pause_rev: u64,
    pub ui_zh_pause_origin: Option<String>,
    pub ui_zh_pause_quiet: bool,
    /// Mirrors `config.official_i18n`: main windows also get the official Chinese pack.
    pub official_on: bool,
    /// The official Chinese pack (see `official_i18n`), replaced when `official_rev` increments.
    pub official: Option<std::sync::Arc<crate::official_i18n::Official>>,
    pub official_rev: u64,
    /// Optional online i18n dictionary/rules (merged with bundled), pushed when `i18n_rev` increments.
    pub i18n_dict: Option<String>,
    pub i18n_rules: Option<String>,
    /// Plugin marketplace translations for the main windows (`None`: turned off or not downloaded
    /// yet), covered by `i18n_rev` too.
    pub market: Option<std::sync::Arc<std::collections::BTreeMap<String, String>>>,
    pub i18n_rev: u64,
    /// Optional online price table from `ncdeng/agy-zh-pack`'s `data/prices.json`.
    pub online_prices: Option<OnlinePrices>,
    /// Conversations currently running, for the restart button's warning.
    pub running: usize,
    /// Conversations the side panel asked about, with the time of its last poll.
    pub panel: HashMap<String, Instant>,
    /// One-time notice to show at the bottom of a visible window (after an automatic update);
    /// cleared once a window showed it.
    pub toast: Option<String>,
    /// When a page last took the notice to try showing it, so only one page tries at a time (a
    /// page that dies mid-try frees it after a few seconds).
    pub toast_claim: Option<Instant>,
    pub wake: bool,
}

impl Shared {
    /// Records what the translator does in one page (see [`Shared::page_ui`]). When a page goes
    /// from English to another UI language, the temporary English override ends everywhere: the
    /// main windows no longer have one, and the Swarm panel would be left without its button.
    pub fn set_page_ui(&mut self, id: &str, ui: &str) {
        let old =
            if ui.is_empty() { self.page_ui.remove(id) } else { self.page_ui.insert(id.to_string(), ui.to_string()) };
        if old.as_deref() == Some("full") && matches!(ui, "fill" | "none") && self.ui_zh_paused {
            self.ui_zh_paused = false;
            self.ui_zh_pause_rev += 1;
            self.ui_zh_pause_origin = None;
            self.ui_zh_pause_quiet = true;
        }
    }

    /// The mode for the settings panel: `full` while any window is in English, `""` when unknown.
    pub fn ui_mode(&self) -> &'static str {
        ["full", "fill", "none"].into_iter().find(|m| self.page_ui.values().any(|v| v == m)).unwrap_or("")
    }
}

pub type SharedRef = Arc<(Mutex<Shared>, Condvar)>;

pub fn wake(shared: &SharedRef) {
    let (m, cv) = &**shared;
    if let Ok(mut s) = m.lock() {
        s.wake = true;
    }
    cv.notify_all();
}

// ---------------------------------------------------------------- usage store (shared with HTTP)

pub struct UsageStore {
    pub history: UsageHistory,
    pub samples: QuotaSamples,
    pub samples_writable: bool,
    pub cli_snap: CliSnapshot,
    pub app_data: PathBuf,
    pub cli_data: PathBuf,
    pub plugin_data: PathBuf,
    pub last_saved: Instant,
    /// History changed since the last save (saves are throttled, so this must outlive a tick).
    pub history_pending: bool,
    save_gen: u64,
    /// On a price-cut day, the day's desktop and CLI calls on disk, read by
    /// [`refresh_cut_day_calls`] with no lock held. `today_totals` prices today from these and the
    /// live engine's calls, so it never reads files under the ENGINE lock.
    cut_day_calls: Option<CutDayCalls>,
}

struct CutDayCalls {
    day: LocalDay,
    calls: Arc<[Call]>,
    read_at: Instant,
}

/// How often [`refresh_cut_day_calls`] re-reads the day's calls; the same cadence as the live
/// engine's calls reaching history.
const CUT_DAY_CALLS_EVERY: Duration = Duration::from_secs(5);

/// On a price-cut day, re-reads the day's desktop and CLI calls from disk when the copy in the
/// usage store is older than [`CUT_DAY_CALLS_EVERY`] or from another day; otherwise drops it. Call
/// with no lock held (it lists and reads conversation databases).
fn refresh_cut_day_calls(cfg: &Config, online: Option<&OnlinePrices>) {
    let clock = Clock::read();
    let day = clock.today;
    let cut_day = Pricer::new(&cfg.models, online, clock.now).is_cut_day(&day);
    let paths = {
        let Ok(mut guard) = USAGE.lock() else { return };
        let Some(store) = guard.as_mut() else { return };
        if !cut_day {
            store.cut_day_calls = None;
            return;
        }
        if store.cut_day_calls.as_ref().is_some_and(|c| c.day == day && c.read_at.elapsed() < CUT_DAY_CALLS_EVERY) {
            return;
        }
        (store.cli_snap.clone(), store.app_data.clone(), store.cli_data.clone(), store.plugin_data.clone())
    };
    let (mut cli_snap, app_data, cli_data, plugin_data) = paths;
    let calls = disk_day_calls(&app_data, &cli_data, &plugin_data, &mut cli_snap, &day);
    if let Ok(mut guard) = USAGE.lock()
        && let Some(store) = guard.as_mut()
    {
        store.cut_day_calls = Some(CutDayCalls { day, calls: calls.into(), read_at: Instant::now() });
    }
}

pub static USAGE: Mutex<Option<UsageStore>> = Mutex::new(None);

/// Last snapshot generation written per file, so a slower writer never replaces newer data.
static HISTORY_WRITTEN: Mutex<u64> = Mutex::new(0);
static SAMPLES_WRITTEN: Mutex<u64> = Mutex::new(0);

/// A file's contents serialized under the USAGE lock, written by `write_snapshot` after the lock
/// is released (an atomic write can retry and sleep on Windows).
pub(crate) struct Snapshot {
    path: PathBuf,
    text: String,
    generation: u64,
    written: &'static Mutex<u64>,
}

impl UsageStore {
    fn history_snapshot(&mut self) -> Option<Snapshot> {
        self.last_saved = Instant::now();
        self.history_pending = false;
        if !self.history.writable {
            return None;
        }
        self.save_gen += 1;
        Some(Snapshot {
            path: self.plugin_data.join("usage-history.json"),
            text: serde_json::to_string(&self.history).ok()?,
            generation: self.save_gen,
            written: &HISTORY_WRITTEN,
        })
    }

    fn samples_snapshot(&mut self) -> Option<Snapshot> {
        if !self.samples_writable {
            return None;
        }
        self.save_gen += 1;
        Some(Snapshot {
            path: self.plugin_data.join("quota-samples.json"),
            text: serde_json::to_string(&self.samples).ok()?,
            generation: self.save_gen,
            written: &SAMPLES_WRITTEN,
        })
    }
}

/// Snapshots to write once the caller has released its locks (ENGINE included).
#[must_use]
#[derive(Default)]
pub struct PendingWrites(Vec<Snapshot>);

impl PendingWrites {
    pub fn write(self) {
        for s in self.0 {
            write_snapshot(Some(s));
        }
    }
}

fn write_snapshot(snap: Option<Snapshot>) {
    let Some(s) = snap else { return };
    let Ok(mut written) = s.written.lock() else { return };
    if s.generation <= *written {
        return;
    }
    let _ = write_atomic(&s.path, &s.text);
    *written = s.generation;
}

fn init_usage_store(app_data: PathBuf, plugin_data: PathBuf, shared: SharedRef) {
    let cli_data = find_cli_data_dir(&app_data);
    let mut history = load_history(&plugin_data);
    let (samples, samples_writable) = load_samples(&plugin_data);
    if maybe_replay_samples(&mut history, &samples) {
        save_history(&plugin_data, &history);
    }
    let need_bf = needs_backfill(&history);
    if let Ok(mut guard) = USAGE.lock() {
        *guard = Some(UsageStore {
            history,
            samples,
            samples_writable,
            cli_snap: CliSnapshot::default(),
            app_data: app_data.clone(),
            cli_data: cli_data.clone(),
            plugin_data: plugin_data.clone(),
            last_saved: Instant::now(),
            history_pending: false,
            save_gen: 0,
            cut_day_calls: None,
        });
    }
    if need_bf {
        let app_bf = app_data.clone();
        let pd_bf = plugin_data.clone();
        std::thread::spawn(move || {
            let mut local_h = USAGE
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|u| u.history.clone()))
                .unwrap_or_else(|| load_history(&pd_bf));
            let changed = run_backfill(&app_bf, &mut local_h, now_ms());
            let mut snap = None;
            if changed
                && let Ok(mut guard) = USAGE.lock()
                && let Some(store) = guard.as_mut()
            {
                let today = LocalDay::today().key();
                for (day, rec) in local_h.days {
                    if day < today {
                        let dst = store.history.days.entry(day).or_default();
                        dst.raw = rec.raw;
                        dst.convs = rec.convs;
                        dst.bf = rec.bf;
                    }
                }
                store.history.bf = local_h.bf;
                snap = store.history_snapshot();
            }
            write_snapshot(snap);
        });
    }
    // Background agy CLI scanner: runs all SQLite reads outside USAGE lock, then merges briefly.
    std::thread::spawn(move || {
        let mut scanner = CliScanner::default();
        loop {
            let meta = USAGE.lock().ok().and_then(|g| {
                g.as_ref().map(|s| (s.cli_data.clone(), s.plugin_data.clone(), s.history.cli_bf.clone()))
            });
            if let Some((cd, pd, cli_bf)) = meta
                && let Some(delta) = scanner.scan_delta(&cd, &pd, cli_bf.as_ref(), now_ms())
            {
                let snap = delta.snapshot.clone();
                let mut file = None;
                let changed = if let Ok(mut guard) = USAGE.lock()
                    && let Some(store) = guard.as_mut()
                {
                    store.cli_snap = snap;
                    let ch = apply_cli_delta(&mut store.history, delta);
                    if ch {
                        // Same 15s throttle as live updates; `sync_usage_store` flushes the rest.
                        store.history_pending = true;
                        if store.last_saved.elapsed() >= Duration::from_secs(15) {
                            file = store.history_snapshot();
                        }
                    }
                    ch
                } else {
                    false
                };
                write_snapshot(file);
                if changed {
                    note_model_use();
                    wake(&shared);
                }
            }
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}

// ---------------------------------------------------------------- engine

/// Bumped whenever a model may have been used (a hook, a conversation's step count moved, new
/// `agy CLI` calls). The quota only changes with use, so it is read sooner after a bump.
static USE_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn note_model_use() {
    USE_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn model_use_gen() -> u64 {
    USE_GEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Only numerical quota windows can be shown as percentages or sampled for history.
fn quota_window(bucket: &Value) -> Option<(&str, f64)> {
    if bucket["disabled"].as_bool() == Some(true) {
        return None;
    }
    let window = bucket["window"].as_str()?;
    let remaining = bucket["remainingFraction"].as_f64()?;
    (!window.is_empty() && (0.0..=1.0).contains(&remaining)).then_some((window, remaining))
}

pub struct Engine {
    ls: LsClient,
    app_data: PathBuf,
    /// Conversations the language_server has loaded, plus those read from their database.
    summaries: HashMap<String, Summary>,
    /// Ids in the latest `GetAllCascadeTrajectories` reply. Only these may be queried by id:
    /// querying any other conversation makes the language_server load it for good.
    ls_loaded: HashSet<String>,
    convs: HashMap<String, Conv>,
    hooks: HashMap<String, HookState>,
    dirty: HashSet<String>,
    /// When a subagent was first seen idle after being active (for the short "done" row).
    sub_done: HashMap<String, i64>,
    sub_steps: HashMap<String, SubStepCache>,
    quota: Value,
    /// When the quota in hand was read (0 = never).
    quota_at_ms: i64,
    /// When it was last asked for, whatever came of it (see `tick::quota_due`).
    quota_ask_ms: i64,
    /// After a failed read: when to retry (0 = follow the normal schedule), and how many retries ran.
    quota_retry_ms: i64,
    quota_retries: u32,
    /// The latest bucket reset time a read was made for (one read per reset).
    quota_reset_asked: i64,
    /// [`USE_GEN`] when the quota was last asked for: a different value means the model was used since.
    quota_use_gen: u64,
    /// Every connected window is hidden (minimized or in the background).
    windows_hidden: bool,
    account: Option<AccountInfo>,
    user_status_at: Option<Instant>,
    summaries_at: Option<Instant>,
    /// Conversation id → transcript mtime, from `brain/` (see `transcript::scan_brain_plan`).
    disk: HashMap<String, i64>,
    /// Copy-on-write key set of `disk`, shared with off-lock incremental `brain/` scans.
    disk_ids: Arc<HashSet<String>>,
    disk_at: Option<Instant>,
    disk_full_at: Option<Instant>,
    disk_stamp: DirStamp,
    disk_day: String,
    /// Newly added `brain/<id>/` directories whose `transcript.jsonl` had not appeared yet.
    disk_pending_new: HashMap<String, Instant>,
    /// Candidate subagent ids from transcripts already probed (see `plan_hints`).
    probed_hints: HashSet<String>,
    /// Workspace path → (when read, git status).
    git: HashMap<String, (Instant, Option<GitInfo>)>,
    last_error: Option<String>,
    /// A hook fired since the last summaries refresh (refreshed sooner, but rate-limited).
    summaries_poke: bool,
    /// Conversation id → (annotation file mtime, title and last view), refreshed every 10s.
    annotations: HashMap<String, (i64, Annotation)>,
    /// Copy-on-write mtime index of `annotations`, shared with off-lock scans without cloning titles.
    annotation_mtimes: Arc<HashMap<String, i64>>,
    /// Most recently viewed annotation IDs, re-stat'd even when `annotations/` dir mtime is unchanged.
    annotations_recent: Vec<String>,
    annotations_at: Option<Instant>,
    annotations_full_at: Option<Instant>,
    annotations_stamp: DirStamp,
    /// Conversations whose last read failed (no database yet), retried after a backoff.
    failed: HashMap<String, Instant>,
    evict_at: Option<Instant>,
    evict_day: String,
    tick_errors: Vec<String>,
    /// Bumped whenever summaries change so `today_cache` invalidates when `created_ms` arrives.
    summaries_rev: u64,
    today_cache: std::cell::Cell<Option<LiveTodayCache>>,
}

impl Engine {
    pub fn new(ls: LsClient) -> Self {
        Self {
            ls,
            app_data: find_app_data_dir(),
            summaries: HashMap::new(),
            ls_loaded: HashSet::new(),
            convs: HashMap::new(),
            hooks: HashMap::new(),
            dirty: HashSet::new(),
            sub_done: HashMap::new(),
            sub_steps: HashMap::new(),
            quota: Value::Null,
            quota_at_ms: 0,
            quota_ask_ms: 0,
            quota_retry_ms: 0,
            quota_retries: 0,
            quota_reset_asked: 0,
            quota_use_gen: 0,
            windows_hidden: false,
            account: None,
            user_status_at: None,
            summaries_at: None,
            disk: HashMap::new(),
            disk_ids: Arc::new(HashSet::new()),
            disk_at: None,
            disk_full_at: None,
            disk_stamp: DirStamp::default(),
            disk_day: String::new(),
            disk_pending_new: HashMap::new(),
            probed_hints: HashSet::new(),
            git: HashMap::new(),
            last_error: None,
            summaries_poke: false,
            annotations: HashMap::new(),
            annotation_mtimes: Arc::new(HashMap::new()),
            annotations_recent: Vec::new(),
            annotations_at: None,
            annotations_full_at: None,
            annotations_stamp: DirStamp::default(),
            failed: HashMap::new(),
            evict_at: None,
            evict_day: String::new(),
            tick_errors: Vec::new(),
            summaries_rev: 0,
            today_cache: std::cell::Cell::new(None),
        }
    }

    fn on_hook(&mut self, event: &str, conv: &str) {
        self.hooks.insert(conv.to_string(), HookState { event: event.to_string(), at_ms: now_ms() });
        self.dirty.insert(conv.to_string());
        // Agent teams fire hooks many times a second; `plan_status` rate-limits these refreshes.
        note_model_use();
        self.summaries_poke = true;
    }

    fn any_active(&self) -> bool {
        self.summaries.values().any(Summary::active)
            || self.hooks.values().any(|h| h.event != "Stop" && now_ms() - h.at_ms < 120_000)
    }

    fn apply_summaries(&mut self, j: &Value) {
        let Some(ts) = j["trajectorySummaries"].as_object() else { return };
        let now = now_ms();
        self.ls_loaded = ts.keys().cloned().collect();
        // A failed read was a database read; the language_server can be asked right away.
        let ls_loaded = &self.ls_loaded;
        self.failed.retain(|id, _| !ls_loaded.contains(id));
        for (id, s) in ts {
            // Read from its database earlier; the language_server has it now, so switch over.
            if self.convs.get(id).is_some_and(|c| c.db_sig.is_some()) {
                self.dirty.insert(id.clone());
            }
            let tm = &s["trajectoryMetadata"];
            let spec = &tm["subagentSpec"];
            let is_side_question = s["trajectoryType"].as_str().is_some_and(|t| t.contains("SIDE_QUESTION"))
                || s["trajectoryType"].as_u64() == Some(22);
            let is_fork = tm["isBattleModeFork"].as_bool().unwrap_or(false)
                || tm["baseTrajectoryIdentifier"].as_str().is_some_and(|b| !b.is_empty())
                || s["baseTrajectoryIdentifier"].as_str().is_some_and(|b| !b.is_empty());
            let is_copy = is_side_question || is_fork;
            let has_sub_spec = spec["typeName"].as_str().is_some_and(|t| !t.is_empty());
            let next = Summary {
                status: s["status"].as_str().unwrap_or("").to_string(),
                step_count: num(&s["stepCount"]),
                created_ms: s["createdTime"].as_str().and_then(parse_ts).unwrap_or(0),
                modified_ms: s["lastModifiedTime"].as_str().and_then(parse_ts).unwrap_or(0),
                parent: if is_copy && !has_sub_spec {
                    None
                } else {
                    tm["parentConversationId"].as_str().filter(|p| *p != id).map(str::to_string)
                },
                root: if is_copy && !has_sub_spec {
                    None
                } else {
                    tm["rootConversationId"].as_str().filter(|r| *r != id).map(str::to_string)
                },
                is_copy,
                sub_type: spec["typeName"].as_str().map(str::to_string),
                sub_role: spec["role"].as_str().map(str::to_string),
                workspace: s["workspaces"][0]["repository"]["computedName"]
                    .as_str()
                    .or_else(|| {
                        s["workspaces"][0]["workspaceFolderAbsoluteUri"].as_str().and_then(|u| u.rsplit('/').next())
                    })
                    .map(str::to_string),
                branch: s["workspaces"][0]["branchName"].as_str().map(str::to_string),
                workspace_path: s["workspaces"][0]["workspaceFolderAbsoluteUri"]
                    .as_str()
                    .and_then(crate::git::uri_to_path),
            };
            if let Some(prev) = self.summaries.get(id) {
                if prev.step_count != next.step_count || prev.status != next.status {
                    self.dirty.insert(id.clone());
                }
                if prev.step_count != next.step_count {
                    note_model_use();
                }
                if prev.active() && !next.active() {
                    self.sub_done.insert(id.clone(), now);
                    if let Some(sc) = self.sub_steps.get_mut(id) {
                        sc.final_fetched = false;
                    }
                }
            }
            if next.active() {
                self.sub_done.remove(id);
                if let Some(sc) = self.sub_steps.get_mut(id) {
                    sc.final_fetched = false;
                }
            }
            self.summaries.insert(id.clone(), next);
        }
        self.summaries_rev = self.summaries_rev.wrapping_add(1);
    }

    /// What to read for `id`: the language_server if it already has the conversation loaded,
    /// otherwise the conversation database (see `convdb`).
    fn conv_req(&self, id: &str) -> ConvReq {
        let conv = self.convs.get(id);
        if self.ls_loaded.contains(id) {
            let len = conv.map_or(0, |c| c.calls.len());
            // Re-read the last record: it may have been written before its usage was filled in.
            let steps = self.summaries.get(id).map(|s| s.step_count);
            ConvReq::Ls { id: id.to_string(), offset: len.saturating_sub(1), len, steps }
        } else {
            ConvReq::Db { id: id.to_string(), have: conv.filter(|c| c.loaded_once).and_then(|c| c.db_sig) }
        }
    }

    /// Merges records fetched for `req`. The caller re-dates changed conversations.
    fn apply_conv(&mut self, req: &ConvReq, data: ConvData) -> Applied {
        let now = Instant::now();
        match (req, data) {
            (ConvReq::Ls { id, offset, len, steps }, ConvData::Ls(j)) => {
                let seen_at = now_ms();
                // As planned, not as now: if the summary moved on during the fetch (the panel and
                // the engine loop fetch concurrently), the next plan sees the steps changed.
                let step_count = *steps;
                let conv = self.convs.entry(id.clone()).or_default();
                if conv.calls.len() != *len {
                    return Applied::Stale;
                }
                let offset = *offset;
                // Database rows match the language_server's records index for index, so this
                // continues incrementally from what was read there.
                conv.db_sig = None;
                conv.fetched_at = Some(now);
                let was_loaded = conv.loaded_once;
                let prev_last = conv.calls.get(offset).map(LiveCall::dating);
                let fresh: Vec<LiveCall> = j["generatorMetadata"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .enumerate()
                            .map(|(i, g)| {
                                let live_seen = match prev_last {
                                    Some(d) if i == 0 => d.live_seen,
                                    _ => was_loaded,
                                };
                                LiveCall::from_json(g, id, seen_at, live_seen)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if fresh.is_empty() && offset < conv.calls.len() {
                    return Applied::Unchanged;
                }
                conv.calls.truncate(offset);
                conv.calls.extend(fresh);
                if let (Some(d), Some(c)) = (prev_last, conv.calls.get_mut(offset)) {
                    c.set_dating(d);
                }
                conv.loaded_once = true;
                conv.changed_at = Some(now);
                conv.rev += 1;
                if let Some(n) = step_count {
                    conv.loaded_steps = n;
                }
                Applied::Changed
            }
            (ConvReq::Db { id, .. }, ConvData::Db(None)) => {
                if let Some(c) = self.convs.get_mut(id.as_str()) {
                    c.fetched_at = Some(now);
                }
                Applied::Unchanged
            }
            (ConvReq::Db { id, have }, ConvData::Db(Some((sig, mut calls, summary)))) => {
                if self.ls_loaded.contains(id.as_str()) {
                    // The language_server loaded it meanwhile; read it from there instead.
                    return Applied::Stale;
                }
                if self.convs.get(id.as_str()).is_some_and(|c| c.loaded_once && c.db_sig != *have) {
                    // Another read was merged since this one was planned; it may be newer.
                    return Applied::Stale;
                }
                let conv = self.convs.entry(id.clone()).or_default();
                conv.fetched_at = Some(now);
                if conv.loaded_once && conv.db_sig == Some(sig) {
                    return Applied::Unchanged;
                }
                for (new, old) in calls.iter_mut().zip(&conv.calls) {
                    if old.dated {
                        new.set_dating(old.dating());
                    }
                }
                conv.calls = calls;
                conv.loaded_once = true;
                conv.loaded_steps = summary.step_count;
                conv.db_sig = Some(sig);
                conv.changed_at = Some(now);
                conv.rev += 1;
                self.summaries.insert(id.clone(), *summary);
                self.summaries_rev = self.summaries_rev.wrapping_add(1);
                Applied::Changed
            }
            _ => Applied::Stale,
        }
    }

    /// Merges a `GetCascadeTrajectorySteps` page (from step `from`) for a visible subagent, so
    /// the bar can show `waiting`, live elapsed duration, total steps, and a recent-steps timeline.
    fn apply_sub_steps(&mut self, id: &str, from: usize, running: bool, j: &Value) {
        let cache = self.sub_steps.entry(id.to_string()).or_default();
        if !running {
            cache.final_fetched = true;
        }
        let Some(arr) = j["steps"].as_array() else { return };
        if arr.is_empty() {
            return;
        }
        for (i, st) in arr.iter().enumerate() {
            let idx = from + i;
            if let Some(parsed) = parse_sub_step(st) {
                if parsed.t0 > 0 && (cache.first_at == 0 || parsed.t0 < cache.first_at) {
                    cache.first_at = parsed.t0;
                }
                cache.steps.insert(idx, parsed);
            }
        }
        cache.total = cache.total.max(from + arr.len());
        cache.next_offset = from.max((from + arr.len()).saturating_sub(2));
        while cache.steps.len() > SUB_STEPS_KEEP {
            if let Some(&first_k) = cache.steps.keys().next() {
                cache.steps.remove(&first_k);
            } else {
                break;
            }
        }
    }

    /// Merges what was read from transcript.jsonl (see `transcript::read_since`), then dates
    /// calls and labels turns from it; `force` re-dates even if nothing new was read (the records
    /// changed). Undated calls fall back to neighbouring calls or the conversation's modified time
    /// rather than `now`, so loading a historical conversation never pollutes today's cost.
    fn apply_transcript(&mut self, id: &str, chunk: Option<TranscriptChunk>, force: bool) {
        let summary_mod = self.summaries.get(id).map(|s| s.modified_ms).unwrap_or(0);
        let disk_mod = self.disk.get(id).copied().unwrap_or(0);
        let Some(conv) = self.convs.get_mut(id) else { return };
        let t = conv.transcript.get_or_insert_with(Transcript::default);
        let parsed_new = chunk.and_then(|c| t.apply(c)).unwrap_or(false);
        let file_mod = if disk_mod > 0 { disk_mod } else { t.mtime_ms() };
        let conv_mod = summary_mod.max(file_mod);
        if force || parsed_new || conv_mod != conv.last_conv_mod {
            conv.last_conv_mod = conv_mod;
            date_calls(&mut conv.calls, &t.steps, &conv.db_step_times, conv_mod);
            conv.rev += 1;
        }
    }

    fn apply_quota(&mut self, j: Value) {
        self.quota = j.get("response").cloned().unwrap_or(j);
        self.quota_at_ms = now_ms();
        self.quota_retry_ms = 0;
        self.quota_retries = 0;
    }

    /// Index in `conv.calls` where conversation `id`'s own calls begin, excluding any prefix
    /// copied from a parent conversation when `/btw` or Fork created it.
    pub(super) fn own_start_with(&self, owners: &CallOwners<'_>, id: &str) -> usize {
        let Some(conv) = self.convs.get(id) else { return 0 };
        let summary = self.summaries.get(id);
        let is_sub = summary.is_some_and(|s| s.root.is_some() || s.sub_type.is_some());
        if is_sub {
            return 0;
        }
        let created_ms = summary.map(|s| s.created_ms).unwrap_or(0);
        let is_copy = summary.is_some_and(|s| s.is_copy);

        let is_inherited = |c: &LiveCall| {
            if created_ms > 0 && c.dated && c.at_ms > 0 && c.at_ms + INHERIT_GRACE_MS < created_ms {
                return true;
            }
            if created_ms > 0
                && let Some(rid) = c.response_id.as_deref().filter(|s| !s.is_empty())
                && let Some(&(owner_id, owner_created)) = owners.by_resp.get(rid)
                && owner_id != id
                && owner_created < created_ms
            {
                return true;
            }
            if created_ms > 0
                && let Some(eid) = c.execution_id.as_deref().filter(|s| !s.is_empty())
                && let Some(&(owner_id, owner_created)) = owners.by_exec.get(eid)
                && owner_id != id
                && owner_created < created_ms
            {
                return true;
            }
            false
        };

        let Some(first_usage) = conv.calls.iter().find(|c| c.has_usage()) else {
            return 0;
        };
        if !is_copy && !is_inherited(first_usage) {
            return 0;
        }
        let mut last_inh = None;
        for (i, c) in conv.calls.iter().enumerate() {
            if c.has_usage() && is_inherited(c) {
                last_inh = Some(i);
            }
        }
        last_inh.map_or(0, |i| i + 1)
    }

    fn ordered_conv_ids(&self) -> Vec<&String> {
        let mut ids: Vec<&String> = self.convs.keys().collect();
        ids.sort_by_key(|cid| {
            let created = self.summaries.get(*cid).map(|s| s.created_ms).unwrap_or(0);
            let key = if created > 0 { created } else { i64::MAX };
            (key, cid.as_str())
        });
        ids
    }

    /// Merges today's live usage into the usage store. Returns the files to write; call
    /// `PendingWrites::write` after releasing the ENGINE lock.
    pub fn sync_usage_store(&self) -> PendingWrites {
        let day = LocalDay::today();
        let today = day.key();
        let owners = CallOwners::build(self);
        let mut seen = DedupSet::default();
        let mut live_by_conv: HashMap<String, HashMap<String, ModelAgg>> = HashMap::new();
        let mut corrected_copies: HashSet<String> = HashSet::new();
        for cid in self.ordered_conv_ids() {
            let Some(conv) = self.convs.get(cid) else { continue };
            let start = self.own_start_with(&owners, cid);
            let mut skipped_dup = false;
            for c in conv.calls_since_from(start, day.start_ms()) {
                if !seen.insert(&c.call) {
                    skipped_dup = true;
                    continue;
                }
                live_by_conv
                    .entry(cid.clone())
                    .or_default()
                    .entry(c.model.bucket_key())
                    .or_default()
                    .add_tokens(&c.tokens);
            }
            if start > 0 || skipped_dup {
                corrected_copies.insert(cid.clone());
            }
        }
        let buckets = self.quota_bucket_samples();

        let (mut hist_file, mut samples_file) = (None, None);
        if let Ok(mut guard) = USAGE.lock()
            && let Some(store) = guard.as_mut()
        {
            let (hd, sd) = update_today(
                &mut store.history,
                &mut store.samples,
                &today,
                &live_by_conv,
                &corrected_copies,
                &buckets,
                self.account.as_ref(),
                self.quota_at_ms,
            );
            if sd {
                samples_file = store.samples_snapshot();
            }
            store.history_pending |= hd;
            if store.history_pending && store.last_saved.elapsed() >= Duration::from_secs(15) {
                hist_file = store.history_snapshot();
            }
        }
        PendingWrites(samples_file.into_iter().chain(hist_file).collect())
    }

    fn quota_bucket_samples(&self) -> Vec<QuotaBucketSample> {
        let mut out = Vec::new();
        for g in self.quota["groups"].as_array().into_iter().flatten() {
            let name = g["displayName"].as_str().unwrap_or("");
            for b in g["buckets"].as_array().into_iter().flatten() {
                let Some((window, rem)) = quota_window(b) else { continue };
                let reset_ms = b["resetTime"].as_str().and_then(parse_ts).unwrap_or(0);
                out.push(QuotaBucketSample {
                    id: quota_group_id(name, window),
                    name: name.to_string(),
                    window: window.to_string(),
                    used: 1.0 - rem,
                    reset_ms,
                });
            }
        }
        out
    }

    /// Exports live in-memory calls for the `/api/usage/day` call-breakdown view.
    pub fn live_call_records(&self) -> Vec<Call> {
        self.convs
            .values()
            .flat_map(|conv| conv.calls.iter())
            .filter(|c| c.has_usage() && c.at_ms > 0)
            .map(|c| c.call.clone())
            .collect()
    }

    fn root_of(&self, id: &str) -> String {
        let mut cur = id.to_string();
        for _ in 0..8 {
            match self.summaries.get(&cur).and_then(|s| s.root.clone()) {
                Some(r) if r != cur => cur = r,
                _ => break,
            }
        }
        cur
    }

    fn is_running(&self, id: &str, now: i64) -> bool {
        if self.summaries.get(id).is_some_and(Summary::active) {
            return true;
        }
        // Hooks fire before the next status poll; trust a fresh PreInvocation/PostInvocation.
        self.hooks.get(id).is_some_and(|h| h.event != "Stop" && now - h.at_ms < 15_000)
    }

    fn tree(&self, root: &str) -> Vec<String> {
        let mut ids = vec![root.to_string()];
        for (id, s) in &self.summaries {
            if id != root && s.root.as_deref() == Some(root) {
                ids.push(id.clone());
            }
        }
        ids
    }

    fn last_call(&self, id: &str) -> Option<&LiveCall> {
        self.convs.get(id)?.calls.iter().rev().find(|c| c.has_usage())
    }

    /// Today's total cost and tokens (desktop live + persisted snapshot + `agy CLI`).
    /// Deduplicates across conversations and strips inherited `/btw` / Fork prefixes so copied
    /// parent calls are never double-counted.
    fn today_totals(&self, pricer: &Pricer, day: &LocalDay) -> TodayTotals {
        let midnight = day.start_ms();
        let rev_sum = self.convs.values().fold(0u64, |acc, c| acc.wrapping_add(c.rev));
        let cache_key = (rev_sum, self.convs.len(), self.summaries_rev, *day, pricer.fingerprint());
        let (live_cost, live_tok) = match self.today_cache.get() {
            Some(c) if c.key == cache_key => (c.cost, c.tokens),
            _ => {
                let owners = CallOwners::build(self);
                let mut seen = DedupSet::default();
                let (mut cost, mut tok) = (0.0, 0u64);
                for cid in self.ordered_conv_ids() {
                    let Some(conv) = self.convs.get(cid) else { continue };
                    let start = self.own_start_with(&owners, cid);
                    for c in conv.calls_since_from(start, midnight) {
                        if !seen.insert(&c.call) {
                            continue;
                        }
                        cost += pricer.call_cost(c).total();
                        tok += c.tokens.total();
                    }
                }
                self.today_cache.set(Some(LiveTodayCache { key: cache_key, cost, tokens: tok }));
                (cost, tok)
            }
        };
        // Today's history, priced the way the Usage tab prices it. Copied under the USAGE lock and
        // priced after releasing it. On a price-cut day the day's calls on disk come from the copy
        // `refresh_cut_day_calls` reads off the ENGINE lock; until its first read only the live
        // calls are priced exactly.
        let snap = USAGE.lock().ok().and_then(|g| {
            let store = g.as_ref()?;
            let rec = store.history.days.get(&day.key())?;
            let rec = DayRecord { raw: rec.raw.clone(), cli_raw: rec.cli_raw.clone(), ..Default::default() };
            let disk = store.cut_day_calls.as_ref().filter(|c| c.day == *day).map(|c| Arc::clone(&c.calls));
            Some((rec, disk))
        });
        let persisted = snap.map(|(rec, disk)| {
            let exact = pricer.is_cut_day(day).then(|| {
                let owners = CallOwners::build(self);
                let mut seen = DedupSet::default();
                let mut live = Vec::new();
                for cid in self.ordered_conv_ids() {
                    let Some(conv) = self.convs.get(cid) else { continue };
                    let start = self.own_start_with(&owners, cid);
                    for c in conv.calls_since_from(start, midnight) {
                        if seen.insert(&c.call) {
                            live.push(c.call.clone());
                        }
                    }
                }
                with_live_calls(&live, disk.as_deref().unwrap_or_default(), day)
            });
            let priced = price_recorded_day(&rec, day, pricer, exact.as_deref());
            let ((desk_usd, desk_tok), (cli_usd, cli_tok)) = (day_sum(&priced.desktop), day_sum(&priced.cli));
            (desk_usd, desk_tok, cli_usd, cli_tok)
        });
        // The live engine's calls reach history every few seconds; until then they are ahead of it.
        match persisted {
            Some((p_desk_cost, p_desk_tok, cli_cost, cli_tok)) => TodayTotals {
                usd: live_cost.max(p_desk_cost) + cli_cost,
                tokens: live_tok.max(p_desk_tok) + cli_tok,
                cli_usd: cli_cost,
            },
            None => TodayTotals { usd: live_cost, tokens: live_tok, cli_usd: 0.0 },
        }
    }

    pub fn summaries(&self) -> &HashMap<String, Summary> {
        &self.summaries
    }
}

fn date_calls(
    calls: &mut [LiveCall],
    steps: &HashMap<u64, crate::transcript::StepInfo>,
    db_steps: &HashMap<u64, i64>,
    conv_mod_ms: i64,
) {
    for c in calls.iter_mut() {
        let (mut at, mut label) = (None::<i64>, None::<&String>);
        for i in c.steps.iter().filter_map(|s| steps.get(s)) {
            if i.at_ms > 0 {
                at = Some(at.map_or(i.at_ms, |a| a.min(i.at_ms)));
            }
            label = label.or(i.label.as_ref());
        }
        if at.is_none() && !db_steps.is_empty() {
            for &ms in c.steps.iter().filter_map(|s| db_steps.get(s)) {
                if ms > 0 {
                    at = Some(at.map_or(ms, |a| a.min(ms)));
                }
            }
        }
        if let Some(at) = at {
            c.at_ms = at;
            c.dated = true;
        }
        if let Some(l) = label
            && c.label.as_ref() != Some(l)
        {
            c.label = Some(l.clone());
        }
    }
    let last_dated_idx = calls.iter().rposition(|c| c.dated);
    let mut prev_dated = 0i64;
    for i in 0..calls.len() {
        if calls[i].dated {
            prev_dated = calls[i].at_ms;
            continue;
        }
        if calls[i].live_seen && calls[i].at_ms > 0 {
            continue;
        }
        let fallback = if last_dated_idx.is_none_or(|last| i > last) {
            conv_mod_ms.max(prev_dated)
        } else if prev_dated > 0 {
            prev_dated
        } else {
            calls[i + 1..].iter().find(|c| c.dated).map(|c| c.at_ms).unwrap_or(conv_mod_ms)
        };
        calls[i].at_ms = fallback;
    }
}

/// When a view is built: the wall clock, read once per request, and the local day it falls in.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub now: i64,
    /// The local day that contains `now`.
    pub today: LocalDay,
}

impl Clock {
    pub fn read() -> Self {
        let now = now_ms();
        Self { now, today: LocalDay::of(now) }
    }
}

// ---------------------------------------------------------------- daemon loop

/// Port file the hook reads to find the UDP socket.
pub fn port_file(plugin_data: &Path) -> PathBuf {
    plugin_data.join("live.port")
}

/// The engine is shared with the side panel's HTTP handlers, which read details from it directly.
pub static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

/// The ENGINE lock, recovered if a holder panicked.
pub fn lock_engine() -> std::sync::MutexGuard<'static, Option<Engine>> {
    ENGINE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The side panel's JSON for `requested` (default: the most recent conversation). What it needs
/// and is not loaded yet is read with the ENGINE lock released, as in the engine loop, so a panel
/// request never holds the lock across an RPC or a database read. If the engine loop reads the
/// same conversation meanwhile, whichever result is merged second is dropped as stale (see
/// `ConvReq`).
pub fn panel_json(
    shared: Option<&SharedRef>,
    requested: Option<&str>,
    cfg: &Config,
    online: Option<&OnlinePrices>,
) -> Value {
    let target = match lock_engine().as_ref() {
        Some(eng) => eng.panel_target(requested),
        None => return json!({ "id": null, "error": "language_server not connected" }),
    };
    let Some(id) = target else { return json!({ "id": null }) };
    let mut tried = HashSet::new();
    for _ in 0..tick::LOAD_ROUNDS {
        let Some(plan) = lock_engine().as_mut().and_then(|eng| eng.plan_load(&id, &mut tried)) else { break };
        let fetched = plan.fetch();
        if let Some(eng) = lock_engine().as_mut() {
            for stale in eng.apply_convs(fetched) {
                tried.remove(&stale);
            }
        }
    }
    // Keeps the engine loop refreshing this conversation while the panel shows it. Registered
    // after loading, so the engine loop doesn't read the same conversations alongside this load.
    if let Some(shared) = shared
        && let Ok(mut s) = shared.0.lock()
    {
        s.panel.insert(id.clone(), Instant::now());
    }
    // Built under the lock, serialized after releasing it.
    let panel = lock_engine().as_ref().map(|eng| eng.panel(&id, cfg, online, Clock::read()));
    match panel {
        Some(p) => serde_json::to_value(p).unwrap_or(Value::Null),
        None => json!({ "id": null, "error": "language_server not connected" }),
    }
}

const LS_GONE_AFTER: Duration = Duration::from_secs(20);

pub fn run(shared: SharedRef) {
    let app_data = find_app_data_dir();
    let plugin_data = find_plugin_data_dir(&app_data);
    init_usage_store(app_data.clone(), plugin_data.clone(), shared.clone());
    spawn_hook_listener(&plugin_data, shared.clone());

    let mut last_payload = String::new();
    // `None` = never synced, so the first tick syncs. Not `Instant::now() - 60s`: on Windows an
    // Instant cannot predate boot, and that subtraction panics in the first minute of uptime.
    let mut last_usage_sync: Option<Instant> = None;
    loop {
        let tick_started = Instant::now();
        let (panes, interest, events, online_prices, hidden) = {
            let (m, _) = &*shared;
            m.lock()
                .map(|mut s| {
                    let panes: HashSet<String> = s.panes.values().flatten().cloned().collect();
                    s.panel.retain(|_, at| at.elapsed() < Duration::from_secs(15));
                    let mut interest = panes.clone();
                    interest.extend(s.panel.keys().cloned());
                    // Without a debug port there is no way to tell: count as visible.
                    let hidden = !s.page_hidden.is_empty() && s.page_hidden.values().all(|h| *h);
                    (panes, interest, std::mem::take(&mut s.hook_events), s.online_prices.clone(), hidden)
                })
                .unwrap_or_default()
        };

        // The ENGINE lock is taken only to plan and to merge; RPCs, SQLite and transcript reads,
        // directory scans and git run unlocked so side-panel requests are never stuck behind them.
        // Finding the language_server spawns processes and probes ports, so it runs before the
        // ENGINE lock is taken; nothing else installs an engine meanwhile.
        let connected = if lock_engine().is_none() {
            match LsClient::connect() {
                Some(ls) => {
                    let addr = ls.addr.clone();
                    set_status(&shared, |s| s.ls_status = format!("connected to {addr}"));
                    Some(Engine::new(ls))
                }
                None => {
                    set_status(&shared, |s| s.ls_status = "language_server not found".into());
                    None
                }
            }
        } else {
            None
        };
        let status_plan = {
            let mut engine = lock_engine();
            if engine.is_none() {
                *engine = connected;
            }
            engine.as_mut().map(|eng| {
                for (e, c) in &events {
                    eng.on_hook(e, c);
                }
                eng.windows_hidden = hidden;
                eng.plan_status()
            })
        };
        if let Some(plan) = status_plan {
            let fetched = plan.fetch();
            let conv_plan = lock_engine().as_mut().map(|eng| {
                eng.apply_status(fetched);
                eng.plan_convs(&interest)
            });
            let fetched = conv_plan.map(tick::ConvPlan::fetch);
            let cfg = load_config(&plugin_data);
            let active_online = cfg.online_data_sync.then_some(online_prices).flatten();
            refresh_cut_day_calls(&cfg, active_online.as_ref());

            let mut writes = PendingWrites::default();
            let mut engine = lock_engine();
            if let (Some(eng), Some(fetched)) = (engine.as_mut(), fetched) {
                eng.apply_convs(fetched);
                if last_usage_sync.is_none_or(|t| t.elapsed() >= Duration::from_secs(5)) {
                    writes = eng.sync_usage_store();
                    last_usage_sync = Some(Instant::now());
                }
                let running = eng.summaries.values().filter(|s| s.active()).count();
                let ui_zh = cfg.ui_zh;
                let official_on = cfg.official_i18n;
                let season = cfg.season.clone();
                set_status(&shared, |s| {
                    s.ui_zh = ui_zh;
                    s.official_on = official_on;
                    s.season = season;
                    s.running = running;
                });
                let payload = eng.build_payload(&panes, &cfg, active_online.as_ref(), Clock::read());
                let payload = serde_json::to_string(&payload).unwrap_or_default();
                if payload != last_payload {
                    last_payload = payload.clone();
                    let (m, cv) = &*shared;
                    if let Ok(mut s) = m.lock() {
                        s.payload = payload;
                        s.rev += 1;
                    }
                    cv.notify_all();
                }
                let err = eng.last_error.clone();
                let addr = eng.ls.addr.clone();
                set_status(&shared, |s| {
                    s.ls_status = match &err {
                        Some(e) => format!("error: {e}"),
                        None => format!("connected to {addr}"),
                    };
                });
                // The language_server went away or moved to a new port.
                let down = eng.ls.unreachable_for();
                if eng.ls.from_env {
                    if down.is_some_and(|d| d >= LS_GONE_AFTER) {
                        eprintln!(
                            "[agy-statusline] language_server at {addr} unreachable for {}s, exiting",
                            LS_GONE_AFTER.as_secs()
                        );
                        drop(engine);
                        writes.write();
                        std::process::exit(1);
                    }
                } else if down.is_some() || err.as_deref().is_some_and(|e| e.contains("HTTP 401")) {
                    *engine = None;
                }
            }
            drop(engine);
            writes.write();
        }

        // Sleep up to 1s; hook datagrams and page pane changes wake the loop early, but not more
        // often than every 250ms (agent teams can send many hooks a second).
        let (m, cv) = &*shared;
        if let Ok(guard) = m.lock() {
            let (mut g, _) = cv
                .wait_timeout_while(guard, Duration::from_millis(1000), |s| !s.wake)
                .unwrap_or_else(|e| e.into_inner());
            g.wake = false;
        }
        let min_gap = Duration::from_millis(250);
        if let Some(rest) = min_gap.checked_sub(tick_started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

/// Hooks send `{"e": event, "c": conversationId}` to this socket; the port is written to `live.port`.
fn spawn_hook_listener(plugin_data: &Path, shared: SharedRef) {
    let Ok(sock) = UdpSocket::bind("127.0.0.1:0") else { return };
    if let Ok(addr) = sock.local_addr() {
        let _ = write_atomic(&port_file(plugin_data), &addr.port().to_string());
    }
    std::thread::spawn(move || {
        let mut buf = [0u8; 2048];
        while let Ok((n, _)) = sock.recv_from(&mut buf) {
            let Ok(v) = serde_json::from_slice::<Value>(&buf[..n]) else { continue };
            let (Some(e), Some(c)) = (v["e"].as_str(), v["c"].as_str()) else { continue };
            if let Ok(mut s) = shared.0.lock() {
                s.hook_events.push((e.to_string(), c.to_string()));
                s.wake = true;
            }
            shared.1.notify_all();
        }
    });
}

fn set_status(shared: &SharedRef, f: impl FnOnce(&mut Shared)) {
    if let Ok(mut s) = shared.0.lock() {
        f(&mut s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::StepInfo;

    #[test]
    fn empty_usage_object_not_counted_as_has_usage() {
        let empty = json!({
            "chatModel": {
                "modelDisplayName": "Gemini 4 Neon",
                "usage": {}
            },
            "stepIndices": []
        });
        let c = LiveCall::from_json(&empty, "c", 9_999, false);
        assert!(!c.has_usage());
        assert_eq!(c.at_ms, 0);

        let real = json!({
            "chatModel": {
                "modelDisplayName": "Claude Opus 5.5",
                "responseModel": "claude-opus-5-5",
                "usage": {
                    "inputTokens": "100",
                    "cacheReadTokens": "900",
                    "cacheWriteTokens": "500",
                    "thinkingOutputTokens": "80",
                    "responseOutputTokens": "40",
                    "responseId": "resp-9"
                }
            },
            "stepIndices": [1]
        });
        let c2 = LiveCall::from_json(&real, "c", 9_999, true);
        assert!(c2.has_usage());
        assert_eq!(c2.tokens.cache_write, 500);
        assert_eq!(c2.tokens.output, 120);
        assert_eq!(c2.response_id.as_deref(), Some("resp-9"));
        assert_eq!((c2.conv_id.as_str(), c2.at_ms), ("c", 9_999));
        let pricer = Pricer::new(&crate::config::default_model_rules(), None, 0);
        let cost = pricer.call_cost(&c2);
        // 500 tokens * $5.0/M = $0.0025
        assert!((cost.cw - 0.0025).abs() < 1e-9);
    }

    #[test]
    fn from_json_parses_context_token_breakdown() {
        let rec = json!({
            "chatModel": {
                "modelDisplayName": "Gemini 4 Neon",
                "usage": { "inputTokens": "100", "outputTokens": "50" },
                "chatStartMetadata": {
                    "contextWindowMetadata": {
                        "estimatedTokensUsed": 243029,
                        "maxContextTokens": 512000,
                        "tokenBreakdown": {
                            "totalTokens": 243029,
                            "groups": [
                                {
                                    "type": "TOKEN_TYPE_SYSTEM_PROMPT",
                                    "numTokens": 3324,
                                    "children": [
                                        { "name": "identity", "numTokens": 99 },
                                        { "name": "artifacts", "numTokens": 1269 }
                                    ]
                                },
                                {
                                    "type": "TOKEN_TYPE_TOOLS",
                                    "numTokens": 9544,
                                    "children": [{ "name": "run_command", "numTokens": 691 }]
                                },
                                {
                                    "type": "TOKEN_TYPE_CHAT_MESSAGES",
                                    "numTokens": 223630,
                                    "children": [{ "name": "0: USER_INPUT", "numTokens": 224 }]
                                }
                            ]
                        }
                    }
                }
            }
        });
        let c = LiveCall::from_json(&rec, "c", 1_000, true);
        let bd = c.ctx_breakdown.as_ref().expect("tokenBreakdown should parse");
        assert_eq!(bd.total, 243029);
        let kinds: Vec<&str> = bd.groups.iter().map(|g| g.kind.as_str()).collect();
        assert_eq!(kinds, vec!["tools", "system", "chat"]);
        assert_eq!(bd.groups[1].items[0], CtxItem { name: "artifacts".into(), tokens: 1269 });
        assert!(bd.groups[2].items.is_empty());
    }

    #[test]
    fn date_calls_handles_historical_cross_day_and_live_calls() {
        let day1 = 1_795_079_391_000i64;
        let day1_end = 1_795_079_455_000i64;
        let day2 = 1_795_409_479_000i64;

        let mut steps = HashMap::new();
        steps.insert(1, StepInfo { at_ms: day1, label: Some("step 1".into()) });
        steps.insert(5, StepInfo { at_ms: day1 + 10_000, label: Some("step 5".into()) });
        steps.insert(10, StepInfo { at_ms: day2, label: Some("step 10".into()) });

        let empty_db = HashMap::new();
        let mut old_calls = vec![
            LiveCall::from(Call { steps: vec![1], ..Default::default() }),
            LiveCall::from(Call { steps: vec![], ..Default::default() }),
        ];
        date_calls(&mut old_calls, &steps, &empty_db, day1_end);
        assert_eq!(old_calls[0].at_ms, day1);
        assert!(old_calls[0].dated);
        assert_eq!(old_calls[1].at_ms, day1_end);
        assert!(!old_calls[1].dated);

        let mut cross = vec![
            LiveCall::from(Call { steps: vec![], ..Default::default() }),
            LiveCall::from(Call { steps: vec![1], ..Default::default() }),
            LiveCall::from(Call { steps: vec![], ..Default::default() }),
            LiveCall::from(Call { steps: vec![5], ..Default::default() }),
            LiveCall::from(Call { steps: vec![10], ..Default::default() }),
            LiveCall {
                call: Call { steps: vec![12], at_ms: day2 + 5_000, ..Default::default() },
                live_seen: true,
                ..Default::default()
            },
        ];
        date_calls(&mut cross, &steps, &empty_db, day2);
        assert_eq!(cross[0].at_ms, day1);
        assert_eq!(cross[1].at_ms, day1);
        assert_eq!(cross[2].at_ms, day1);
        assert_eq!(cross[3].at_ms, day1 + 10_000);
        assert_eq!(cross[4].at_ms, day2);
        assert_eq!(cross[5].at_ms, day2 + 5_000);

        steps.insert(12, StepInfo { at_ms: day2 + 4_500, label: Some("Final reply".into()) });
        date_calls(&mut cross, &steps, &empty_db, day2 + 5_000);
        assert_eq!(cross[5].at_ms, day2 + 4_500);
        assert!(cross[5].dated);
        assert_eq!(cross[5].label.as_deref(), Some("Final reply"));
    }

    #[test]
    fn parses_subagent_waiting_step() {
        let st = json!({
            "type": "CORTEX_STEP_TYPE_RUN_COMMAND",
            "status": "CORTEX_STEP_STATUS_WAITING",
            "runCommand": { "commandLine": "cargo test" },
            "metadata": { "createdAt": "2026-11-23T06:00:00Z" }
        });
        let p = parse_sub_step(&st).unwrap();
        assert_eq!(p.status, "WAITING");
        assert!(p.text.contains("cargo test"));
    }

    #[test]
    fn apply_summaries_tracks_parent_root_and_ls_loaded() {
        let mut eng = Engine::new(LsClient::new("127.0.0.1:0", "tok", false));
        eng.apply_summaries(&json!({
            "trajectorySummaries": {
                "root-1": {
                    "status": "CASCADE_RUN_STATUS_IDLE",
                    "stepCount": 4,
                    "trajectoryMetadata": {
                        "rootConversationId": "root-1"
                    }
                },
                "child-1": {
                    "status": "CASCADE_RUN_STATUS_IDLE",
                    "stepCount": 2,
                    "trajectoryMetadata": {
                        "parentConversationId": "root-1",
                        "rootConversationId": "root-1",
                        "subagentSpec": { "typeName": "browser", "role": "Blog Previewer" }
                    }
                },
                "grand-1": {
                    "status": "CASCADE_RUN_STATUS_RUNNING",
                    "stepCount": 1,
                    "trajectoryMetadata": {
                        "parentConversationId": "child-1",
                        "rootConversationId": "root-1",
                        "subagentSpec": { "typeName": "research", "role": "Deep Reader" }
                    }
                }
            }
        }));
        assert_eq!(eng.summaries["root-1"].parent, None);
        assert_eq!(eng.summaries["root-1"].root, None);
        assert_eq!(eng.summaries["child-1"].parent.as_deref(), Some("root-1"));
        assert_eq!(eng.summaries["child-1"].root.as_deref(), Some("root-1"));
        assert_eq!(eng.summaries["grand-1"].parent.as_deref(), Some("child-1"));
        assert_eq!(eng.summaries["grand-1"].root.as_deref(), Some("root-1"));
        assert!(eng.ls_loaded.contains("child-1"));
        assert!(eng.ls_loaded.contains("grand-1"));
        assert!(!eng.ls_loaded.contains("historical-only"));
    }

    #[test]
    fn btw_and_fork_exclude_inherited_prefix_from_conv_and_today_totals() {
        let mut eng = Engine::new(LsClient::new("127.0.0.1:0", "tok", false));
        let cfg = test_support::view_config();
        let clock = test_support::clock();
        let now = clock.now;
        let min = 60_000i64;

        let mk_call = |conv: &str, step: u64, at_ms: i64, rid: &str, exec: &str, input: u64| LiveCall {
            call: Call {
                conv_id: conv.into(),
                source: crate::call::DESKTOP,
                model: ModelId::new("gemini-4-neon", "Gemini 4 Neon"),
                tokens: Tokens { input, output: 100, ..Default::default() },
                at_ms,
                steps: vec![step],
                response_id: Some(rid.into()),
                execution_id: Some(exec.into()),
                ..Default::default()
            },
            dated: true,
            ..Default::default()
        };

        // 1. SIDE_QUESTION summary is flagged as copy and NOT misclassified as a subagent.
        eng.apply_summaries(&json!({
            "trajectorySummaries": {
                "parent": {
                    "status": "CASCADE_RUN_STATUS_IDLE",
                    "stepCount": 4,
                    "createdTime": "2026-11-27T10:00:00Z"
                },
                "btw": {
                    "status": "CASCADE_RUN_STATUS_IDLE",
                    "stepCount": 6,
                    "createdTime": "2026-11-27T11:00:00Z",
                    "trajectoryType": "CORTEX_TRAJECTORY_TYPE_SIDE_QUESTION",
                    "trajectoryMetadata": {
                        "parentConversationId": "parent",
                        "rootConversationId": "parent"
                    }
                },
                "fork-fast": {
                    "status": "CASCADE_RUN_STATUS_IDLE",
                    "stepCount": 5,
                    "createdTime": "2026-11-27T10:01:01Z"
                },
                "fork-from-yesterday": {
                    "status": "CASCADE_RUN_STATUS_IDLE",
                    "stepCount": 4,
                    "createdTime": "2026-11-27T11:30:00Z"
                }
            }
        }));
        assert!(eng.summaries["btw"].is_copy);
        assert_eq!(eng.summaries["btw"].parent, None);
        assert_eq!(eng.summaries["btw"].root, None);

        let p_t1 = parse_ts("2026-11-27T10:01:00Z").unwrap();
        let p_t2 = parse_ts("2026-11-27T10:20:00Z").unwrap();
        let btw_t = parse_ts("2026-11-27T11:01:00Z").unwrap();
        let fast_t = parse_ts("2026-11-27T10:02:00Z").unwrap();
        let yest_t = now - 26 * 3_600_000;
        let fork_t = parse_ts("2026-11-27T11:31:00Z").unwrap();

        // Parent has 2 calls (100k + 100k input).
        eng.convs.insert(
            "parent".into(),
            Conv {
                calls: vec![
                    mk_call("parent", 1, p_t1, "r-p1", "e-p1", 100_000),
                    mk_call("parent", 3, p_t2, "r-p2", "e-p2", 100_000),
                ],
                ..Default::default()
            },
        );
        // `/btw` copied both parent calls and added 1 own call (50k input).
        eng.convs.insert(
            "btw".into(),
            Conv {
                calls: vec![
                    mk_call("btw", 1, p_t1, "r-p1", "e-p1", 100_000),
                    mk_call("btw", 3, p_t2, "r-p2", "e-p2", 100_000),
                    mk_call("btw", 5, btw_t, "r-btw", "e-btw", 50_000),
                ],
                ..Default::default()
            },
        );
        // `fork-fast` was created 1s after `p_t1` (inside 2s grace), caught via `response_id`/`execution_id`.
        eng.convs.insert(
            "fork-fast".into(),
            Conv {
                calls: vec![
                    mk_call("fork-fast", 1, p_t1, "r-p1", "e-p1", 100_000),
                    mk_call("fork-fast", 2, fast_t, "r-fast", "e-fast", 25_000),
                ],
                ..Default::default()
            },
        );
        // `fork-from-yesterday` copied an unloaded yesterday parent's call, dated via `db_step_times`.
        let mut fork_calls = vec![
            LiveCall {
                call: Call {
                    conv_id: "fork-from-yesterday".into(),
                    source: crate::call::DESKTOP,
                    model: ModelId::new("gemini-4-neon", "Gemini 4 Neon"),
                    tokens: Tokens { input: 200_000, output: 100, ..Default::default() },
                    steps: vec![1],
                    response_id: Some("r-yest".into()),
                    ..Default::default()
                },
                dated: false,
                ..Default::default()
            },
            mk_call("fork-from-yesterday", 3, fork_t, "r-fork", "e-fork", 25_000),
        ];
        let db_steps = HashMap::from([(1u64, yest_t)]);
        date_calls(&mut fork_calls, &HashMap::new(), &db_steps, fork_t + min);
        assert_eq!(fork_calls[0].at_ms, yest_t);
        assert!(fork_calls[0].dated);
        eng.convs.insert("fork-from-yesterday".into(), Conv { calls: fork_calls, ..Default::default() });

        let panes = HashSet::from([
            "parent".to_string(),
            "btw".to_string(),
            "fork-fast".to_string(),
            "fork-from-yesterday".to_string(),
        ]);
        let payload = eng.build_payload(&panes, &cfg, None, clock);
        let pricer = Pricer::new(&cfg.models, None, now);
        let c100 = pricer.call_cost(&mk_call("x", 1, now, "a", "b", 100_000)).total();
        let c50 = pricer.call_cost(&mk_call("x", 1, now, "a", "b", 50_000)).total();
        let c25 = pricer.call_cost(&mk_call("x", 1, now, "a", "b", 25_000)).total();

        assert!((payload.views["parent"].cost_conv - 2.0 * c100).abs() < 1e-9);
        assert!((payload.views["btw"].cost_conv - c50).abs() < 1e-9, "/btw counts only its own call");
        assert!((payload.views["fork-fast"].cost_conv - c25).abs() < 1e-9, "fast fork strips parent call by owner");
        assert!(
            (payload.views["fork-from-yesterday"].cost_conv - c25).abs() < 1e-9,
            "fork from unloaded yesterday parent strips copied prefix via db_step_times"
        );
        let expected_today = 2.0 * c100 + c50 + 2.0 * c25;
        assert!(
            (payload.today - expected_today).abs() < 1e-9,
            "today total must count every unique call once (got {}, expected {})",
            payload.today,
            expected_today
        );
    }

    #[test]
    fn quota_skips_disabled_buckets_and_parses_banked_resets() {
        let mut eng = Engine::new(LsClient::new("127.0.0.1:9", "", false));
        eng.quota = json!({
            "groups": [{
                "displayName": "Gemini Models",
                "description": "Gemini 4 Neon",
                "buckets": [
                    { "bucketId": "b-5h", "window": "5h", "remainingFraction": 0.4, "resetTime": "2026-12-09T05:00:00Z" },
                    { "bucketId": "b-off", "window": "weekly", "remainingFraction": 1.0, "disabled": true }
                ]
            }],
            "bankedResets": [
                {
                    "resetId": "r-late",
                    "displayLabel": "Bonus reset",
                    "expireTime": "2027-01-15T00:00:00Z",
                    "claimable": false,
                    "ineligibleReason": "USAGE_BELOW_THRESHOLD",
                    "remainingCount": 1,
                    "bucketIds": ["b-5h"]
                },
                {
                    "resetId": "r-empty",
                    "remainingCount": 0,
                    "claimable": false
                },
                {
                    "resetId": "r-soon",
                    "expireTime": "2026-12-20T00:00:00Z",
                    "claimable": true,
                    "remainingCount": 2,
                    "bucketIds": ["b-5h"]
                }
            ]
        });
        let samples = eng.quota_bucket_samples();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].window, "5h");

        let clock = test_support::clock();
        let cfg = test_support::view_config();
        let payload = eng.build_payload(&HashSet::new(), &cfg, None, clock);
        assert_eq!(payload.quota_groups.len(), 1);
        assert_eq!(payload.quota_groups[0].buckets.len(), 1);
        assert_eq!(payload.quota_groups[0].buckets[0].bucket_id.as_deref(), Some("b-5h"));

        assert_eq!(payload.banked_resets.len(), 2);
        assert_eq!(payload.banked_resets[0].label, "Gemini quota reset");
        assert_eq!(payload.banked_resets[0].remaining_count, 2);
        assert!(payload.banked_resets[0].claimable);
        assert_eq!(payload.banked_resets[0].ineligible_reason, None);
        assert_eq!(payload.banked_resets[1].label, "Bonus reset");
        assert_eq!(payload.banked_resets[1].remaining_count, 1);
        assert!(!payload.banked_resets[1].claimable);
        assert_eq!(payload.banked_resets[1].ineligible_reason.as_deref(), Some("usage_below_threshold"));
        assert!(payload.banked_resets[0].expire_ms < payload.banked_resets[1].expire_ms);
    }

    #[test]
    fn temporary_english_ends_when_a_window_leaves_the_english_ui() {
        let mut s = Shared::default();
        assert_eq!(s.ui_mode(), "");
        s.set_page_ui("a", "full");
        s.set_page_ui("b", "fill");
        assert_eq!(s.ui_mode(), "full", "one English window is enough for the temporary English button");
        s.ui_zh_paused = true;
        // Already in the official Chinese UI (the Swarm panel's own shortcut): nothing changes.
        s.set_page_ui("b", "fill");
        assert!(s.ui_zh_paused);
        // The translator is off or was just replaced.
        s.set_page_ui("a", "");
        assert!(s.ui_zh_paused);
        assert_eq!(s.ui_mode(), "fill");
        s.set_page_ui("a", "full");
        s.set_page_ui("a", "fill");
        assert!(!s.ui_zh_paused);
        assert_eq!(s.ui_zh_pause_rev, 1);
        assert!(s.ui_zh_pause_origin.is_none() && s.ui_zh_pause_quiet);
        s.set_page_ui("a", "none");
        s.set_page_ui("b", "none");
        assert_eq!(s.ui_mode(), "none");
    }
}
