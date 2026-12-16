//! One engine step, split so the ENGINE lock is never held across language_server RPCs, SQLite or
//! transcript reads, directory scans or git subprocesses (the side panel's HTTP handlers wait on
//! that lock):
//!
//! 1. `plan_status` (locked) → `StatusPlan::fetch` (unlocked) → `apply_status` (locked):
//!    trajectory summaries, quota, account, `brain/` scan, annotation titles.
//! 2. `plan_convs` (locked) → `ConvPlan::fetch` (unlocked) → `apply_convs` (locked):
//!    generator records and the transcripts that date them, visible subagents' steps, git
//!    status, then eviction.
//!
//! The second plan depends on the first apply (new summaries decide what is stale).

use super::*;

/// Hooks can arrive many times a second in agent teams; never refresh summaries faster than this.
const SUMMARY_MIN_GAP: Duration = Duration::from_millis(1500);
/// Quota reads (`RetrieveUserQuotaSummary`, the same read-only call as Antigravity's "View usage"),
/// following `agy-zh-pack` v2.0.30: the quota only moves when a model is used, so
/// - after use (or while running): every 5 minutes, every 15 while every window is hidden;
/// - without use: once an hour (other machines may share the account), never while hidden;
/// - once when a bucket reaches its reset time;
/// - never twice within a minute; a failed read is retried after 20s, at most 3 times.
const QUOTA_BUSY_MS: i64 = 5 * 60_000;
const QUOTA_HIDDEN_BUSY_MS: i64 = 15 * 60_000;
const QUOTA_IDLE_MS: i64 = 60 * 60_000;
const QUOTA_MIN_GAP_MS: i64 = 60_000;
const QUOTA_RETRY_MS: i64 = 20_000;
/// A read right after a reset time can still return the ended period; read again this much later.
const QUOTA_STALE_RETRY_MS: i64 = 2 * 60_000;
const QUOTA_RETRIES: u32 = 3;

/// What `quota_due` looks at; times in epoch ms, `0` = never.
pub(super) struct QuotaClock<'a> {
    pub now: i64,
    /// Last time the quota was asked for, and when the reading in hand was taken.
    pub ask: i64,
    pub at: i64,
    pub retry: i64,
    pub hidden: bool,
    pub resets: &'a [i64],
    pub reset_asked: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QuotaDue {
    No,
    Yes,
    /// A bucket reached its reset time since the reading in hand.
    Reset(i64),
}

/// Whether to read the quota now. `used` (was a model used since the last ask) is only asked
/// for once the minimum interval has passed.
pub(super) fn quota_due(c: &QuotaClock<'_>, used: impl FnOnce() -> bool) -> QuotaDue {
    if c.retry > 0 {
        return if c.now >= c.retry { QuotaDue::Yes } else { QuotaDue::No };
    }
    let gap = c.now - c.ask.max(c.at);
    if gap < QUOTA_MIN_GAP_MS {
        return QuotaDue::No;
    }
    if c.at > 0
        && let Some(r) = c.resets.iter().copied().filter(|&r| r > c.at && r <= c.now && r > c.reset_asked).max()
    {
        return QuotaDue::Reset(r);
    }
    if gap < if c.hidden { QUOTA_HIDDEN_BUSY_MS } else { QUOTA_BUSY_MS } {
        return QuotaDue::No;
    }
    if c.at == 0 || used() {
        return QuotaDue::Yes;
    }
    if !c.hidden && gap >= QUOTA_IDLE_MS { QuotaDue::Yes } else { QuotaDue::No }
}
/// Conversations not on screen (needed only for today's cost) are re-read at most this often.
const OFFSCREEN_GAP: Duration = Duration::from_secs(5);
/// Database reads per tick, so a restart or opening a large agent tree doesn't stall one tick.
const DB_LOADS_PER_TICK: usize = 24;
/// Rounds of loading per side-panel request (and per CLI tick); each round can reveal subagents one
/// level deeper (named in transcripts read by the previous round). The engine loop finds the rest.
pub(super) const LOAD_ROUNDS: usize = 4;
const FAIL_BACKOFF: Duration = Duration::from_secs(60);
/// Transcript lines for new records are usually flushed within seconds; stop retrying after this.
const RESYNC_WINDOW: Duration = Duration::from_secs(600);
const BRAIN_EVERY: Duration = Duration::from_secs(30);
/// Full `brain/` reconciliation sweep even when `brain/` directory mtime has not changed.
const BRAIN_FULL_EVERY: Duration = Duration::from_secs(600);
/// Keep re-checking newly created `brain/<id>/` dirs until their `transcript.jsonl` appears.
const BRAIN_PENDING_WINDOW: Duration = Duration::from_secs(300);
const ANNOTATIONS_EVERY: Duration = Duration::from_secs(10);
/// Full `annotations/` reconciliation sweep even when `annotations/` directory mtime has not changed.
const ANNOTATIONS_FULL_EVERY: Duration = Duration::from_secs(300);
/// Number of most-recently-viewed annotation files checked on hot-only incremental ticks.
const ANNOTATIONS_HOT_RECENT: usize = 20;
const EVICT_EVERY: Duration = Duration::from_secs(60);
/// Conversations not needed for today's cost or on screen are dropped after this long unused.
const EVICT_IDLE: Duration = Duration::from_secs(600);
const EVICT_IDLE_MS: i64 = EVICT_IDLE.as_millis() as i64;

/// The conversation reads planned for one round, with at most [`DB_LOADS_PER_TICK`] database reads.
struct ReadQueue {
    db_budget: usize,
    queued: HashSet<String>,
    reqs: Vec<ConvReq>,
}

impl ReadQueue {
    fn new() -> Self {
        Self { db_budget: DB_LOADS_PER_TICK, queued: HashSet::new(), reqs: Vec::new() }
    }

    /// Queues `req` unless it is a database read and the budget is spent.
    fn push(&mut self, req: ConvReq) {
        if matches!(req, ConvReq::Db { .. }) {
            if self.db_budget == 0 {
                return;
            }
            self.db_budget -= 1;
        }
        self.queued.insert(req.id().to_string());
        self.reqs.push(req);
    }
}

pub(super) struct StatusPlan {
    ls: LsClient,
    app_data: PathBuf,
    summaries: bool,
    quota: bool,
    /// On an account poll, carry the last reading (if any) so the unlocked fetch can compare it.
    user_status: Option<Option<AccountInfo>>,
    disk: Option<BrainScanPlan>,
    annotations: Option<AnnotationsScanPlan>,
}

pub(super) struct StatusFetched {
    summaries: Option<Result<Value, String>>,
    quota: QuotaUpdate,
    disk: Option<BrainScanResult>,
    annotations: Option<AnnotationsScanResult>,
}

struct QuotaUpdate {
    account: Option<Option<AccountInfo>>,
    changed: bool,
    reading: Option<Result<Value, String>>,
}

/// Compare only confirmed plans, as in Antigravity 2.41. A partial reply can still update credits
/// but must neither trigger a refresh nor erase the baseline for the next complete reply.
fn quota_changed(previous: AccountInfo, current: &mut AccountInfo) -> bool {
    if previous.key != current.key {
        return true;
    }
    if previous.tier_id.is_empty() || previous.tier.is_empty() {
        return false;
    }
    if current.tier_id.is_empty() || current.tier.is_empty() {
        current.tier_id = previous.tier_id;
        current.tier = previous.tier;
        return false;
    }
    previous.tier_id != current.tier_id || previous.tier != current.tier
}

impl QuotaUpdate {
    /// Read status first. A switch supersedes even a scheduled quota poll: one fresh read this tick.
    fn fetch(
        user_status: Option<Option<AccountInfo>>,
        due: bool,
        mut call: impl FnMut(&str, &Value) -> Result<Value, String>,
    ) -> Self {
        let mut changed = false;
        let account = user_status.map(|previous| {
            let mut current = account_from_user_status(&call("GetUserStatus", &json!({})).ok()?)?;
            changed = previous.is_some_and(|prev| quota_changed(prev, &mut current));
            Some(current)
        });
        let reading = (due || changed).then(|| {
            let body = if changed { json!({ "forceRefresh": true }) } else { json!({}) };
            call("RetrieveUserQuotaSummary", &body)
        });
        Self { account, changed, reading }
    }
}

impl StatusPlan {
    pub(super) fn fetch(self) -> StatusFetched {
        let ls = &self.ls;
        StatusFetched {
            summaries: self.summaries.then(|| ls.call("GetAllCascadeTrajectories", &json!({}))),
            quota: QuotaUpdate::fetch(self.user_status, self.quota, |method, body| ls.call(method, body)),
            disk: self.disk.map(|plan| crate::transcript::scan_brain_plan(&self.app_data, plan)),
            annotations: self.annotations.map(|plan| crate::transcript::scan_annotations_plan(&self.app_data, plan)),
        }
    }
}

struct SubReq {
    id: String,
    from: usize,
    running: bool,
}

pub(super) struct ConvPlan {
    ls: LsClient,
    app_data: PathBuf,
    convs: Vec<ConvReq>,
    subs: Vec<SubReq>,
    /// Transcripts to read, each from where its conversation has read up to.
    transcripts: Vec<(String, ReadPos)>,
    /// Conversations needing a one-shot SQLite `steps` timestamp fallback off-lock (e.g. `/btw`
    /// or Fork copies whose inherited steps are absent from `transcript.jsonl`).
    step_times: Vec<String>,
    git: Vec<String>,
    /// Kept for `apply_convs`: what the bar/panel shows and what today's cost needs. `None` for a
    /// side-panel load, which only adds conversations: it neither evicts nor reports errors.
    keep: Option<HashSet<String>>,
}

pub(super) struct ConvFetched {
    convs: Vec<(ConvReq, Result<ConvData, String>)>,
    subs: Vec<(SubReq, Option<Value>)>,
    transcripts: Vec<(String, TranscriptChunk)>,
    step_times: Vec<(String, HashMap<u64, i64>)>,
    git: Vec<(String, Option<GitInfo>)>,
    keep: Option<HashSet<String>>,
}

impl ConvPlan {
    pub(super) fn fetch(self) -> ConvFetched {
        let convs: Vec<(ConvReq, Result<ConvData, String>)> = self
            .convs
            .into_iter()
            .map(|req| {
                let res = fetch_conv(&self.ls, &self.app_data, &req);
                (req, res)
            })
            .collect();
        // A conversation read for the first time whose records failed is not merged, nor is its
        // transcript: don't read the whole file for nothing.
        let unread: HashSet<&str> = convs.iter().filter(|(_, res)| res.is_err()).map(|(req, _)| req.id()).collect();
        let subs = self
            .subs
            .into_iter()
            .map(|r| {
                let j = self.ls.call("GetCascadeTrajectorySteps", &json!({ "cascadeId": r.id, "stepOffset": r.from }));
                (r, j.ok())
            })
            .collect();
        // After the records, so the transcript has the steps those records refer to.
        let transcripts = self
            .transcripts
            .into_iter()
            .filter(|(id, at)| !(at.offset() == 0 && unread.contains(id.as_str())))
            .map(|(id, at)| {
                let chunk = crate::transcript::read_since(&self.app_data, &id, at);
                (id, chunk)
            })
            .collect();
        let step_times = self
            .step_times
            .into_iter()
            .filter(|id| !unread.contains(id.as_str()))
            .map(|id| {
                let times = convdb::read_step_times(&self.app_data, &id);
                (id, times)
            })
            .collect();
        let git = self
            .git
            .into_iter()
            .map(|p| {
                let info = crate::git::read(&p);
                (p, info)
            })
            .collect();
        ConvFetched { convs, subs, transcripts, step_times, git, keep: self.keep }
    }
}

impl Engine {
    /// One full step without releasing `self` (the CLI; the sidecar uses the phases directly).
    /// Repeats the conversation phase while it finds more to load (subagents discovered in
    /// transcripts read by the previous round), which the sidecar spreads over its ticks.
    pub fn tick(&mut self, interest: &HashSet<String>) {
        let f = self.plan_status().fetch();
        self.apply_status(f);
        for _ in 0..LOAD_ROUNDS {
            let plan = self.plan_convs(interest);
            let more = plan.convs.iter().any(|r| !self.convs.contains_key(r.id()));
            self.apply_convs(plan.fetch());
            if !more {
                break;
            }
        }
    }

    /// Loads what the side panel needs for `id` without releasing `self` (the CLI; the sidecar
    /// releases the ENGINE lock between phases, see `live::panel_json`).
    pub fn load_for_panel(&mut self, id: &str) {
        let mut tried = HashSet::new();
        for _ in 0..LOAD_ROUNDS {
            let Some(plan) = self.plan_load(id, &mut tried) else { break };
            for stale in self.apply_convs(plan.fetch()) {
                tried.remove(&stale);
            }
        }
    }

    fn plan_brain(&self) -> Option<BrainScanPlan> {
        if !self.disk_at.is_none_or(|t| t.elapsed() >= BRAIN_EVERY) {
            return None;
        }
        let clock = Clock::read();
        let today = clock.today.key();
        if self.disk_full_at.is_none_or(|t| t.elapsed() >= BRAIN_FULL_EVERY) || self.disk_day != today {
            return Some(BrainScanPlan::Full);
        }
        let midnight = clock.today.start_ms();
        let mut hot: HashSet<String> = HashSet::new();
        for (id, &mtime) in &self.disk {
            if mtime >= midnight {
                hot.insert(id.clone());
            }
        }
        hot.extend(self.ls_loaded.iter().cloned());
        hot.extend(self.convs.keys().cloned());
        hot.extend(self.disk_pending_new.keys().cloned());
        Some(BrainScanPlan::Incremental {
            prev_stamp: self.disk_stamp,
            known: Arc::clone(&self.disk_ids),
            hot: hot.into_iter().collect(),
        })
    }

    fn plan_annotations(&self) -> Option<AnnotationsScanPlan> {
        if !self.annotations_at.is_none_or(|t| t.elapsed() >= ANNOTATIONS_EVERY) {
            return None;
        }
        let known = Arc::clone(&self.annotation_mtimes);
        if self.annotations_full_at.is_none_or(|t| t.elapsed() >= ANNOTATIONS_FULL_EVERY) {
            return Some(AnnotationsScanPlan::Full { known });
        }
        let mut hot: HashSet<String> = self.ls_loaded.iter().cloned().collect();
        hot.extend(self.convs.keys().cloned());
        hot.extend(self.annotations_recent.iter().cloned());
        Some(AnnotationsScanPlan::Incremental {
            prev_stamp: self.annotations_stamp,
            known,
            hot: hot.into_iter().collect(),
        })
    }

    fn apply_brain(&mut self, res: BrainScanResult, now: Instant) {
        self.disk_at = Some(now);
        self.disk_stamp = res.stamp;
        self.disk_pending_new.retain(|_, t| t.elapsed() < BRAIN_PENDING_WINDOW);
        if res.full {
            self.disk = res.updated;
            self.disk_ids = Arc::new(self.disk.keys().cloned().collect());
            self.disk_full_at = Some(now);
            self.disk_day = Clock::read().today.key();
            self.disk_pending_new.retain(|id, _| self.disk.get(id).copied() == Some(0));
            return;
        }
        let keys_changed = !res.removed.is_empty() || res.updated.keys().any(|k| !self.disk_ids.contains(k));
        if keys_changed {
            let ids = Arc::make_mut(&mut self.disk_ids);
            for id in &res.removed {
                self.disk.remove(id);
                ids.remove(id);
                self.disk_pending_new.remove(id);
            }
            for (id, mt) in res.updated {
                if mt > 0 {
                    self.disk_pending_new.remove(&id);
                }
                ids.insert(id.clone());
                self.disk.insert(id, mt);
            }
        } else {
            for (id, mt) in res.updated {
                if mt > 0 {
                    self.disk_pending_new.remove(&id);
                }
                self.disk.insert(id, mt);
            }
        }
        for id in res.pending_new {
            self.disk_pending_new.entry(id).or_insert(now);
        }
    }

    fn apply_annotations(&mut self, res: AnnotationsScanResult, now: Instant) {
        self.annotations_at = Some(now);
        self.annotations_stamp = res.stamp;
        if res.full {
            self.annotations_full_at = Some(now);
        }
        if res.updated.is_empty() && res.removed.is_empty() {
            return;
        }
        let mtimes = Arc::make_mut(&mut self.annotation_mtimes);
        for id in res.removed {
            self.annotations.remove(&id);
            mtimes.remove(&id);
        }
        for (id, (mt, ann)) in res.updated {
            mtimes.insert(id.clone(), mt);
            self.annotations.insert(id, (mt, ann));
        }
        let mut ranked: Vec<(i64, &str)> =
            self.annotations.iter().map(|(id, (_, a))| (a.viewed_ms, id.as_str())).collect();
        ranked.sort_by(|a, b| b.cmp(a));
        self.annotations_recent =
            ranked.into_iter().take(ANNOTATIONS_HOT_RECENT).map(|(_, id)| id.to_string()).collect();
    }

    pub(super) fn plan_status(&mut self) -> StatusPlan {
        self.tick_errors.clear();
        let busy = self.any_active() || !self.dirty.is_empty();
        let every = Duration::from_secs(if busy { 2 } else { 10 });
        let summaries = self
            .summaries_at
            .is_none_or(|t| t.elapsed() >= every || (self.summaries_poke && t.elapsed() >= SUMMARY_MIN_GAP));
        let quota = self.plan_quota(now_ms());
        let user_status = self.user_status_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(300));
        let disk = self.plan_brain();
        let annotations = self.plan_annotations();
        StatusPlan {
            ls: self.ls.clone(),
            app_data: self.app_data.clone(),
            summaries,
            quota,
            user_status: user_status.then(|| self.account.clone()),
            disk,
            annotations,
        }
    }

    /// Decides whether this tick reads the quota (see [`quota_due`]) and, if so, records the ask.
    fn plan_quota(&mut self, now: i64) -> bool {
        let resets: Vec<i64> = self.quota_bucket_samples().iter().map(|b| b.reset_ms).filter(|r| *r > 0).collect();
        // If the wall clock moved back, intervals count from now instead of stalling until the
        // clock passes the old times again.
        self.quota_ask_ms = self.quota_ask_ms.min(now);
        self.quota_at_ms = self.quota_at_ms.min(now);
        let clock = QuotaClock {
            now,
            ask: self.quota_ask_ms,
            at: self.quota_at_ms,
            retry: self.quota_retry_ms,
            hidden: self.windows_hidden,
            resets: &resets,
            reset_asked: self.quota_reset_asked,
        };
        let due = quota_due(&clock, || self.any_active() || model_use_gen() != self.quota_use_gen);
        if due == QuotaDue::No {
            return false;
        }
        if let QuotaDue::Reset(r) = due {
            self.quota_reset_asked = r;
        }
        self.note_quota_ask(now);
        true
    }

    fn note_quota_ask(&mut self, now: i64) {
        self.quota_ask_ms = now;
        self.quota_retry_ms = 0;
        self.quota_use_gen = model_use_gen();
    }

    /// After a successful read: if a bucket still shows a reset time already past (the server had
    /// not rolled the period over yet), read again shortly, at most [`QUOTA_RETRIES`] times.
    fn quota_read(&mut self, now: i64) {
        let stale = self.quota_bucket_samples().iter().any(|b| b.reset_ms > 0 && b.reset_ms <= now);
        if stale && self.quota_retries < QUOTA_RETRIES {
            self.quota_retries += 1;
            self.quota_retry_ms = now + QUOTA_STALE_RETRY_MS;
        }
    }

    fn quota_failed(&mut self, now: i64) {
        if self.quota_retries < QUOTA_RETRIES {
            self.quota_retries += 1;
            self.quota_retry_ms = now + QUOTA_RETRY_MS;
        } else {
            self.quota_retries = 0;
        }
    }

    pub(super) fn apply_status(&mut self, f: StatusFetched) {
        let now = Instant::now();
        match f.summaries {
            Some(Ok(j)) => {
                self.apply_summaries(&j);
                self.summaries_at = Some(now);
                self.summaries_poke = false;
            }
            Some(Err(e)) => self.tick_errors.push(e),
            None => {}
        }
        self.apply_quota_update(f.quota);
        if let Some(d) = f.disk {
            self.apply_brain(d, now);
        }
        if let Some(a) = f.annotations {
            self.apply_annotations(a, now);
        }
    }

    fn apply_quota_update(&mut self, update: QuotaUpdate) {
        if let Some(account) = update.account {
            self.user_status_at = Some(Instant::now());
            if account.is_some() {
                self.account = account;
            }
        }
        if update.changed {
            // Never publish or record the previous account/plan's quota if the fresh read failed.
            self.quota = Value::Null;
            self.quota_at_ms = 0;
            self.quota_retries = 0;
            self.quota_reset_asked = 0;
            self.note_quota_ask(now_ms());
        }
        match update.reading {
            Some(Ok(j)) => {
                let retries = self.quota_retries;
                self.apply_quota(j);
                self.quota_retries = retries;
                self.quota_read(now_ms());
                if self.quota_retry_ms == 0 {
                    self.quota_retries = 0;
                }
            }
            Some(Err(e)) => {
                self.quota_failed(now_ms());
                self.tick_errors.push(e);
            }
            None => {}
        }
    }

    /// Running or just-finished subagents of `root`, in the bar's order (see `view`).
    pub(super) fn shown_subs(&self, root: &str, now: i64) -> Vec<String> {
        let mut ids: Vec<&String> = self
            .summaries
            .iter()
            .filter(|(sid, s)| *sid != root && s.root.as_deref() == Some(root))
            .filter(|(sid, _)| {
                self.is_running(sid, now) || self.sub_done.get(*sid).is_some_and(|t| now - t < SUB_DONE_SHOW_MS)
            })
            .map(|(sid, _)| sid)
            .collect();
        ids.sort_by_key(|sid| (!self.is_running(sid, now), std::cmp::Reverse(self.last_call(sid).map(|c| c.at_ms))));
        ids.into_iter().cloned().collect()
    }

    /// Decides what to (re)load. `interest` holds the conversations on screen (chat panes and the
    /// side panel); everything touched today is also kept current for today's cost.
    pub(super) fn plan_convs(&mut self, interest: &HashSet<String>) -> ConvPlan {
        let clock = Clock::read();
        let (now, midnight) = (clock.now, clock.today.start_ms());
        let mut want: HashSet<String> = HashSet::new();
        for (id, s) in &self.summaries {
            if s.modified_ms >= midnight {
                want.insert(id.clone());
            }
        }
        for (id, mtime) in &self.disk {
            if *mtime >= midnight {
                want.insert(id.clone());
            }
        }
        let mut roots: HashSet<String> = HashSet::new();
        for p in interest {
            want.insert(p.clone());
            roots.insert(self.root_of(p));
        }
        // Only the subagents the bar can show (MAX_SUBS per root) are polled live; the rest of
        // a tree is kept current for its cost at the off-screen pace.
        let mut subs_shown: HashSet<String> = HashSet::new();
        for root in &roots {
            want.insert(root.clone());
            for (id, s) in &self.summaries {
                if s.root.as_deref() == Some(root.as_str()) {
                    want.insert(id.clone());
                }
            }
            subs_shown.extend(self.shown_subs(root, now).into_iter().take(MAX_SUBS));
        }
        let mut visible: HashSet<String> = interest.clone();
        visible.extend(subs_shown.iter().cloned());
        // Hook ids that are not wanted (e.g. other windows' conversations) would otherwise stay
        // dirty forever and keep summaries on the fast 2s cadence.
        self.dirty.retain(|id| want.contains(id));
        self.failed.retain(|_, t| t.elapsed() < FAIL_BACKOFF);

        let mut todo: Vec<(bool, &String)> = want
            .iter()
            .filter(|id| !self.failed.contains_key(*id))
            .filter_map(|id| {
                let conv = self.convs.get(id);
                let loaded = conv.is_some_and(|c| c.loaded_once);
                let steps_changed = match (conv, self.summaries.get(id)) {
                    (Some(c), Some(s)) => c.loaded_steps != s.step_count,
                    _ => false,
                };
                let on_screen = visible.contains(id);
                let running_on_screen = on_screen && self.summaries.get(id).is_some_and(Summary::active);
                if !(!loaded || steps_changed || self.dirty.contains(id) || running_on_screen) {
                    return None;
                }
                if loaded && !on_screen && conv.and_then(|c| c.fetched_at).is_some_and(|t| t.elapsed() < OFFSCREEN_GAP)
                {
                    return None;
                }
                Some((!on_screen, id))
            })
            .collect();
        todo.sort();

        let mut q = ReadQueue::new();
        for (_, id) in todo {
            q.push(self.conv_req(id));
        }

        // Historical subagents of conversations on screen, found in their transcripts, so a
        // restart doesn't omit subagent cost. Read from their databases; their summaries then
        // name the root, so deeper levels are found on later ticks.
        let mut seeds: Vec<String> = interest.iter().cloned().collect();
        for root in &roots {
            seeds.extend(self.tree(root));
        }
        self.plan_hints(&seeds, &mut q);
        let convs = q.reqs;

        // Steps for the subagents the bar shows. The first page starts near the end: only the
        // last SUB_STEPS_KEEP steps are kept, and early pages can carry large tool outputs.
        let mut subs = Vec::new();
        let mut shown: Vec<&String> = subs_shown.iter().collect();
        shown.sort();
        for sid in shown {
            if !self.ls_loaded.contains(sid) {
                continue;
            }
            let running = self.is_running(sid, now);
            let step_count = self.summaries.get(sid).map_or(0, |s| s.step_count as usize);
            let cache = self.sub_steps.entry(sid.clone()).or_default();
            let due = if running {
                cache.fetched_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(3))
            } else {
                !cache.final_fetched && cache.fetched_at.is_none_or(|t| t.elapsed() >= Duration::from_millis(1200))
            };
            if !due {
                continue;
            }
            let from =
                if cache.fetched_at.is_none() { step_count.saturating_sub(SUB_STEPS_KEEP) } else { cache.next_offset };
            cache.fetched_at = Some(Instant::now());
            subs.push(SubReq { id: sid.clone(), from, running });
        }

        // Git status for the workspaces on screen, at most every 5s per workspace.
        let mut git: Vec<String> = interest
            .iter()
            .filter_map(|id| self.summaries.get(id)?.workspace_path.clone())
            .filter(|p| self.git.get(p).is_none_or(|(at, _)| at.elapsed() >= Duration::from_secs(5)))
            .collect();
        git.sort();
        git.dedup();

        let mut keep = want;
        keep.extend(visible);
        let transcripts = self.plan_transcripts(&convs, true);
        let step_times = self.plan_step_times(&convs, true);
        ConvPlan {
            ls: self.ls.clone(),
            app_data: self.app_data.clone(),
            convs,
            subs,
            transcripts,
            step_times,
            git,
            keep: Some(keep),
        }
    }

    /// Plans reading what the side panel needs for `id` and does not have yet: the conversation,
    /// its root's subagent tree, and subagents named in their transcripts. `tried` holds what
    /// earlier rounds of the same request asked for, so a failing read is tried once per request;
    /// remove from it what [`Engine::apply_convs`] dropped as stale, so it is planned again (e.g. from
    /// the language_server, which loaded it during a database read).
    /// `None` when nothing is missing; keeping loaded conversations current is left to the engine
    /// loop.
    pub(super) fn plan_load(&mut self, id: &str, tried: &mut HashSet<String>) -> Option<ConvPlan> {
        let root = self.root_of(id);
        let mut seeds = vec![id.to_string()];
        seeds.extend(self.tree(&root).into_iter().filter(|cid| cid != id));
        let mut q = ReadQueue::new();
        for cid in &seeds {
            if self.convs.contains_key(cid) || tried.contains(cid) {
                continue;
            }
            let req = self.conv_req(cid);
            // Failed reads are database reads (see `apply_summaries`).
            if matches!(req, ConvReq::Db { .. }) && self.failed.get(cid).is_some_and(|t| t.elapsed() < FAIL_BACKOFF) {
                continue;
            }
            q.push(req);
        }
        q.queued.extend(tried.iter().cloned());
        self.plan_hints(&seeds, &mut q);
        let convs = q.reqs;
        tried.extend(convs.iter().map(|r| r.id().to_string()));
        if convs.is_empty() {
            return None;
        }
        let transcripts = self.plan_transcripts(&convs, false);
        let step_times = self.plan_step_times(&convs, false);
        Some(ConvPlan {
            ls: self.ls.clone(),
            app_data: self.app_data.clone(),
            convs,
            subs: Vec::new(),
            transcripts,
            step_times,
            git: Vec::new(),
            keep: None,
        })
    }

    /// Plans one-shot SQLite `steps` timestamp lookups for live conversations whose inherited
    /// prefix steps may be missing from `transcript.jsonl` (`/btw` side questions, forks, or any
    /// already-loaded conversation that still has undated calls after its transcript was read).
    fn plan_step_times(&self, convs: &[ConvReq], include_existing: bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for req in convs {
            if let ConvReq::Ls { id, offset: 0, .. } = req
                && self.summaries.get(id).is_some_and(|s| s.is_copy)
                && self.convs.get(id).is_none_or(|c| !c.db_times_probed)
            {
                out.push(id.clone());
            }
        }
        if include_existing {
            for (id, c) in &self.convs {
                if c.db_times_probed || c.db_sig.is_some() {
                    continue;
                }
                if c.calls.iter().any(|call| call.has_usage() && !call.dated && !call.steps.is_empty())
                    && !out.contains(id)
                {
                    out.push(id.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// The transcripts to read alongside `convs`: theirs, and with `resync` those of recently
    /// changed conversations that still have undated or unlabeled calls. Late-flushed
    /// transcript.jsonl entries are picked up that way without an LS RPC, only for a while: some
    /// records never get a label, and re-reading every transcript every second is costly with
    /// many subagents.
    fn plan_transcripts(&self, convs: &[ConvReq], resync: bool) -> Vec<(String, ReadPos)> {
        let mut ids: Vec<&str> = convs.iter().map(ConvReq::id).collect();
        if resync {
            let mut late: Vec<&str> = self
                .convs
                .iter()
                .filter(|(_, c)| c.changed_at.is_some_and(|t| t.elapsed() < RESYNC_WINDOW))
                .filter(|(_, c)| c.calls.iter().any(|call| call.has_usage() && (!call.dated || call.label.is_none())))
                .map(|(id, _)| id.as_str())
                .filter(|id| !ids.contains(id))
                .collect();
            late.sort();
            ids.extend(late);
        }
        ids.into_iter()
            .map(|id| {
                let at = self.convs.get(id).and_then(|c| c.transcript.as_ref()).map(Transcript::position);
                (id.to_string(), at.unwrap_or_default())
            })
            .collect()
    }

    /// Queues historical subagents named in the transcripts of `seeds`, each probed once (see
    /// `probed_hints`), within the remaining database budget.
    fn plan_hints(&mut self, seeds: &[String], q: &mut ReadQueue) {
        let mut hints: Vec<String> = Vec::new();
        for cid in seeds {
            if let Some(t) = self.convs.get(cid).and_then(|c| c.transcript.as_ref()) {
                hints.extend(t.subagent_hints.iter().filter(|sid| *sid != cid).cloned());
            }
        }
        hints.sort();
        hints.dedup();
        for sid in hints {
            if q.db_budget == 0 {
                break;
            }
            // Not on disk (as of the last `brain/` scan): nothing to read yet, ask again later.
            if self.convs.contains_key(&sid)
                || q.queued.contains(&sid)
                || self.probed_hints.contains(&sid)
                || !self.disk.contains_key(&sid)
            {
                continue;
            }
            self.probed_hints.insert(sid.clone());
            q.push(self.conv_req(&sid));
        }
    }

    /// Merges a fetched plan. Returns the conversations whose read was dropped as stale (something
    /// changed while it was fetched), so a side-panel request can plan them again.
    pub(super) fn apply_convs(&mut self, f: ConvFetched) -> Vec<String> {
        let now = Instant::now();
        let mut changed: HashSet<String> = HashSet::new();
        let mut stale = Vec::new();
        for (req, res) in f.convs {
            let id = req.id().to_string();
            match res {
                Ok(data) => match self.apply_conv(&req, data) {
                    Applied::Changed => {
                        self.dirty.remove(&id);
                        changed.insert(id);
                    }
                    Applied::Unchanged => {
                        self.dirty.remove(&id);
                    }
                    Applied::Stale => stale.push(id),
                },
                Err(e) => {
                    if matches!(req, ConvReq::Db { .. }) {
                        self.failed.insert(id.clone(), now);
                    }
                    self.dirty.remove(&id);
                    if f.keep.is_some() {
                        self.tick_errors.push(e);
                    }
                }
            }
        }
        for (r, j) in f.subs {
            if let Some(j) = j {
                self.apply_sub_steps(&r.id, r.from, r.running, &j);
            }
        }
        for (id, times) in f.step_times {
            if let Some(conv) = self.convs.get_mut(&id) {
                conv.db_times_probed = true;
                let before = conv.db_step_times.len();
                conv.db_step_times.extend(times);
                if conv.db_step_times.len() > before {
                    changed.insert(id);
                }
            }
        }
        for (id, chunk) in f.transcripts {
            let force = changed.remove(&id);
            self.apply_transcript(&id, Some(chunk), force);
        }
        for id in changed {
            self.apply_transcript(&id, None, true);
        }
        for (path, info) in f.git {
            self.git.insert(path, (now, info));
        }
        let Some(keep) = f.keep else { return stale };
        self.last_error = self.tick_errors.first().cloned();

        if self.evict_at.is_none_or(|t| t.elapsed() >= EVICT_EVERY) {
            self.evict(&keep, now);
            self.evict_at = Some(now);
        }
        stale
    }

    /// Drops state for conversations that are neither on screen nor touched today and have not
    /// been used for a while; they are re-read (cheaply, from the language_server or their
    /// database) if they come back. Today's cost is unaffected: those conversations are kept, and
    /// earlier days live in the persisted usage history.
    fn evict(&mut self, keep: &HashSet<String>, at: Instant) {
        let idle = |t: &Instant| at.saturating_duration_since(*t) >= EVICT_IDLE;
        let now = now_ms();
        let today = LocalDay::today().key();
        if self.evict_day != today {
            // Lets yesterday's probed subagent ids be tried again; bounds the set.
            self.probed_hints.clear();
            self.evict_day = today;
        }
        self.convs.retain(|id, c| keep.contains(id) || c.fetched_at.is_some_and(|t| !idle(&t)));
        let convs = &self.convs;
        let ls_loaded = &self.ls_loaded;
        self.summaries.retain(|id, _| ls_loaded.contains(id) || convs.contains_key(id));
        self.dirty.retain(|id| keep.contains(id));
        self.sub_done.retain(|_, t| now - *t < EVICT_IDLE_MS);
        self.hooks.retain(|_, h| now - h.at_ms < EVICT_IDLE_MS);
        let sub_done = &self.sub_done;
        self.sub_steps
            .retain(|id, c| keep.contains(id) || sub_done.contains_key(id) || c.fetched_at.is_some_and(|t| !idle(&t)));
        self.git.retain(|_, (t, _)| !idle(t));
    }
}

#[cfg(test)]
mod tests {
    use super::{QuotaClock, QuotaDue, quota_due};

    const MIN: i64 = 60_000;
    const T0: i64 = 1_000_000_000_000;

    fn due(ask_ago: f64, at_ago: Option<f64>, hidden: bool, used: bool) -> QuotaDue {
        let ago = |m: f64| T0 - (m * MIN as f64) as i64;
        let c = QuotaClock {
            now: T0,
            ask: ago(ask_ago),
            at: at_ago.map_or(0, ago),
            retry: 0,
            hidden,
            resets: &[],
            reset_asked: 0,
        };
        quota_due(&c, || used)
    }

    #[test]
    fn quota_due_reads_after_use_and_rarely_when_idle() {
        assert_eq!(due(4.9, Some(4.9), false, true), QuotaDue::No);
        assert_eq!(due(5.0, Some(5.0), false, true), QuotaDue::Yes);
        assert_eq!(due(14.9, Some(14.9), true, true), QuotaDue::No);
        assert_eq!(due(15.0, Some(15.0), true, true), QuotaDue::Yes);
        assert_eq!(due(59.0, Some(59.0), false, false), QuotaDue::No);
        assert_eq!(due(60.0, Some(60.0), false, false), QuotaDue::Yes);
        assert_eq!(due(600.0, Some(600.0), true, false), QuotaDue::No, "hidden and unused: never");
        assert_eq!(due(5.0, None, true, false), QuotaDue::No, "hidden, no reading yet: wait 15 minutes");
        assert_eq!(due(15.0, None, true, false), QuotaDue::Yes);
        // The minimum gap is checked before asking about use.
        let c = QuotaClock { now: T0, ask: T0 - MIN / 2, at: 0, retry: 0, hidden: false, resets: &[], reset_asked: 0 };
        assert_eq!(quota_due(&c, || panic!("not asked")), QuotaDue::No);
    }

    #[test]
    fn quota_due_reads_once_per_reset_and_honors_retries() {
        let r = T0 - 30_000;
        let resets = [r - 1000, r, T0 + 1];
        let base = QuotaClock {
            now: T0,
            ask: T0 - 2 * MIN,
            at: T0 - 2 * MIN,
            retry: 0,
            hidden: true,
            resets: &resets,
            reset_asked: 0,
        };
        assert_eq!(quota_due(&base, || false), QuotaDue::Reset(r));
        assert_eq!(quota_due(&QuotaClock { reset_asked: r, ..base }, || false), QuotaDue::No);
        let stale = [T0 - 5 * MIN];
        assert_eq!(quota_due(&QuotaClock { resets: &stale, ..base }, || false), QuotaDue::No, "read since the reset");
        let soon = QuotaClock { ask: T0 - 10_000, at: T0 - 10_000, ..base };
        assert_eq!(quota_due(&soon, || true), QuotaDue::No, "never twice within a minute");
        let retry =
            QuotaClock { ask: T0 - 20_000, at: 0, retry: T0 + 1, hidden: false, resets: &[], reset_asked: 0, now: T0 };
        assert_eq!(quota_due(&retry, || false), QuotaDue::No);
        assert_eq!(quota_due(&QuotaClock { retry: T0, ..retry }, || false), QuotaDue::Yes);
    }

    #[test]
    fn quota_due_reads_24_times_a_day_when_idle_and_288_when_busy() {
        let run = |hidden: bool, used: bool| {
            let (mut ask, mut at, mut n) = (T0, T0, 0);
            let mut now = T0;
            for _ in 0..8640 {
                now += 10_000;
                let c = QuotaClock { now, ask, at, retry: 0, hidden, resets: &[], reset_asked: 0 };
                if quota_due(&c, || used) != QuotaDue::No {
                    n += 1;
                    ask = now;
                    at = now;
                }
            }
            n
        };
        assert_eq!(run(false, false), 24);
        assert_eq!(run(true, false), 0);
        assert_eq!(run(false, true), 288);
        assert_eq!(run(true, true), 96);
    }

    use super::*;
    use crate::live::test_support::*;

    fn quota_json(used: f64, reset: &str) -> Value {
        json!({ "groups": [{ "displayName": "Gemini", "buckets": [
            { "window": "weekly", "remainingFraction": 1.0 - used, "resetTime": reset }
        ] }] })
    }

    fn status(email: &str, tier: Value) -> Value {
        json!({ "userStatus": { "email": email, "userTier": tier } })
    }

    fn poll(e: &mut Engine, status: Value, due: bool, fresh: Result<Value, String>) -> Vec<Value> {
        let mut requests = Vec::new();
        let update = QuotaUpdate::fetch(Some(e.account.clone()), due, |method, body| match method {
            "GetUserStatus" => Ok(status.clone()),
            "RetrieveUserQuotaSummary" => {
                requests.push(body.clone());
                fresh.clone()
            }
            _ => unreachable!(),
        });
        e.apply_quota_update(update);
        requests
    }

    #[test]
    fn an_account_switch_drops_the_previous_accounts_quota_and_reads_again() {
        let mut e = engine();
        let pro = json!({ "id": "pro", "name": "Pro" });
        let initial = quota_json(0.5, "2099-01-01T00:00:00Z");
        let first = poll(&mut e, status("a@example.com", pro.clone()), true, Ok(initial.clone()));
        assert_eq!(first, [json!({})]);
        assert!(poll(&mut e, status("A@example.com", pro.clone()), false, Err("unexpected".into())).is_empty());
        assert_eq!(e.quota, initial);
        assert!(!e.plan_quota(now_ms()));
        let switched = poll(&mut e, status("b@example.com", pro), false, Err("offline".into()));
        assert_eq!(switched, [json!({ "forceRefresh": true })]);
        assert_eq!(e.quota_at_ms, 0);
        assert!(e.quota_bucket_samples().is_empty(), "nothing of a@ can be filed under b@");
        assert!(e.plan_quota(e.quota_retry_ms));
    }

    #[test]
    fn plan_changes_refresh_once_even_when_hidden_or_already_due() {
        let mut e = engine();
        e.windows_hidden = true;
        let pro = status("a@example.com", json!({ "id": "pro", "name": "Pro" }));
        let ultra = status("a@example.com", json!({ "id": "ultra", "name": "Ultra" }));
        let reading = |used| Ok(quota_json(used, "2099-01-01T00:00:00Z"));
        poll(&mut e, pro.clone(), true, reading(0.75));
        let key = e.account.as_ref().unwrap().key.clone();
        assert!(!e.plan_quota(now_ms()));
        for (status, due, used) in [(ultra, false, 0.25), (pro, true, 0.75)] {
            let requests = poll(&mut e, status, due, reading(used));
            assert_eq!(requests, [json!({ "forceRefresh": true })]);
            assert_eq!(e.account.as_ref().unwrap().key, key);
            assert_eq!(e.quota_bucket_samples()[0].used, used);
            assert!(!e.plan_quota(now_ms()));
        }
    }

    #[test]
    fn partial_status_and_credits_keep_the_last_confirmed_plan() {
        let mut e = engine();
        let same = |tier| status("a@example.com", tier);
        let initial = quota_json(0.5, "2099-01-01T00:00:00Z");
        let pro = same(json!({ "id": " pro ", "name": "  ", "description": " Pro " }));
        poll(&mut e, pro, true, Ok(initial.clone()));
        for status in [
            same(json!({ "id": "pro", "name": "Pro", "availableCredits": [{ "creditAmount": 50 }] })),
            same(json!({ "id": "ultra" })),
            same(json!({ "name": "Ultra" })),
            json!({ "userStatus": { "email": "a@example.com" } }),
            json!({}),
        ] {
            assert!(poll(&mut e, status, false, Err("unexpected".into())).is_empty());
            assert_eq!(e.account.as_ref().unwrap().tier, "Pro");
            assert_eq!(e.quota, initial);
        }
        // A different id alone is enough, as is a new label for the same id.
        for name in ["Pro", "Ultra"] {
            let next = same(json!({ "id": "other", "name": name }));
            let requests = poll(&mut e, next, false, Ok(quota_json(0.25, "2099-01-01T00:00:00Z")));
            assert_eq!(requests, [json!({ "forceRefresh": true })]);
        }
    }

    #[test]
    fn a_reading_still_showing_a_past_reset_is_read_again_shortly() {
        let mut e = engine();
        let now = now_ms();
        e.apply_quota(quota_json(0.93, "2001-01-01T00:00:00Z"));
        e.quota_read(now);
        assert_eq!(e.quota_retry_ms, now + QUOTA_STALE_RETRY_MS);
        for _ in 0..QUOTA_RETRIES {
            e.quota_read(now);
        }
        assert!(e.quota_retries <= QUOTA_RETRIES, "bounded");
        let mut fresh = engine();
        fresh.apply_quota(quota_json(0.0, "2099-01-01T00:00:00Z"));
        fresh.quota_read(now);
        assert_eq!(fresh.quota_retry_ms, 0);
    }

    #[test]
    fn quota_reads_resume_after_the_clock_moves_back() {
        let mut e = engine();
        let now = now_ms();
        e.apply_quota(quota_json(0.1, "2099-01-01T00:00:00Z"));
        // Read two hours "in the future", then the clock was set back.
        e.quota_at_ms = now + 2 * 3_600_000;
        e.quota_ask_ms = now + 2 * 3_600_000;
        e.quota_use_gen = model_use_gen().wrapping_sub(1);
        assert!(!e.plan_quota(now));
        assert!(e.plan_quota(now + QUOTA_BUSY_MS), "five minutes later, not two hours");
    }

    /// Merges fetched conversations, keeping every conversation so eviction stays out of the way.
    fn apply(e: &mut Engine, convs: Vec<(ConvReq, Result<ConvData, String>)>) {
        let keep = e.convs.keys().cloned().chain(convs.iter().map(|(r, _)| r.id().to_string())).collect();
        e.apply_convs(ConvFetched {
            convs,
            subs: Vec::new(),
            transcripts: Vec::new(),
            step_times: Vec::new(),
            git: Vec::new(),
            keep: Some(keep),
        });
    }

    #[test]
    fn language_server_records_fetched_against_an_older_length_are_dropped() {
        let mut e = engine();
        let a = uuid(1);
        e.ls_loaded.insert(a.clone());
        let first = e.conv_req(&a);
        apply(&mut e, vec![(first, ls_page(&[record(10), record(20)]))]);
        assert_eq!(e.convs[&a].calls.len(), 2);

        // Two fetches planned from the same state (e.g. the panel and the engine loop).
        let (r1, r2) = (e.conv_req(&a), e.conv_req(&a));
        assert!(matches!(r1, ConvReq::Ls { offset: 1, len: 2, .. }));
        apply(&mut e, vec![(r1, ls_page(&[record(20), record(30)]))]);
        let rev = e.convs[&a].rev;
        apply(&mut e, vec![(r2, ls_page(&[record(20), record(99)]))]);
        let c = &e.convs[&a];
        assert_eq!(c.calls.iter().map(|c| c.tokens.input).collect::<Vec<_>>(), vec![10, 20, 30]);
        assert_eq!(c.rev, rev, "the stale page must not touch the conversation");
    }

    #[test]
    fn database_result_is_dropped_once_the_language_server_has_the_conversation() {
        let mut e = engine();
        let a = uuid(1);
        let req = e.conv_req(&a);
        assert!(matches!(req, ConvReq::Db { have: None, .. }));
        // The language_server loads the conversation while its database is being read.
        e.ls_loaded.insert(a.clone());
        let db = ConvData::Db(Some((
            DbSig { mtime_ms: 1, len: 1 },
            vec![LiveCall::default()],
            Box::new(Summary { step_count: 3, ..Default::default() }),
        )));
        apply(&mut e, vec![(req, Ok(db))]);
        assert!(!e.convs.contains_key(&a));

        let plan = e.plan_convs(&HashSet::from([a.clone()]));
        assert!(matches!(plan.convs.as_slice(), [ConvReq::Ls { .. }]));
    }

    #[test]
    fn database_reads_per_tick_are_capped_and_on_screen_conversations_go_first() {
        let mut e = engine();
        // Tomorrow is "today or later" even if local midnight passes while the test runs.
        let now = LocalDay::today().next().start_ms();
        for n in 0..DB_LOADS_PER_TICK + 6 {
            e.disk.insert(uuid(n), now);
        }
        for n in 100..103 {
            e.ls_loaded.insert(uuid(n));
            e.summaries.insert(uuid(n), Summary { modified_ms: now, ..Default::default() });
        }
        let on_screen = uuid(DB_LOADS_PER_TICK + 5); // sorts after every other database read
        let plan = e.plan_convs(&HashSet::from([on_screen.clone()]));
        let db: Vec<&str> = plan.convs.iter().filter(|r| matches!(r, ConvReq::Db { .. })).map(ConvReq::id).collect();
        assert_eq!(db.len(), DB_LOADS_PER_TICK);
        assert_eq!(db[0], on_screen);
        assert_eq!(plan.convs.iter().filter(|r| matches!(r, ConvReq::Ls { .. })).count(), 3, "no cap on RPCs");
    }

    #[test]
    fn transcript_subagent_hints_are_probed_once() {
        let mut e = engine();
        let (root, on_disk, missing) = (uuid(1), uuid(2), uuid(3));
        let mut t = Transcript::default();
        t.subagent_hints.extend([on_disk.clone(), missing.clone()]);
        e.convs.insert(root.clone(), Conv { loaded_once: true, transcript: Some(t), ..Default::default() });
        e.disk.insert(on_disk.clone(), 1); // an old subagent: not wanted for today's cost

        let interest = HashSet::from([root.clone()]);
        let ids = |p: &ConvPlan| p.convs.iter().map(|r| r.id().to_string()).collect::<Vec<_>>();
        let first = e.plan_convs(&interest);
        assert!(ids(&first).contains(&on_disk));
        assert!(!ids(&first).contains(&missing), "not on disk: nothing to read");
        let second = e.plan_convs(&interest);
        assert!(!ids(&second).contains(&on_disk));
        // It appears in the next `brain/` scan.
        e.disk.insert(missing.clone(), 1);
        assert!(ids(&e.plan_convs(&interest)).contains(&missing));
    }

    #[test]
    fn eviction_keeps_wanted_conversations_and_drops_idle_ones() {
        let mut e = engine();
        // Evict "later" rather than fetch "earlier": on Windows an `Instant` cannot predate boot.
        let fetched = Instant::now();
        let later = fetched + EVICT_IDLE + Duration::from_secs(60);
        let (kept, idle, recent) = (uuid(1), uuid(2), uuid(3));
        for (id, at) in [(&kept, fetched), (&idle, fetched), (&recent, later)] {
            e.convs.insert(id.clone(), Conv { fetched_at: Some(at), ..Default::default() });
            e.summaries.insert(id.clone(), Summary::default());
        }
        e.evict(&HashSet::from([kept.clone()]), later);
        assert!(e.convs.contains_key(&kept) && e.convs.contains_key(&recent));
        assert!(!e.convs.contains_key(&idle));
        assert!(!e.summaries.contains_key(&idle), "summaries go with their conversation");
    }

    fn db_conv(root: Option<&str>) -> Result<ConvData, String> {
        let summary = Summary { root: root.map(str::to_string), step_count: 1, ..Default::default() };
        Ok(ConvData::Db(Some((DbSig { mtime_ms: 1, len: 1 }, Vec::new(), Box::new(summary)))))
    }

    fn panel_round(
        e: &mut Engine,
        id: &str,
        tried: &mut HashSet<String>,
        data: impl Fn(&str) -> Result<ConvData, String>,
    ) -> Vec<String> {
        let Some(plan) = e.plan_load(id, tried) else { return Vec::new() };
        let ids: Vec<String> = plan.convs.iter().map(|r| r.id().to_string()).collect();
        let convs = plan.convs.into_iter().map(|r| (r.clone(), data(r.id()))).collect();
        let stale = e.apply_convs(ConvFetched {
            convs,
            subs: Vec::new(),
            transcripts: Vec::new(),
            step_times: Vec::new(),
            git: Vec::new(),
            keep: plan.keep,
        });
        for id in stale {
            tried.remove(&id);
        }
        ids
    }

    #[test]
    fn panel_load_follows_a_subagent_to_its_root_then_stops() {
        let mut e = engine();
        let (sub, root, sibling) = (uuid(1), uuid(2), uuid(3));
        // The sibling is known from the language_server's summaries but its records are not loaded.
        e.summaries.insert(sibling.clone(), Summary { root: Some(root.clone()), ..Default::default() });
        let data = |id: &str| db_conv((id != root).then_some(root.as_str()));
        let mut tried = HashSet::new();

        // Round 1: only the subagent is known; its database names the root.
        assert_eq!(panel_round(&mut e, &sub, &mut tried, data), vec![sub.clone()]);
        // Round 2: the root's tree, minus what is loaded.
        let mut second = panel_round(&mut e, &sub, &mut tried, data);
        second.sort();
        assert_eq!(second, vec![root.clone(), sibling.clone()]);
        assert!(e.plan_load(&sub, &mut HashSet::new()).is_none(), "everything loaded: nothing to plan");
    }

    #[test]
    fn panel_load_neither_evicts_nor_reports_errors_and_backs_off_failures() {
        let mut e = engine();
        let (idle, missing) = (uuid(1), uuid(2));
        // Never fetched and not kept: an engine-loop merge would evict it right away.
        e.convs.insert(idle.clone(), Conv::default());
        assert!(e.evict_at.is_none());

        let planned = panel_round(&mut e, &missing, &mut HashSet::new(), |_| Err("no database".to_string()));
        assert_eq!(planned, vec![missing.clone()]);
        assert!(e.convs.contains_key(&idle), "a panel load only adds conversations");
        // The engine loop's next merge reports its own tick's errors; the panel's must not be among them.
        apply(&mut e, Vec::new());
        assert!(e.last_error.is_none(), "panel load errors do not reach the bar");
        assert!(e.plan_load(&missing, &mut HashSet::new()).is_none(), "a failed read waits for FAIL_BACKOFF");

        // Once the language_server has it, it is read from there without waiting.
        e.apply_summaries(&json!({ "trajectorySummaries": { missing.clone(): {} } }));
        let plan = e.plan_load(&missing, &mut HashSet::new()).expect("planned");
        assert!(matches!(plan.convs.as_slice(), [ConvReq::Ls { .. }]));
    }

    #[test]
    fn panel_load_tries_a_failing_read_once_per_request() {
        let mut e = engine();
        let a = uuid(1);
        e.ls_loaded.insert(a.clone());
        let mut tried = HashSet::new();
        let fail = |_: &str| Err("timed out".to_string());
        assert_eq!(panel_round(&mut e, &a, &mut tried, fail), vec![a.clone()]);
        assert!(e.plan_load(&a, &mut tried).is_none(), "the same request does not ask again");
        assert!(e.plan_load(&a, &mut HashSet::new()).is_some(), "the next request does");
    }

    #[test]
    fn panel_load_rereads_from_the_language_server_a_database_read_it_loaded_meanwhile() {
        let mut e = engine();
        let a = uuid(1);
        let mut tried = HashSet::new();
        let plan = e.plan_load(&a, &mut tried).expect("planned");
        assert!(matches!(plan.convs.as_slice(), [ConvReq::Db { .. }]));
        // While the database is read, the engine loop's summaries say the language_server has it.
        e.ls_loaded.insert(a.clone());
        let convs = plan.convs.into_iter().map(|r| (r, db_conv(None))).collect();
        let stale = e.apply_convs(ConvFetched {
            convs,
            subs: Vec::new(),
            transcripts: Vec::new(),
            step_times: Vec::new(),
            git: Vec::new(),
            keep: plan.keep,
        });
        assert_eq!(stale, vec![a.clone()]);
        assert!(!e.convs.contains_key(&a));
        for id in stale {
            tried.remove(&id);
        }
        let plan = e.plan_load(&a, &mut tried).expect("planned again in the same request");
        assert!(matches!(plan.convs.as_slice(), [ConvReq::Ls { .. }]));
    }

    #[test]
    fn panel_load_reads_transcript_hints_within_the_database_budget() {
        let mut e = engine();
        let root = uuid(1);
        let hint = uuid(500);
        for n in 0..DB_LOADS_PER_TICK + 6 {
            e.summaries.insert(uuid(100 + n), Summary { root: Some(root.clone()), ..Default::default() });
        }
        let plan = e.plan_load(&root, &mut HashSet::new()).expect("planned");
        assert_eq!(plan.convs.len(), DB_LOADS_PER_TICK, "root and tree members share one budget");

        let mut e = engine();
        let mut t = Transcript::default();
        t.subagent_hints.insert(hint.clone());
        e.convs.insert(root.clone(), Conv { loaded_once: true, transcript: Some(t), ..Default::default() });
        e.disk.insert(hint.clone(), 1);
        let ids: Vec<String> = e
            .plan_load(&root, &mut HashSet::new())
            .expect("planned")
            .convs
            .iter()
            .map(|r| r.id().to_string())
            .collect();
        assert_eq!(ids, vec![hint]);
    }

    #[test]
    fn a_database_read_planned_before_another_merge_is_stale() {
        let mut e = engine();
        let a = uuid(1);
        let (older, newer) = (e.conv_req(&a), e.conv_req(&a));
        let read = |len| {
            Ok(ConvData::Db(Some((
                DbSig { mtime_ms: len as i64, len },
                vec![LiveCall::default(); len as usize],
                Box::default(),
            ))))
        };
        apply(&mut e, vec![(newer, read(3))]);
        apply(&mut e, vec![(older, read(2))]);
        assert_eq!(e.convs[&a].calls.len(), 3, "the read merged second was planned before the first");
    }

    #[test]
    fn records_are_current_to_the_steps_seen_when_planned() {
        let mut e = engine();
        let a = uuid(1);
        e.ls_loaded.insert(a.clone());
        e.summaries.insert(a.clone(), Summary { step_count: 5, ..Default::default() });
        let req = e.conv_req(&a);
        // The engine loop refreshes the summary while this read is in flight.
        e.summaries.get_mut(&a).unwrap().step_count = 7;
        apply(&mut e, vec![(req, ls_page(&[record(10)]))]);
        assert_eq!(e.convs[&a].loaded_steps, 5);
        let plan = e.plan_convs(&HashSet::from([a.clone()]));
        assert!(plan.convs.iter().any(|r| r.id() == a), "steps changed since the read: read again");
    }

    #[test]
    fn a_failed_database_read_does_not_hold_back_the_language_server_read() {
        let mut e = engine();
        let a = uuid(1);
        let interest = HashSet::from([a.clone()]);
        let req = e.conv_req(&a);
        apply(&mut e, vec![(req, Err("no database yet".to_string()))]);
        assert!(e.plan_convs(&interest).convs.is_empty(), "the database read backs off");
        e.apply_summaries(&json!({ "trajectorySummaries": { a.clone(): {} } }));
        assert!(matches!(e.plan_convs(&interest).convs.as_slice(), [ConvReq::Ls { .. }]));
    }

    #[test]
    fn transcripts_are_read_with_their_conversations_and_late_ones_resynced() {
        let mut e = engine();
        let call = |input: u64, dated: bool, label: Option<&str>| LiveCall {
            call: Call { tokens: Tokens { input, ..Default::default() }, ..Default::default() },
            dated,
            label: label.map(str::to_string),
            ..Default::default()
        };
        let now = Some(Instant::now());
        let (fetched, late, labeled, no_usage, old, undated) = (uuid(1), uuid(2), uuid(3), uuid(4), uuid(5), uuid(6));
        // Fetched (not loaded yet) and late at once: read once.
        e.ls_loaded.insert(fetched.clone());
        e.convs
            .insert(fetched.clone(), Conv { changed_at: now, calls: vec![call(1, false, None)], ..Default::default() });
        e.convs.insert(
            late.clone(),
            Conv { loaded_once: true, changed_at: now, calls: vec![call(1, true, None)], ..Default::default() },
        );
        e.convs.insert(
            undated.clone(),
            Conv {
                loaded_once: true,
                changed_at: now,
                calls: vec![call(1, false, Some("Read"))],
                ..Default::default()
            },
        );
        let settled = [(&labeled, call(1, true, Some("Read"))), (&no_usage, call(0, false, None))];
        for (id, c) in settled {
            e.convs
                .insert(id.clone(), Conv { loaded_once: true, changed_at: now, calls: vec![c], ..Default::default() });
        }
        // Changed longer ago than RESYNC_WINDOW (not representable on Windows shortly after boot).
        if let Some(t) = Instant::now().checked_sub(RESYNC_WINDOW + Duration::from_secs(1)) {
            e.convs.insert(
                old.clone(),
                Conv {
                    loaded_once: true,
                    changed_at: Some(t),
                    calls: vec![call(1, false, None)],
                    ..Default::default()
                },
            );
        }
        let plan = e.plan_convs(&HashSet::from([fetched.clone()]));
        let ids: Vec<&str> = plan.transcripts.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, vec![fetched.as_str(), late.as_str(), undated.as_str()]);

        let mut tried = HashSet::new();
        let panel = e.plan_load(&uuid(9), &mut tried).expect("planned");
        assert_eq!(panel.transcripts.len(), 1, "a panel load reads only what it loads");
    }

    /// A throwaway app-data directory for tests that read real transcript files.
    struct TempData(PathBuf);

    impl TempData {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("agy-engine-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn write(&self, id: &str, steps: &[u64]) {
            let path = crate::transcript::transcript_path(&self.0, id);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text: String = steps
                .iter()
                .map(|n| {
                    format!("{}\n", json!({ "step_index": n, "type": "PLANNER_RESPONSE", "created_at": step_at(*n) }))
                })
                .collect();
            std::fs::write(path, text).unwrap();
        }
    }

    impl Drop for TempData {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn step_at(n: u64) -> String {
        format!("2026-11-27T0{n}:00:00Z")
    }

    fn record_for(step: u64) -> Value {
        json!({ "chatModel": { "responseModel": "m", "usage": { "inputTokens": 1 } }, "stepIndices": [step] })
    }

    /// One engine-loop round for `id` as `plan_convs` builds it: records, then the planned transcript read.
    fn round(e: &mut Engine, id: &str, records: &[Value]) {
        let req = e.conv_req(id);
        let transcripts = e
            .plan_transcripts(std::slice::from_ref(&req), false)
            .into_iter()
            .map(|(id, at)| {
                let chunk = crate::transcript::read_since(&e.app_data, &id, at);
                (id, chunk)
            })
            .collect();
        let keep = Some(HashSet::from([id.to_string()]));
        e.apply_convs(ConvFetched {
            convs: vec![(req, ls_page(records))],
            subs: Vec::new(),
            transcripts,
            step_times: Vec::new(),
            git: Vec::new(),
            keep,
        });
    }

    #[test]
    fn a_changed_conversation_is_dated_from_its_transcript() {
        let data = TempData::new("dating");
        let mut e = engine();
        e.app_data = data.0.clone();
        let a = uuid(1);
        e.ls_loaded.insert(a.clone());
        let dated_at = |e: &Engine, i: usize| {
            let c = &e.convs[&a].calls[i];
            (c.dated, c.at_ms, c.label.clone())
        };
        let expect = |n: u64| (true, parse_ts(&step_at(n)).unwrap(), Some("Final reply".to_string()));

        data.write(&a, &[1, 2]);
        round(&mut e, &a, &[record_for(1)]);
        assert_eq!(dated_at(&e, 0), expect(1));

        // A new record for a step already read: nothing new in the transcript, still dated.
        round(&mut e, &a, &[record_for(1), record_for(2)]);
        assert_eq!(dated_at(&e, 1), expect(2));

        // New lines are read from where the last read ended.
        data.write(&a, &[1, 2, 3]);
        round(&mut e, &a, &[record_for(2), record_for(3)]);
        assert_eq!(dated_at(&e, 2), expect(3));
    }

    #[test]
    fn fetch_reads_planned_transcripts_but_not_for_records_that_failed_first() {
        let data = TempData::new("fetch");
        let (a, b) = (uuid(1), uuid(2));
        data.write(&a, &[1]);
        data.write(&b, &[1]);
        let plan = ConvPlan {
            ls: LsClient::new("127.0.0.1:9", "", false),
            app_data: data.0.clone(),
            // No database for `b`: its records fail without any RPC.
            convs: vec![ConvReq::Db { id: b.clone(), have: None }],
            subs: Vec::new(),
            transcripts: vec![(a.clone(), ReadPos::default()), (b.clone(), ReadPos::default())],
            step_times: Vec::new(),
            git: Vec::new(),
            keep: None,
        };
        let fetched = plan.fetch();
        let ids: Vec<&str> = fetched.transcripts.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, vec![a.as_str()]);
        let (_, chunk) = fetched.transcripts.into_iter().next().unwrap();
        let mut t = Transcript::default();
        assert_eq!(t.apply(chunk), Some(true));
        assert!(t.steps.contains_key(&1));
    }

    #[test]
    fn engine_status_scan_uses_incremental_plans_and_shares_cow_indexes() {
        let data = TempData::new("status-incr");
        let a = uuid(1);
        data.write(&a, &[1]);
        let ann_dir = data.0.join("annotations");
        std::fs::create_dir_all(&ann_dir).unwrap();
        std::fs::write(ann_dir.join(format!("{a}.pbtxt")), "title: \"First\"\nlast_user_view_time: { seconds: 100 }\n")
            .unwrap();

        let mut e = engine();
        e.app_data = data.0.clone();
        // Suppress LS RPCs so `plan_status().fetch()` exercises only disk + annotations scans.
        let now = Instant::now();
        e.summaries_at = Some(now);
        e.quota_ask_ms = now_ms();
        e.user_status_at = Some(now);

        let p1 = e.plan_status();
        assert!(matches!(p1.disk, Some(BrainScanPlan::Full)));
        assert!(matches!(p1.annotations, Some(AnnotationsScanPlan::Full { .. })));
        e.apply_status(p1.fetch());
        assert!(e.disk.contains_key(&a));
        assert_eq!(e.annotations[&a].1.title, "First");
        assert_eq!(e.annotations_recent, vec![a.clone()]);

        // Next refresh after settling: incremental plans run without `read_dir` and keep CoW `Arc`s shared.
        e.disk_stamp.force_settled();
        e.annotations_stamp.force_settled();
        e.disk_at = None;
        e.annotations_at = None;
        let prev_disk_ids = Arc::clone(&e.disk_ids);
        let prev_ann_mtimes = Arc::clone(&e.annotation_mtimes);

        let p2 = e.plan_status();
        assert!(matches!(p2.disk, Some(BrainScanPlan::Incremental { .. })));
        assert!(matches!(p2.annotations, Some(AnnotationsScanPlan::Incremental { .. })));
        let f2 = p2.fetch();
        assert!(!f2.disk.as_ref().unwrap().dir_read);
        assert!(!f2.annotations.as_ref().unwrap().dir_read);
        e.apply_status(f2);
        assert!(Arc::ptr_eq(&prev_disk_ids, &e.disk_ids));
        assert!(Arc::ptr_eq(&prev_ann_mtimes, &e.annotation_mtimes));
    }
}
