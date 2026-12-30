//! One model call, as read from the language_server or from a conversation database.
//!
//! Both sources describe the same record (see `convdb` for the protobuf field map), so live
//! tracking, usage history and the `agy CLI` scan all share this type. State the live engine keeps
//! about a call (transcript dating, labels) lives in `live::LiveCall`, not here.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Desktop Antigravity.
pub const DESKTOP: &str = "desktop";
/// `agy CLI`.
pub const CLI: &str = "cli";

/// Longest model name kept, so a malformed record can't bloat persisted history.
const MODEL_NAME_MAX_CHARS: usize = 64;
/// Maximum top child items kept per non-chat token-breakdown category.
const CTX_ITEMS_LIMIT: usize = 8;

/// One child entry inside a context-window token breakdown group (e.g. a tool, MCP server, rule, or skill).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CtxItem {
    pub name: String,
    pub tokens: u64,
}

/// One merged top-level category inside a context-window token breakdown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CtxGroup {
    pub kind: String,
    pub tokens: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<CtxItem>,
}

/// Compact breakdown group for the in-page statusline tooltip (no child items).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CtxBarGroup {
    pub kind: String,
    pub tokens: u64,
}

/// Token breakdown reported by `contextWindowMetadata.tokenBreakdown` on the latest model call.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CtxBreakdown {
    pub total: u64,
    pub groups: Vec<CtxGroup>,
}

impl CtxBreakdown {
    /// Normalizes a `TokenType` JSON enum string (e.g. `TOKEN_TYPE_MCP_TOOLS`) into a compact key.
    pub fn kind_from_json(s: &str) -> &'static str {
        match s.trim_start_matches("TOKEN_TYPE_") {
            "SYSTEM_PROMPT" => "system",
            "TOOLS" => "tools",
            "RULES" => "rules",
            "MCP_TOOLS" => "mcp",
            "SKILLS" => "skills",
            "SUBAGENTS" => "subagents",
            "CHAT_MESSAGES" => "chat",
            "WORKFLOWS" => "workflows",
            "PLUGINS" => "plugins",
            "FLOWS" => "flows",
            _ => "other",
        }
    }

    /// Normalizes a `TokenType` protobuf enum value into a compact key.
    pub fn kind_from_pb(code: u64) -> &'static str {
        match code {
            1 => "system",
            2 => "tools",
            3 => "rules",
            4 => "mcp",
            5 => "skills",
            6 => "subagents",
            7 => "chat",
            8 => "workflows",
            9 => "plugins",
            10 => "flows",
            _ => "other",
        }
    }

    /// Builds a normalized breakdown by merging duplicate categories, keeping top items for
    /// non-chat categories, and ordering static/instruction groups before `chat`.
    pub fn from_raw_groups(
        total: u64,
        raw: impl IntoIterator<Item = (&'static str, u64, Vec<CtxItem>)>,
    ) -> Option<Self> {
        let mut by_kind: HashMap<&'static str, (u64, HashMap<String, u64>)> = HashMap::new();
        for (kind, tokens, children) in raw {
            if tokens == 0 {
                continue;
            }
            let entry = by_kind.entry(kind).or_default();
            entry.0 = entry.0.saturating_add(tokens);
            if kind != "chat" {
                for child in children {
                    let name: String = child.name.trim().chars().take(MODEL_NAME_MAX_CHARS).collect();
                    if name.is_empty() || child.tokens == 0 {
                        continue;
                    }
                    *entry.1.entry(name).or_insert(0) += child.tokens;
                }
            }
        }
        if by_kind.is_empty() {
            return None;
        }
        let mut groups: Vec<CtxGroup> = by_kind
            .into_iter()
            .map(|(kind, (tokens, item_map))| {
                let mut items: Vec<CtxItem> =
                    item_map.into_iter().map(|(name, tokens)| CtxItem { name, tokens }).collect();
                items.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
                items.truncate(CTX_ITEMS_LIMIT);
                CtxGroup { kind: kind.to_string(), tokens, items }
            })
            .collect();
        // Order static/instruction groups (largest first) ahead of `chat`, mirroring the prompt layout.
        groups.sort_by(|a, b| {
            let a_chat = a.kind == "chat";
            let b_chat = b.kind == "chat";
            a_chat.cmp(&b_chat).then_with(|| b.tokens.cmp(&a.tokens)).then_with(|| a.kind.cmp(&b.kind))
        });
        let sum: u64 = groups.iter().map(|g| g.tokens).sum();
        Some(Self { total: total.max(sum), groups })
    }

    pub fn bar_groups(&self) -> Vec<CtxBarGroup> {
        self.groups.iter().map(|g| CtxBarGroup { kind: g.kind.clone(), tokens: g.tokens }).collect()
    }
}

/// Backend model name (`raw`, e.g. `gemini-4-neon`) plus the name shown to the user.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ModelId {
    pub raw: String,
    pub display: String,
}

impl ModelId {
    pub fn new(raw: &str, display: &str) -> Self {
        let clip = |s: &str| s.chars().take(MODEL_NAME_MAX_CHARS).collect();
        Self { raw: clip(raw), display: clip(display) }
    }

    /// Lowercased `"raw display"`, the text model rules are matched against.
    pub fn price_key(&self) -> String {
        format!("{} {}", self.raw, self.display).to_lowercase()
    }

    /// Key for daily aggregates: `"raw|display"` (see ADR 0001), or `"unknown"` when both are empty.
    pub fn bucket_key(&self) -> String {
        if self.raw.is_empty() && self.display.is_empty() {
            "unknown".to_string()
        } else {
            format!("{}|{}", self.raw, self.display)
        }
    }

    /// The key this model's daily aggregates had before ADR 0001: the raw name, else the display
    /// name, else `"unknown"`.
    pub fn legacy_bucket_key(&self) -> &str {
        if !self.raw.is_empty() {
            &self.raw
        } else if !self.display.is_empty() {
            &self.display
        } else {
            "unknown"
        }
    }

    /// Reads a daily-aggregate key. Keys written before ADR 0001 hold only the raw name.
    pub fn from_bucket_key(key: &str) -> Self {
        match key.split_once('|') {
            Some((raw, display)) => Self { raw: raw.to_string(), display: display.to_string() },
            None => Self { raw: key.to_string(), display: String::new() },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    pub fn any(&self) -> bool {
        self.total() > 0
    }

    /// Share of prompt tokens read from cache: `cache_read / (cache_read + input)`, `None` when the
    /// prompt was empty.
    pub fn cache_hit(&self) -> Option<f64> {
        let prompt = self.cache_read + self.input;
        (prompt > 0).then_some(self.cache_read as f64 / prompt as f64)
    }

    pub fn saturating_sub(&self, o: &Tokens) -> Tokens {
        Tokens {
            input: self.input.saturating_sub(o.input),
            cache_read: self.cache_read.saturating_sub(o.cache_read),
            cache_write: self.cache_write.saturating_sub(o.cache_write),
            output: self.output.saturating_sub(o.output),
        }
    }
}

impl std::ops::AddAssign<&Tokens> for Tokens {
    fn add_assign(&mut self, o: &Tokens) {
        self.input += o.input;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
        self.output += o.output;
    }
}

impl From<Tokens> for ModelAgg {
    /// Totals with no calls counted.
    fn from(t: Tokens) -> Self {
        Self { calls: 0, input: t.input, cache_read: t.cache_read, cache_write: t.cache_write, output: t.output }
    }
}

/// Calls and tokens summed per model for one day; the unit of usage history.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelAgg {
    pub calls: u64,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl ModelAgg {
    /// Adds one call.
    pub fn add_tokens(&mut self, t: &Tokens) {
        self.calls += 1;
        self.input += t.input;
        self.cache_read += t.cache_read;
        self.cache_write += t.cache_write;
        self.output += t.output;
    }

    pub fn merge_from(&mut self, other: &ModelAgg) {
        self.calls += other.calls;
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
    }

    pub fn tokens(&self) -> Tokens {
        Tokens { input: self.input, cache_read: self.cache_read, cache_write: self.cache_write, output: self.output }
    }

    pub fn total_tokens(&self) -> u64 {
        self.tokens().total()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Call {
    pub conv_id: String,
    /// [`DESKTOP`] or [`CLI`].
    pub source: &'static str,
    pub model: ModelId,
    pub tokens: Tokens,
    /// 0 when unknown.
    pub at_ms: i64,
    pub steps: Vec<u64>,
    pub ttft_ms: Option<f64>,
    pub stream_ms: Option<f64>,
    pub ctx_used: u64,
    pub ctx_max: u64,
    /// Per-category context window token breakdown (populated on the latest call by Antigravity).
    pub ctx_breakdown: Option<CtxBreakdown>,
    pub checkpoint: i64,
    /// The provider's response ID; the same value in the language_server and in the database.
    pub response_id: Option<String>,
    /// Antigravity's turn execution ID; preserved verbatim when `/btw` or Fork copies parent calls.
    pub execution_id: Option<String>,
}

impl Call {
    /// Aborted or placeholder records carry no tokens at all.
    pub fn has_usage(&self) -> bool {
        self.tokens.any()
    }

    pub fn step(&self) -> Option<u64> {
        self.steps.first().copied()
    }

    pub fn tps(&self) -> Option<f64> {
        let ms = self.stream_ms?;
        let out = self.tokens.output;
        (ms > 50.0 && out > 0).then_some(out as f64 / (ms / 1000.0))
    }
}

/// Recognizes the same call read twice: from the language_server and a database, or copied into a
/// `/btw` side question or forked conversation.
///
/// Calls with equal response IDs are the same call across conversations. When a response ID is
/// missing, calls sharing `(execution_id, step, input, output)` across conversations (or
/// `(conv_id, second, input, output)` within one conversation) are treated as the same call,
/// unless both carry distinct response IDs.
#[derive(Default)]
pub struct DedupSet {
    ids: HashSet<String>,
    /// Cross-conversation fallback key (`execution_id:step:in:out`) -> whether some copy lacked a response ID.
    execs: HashMap<String, bool>,
    /// Soft key -> whether some call with that key had no response ID.
    soft: HashMap<String, bool>,
}

impl DedupSet {
    /// Records `c` and returns true if no earlier call was the same call.
    pub fn insert(&mut self, c: &Call) -> bool {
        let id = c.response_id.as_deref().filter(|s| !s.is_empty());
        if id.is_some_and(|id| self.ids.contains(id)) {
            return false;
        }
        let exec_key = c
            .execution_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .zip(c.step())
            .map(|(e, step)| format!("{e}:{step}:{}:{}", c.tokens.input, c.tokens.output));
        let soft = format!("{}:{}:{}:{}", c.conv_id, c.at_ms.div_euclid(1000), c.tokens.input, c.tokens.output);
        if let Some(id) = id {
            self.ids.insert(id.to_string());
        }
        let mut dup = false;
        if let Some(ek) = exec_key {
            match self.execs.get_mut(&ek) {
                Some(without_id) if *without_id => {
                    *without_id = id.is_none();
                    dup = true;
                }
                Some(_) if id.is_none() => dup = true,
                Some(_) => {}
                None => {
                    self.execs.insert(ek, id.is_none());
                }
            }
        }
        match self.soft.get_mut(&soft) {
            // A copy without an ID was seen: this is that call. With an ID, it now names the copy,
            // so a third call with the same key and another ID is a different call.
            Some(without_id) if *without_id => {
                *without_id = id.is_none();
                false
            }
            // Only calls with IDs had this key: the same call only if this one has no ID.
            Some(_) if id.is_none() => false,
            Some(_) => !dup,
            None => {
                self.soft.insert(soft, id.is_none());
                !dup
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: Option<&str>, at_ms: i64, input: u64) -> Call {
        Call {
            conv_id: "c".into(),
            at_ms,
            tokens: Tokens { input, output: 7, ..Default::default() },
            response_id: id.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn same_response_id_is_the_same_call_even_at_another_time() {
        let mut seen = DedupSet::default();
        assert!(seen.insert(&call(Some("r1"), 1_000, 10)));
        assert!(!seen.insert(&call(Some("r1"), 9_000, 10)));
    }

    #[test]
    fn soft_key_matches_when_either_call_lacks_a_response_id() {
        let mut seen = DedupSet::default();
        assert!(seen.insert(&call(Some("r1"), 1_200, 10)));
        assert!(!seen.insert(&call(None, 1_900, 10)), "same second, same tokens");
        assert!(seen.insert(&call(None, 2_000, 10)), "next second is another call");

        let mut seen = DedupSet::default();
        assert!(seen.insert(&call(None, 1_000, 10)));
        assert!(!seen.insert(&call(Some("r2"), 1_000, 10)));
    }

    #[test]
    fn a_call_matched_by_the_soft_key_still_records_its_response_id() {
        let mut seen = DedupSet::default();
        assert!(seen.insert(&call(None, 1_000, 10)));
        assert!(!seen.insert(&call(Some("r1"), 1_500, 10)), "the copy without an ID");
        assert!(!seen.insert(&call(Some("r1"), 5_000, 10)), "r1 again, at another second");
    }

    #[test]
    fn a_copy_without_an_id_stands_for_one_call_only() {
        let mut seen = DedupSet::default();
        assert!(seen.insert(&call(None, 1_000, 10)));
        assert!(!seen.insert(&call(Some("r1"), 1_100, 10)));
        assert!(seen.insert(&call(Some("r2"), 1_200, 10)), "another call in the same second");
    }

    #[test]
    fn different_response_ids_are_different_calls_despite_equal_soft_keys() {
        let mut seen = DedupSet::default();
        assert!(seen.insert(&call(Some("r1"), 1_000, 10)));
        assert!(seen.insert(&call(Some("r2"), 1_000, 10)));
    }

    #[test]
    fn cache_hit_is_none_without_a_prompt() {
        let t = |input, cache_read, output| Tokens { input, cache_read, output, ..Default::default() };
        assert_eq!(t(0, 0, 50).cache_hit(), None, "output only: nothing to hit");
        assert_eq!(t(0, 30, 0).cache_hit(), Some(1.0));
        assert_eq!(t(10, 30, 0).cache_hit(), Some(0.75));
    }

    #[test]
    fn model_id_clips_long_names_and_falls_back_for_buckets() {
        let long = "x".repeat(80);
        assert_eq!(ModelId::new(&long, "").raw.chars().count(), 64);
        assert_eq!(ModelId::new("gemini-4-neon", "Gemini 4 Neon").bucket_key(), "gemini-4-neon|Gemini 4 Neon");
        assert_eq!(ModelId::new("", "").bucket_key(), "unknown");
        let m = ModelId::new("orchestrator-exec", "Gemini 4 Hydrogen (Orchestrator)");
        assert_eq!(ModelId::from_bucket_key(&m.bucket_key()), m);
        assert_eq!(ModelId::from_bucket_key("gemini-4-neon"), ModelId::new("gemini-4-neon", ""), "pre-ADR key");
        assert_eq!(ModelId::new("gemini-4-neon", "Gemini 4 Neon").price_key(), "gemini-4-neon gemini 4 neon");
    }

    #[test]
    fn dedup_matches_cross_conversation_copy_by_execution_id_when_response_id_missing() {
        let mk = |conv: &str, rid: Option<&str>, exec: &str, step: u64, at_ms: i64| Call {
            conv_id: conv.into(),
            at_ms,
            steps: vec![step],
            tokens: Tokens { input: 500, output: 100, ..Default::default() },
            response_id: rid.map(str::to_string),
            execution_id: Some(exec.into()),
            ..Default::default()
        };
        let mut seen = DedupSet::default();
        assert!(seen.insert(&mk("parent", Some("r1"), "exec-1", 3, 1_000)));
        assert!(!seen.insert(&mk("btw", None, "exec-1", 3, 9_000)), "id-less copy matches by execution_id + step");
        assert!(seen.insert(&mk("parent", Some("r2"), "exec-1", 3, 2_000)), "distinct response_id still counts");

        let mut seen = DedupSet::default();
        assert!(seen.insert(&mk("btw", None, "exec-2", 5, 9_000)));
        assert!(!seen.insert(&mk("parent", Some("r3"), "exec-2", 5, 1_000)), "reverse order also deduplicates");
    }

    #[test]
    fn ctx_breakdown_merges_categories_sorts_items_and_places_chat_last() {
        let bd = CtxBreakdown::from_raw_groups(
            20_000,
            [
                ("chat", 15_000, vec![CtxItem { name: "0: USER_INPUT".into(), tokens: 100 }]),
                (
                    "rules",
                    1_000,
                    vec![CtxItem { name: "a.md".into(), tokens: 600 }, CtxItem { name: "b.md".into(), tokens: 400 }],
                ),
                (
                    "rules",
                    500,
                    vec![CtxItem { name: "a.md".into(), tokens: 200 }, CtxItem { name: "c.md".into(), tokens: 300 }],
                ),
                ("tools", 3_500, vec![CtxItem { name: "run_command".into(), tokens: 2_000 }]),
                ("mcp", 0, vec![]),
            ],
        )
        .unwrap();
        assert_eq!(bd.total, 20_000);
        let kinds: Vec<&str> = bd.groups.iter().map(|g| g.kind.as_str()).collect();
        assert_eq!(kinds, vec!["tools", "rules", "chat"]);
        assert_eq!(bd.groups[1].tokens, 1_500);
        assert_eq!(bd.groups[1].items[0], CtxItem { name: "a.md".into(), tokens: 800 });
        assert!(bd.groups[2].items.is_empty(), "chat step items should not be retained");
        assert_eq!(bd.bar_groups().len(), 3);
    }
}
