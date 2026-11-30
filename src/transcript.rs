//! Local files that the language_server API doesn't expose:
//! - `brain/<id>/.system_generated/logs/transcript.jsonl`: per-step `created_at` (to date model calls)
//!   and the tool calls each planner step made (to label a turn). Read incrementally from a byte offset.
//! - `annotations/<id>.pbtxt`: the conversation title and when the user last looked at it.

use crate::convdb::{DirStamp, mtime_ms};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug, Default)]
pub struct StepMarkers {
    pub user: HashSet<u64>,
    pub ckpt: HashSet<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct StepInfo {
    pub at_ms: i64,
    /// Set only on planner steps: what the model did with this response.
    pub label: Option<String>,
}

/// The part of a conversation's transcript read so far. Reading happens without it (see
/// [`read_since`]), so the engine can read with its lock released and merge the result after.
#[derive(Default)]
pub struct Transcript {
    pos: ReadPos,
    mtime_ms: i64,
    pub steps: HashMap<u64, StepInfo>,
    pub markers: StepMarkers,
    /// Candidate subagent conversation ids seen in this transcript (used only as load hints;
    /// actual parent-child ownership still comes from `GetAllCascadeTrajectories`).
    pub subagent_hints: HashSet<String>,
}

/// Where a read starts: the byte offset, and how many reads were merged before it. A read is
/// merged only if nothing else was merged since it started (comparing offsets alone would accept
/// a read that started before a rewrite reset the offset back to where it was).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadPos {
    offset: u64,
    merged: u64,
}

impl ReadPos {
    pub fn offset(&self) -> u64 {
        self.offset
    }
}

/// Lines appended to a transcript after a byte offset, read by [`read_since`].
#[derive(Debug, Default)]
pub struct TranscriptChunk {
    /// Where the read started, as passed to [`read_since`].
    at: ReadPos,
    /// The file was rewritten (shorter than `from`), so this was parsed from the start.
    reset: bool,
    /// Offset after the last complete line read.
    end: u64,
    steps: HashMap<u64, StepInfo>,
    markers: StepMarkers,
    subagent_hints: HashSet<String>,
    /// Modification time of the file when read (0 if missing).
    mtime_ms: i64,
}

/// `brain/<id>/.system_generated/logs`: the conversation's transcripts.
fn logs_dir(app_data: &Path, id: &str) -> PathBuf {
    app_data.join("brain").join(id).join(".system_generated").join("logs")
}

pub fn transcript_path(app_data: &Path, id: &str) -> PathBuf {
    logs_dir(app_data, id).join("transcript.jsonl")
}

/// Reads the complete lines appended to `id`'s transcript after `at` (a partially written last
/// line is left for the next read).
pub fn read_since(app_data: &Path, id: &str, at: ReadPos) -> TranscriptChunk {
    let from = at.offset;
    let mut chunk = TranscriptChunk { at, end: from, ..Default::default() };
    let Ok(mut f) = File::open(transcript_path(app_data, id)) else { return chunk };
    let Ok(md) = f.metadata() else { return chunk };
    chunk.mtime_ms = mtime_ms(&md);
    let len = md.len();
    let start = if len < from {
        chunk.reset = true;
        chunk.end = 0;
        0
    } else {
        from
    };
    if len == start || f.seek(SeekFrom::Start(start)).is_err() {
        return chunk;
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    if f.read_to_end(&mut buf).is_err() {
        return chunk;
    }
    let Some(end) = buf.iter().rposition(|&b| b == b'\n') else { return chunk };
    for line in buf[..end].split(|&b| b == b'\n') {
        let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
        let Some(idx) = v["step_index"].as_u64() else { continue };
        let kind = v["type"].as_str().unwrap_or("");
        if kind == "USER_INPUT" {
            chunk.markers.user.insert(idx);
        } else if kind == "CHECKPOINT" {
            chunk.markers.ckpt.insert(idx);
        }
        let at_ms = v["created_at"].as_str().and_then(crate::live::parse_ts).unwrap_or(0);
        let label = (kind == "PLANNER_RESPONSE").then(|| {
            v["tool_calls"]
                .as_array()
                .and_then(|tcs| tcs.last())
                .map(describe_tool_call)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Final reply".into())
        });
        extract_subagent_hints(&v, &mut chunk.subagent_hints);
        chunk.steps.insert(idx, StepInfo { at_ms, label });
    }
    chunk.end = start + end as u64 + 1;
    chunk
}

impl Transcript {
    /// Where the next [`read_since`] should start.
    pub fn position(&self) -> ReadPos {
        self.pos
    }

    /// The file's modification time at the last merged read.
    pub fn mtime_ms(&self) -> i64 {
        self.mtime_ms
    }

    /// Merges a chunk read from [`Transcript::position`]. Returns `None`, merging nothing, if
    /// another chunk was merged since that read was started (the read is stale); otherwise
    /// whether any new line was parsed.
    pub fn apply(&mut self, chunk: TranscriptChunk) -> Option<bool> {
        if chunk.at != self.pos {
            return None;
        }
        self.mtime_ms = chunk.mtime_ms;
        let mut offset = self.pos.offset;
        if chunk.reset {
            offset = 0;
            self.steps.clear();
            self.markers.user.clear();
            self.markers.ckpt.clear();
            self.subagent_hints.clear();
        }
        let parsed_new = chunk.end != offset;
        self.steps.extend(chunk.steps);
        self.markers.user.extend(chunk.markers.user);
        self.markers.ckpt.extend(chunk.markers.ckpt);
        self.subagent_hints.extend(chunk.subagent_hints);
        self.pos = ReadPos { offset: chunk.end, merged: self.pos.merged + 1 };
        Some(parsed_new)
    }
}

/// Scans `brain/<id>/.system_generated/logs/transcript.jsonl` for `USER_INPUT` and `CHECKPOINT`
/// step indices (used for historical cache-miss attribution without loading the full transcript).
pub fn scan_step_markers(app_data: &Path, id: &str) -> Option<StepMarkers> {
    if !is_uuid(id) {
        return None;
    }
    let f = File::open(transcript_path(app_data, id)).ok()?;
    let mut out = StepMarkers::default();
    for line in BufReader::new(f).lines().map_while(Result::ok) {
        if !line.contains("USER_INPUT") && !line.contains("CHECKPOINT") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(idx) = v["step_index"].as_u64() else { continue };
        match v["type"].as_str() {
            Some("USER_INPUT") => {
                out.user.insert(idx);
            }
            Some("CHECKPOINT") => {
                out.ckpt.insert(idx);
            }
            _ => {}
        }
    }
    Some(out)
}

/// Reads the latest (plus compact history of all) compaction checkpoint continuation messages from
/// `brain/<id>/.system_generated/logs/transcript_full.jsonl` (falling back to `transcript.jsonl`).
pub fn read_checkpoint(app_data: &Path, conv_id: &str) -> Value {
    if !is_uuid(conv_id) {
        return json!({ "conv": conv_id, "err": "无效的对话 ID" });
    }
    let dir = logs_dir(app_data, conv_id);
    let mut chosen: Option<PathBuf> = None;
    let mut text = String::new();
    for name in ["transcript_full.jsonl", "transcript.jsonl"] {
        let p = dir.join(name);
        if let Ok(s) = fs::read_to_string(&p) {
            text = s;
            chosen = Some(p);
            break;
        }
    }
    let Some(log_path) = chosen else {
        return json!({ "conv": conv_id, "err": format!("这个对话没有日志文件（{}）", dir.display()) });
    };

    let mut checkpoints: Vec<Value> = Vec::new();
    for line in text.lines() {
        if !line.contains("CHECKPOINT") {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(line)
            && v["type"].as_str() == Some("CHECKPOINT")
        {
            checkpoints.push(v);
        }
    }
    if checkpoints.is_empty() {
        return json!({
            "conv": conv_id,
            "err": "这个对话的日志里还没有压缩记录（压缩刚发生时，日志可能晚几秒才写进去）"
        });
    }

    static REQ_LINE: OnceLock<Regex> = OnceLock::new();
    let req_re = REQ_LINE.get_or_init(|| Regex::new(r"(?m)^\d+\.\s").unwrap());

    let parse_entry = |o: &Value| -> (u64, i64, usize, usize, String) {
        let step = o["step_index"].as_u64().unwrap_or(0);
        let at = o["created_at"].as_str().and_then(crate::live::parse_ts).unwrap_or(0);
        let content = o["content"].as_str().unwrap_or("");
        let (before, summary) = match content.find("<summary>") {
            Some(a) => {
                let start = a + "<summary>".len();
                let end = content[start..].find("</summary>").map(|rel| start + rel).unwrap_or(content.len());
                (&content[..a], content[start..end].trim())
            }
            None => (content, ""),
        };
        let requests = req_re.find_iter(before).count();
        let artifacts = content.matches("[ARTIFACT: ").count();
        let clipped: String = summary.chars().take(80_000).collect();
        (step, at, requests, artifacts, clipped)
    };

    let history: Vec<Value> = checkpoints
        .iter()
        .enumerate()
        .map(|(idx, o)| {
            let (step, at, requests, artifacts, _) = parse_entry(o);
            json!({ "index": idx + 1, "step": step, "at": at, "requests": requests, "artifacts": artifacts })
        })
        .collect();
    let (step, at, requests, artifacts, summary) = parse_entry(checkpoints.last().unwrap());

    json!({
        "conv": conv_id,
        "n": checkpoints.len(),
        "step": step,
        "at": at,
        "requests": requests,
        "artifacts": artifacts,
        "summary": summary,
        "log": log_path.to_string_lossy(),
        "history": history,
    })
}

fn extract_subagent_hints(v: &Value, out: &mut HashSet<String>) {
    static CREATED_SUB: OnceLock<Regex> = OnceLock::new();
    static MSG_SENDER: OnceLock<Regex> = OnceLock::new();
    let Some(content) = v["content"].as_str() else { return };
    if v["type"] == "GENERIC"
        && let Some((_, rest)) = content.split_once("Created the following subagent:")
    {
        let re = CREATED_SUB.get_or_init(|| {
            Regex::new(r#""conversationId"\s*:\s*"([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})""#)
                .unwrap()
        });
        if let Some(id) = re.captures(rest).and_then(|c| c.get(1)) {
            out.insert(id.as_str().to_string());
        }
    } else if v["type"] == "SYSTEM_MESSAGE" && content.contains("sender=") {
        // Subagent messages use `sender=<uuid> ` (whereas background tasks use `sender=<uuid>/task-N`).
        let re = MSG_SENDER.get_or_init(|| {
            Regex::new(r"sender=([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})(?:\s|$)").unwrap()
        });
        for cap in re.captures_iter(content) {
            if let Some(id) = cap.get(1) {
                out.insert(id.as_str().to_string());
            }
        }
    }
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        serde_json::from_str::<String>(t).unwrap_or_else(|_| t[1..t.len() - 1].to_string())
    } else {
        t.to_string()
    }
}

fn describe_tool_call(tc: &Value) -> String {
    let name = tc["name"].as_str().unwrap_or("");
    if name.is_empty() {
        return String::new();
    }
    if let Some(args) = tc["args"].as_object() {
        for key in ["toolSummary", "Description", "Role"] {
            if let Some(v) = args.get(key).and_then(Value::as_str) {
                let u = unquote(v);
                if !u.is_empty() {
                    return u.chars().take(48).collect();
                }
            }
        }
        for key in ["Path", "TargetFile"] {
            if let Some(v) = args.get(key).and_then(Value::as_str) {
                let u = unquote(v);
                if let Some(fname) = Path::new(&u).file_name().and_then(|f| f.to_str()) {
                    return format!("{name} {fname}");
                }
            }
        }
    }
    name.to_string()
}

pub(crate) fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Conversations on disk with their transcript mtime. After Antigravity restarts, the
/// language_server only lists conversations it has loaded, so this is how older ones are found;
/// querying a conversation's metadata loads it.
pub fn scan_brain(app_data: &Path) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    let Ok(rd) = fs::read_dir(app_data.join("brain")) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !is_uuid(&name) {
            continue;
        }
        let mtime = fs::metadata(transcript_path(app_data, &name)).map(|m| mtime_ms(&m)).unwrap_or(0);
        out.insert(name, mtime);
    }
    out
}

/// Off-lock scan plan for `<app_data>/brain/`.
pub(crate) enum BrainScanPlan {
    /// Full `read_dir` + `stat(transcript.jsonl)` on every UUID directory.
    Full,
    /// Checks `brain/` dir mtime; skips `read_dir` if unchanged and settled, otherwise discovers
    /// added/removed UUID directories and only `stat`s newly added + `hot` directories.
    Incremental { prev_stamp: DirStamp, known: Arc<HashSet<String>>, hot: Vec<String> },
}

/// Result of executing a [`BrainScanPlan`] off-lock, merged into `Engine` under lock.
pub(crate) struct BrainScanResult {
    pub stamp: DirStamp,
    pub full: bool,
    pub updated: HashMap<String, i64>,
    pub removed: Vec<String>,
    /// Newly added UUID directories whose `transcript.jsonl` did not exist yet (`mtime == 0`).
    pub pending_new: Vec<String>,
    #[cfg(test)]
    pub dir_read: bool,
    #[cfg(test)]
    pub stat_count: usize,
}

pub(crate) fn scan_brain_plan(app_data: &Path, plan: BrainScanPlan) -> BrainScanResult {
    let brain_dir = app_data.join("brain");
    match plan {
        BrainScanPlan::Full => {
            let stamp = DirStamp::capture(&brain_dir);
            let updated = scan_brain(app_data);
            #[cfg(test)]
            let stat_count = updated.len();
            BrainScanResult {
                stamp,
                full: true,
                updated,
                removed: Vec::new(),
                pending_new: Vec::new(),
                #[cfg(test)]
                dir_read: true,
                #[cfg(test)]
                stat_count,
            }
        }
        BrainScanPlan::Incremental { prev_stamp, known, hot } => {
            if prev_stamp.is_unchanged(&brain_dir) {
                let mut updated = HashMap::new();
                #[cfg(test)]
                let mut stat_count = 0usize;
                for id in hot {
                    #[cfg(test)]
                    {
                        stat_count += 1;
                    }
                    match fs::metadata(transcript_path(app_data, &id)) {
                        Ok(m) => {
                            updated.insert(id, mtime_ms(&m));
                        }
                        Err(_) if known.contains(&id) => {
                            updated.insert(id, 0);
                        }
                        Err(_) => {}
                    }
                }
                return BrainScanResult {
                    stamp: prev_stamp,
                    full: false,
                    updated,
                    removed: Vec::new(),
                    pending_new: Vec::new(),
                    #[cfg(test)]
                    dir_read: false,
                    #[cfg(test)]
                    stat_count,
                };
            }

            let stamp = DirStamp::capture(&brain_dir);
            let rd = match fs::read_dir(&brain_dir) {
                Ok(rd) => rd,
                Err(e) => {
                    let removed =
                        if e.kind() == ErrorKind::NotFound { known.iter().cloned().collect() } else { Vec::new() };
                    return BrainScanResult {
                        stamp,
                        full: false,
                        updated: HashMap::new(),
                        removed,
                        pending_new: Vec::new(),
                        #[cfg(test)]
                        dir_read: false,
                        #[cfg(test)]
                        stat_count: 0,
                    };
                }
            };
            let mut present = HashSet::new();
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if is_uuid(&name) {
                    present.insert(name);
                }
            }
            let removed: Vec<String> = known.iter().filter(|id| !present.contains(*id)).cloned().collect();
            let mut to_stat: HashSet<String> = present.iter().filter(|id| !known.contains(*id)).cloned().collect();
            for id in hot {
                if present.contains(&id) {
                    to_stat.insert(id);
                }
            }
            let mut updated = HashMap::with_capacity(to_stat.len());
            let mut pending_new = Vec::new();
            #[cfg(test)]
            let stat_count = to_stat.len();
            for id in to_stat {
                let is_new = !known.contains(&id);
                let mtime = fs::metadata(transcript_path(app_data, &id)).map(|m| mtime_ms(&m)).unwrap_or(0);
                if is_new && mtime == 0 {
                    pending_new.push(id.clone());
                }
                updated.insert(id, mtime);
            }
            BrainScanResult {
                stamp,
                full: false,
                updated,
                removed,
                pending_new,
                #[cfg(test)]
                dir_read: true,
                #[cfg(test)]
                stat_count,
            }
        }
    }
}

/// Off-lock scan plan for `<app_data>/annotations/*.pbtxt`.
pub(crate) enum AnnotationsScanPlan {
    /// Full `read_dir` over `annotations/`, re-reading only files whose mtime differs from `known`.
    Full { known: Arc<HashMap<String, i64>> },
    /// Checks `annotations/` dir mtime; skips `read_dir` when unchanged and settled (checking only
    /// `hot` IDs), otherwise performs a full `read_dir` delta against `known`.
    Incremental { prev_stamp: DirStamp, known: Arc<HashMap<String, i64>>, hot: Vec<String> },
}

/// Result of executing an [`AnnotationsScanPlan`] off-lock, merged into `Engine` under lock.
pub(crate) struct AnnotationsScanResult {
    pub stamp: DirStamp,
    pub full: bool,
    /// Only entries newly added or whose file mtime changed.
    pub updated: HashMap<String, (i64, Annotation)>,
    /// Entries removed from `annotations/`.
    pub removed: Vec<String>,
    #[cfg(test)]
    pub dir_read: bool,
    #[cfg(test)]
    pub files_read: usize,
}

fn entry_mtime_ms(entry: &fs::DirEntry, path: &Path) -> i64 {
    let meta = match entry.metadata() {
        Ok(m) if !m.file_type().is_symlink() => Ok(m),
        _ => fs::metadata(path),
    };
    meta.map(|m| mtime_ms(&m)).unwrap_or(0)
}

/// Scans `annotations/*.pbtxt` incrementally, returning only added/modified entries and removed
/// IDs so the engine never clones its full annotations map under lock.
pub(crate) fn scan_annotations_plan(app_data: &Path, plan: AnnotationsScanPlan) -> AnnotationsScanResult {
    let ann_dir = app_data.join("annotations");
    let known = match plan {
        AnnotationsScanPlan::Full { known } => known,
        AnnotationsScanPlan::Incremental { prev_stamp, known, hot } => {
            if prev_stamp.is_unchanged(&ann_dir) {
                let mut updated = HashMap::new();
                let mut removed = Vec::new();
                #[cfg(test)]
                let mut files_read = 0usize;
                for id in hot {
                    let path = ann_dir.join(format!("{id}.pbtxt"));
                    match fs::metadata(&path) {
                        Ok(m) => {
                            let mtime = mtime_ms(&m);
                            if known.get(&id) != Some(&mtime) {
                                let ann = read_annotation(app_data, &id).unwrap_or_default();
                                #[cfg(test)]
                                {
                                    files_read += 1;
                                }
                                updated.insert(id, (mtime, ann));
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::NotFound => {
                            if known.contains_key(&id) {
                                removed.push(id);
                            }
                        }
                        Err(_) => {}
                    }
                }
                return AnnotationsScanResult {
                    stamp: prev_stamp,
                    full: false,
                    updated,
                    removed,
                    #[cfg(test)]
                    dir_read: false,
                    #[cfg(test)]
                    files_read,
                };
            }
            known
        }
    };

    let stamp = DirStamp::capture(&ann_dir);
    let rd = match fs::read_dir(&ann_dir) {
        Ok(rd) => rd,
        Err(e) => {
            let (full, removed) = if e.kind() == ErrorKind::NotFound {
                (true, known.keys().cloned().collect())
            } else {
                (false, Vec::new())
            };
            return AnnotationsScanResult {
                stamp,
                full,
                updated: HashMap::new(),
                removed,
                #[cfg(test)]
                dir_read: false,
                #[cfg(test)]
                files_read: 0,
            };
        }
    };

    let mut present = HashSet::new();
    let mut updated = HashMap::new();
    #[cfg(test)]
    let mut files_read = 0usize;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".pbtxt").filter(|n| is_uuid(n)) else { continue };
        let path = e.path();
        let mtime = entry_mtime_ms(&e, &path);
        present.insert(id.to_string());
        if known.get(id) != Some(&mtime) {
            let ann = read_annotation(app_data, id).unwrap_or_default();
            #[cfg(test)]
            {
                files_read += 1;
            }
            updated.insert(id.to_string(), (mtime, ann));
        }
    }
    let removed = known.keys().filter(|id| !present.contains(*id)).cloned().collect();
    AnnotationsScanResult {
        stamp,
        full: true,
        updated,
        removed,
        #[cfg(test)]
        dir_read: true,
        #[cfg(test)]
        files_read,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Annotation {
    pub title: String,
    pub viewed_ms: i64,
}

/// Title and last-viewed time from `annotations/<id>.pbtxt` (protobuf text format).
pub fn read_annotation(app_data: &Path, id: &str) -> Option<Annotation> {
    static TITLE: OnceLock<Regex> = OnceLock::new();
    static VIEW: OnceLock<Regex> = OnceLock::new();
    let text = fs::read_to_string(app_data.join("annotations").join(format!("{id}.pbtxt"))).ok()?;
    let title = TITLE
        .get_or_init(|| Regex::new(r#"title:\s*"((?:[^"\\]|\\.)*)""#).unwrap())
        .captures(&text)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().replace("\\\"", "\""))
        .unwrap_or_default();
    let viewed_ms = VIEW
        .get_or_init(|| Regex::new(r"last_user_view_time:\s*\{\s*seconds:\s*(\d+)(?:\s+nanos:\s*(\d+))?").unwrap())
        .captures(&text)
        .map(|c| {
            let sec: i64 = c.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            let nanos: i64 = c.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            sec * 1000 + nanos / 1_000_000
        })
        .unwrap_or(0);
    Some(Annotation { title, viewed_ms })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A throwaway app-data directory with one conversation's transcript.
    struct Fixture {
        dir: PathBuf,
        id: &'static str,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("agy-transcript-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let f = Self { dir, id: "00000000-0000-4000-8000-000000000001" };
            fs::create_dir_all(transcript_path(&f.dir, f.id).parent().unwrap()).unwrap();
            f
        }

        fn write(&self, text: &str) {
            fs::write(transcript_path(&self.dir, self.id), text).unwrap();
        }

        fn read(&self, t: &Transcript) -> TranscriptChunk {
            read_since(&self.dir, self.id, t.position())
        }

        fn set_mtime(&self, secs: u64) {
            let f = File::options().write(true).open(transcript_path(&self.dir, self.id)).unwrap();
            f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
        }

        fn len(&self) -> u64 {
            fs::metadata(transcript_path(&self.dir, self.id)).unwrap().len()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn line(step: u64, kind: &str) -> String {
        format!("{}\n", json!({ "step_index": step, "type": kind, "created_at": "2026-11-27T01:00:00Z" }))
    }

    #[test]
    fn reads_complete_lines_incrementally() {
        let f = Fixture::new("incremental");
        let mut t = Transcript::default();
        let complete = line(1, "USER_INPUT") + &line(2, "PLANNER_RESPONSE");
        f.write(&(complete.clone() + r#"{"step_index": 3"#));
        assert_eq!(t.apply(f.read(&t)), Some(true));
        assert_eq!(t.steps.len(), 2, "the partial last line waits");
        assert_eq!(t.position().offset(), complete.len() as u64);
        assert!(t.markers.user.contains(&1));
        assert_eq!(t.steps[&2].label.as_deref(), Some("Final reply"));
        assert!(t.mtime_ms() > 0);

        f.write(&(line(1, "USER_INPUT") + &line(2, "PLANNER_RESPONSE") + &line(3, "CHECKPOINT")));
        assert_eq!(t.apply(f.read(&t)), Some(true));
        assert_eq!(t.steps.len(), 3);
        assert!(t.markers.ckpt.contains(&3));
        assert_eq!(t.position().offset(), f.len());
        assert_eq!(t.apply(f.read(&t)), Some(false), "nothing new");
    }

    fn hint_line(sub: &str) -> String {
        let content = format!("[Message] timestamp=2026-11-27T01:00:00Z sender={sub} priority=HIGH");
        format!("{}\n", json!({ "step_index": 4, "type": "SYSTEM_MESSAGE", "content": content }))
    }

    #[test]
    fn a_rewritten_file_is_read_from_the_start() {
        let f = Fixture::new("rewrite");
        let mut t = Transcript::default();
        let sub = "1d1ccfdb-56ca-48fb-a613-a38ffe68f9e4";
        f.write(&(line(1, "USER_INPUT") + &line(2, "CHECKPOINT") + &hint_line(sub)));
        t.apply(f.read(&t));
        assert!(t.subagent_hints.contains(sub), "hints are merged");
        f.write(&line(7, "USER_INPUT"));
        assert_eq!(t.apply(f.read(&t)), Some(true));
        assert_eq!(t.steps.keys().copied().collect::<Vec<_>>(), vec![7]);
        assert!(!t.markers.user.contains(&1) && t.markers.ckpt.is_empty() && t.subagent_hints.is_empty());
        assert_eq!(t.position().offset(), f.len());

        // Rewritten again to a single partial line: everything is dropped, nothing parsed yet.
        f.write(r#"{"step_index": 9"#);
        assert_eq!(t.apply(f.read(&t)), Some(false));
        assert!(t.steps.is_empty());
        assert_eq!(t.position().offset(), 0);
    }

    #[test]
    fn a_read_started_before_another_merge_is_stale() {
        let f = Fixture::new("stale");
        let mut t = Transcript::default();
        f.write(&line(1, "USER_INPUT"));
        f.set_mtime(1_000);
        // Two reads from the same offset (the side panel and the engine loop).
        let first = f.read(&t);
        f.write(&(line(1, "USER_INPUT") + &line(2, "PLANNER_RESPONSE")));
        let second = f.read(&t);
        let mtime = second.mtime_ms;
        assert_eq!(t.apply(second), Some(true));
        assert_eq!(t.apply(first), None);
        assert_eq!(t.mtime_ms(), mtime, "a stale read leaves the file time alone");
        f.write(&(line(1, "USER_INPUT") + &line(2, "PLANNER_RESPONSE") + &line(3, "PLANNER_RESPONSE")));
        assert_eq!(t.apply(f.read(&t)), Some(true));
        assert_eq!(t.steps.len(), 3, "nothing lost");
        assert_eq!(t.position().offset(), f.len(), "nothing read twice");
    }

    #[test]
    fn a_read_from_before_a_rewrite_is_stale_even_at_the_same_offset() {
        let f = Fixture::new("aba");
        let mut t = Transcript::default();
        f.write(&line(1, "USER_INPUT"));
        let old = f.read(&t); // started before everything below, from offset 0
        t.apply(f.read(&t));
        f.write(r#"{"step_index": 2"#); // rewritten: back to offset 0
        assert_eq!(t.apply(f.read(&t)), Some(false));
        assert_eq!(t.position().offset(), 0);
        assert_eq!(t.apply(old), None, "same offset, but merged after a rewrite");
        assert!(t.steps.is_empty());
    }

    #[test]
    fn a_missing_transcript_reads_as_nothing() {
        let f = Fixture::new("missing");
        let mut t = Transcript::default();
        let chunk = read_since(&f.dir, "00000000-0000-4000-8000-000000000009", t.position());
        assert_eq!(t.apply(chunk), Some(false));
        assert_eq!((t.position().offset(), t.mtime_ms()), (0, 0));
    }

    #[test]
    fn extracts_subagent_hints_without_task_ids() {
        let mut hints = HashSet::new();
        let created = json!({
            "type": "GENERIC",
            "content": "Created At: 2026-11-19\nCreated the following subagent:\n{\n  \"conversationId\": \"09209826-31ff-4ac7-85c3-d5de1fad9d1f\"\n}"
        });
        extract_subagent_hints(&created, &mut hints);

        let sub_msg = json!({
            "type": "SYSTEM_MESSAGE",
            "content": "[Message] timestamp=2026-11-19T09:14:32Z sender=1d1ccfdb-56ca-48fb-a613-a38ffe68f9e4 priority=HIGH"
        });
        extract_subagent_hints(&sub_msg, &mut hints);

        let task_msg = json!({
            "type": "SYSTEM_MESSAGE",
            "content": "[Message] timestamp=2026-11-19T09:09:26Z sender=64259309-8ea1-426a-9a74-5b0fce55ad48/task-30 priority=HIGH"
        });
        extract_subagent_hints(&task_msg, &mut hints);

        assert!(hints.contains("09209826-31ff-4ac7-85c3-d5de1fad9d1f"));
        assert!(hints.contains("1d1ccfdb-56ca-48fb-a613-a38ffe68f9e4"));
        assert!(!hints.contains("64259309-8ea1-426a-9a74-5b0fce55ad48"));
    }

    #[test]
    fn reads_latest_checkpoint_and_scans_step_markers() {
        let root = std::env::temp_dir().join(format!("agy-ckpt-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let conv = "00000000-0000-4000-8000-000000000001";
        let log_dir = root.join("brain").join(conv).join(".system_generated/logs");
        fs::create_dir_all(&log_dir).unwrap();

        let mk_ck = |step: u64, reqs: usize, sum: &str| {
            let req_block = (1..=reqs).map(|i| format!("{i}. request {i}")).collect::<Vec<_>>().join("\n");
            json!({
                "step_index": step,
                "type": "CHECKPOINT",
                "created_at": "2026-11-24T12:49:27Z",
                "content": format!("# Resuming from a compaction\n\n# User Requests\n{req_block}\n<summary>\n{sum}\n</summary>\n\n[ARTIFACT: a]\nPath: x\n\n[ARTIFACT: b]\nPath: y\n")
            })
            .to_string()
        };

        let full_text = [
            json!({ "step_index": 0, "type": "USER_INPUT", "content": "hi" }).to_string(),
            mk_ck(212, 2, "old summary"),
            json!({ "step_index": 300, "type": "PLANNER_RESPONSE", "content": "x" }).to_string(),
            mk_ck(702, 3, "1. **Task Overview**\n   - done"),
        ]
        .join("\n")
            + "\n";
        fs::write(log_dir.join("transcript_full.jsonl"), &full_text).unwrap();
        fs::write(log_dir.join("transcript.jsonl"), &full_text).unwrap();

        let out = read_checkpoint(&root, conv);
        assert_eq!(out["n"], 2);
        assert_eq!(out["step"], 702);
        assert_eq!(out["requests"], 3);
        assert_eq!(out["artifacts"], 2);
        assert_eq!(out["summary"], "1. **Task Overview**\n   - done");
        assert!(out["log"].as_str().unwrap().ends_with("transcript_full.jsonl"));
        assert_eq!(out["history"].as_array().unwrap().len(), 2);

        let markers = scan_step_markers(&root, conv).unwrap();
        assert!(markers.user.contains(&0));
        assert!(markers.ckpt.contains(&212));
        assert!(markers.ckpt.contains(&702));

        let missing = read_checkpoint(&root, "00000000-0000-4000-8000-000000000002");
        assert!(missing["err"].as_str().unwrap().contains("没有日志文件"));

        let bad_id = read_checkpoint(&root, "../etc/passwd");
        assert!(bad_id["err"].as_str().unwrap().contains("无效"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn incremental_brain_scan_skips_cold_dirs_and_tracks_pending_new() {
        let root = std::env::temp_dir().join(format!("agy-brain-incr-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cold = "00000000-0000-4000-8000-0000000000b1";
        let hot = "00000000-0000-4000-8000-0000000000b2";
        let fresh = "00000000-0000-4000-8000-0000000000b3";

        for id in [cold, hot] {
            let p = transcript_path(&root, id);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "{}\n").unwrap();
        }

        let r1 = scan_brain_plan(&root, BrainScanPlan::Full);
        assert!(r1.full && r1.dir_read);
        assert_eq!(r1.stat_count, 2);
        assert!(r1.updated[cold] > 0 && r1.updated[hot] > 0);
        let mut stamp = r1.stamp;
        stamp.force_settled();
        let mut known: HashSet<String> = r1.updated.keys().cloned().collect();

        // Settled unchanged `brain/`: skips `read_dir` and stats only `hot` (never `cold`).
        let hot_path = transcript_path(&root, hot);
        let bumped = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        fs::File::options().write(true).open(&hot_path).unwrap().set_modified(bumped).unwrap();
        let r2 = scan_brain_plan(
            &root,
            BrainScanPlan::Incremental { prev_stamp: stamp, known: Arc::new(known.clone()), hot: vec![hot.into()] },
        );
        assert!(!r2.dir_read);
        assert_eq!(r2.stat_count, 1);
        assert!(r2.updated[hot] > r1.updated[hot]);
        assert!(!r2.updated.contains_key(cold));

        // New conversation dir appears before its `transcript.jsonl` is flushed: `read_dir` runs,
        // `cold` is still NOT stat'd, and `fresh` is reported in `pending_new`.
        fs::create_dir_all(root.join("brain").join(fresh)).unwrap();
        stamp.force_stale();
        let r3 = scan_brain_plan(
            &root,
            BrainScanPlan::Incremental { prev_stamp: stamp, known: Arc::new(known.clone()), hot: vec![hot.into()] },
        );
        assert!(r3.dir_read);
        assert_eq!(r3.stat_count, 2, "only `fresh` + `hot` should be stat'd, not `cold`");
        assert_eq!(r3.updated.get(fresh), Some(&0));
        assert_eq!(r3.pending_new, vec![fresh.to_string()]);
        assert!(!r3.updated.contains_key(cold));
        known.insert(fresh.into());

        // Deleting `cold` removes it on the next directory scan.
        fs::remove_dir_all(root.join("brain").join(cold)).unwrap();
        stamp.force_stale();
        let r4 = scan_brain_plan(
            &root,
            BrainScanPlan::Incremental { prev_stamp: stamp, known: Arc::new(known), hot: vec![hot.into()] },
        );
        assert_eq!(r4.removed, vec![cold.to_string()]);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn incremental_annotations_scan_skips_readdir_and_reads_only_changed_files() {
        let root = std::env::temp_dir().join(format!("agy-ann-incr-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let ann_dir = root.join("annotations");
        fs::create_dir_all(&ann_dir).unwrap();

        let cold = "00000000-0000-4000-8000-0000000000c1";
        let hot = "00000000-0000-4000-8000-0000000000c2";
        let added = "00000000-0000-4000-8000-0000000000c3";
        fs::write(ann_dir.join(format!("{cold}.pbtxt")), "title: \"Cold\"\n").unwrap();
        fs::write(ann_dir.join(format!("{hot}.pbtxt")), "title: \"Hot\"\n").unwrap();

        let r1 = scan_annotations_plan(&root, AnnotationsScanPlan::Full { known: Arc::new(HashMap::new()) });
        assert!(r1.full && r1.dir_read);
        assert_eq!(r1.files_read, 2);
        let mut known: HashMap<String, i64> = r1.updated.iter().map(|(k, (mt, _))| (k.clone(), *mt)).collect();
        let mut stamp = r1.stamp;
        stamp.force_settled();

        // Settled and unchanged: 0 `read_dir`, 0 files read.
        let r2 = scan_annotations_plan(
            &root,
            AnnotationsScanPlan::Incremental {
                prev_stamp: stamp,
                known: Arc::new(known.clone()),
                hot: vec![hot.into()],
            },
        );
        assert!(!r2.dir_read);
        assert_eq!(r2.files_read, 0);
        assert!(r2.updated.is_empty() && r2.removed.is_empty());

        // In-place update to `hot` is detected without `read_dir`.
        let hot_path = ann_dir.join(format!("{hot}.pbtxt"));
        fs::write(&hot_path, "title: \"Hot Updated\"\n").unwrap();
        let bumped = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        fs::File::options().write(true).open(&hot_path).unwrap().set_modified(bumped).unwrap();
        let r3 = scan_annotations_plan(
            &root,
            AnnotationsScanPlan::Incremental {
                prev_stamp: stamp,
                known: Arc::new(known.clone()),
                hot: vec![hot.into()],
            },
        );
        assert!(!r3.dir_read);
        assert_eq!(r3.files_read, 1);
        assert_eq!(r3.updated[hot].1.title, "Hot Updated");
        known.insert(hot.into(), r3.updated[hot].0);

        // Directory changed (add `added`, delete `cold`): re-reads ONLY `added`, not unchanged `hot`.
        fs::write(ann_dir.join(format!("{added}.pbtxt")), "title: \"Added\"\n").unwrap();
        fs::remove_file(ann_dir.join(format!("{cold}.pbtxt"))).unwrap();
        stamp.force_stale();
        let r4 = scan_annotations_plan(
            &root,
            AnnotationsScanPlan::Incremental { prev_stamp: stamp, known: Arc::new(known), hot: vec![hot.into()] },
        );
        assert!(r4.dir_read && r4.full);
        assert_eq!(r4.files_read, 1);
        assert_eq!(r4.updated.len(), 1);
        assert_eq!(r4.updated[added].1.title, "Added");
        assert_eq!(r4.removed, vec![cold.to_string()]);

        let _ = fs::remove_dir_all(&root);
    }
}
