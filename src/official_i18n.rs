//! Antigravity's own Chinese language pack as a fallback for text our dictionary lacks
//! (ported from `agy-zh-pack` v2.0.38 `lib/official-i18n.mjs`, MIT, see `i18n/LICENSE`).
//!
//! Since 2.42.0 the front end looks its strings up with `chrome.i18n.getMessage("<id>")`, from
//! packs served by the main window itself at `/i18n/<lang>.json` (`en`, `zh-CN`, ...). The
//! official Chinese UI has been rolling out in stages since 2.43.0; elsewhere the UI is English. The
//! CDP thread reads `en.json` and `zh-CN.json` from the user's own Antigravity (see
//! [`catalog_expr`]); [`build`] pairs them into an "English → Chinese" dictionary and pattern
//! rules, which go after our own dictionary and rules:
//!   - an entry our dictionary has keeps our wording (informal 你, feature names kept in
//!     English), and our rules are tried first;
//!   - the official strings are used on this computer only: cached in the plugin data
//!     directory (`official-i18n.json`), never uploaded or shipped.
//!
//! Pack format: `{ id: { message: "Inspect $APP$", placeholders: {...} } }`. A message is plain
//! text, text with `$PLACEHOLDER$`s, or ICU (`{COUNT, plural, =1 {# item} other {# items}}`,
//! possibly with `{name}` arguments). Plain text goes into the dictionary; the other two become
//! `[regex, replacement, index word]` rules. The index word is the longest English word of the
//! pattern (lowercased): the translator only tries the rules filed under the words a text
//! contains instead of all of them (see `i18n/translator.js`).

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Rules are only tried on text this long or shorter (the translator has the same limit).
pub const RULE_MAX: usize = 400;
/// At most this many spellings from one ICU message.
const MAX_VARIANTS: usize = 8;
/// Waiting time after the packs could not be read (an Antigravity older than 2.42.0 has none).
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
const CACHE_FILE: &str = "official-i18n.json";

/// Feature names stay English (agy-zh-pack's choice, 2026-11-23): official sentences with these
/// words are not used, so they never mix with our "Artifact", "Swarm" and so on.
const KEEP_EN: [&str; 7] = ["artifact", "artifacts", "turbo", "coordinator", "coordinators", "swarm", "swarms"];
/// Ambiguous single words and Coordinator icon names our dictionary leaves out on purpose: the
/// translator replaces whole texts without looking at context, so these stay English.
const SKIP: [&str; 14] = [
    "Plan",
    "Type",
    "Space",
    "System",
    "Eye",
    "Flask",
    "Gauge",
    "Radar",
    "Robot",
    "Shield",
    "Sliders",
    "Sparkles",
    "Speedometer",
    "Wrench",
];

/// Counts reported in the side panel and the log.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub messages: usize,
    pub plain: usize,
    pub rules: usize,
    pub skipped: usize,
    pub ambiguous: usize,
}

/// The paired packs of one front-end version.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Official {
    /// Front-end version (`?v=` of `main.js`); a new Antigravity build is read again.
    pub v: String,
    /// When it was built (ms since the epoch).
    pub at: i64,
    pub dict: BTreeMap<String, String>,
    /// `[pattern, replacement, index word]`, in pack order.
    pub rules: Vec<(String, String, String)>,
    pub stats: Stats,
}

// ---------------------------------------------------------------- reading the packs

/// One pack's messages in the order JavaScript's `Object.entries` gives them (array-index keys
/// first, ascending, then the rest as written), which decides which of two rules is tried first.
#[derive(Debug, Default)]
struct Pack(Vec<(String, String)>);

impl<'de> Deserialize<'de> for Pack {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Pack;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a language pack object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Pack, A::Error> {
                let mut out = Vec::new();
                while let Some((k, v)) = m.next_entry::<String, Value>()? {
                    let msg = v["message"].as_str().unwrap_or("").to_string();
                    match out.iter().position(|(id, _): &(String, String)| *id == k) {
                        Some(i) => out[i].1 = msg,
                        None => out.push((k, msg)),
                    }
                }
                js_key_order(&mut out, |e| &e.0);
                Ok(Pack(out))
            }
        }
        d.deserialize_map(V)
    }
}

/// Whether JavaScript treats `k` as an array index (those keys come first in an object).
fn is_index_key(k: &str) -> bool {
    !k.is_empty()
        && k.bytes().all(|b| b.is_ascii_digit())
        && (k == "0" || !k.starts_with('0'))
        && k.parse::<u64>().is_ok_and(|n| n < u32::MAX as u64)
}

fn js_key_order<T>(v: &mut [T], key: impl Fn(&T) -> &str) {
    v.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        match (is_index_key(a), is_index_key(b)) {
            (true, true) => a.parse::<u64>().unwrap_or(0).cmp(&b.parse::<u64>().unwrap_or(0)),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (false, false) => std::cmp::Ordering::Equal,
        }
    });
}

// ---------------------------------------------------------------- small text helpers

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
}

fn informal(s: &str) -> String {
    s.replace('您', "你")
}

fn re_esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// `$` in a JavaScript replacement string is written `$$`.
fn rep_esc(s: &str) -> String {
    s.replace('$', "$$")
}

fn gname(kind: char, name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    format!("{kind}_{n}")
}

/// Words as the translator splits text: `[A-Za-z][A-Za-z']*`.
pub fn words(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphabetic() {
            let st = i;
            while i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'\'') {
                i += 1;
            }
            out.push(&s[st..i]);
        } else {
            i += 1;
        }
    }
    out
}

/// `\b(artifacts?|turbo|coordinators?|swarms?)\b`, case-insensitive.
fn keeps_english(s: &str) -> bool {
    s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|w| KEEP_EN.contains(&w.to_ascii_lowercase().as_str()))
}

/// The longest word (at least 3 letters) of the literal parts, lowercased.
fn key_word(lits: &[String]) -> String {
    let mut best = "";
    for l in lits {
        for w in words(l) {
            if w.len() > best.len() {
                best = w;
            }
        }
    }
    if best.len() >= 3 { best.to_ascii_lowercase() } else { String::new() }
}

fn ph_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\$[A-Za-z0-9_]+\$").expect("valid regex"))
}

/// `$name$` placeholders written as ICU `{NAME}` arguments (chrome.i18n names ignore case).
fn ph_to_icu(s: &str) -> String {
    ph_re().replace_all(s, |c: &regex::Captures| format!("{{{}}}", c[0][1..c[0].len() - 1].to_uppercase())).into_owned()
}

// ---------------------------------------------------------------- ICU messages

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Text(String),
    Arg(String),
    /// `#` inside a plural branch.
    Num,
    Choice {
        name: String,
        plural: bool,
        branches: Vec<(String, Vec<Node>)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Text(String),
    Arg(String),
    /// A number, named after its plural variable.
    Num(String),
}

type Fail = ();

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_') && c.all(|x| x.is_ascii_alphanumeric() || x == '_')
}

/// Parses an ICU message. Anything it does not understand (unbalanced braces, ICU quoting,
/// `selectordinal`, formatted arguments) fails, and the message is skipped.
fn parse_icu(s: &str) -> Result<Vec<Node>, Fail> {
    struct P {
        s: Vec<char>,
        i: usize,
    }
    impl P {
        fn at(&self, i: usize) -> Option<char> {
            self.s.get(i).copied()
        }
        fn find(&self, c: char) -> Option<usize> {
            (self.i..self.s.len()).find(|&j| self.s[j] == c)
        }
        fn skip_ws(&mut self) {
            while self.at(self.i).is_some_and(char::is_whitespace) {
                self.i += 1;
            }
        }
        fn ident(&mut self) -> Option<String> {
            let st = self.i;
            if !self.at(self.i).is_some_and(|c| c.is_ascii_alphabetic() || c == '_') {
                return None;
            }
            while self.at(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                self.i += 1;
            }
            Some(self.s[st..self.i].iter().collect())
        }
        fn nodes(&mut self, in_branch: bool) -> Result<Vec<Node>, Fail> {
            let mut out = Vec::new();
            let mut text = String::new();
            while let Some(c) = self.at(self.i) {
                if c == '\'' && self.at(self.i + 1).is_some_and(|n| "'{}#".contains(n)) {
                    return Err(());
                }
                if c == '}' {
                    if !in_branch {
                        return Err(());
                    }
                    break;
                }
                if c == '#' && in_branch {
                    if !text.is_empty() {
                        out.push(Node::Text(std::mem::take(&mut text)));
                    }
                    out.push(Node::Num);
                    self.i += 1;
                    continue;
                }
                if c != '{' {
                    text.push(c);
                    self.i += 1;
                    continue;
                }
                if !text.is_empty() {
                    out.push(Node::Text(std::mem::take(&mut text)));
                }
                let close = self.find('}').ok_or(())?;
                let comma = self.find(',');
                if comma.is_none_or(|c| c > close) {
                    let name: String = self.s[self.i + 1..close].iter().collect::<String>().trim().to_string();
                    if !is_ident(&name) {
                        return Err(());
                    }
                    out.push(Node::Arg(name));
                    self.i = close + 1;
                    continue;
                }
                // `{NAME, plural|select,`
                self.i += 1;
                self.skip_ws();
                let name = self.ident().ok_or(())?;
                self.skip_ws();
                if self.at(self.i) != Some(',') {
                    return Err(());
                }
                self.i += 1;
                self.skip_ws();
                let rest: String = self.s[self.i..self.s.len().min(self.i + 6)].iter().collect();
                let plural = if rest == "plural" {
                    true
                } else if rest == "select" {
                    false
                } else {
                    return Err(());
                };
                self.i += 6;
                self.skip_ws();
                if self.at(self.i) != Some(',') {
                    return Err(());
                }
                self.i += 1;
                let mut branches: Vec<(String, Vec<Node>)> = Vec::new();
                loop {
                    self.skip_ws();
                    if self.at(self.i) == Some('}') {
                        self.i += 1;
                        break;
                    }
                    // `=?[\w-]+\s*\{`
                    let st = self.i;
                    if self.at(self.i) == Some('=') {
                        self.i += 1;
                    }
                    let ws = self.i;
                    while self.at(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                        self.i += 1;
                    }
                    if self.i == ws {
                        return Err(());
                    }
                    let key: String = self.s[st..self.i].iter().collect();
                    self.skip_ws();
                    if self.at(self.i) != Some('{') {
                        return Err(());
                    }
                    self.i += 1;
                    let body = self.nodes(true)?;
                    if self.at(self.i) != Some('}') {
                        return Err(());
                    }
                    self.i += 1;
                    match branches.iter().position(|(k, _)| *k == key) {
                        Some(j) => branches[j].1 = body,
                        None => branches.push((key, body)),
                    }
                }
                if branches.is_empty() {
                    return Err(());
                }
                js_key_order(&mut branches, |b| &b.0);
                out.push(Node::Choice { name, plural, branches });
            }
            if !text.is_empty() {
                out.push(Node::Text(text));
            }
            Ok(out)
        }
    }
    let mut p = P { s: s.chars().collect(), i: 0 };
    let r = p.nodes(false)?;
    if p.i < p.s.len() {
        return Err(());
    }
    Ok(r)
}

#[derive(Clone, Debug)]
struct Variant {
    pick: HashMap<String, String>,
    toks: Vec<Tok>,
}

/// Every spelling of the English message (one per choice of branches).
fn variants(ns: &[Node], pick: &HashMap<String, String>, num: Option<&str>) -> Result<Vec<Variant>, Fail> {
    let mut acc = vec![Variant { pick: pick.clone(), toks: Vec::new() }];
    for n in ns {
        match n {
            Node::Text(t) => acc.iter_mut().for_each(|v| v.toks.push(Tok::Text(t.clone()))),
            Node::Arg(a) => acc.iter_mut().for_each(|v| v.toks.push(Tok::Arg(a.clone()))),
            Node::Num => {
                let nv = num.ok_or(())?;
                acc.iter_mut().for_each(|v| v.toks.push(Tok::Num(nv.to_string())));
            }
            Node::Choice { name, plural, branches } => {
                // `other` first: when two branches read the same in English but differently in
                // Chinese, the more general `other` is the one kept.
                let mut sels: Vec<&(String, Vec<Node>)> = branches.iter().collect();
                sels.sort_by_key(|b| b.0 != "other");
                let mut next = Vec::new();
                for v in &acc {
                    for (sel, body) in &sels {
                        let mut p = v.pick.clone();
                        p.insert(name.clone(), sel.clone());
                        let nv = if *plural { Some(name.as_str()) } else { num };
                        for sub in variants(body, &p, nv)? {
                            let mut toks = v.toks.clone();
                            toks.extend(sub.toks);
                            next.push(Variant { pick: sub.pick, toks });
                        }
                    }
                }
                acc = next;
                if acc.len() > MAX_VARIANTS {
                    return Err(());
                }
            }
        }
    }
    Ok(acc)
}

/// The Chinese message for the branches one English spelling picked (same branch, else
/// `other`, else the first).
fn zh_variant(ns: &[Node], pick: &HashMap<String, String>, num: Option<&str>) -> Result<Vec<Tok>, Fail> {
    let mut toks = Vec::new();
    for n in ns {
        match n {
            Node::Text(t) => toks.push(Tok::Text(t.clone())),
            Node::Arg(a) => toks.push(Tok::Arg(a.clone())),
            Node::Num => toks.push(Tok::Num(num.ok_or(())?.to_string())),
            Node::Choice { name, plural, branches } => {
                let want = pick.get(name);
                let body = want
                    .and_then(|w| branches.iter().find(|b| &b.0 == w))
                    .or_else(|| branches.iter().find(|b| b.0 == "other"))
                    .or_else(|| branches.first())
                    .map(|b| &b.1)
                    .ok_or(())?;
                let nv = if *plural { Some(name.as_str()) } else { num };
                toks.extend(zh_variant(body, pick, nv)?);
            }
        }
    }
    Ok(toks)
}

/// One English spelling and its Chinese as `(pattern, replacement, index word)`; `None` when it
/// cannot be a rule (only placeholders, two placeholders side by side, an argument only the
/// Chinese has) or would be too loose.
fn to_rule(en: &[Tok], zh: &[Tok]) -> Option<(String, String, String)> {
    let mut pat = String::from("^");
    let mut lits: Vec<String> = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    let mut prev_ph = false;
    for t in en {
        let g = match t {
            Tok::Text(s) => {
                if !s.is_empty() {
                    pat.push_str(&re_esc(s));
                    lits.push(s.clone());
                    prev_ph = false;
                }
                continue;
            }
            Tok::Arg(a) => gname('a', a),
            Tok::Num(n) => gname('n', n),
        };
        if prev_ph {
            return None; // nothing between two placeholders tells them apart
        }
        prev_ph = true;
        if groups.contains(&g) {
            pat.push_str(&format!("\\k<{g}>"));
            continue;
        }
        let body = if matches!(t, Tok::Num(_)) { "\\d[\\d,.\u{a0}]*" } else { ".+?" };
        pat.push_str(&format!("(?<{g}>{body})"));
        groups.push(g);
    }
    pat.push('$');
    let lit = lits.concat();
    if lit.chars().filter(char::is_ascii_alphabetic).count() < 4 || utf16_len(&lit) > RULE_MAX {
        return None;
    }
    // Too loose: one English word and nothing else ("Open $NAME$", "$NAME$ added") would turn
    // unrelated text ("Open Settings", an agent's "Update the docs") half Chinese. Numbers
    // ("3 comments") and marks such as colons, quotes and brackets make it specific enough.
    let joined = lits.join(" ");
    if !groups.is_empty()
        && words(&joined).len() < 2
        && !en.iter().any(|t| matches!(t, Tok::Num(_)))
        && !lit.chars().any(|c| ":：“”\"'(（)）·#%…,，/".contains(c))
    {
        return None;
    }
    let mut rep = String::new();
    for t in zh {
        let g = match t {
            Tok::Text(s) => {
                rep.push_str(&rep_esc(&informal(s)));
                continue;
            }
            Tok::Arg(a) => gname('a', a),
            Tok::Num(n) => gname('n', n),
        };
        if !groups.contains(&g) {
            return None;
        }
        rep.push_str(&format!("$<{g}>"));
    }
    if !has_cjk(&rep) {
        return None; // not translated
    }
    let key = key_word(&lits);
    (!key.is_empty()).then_some((pat, rep, key))
}

/// `$NAME$` placeholders as tokens (`$$` is a literal dollar: rare, skipped).
fn ph_toks(s: &str) -> Result<Vec<Tok>, Fail> {
    if s.contains("$$") {
        return Err(());
    }
    let mut out = Vec::new();
    let mut last = 0;
    for m in ph_re().find_iter(s) {
        if m.start() > last {
            out.push(Tok::Text(s[last..m.start()].to_string()));
        }
        out.push(Tok::Arg(m.as_str()[1..m.as_str().len() - 1].to_uppercase()));
        last = m.end();
    }
    if last < s.len() {
        out.push(Tok::Text(s[last..].to_string()));
    }
    Ok(out)
}

fn flat_toks(ns: Vec<Node>) -> Result<Vec<Tok>, Fail> {
    ns.into_iter()
        .map(|n| match n {
            Node::Text(t) => Ok(Tok::Text(t)),
            Node::Arg(a) => Ok(Tok::Arg(a)),
            _ => Err(()),
        })
        .collect()
}

fn is_icu_choice(s: &str) -> bool {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\{\s*[A-Za-z_]\w*\s*,").expect("valid regex")).is_match(s)
}

fn has_icu_arg(s: &str) -> bool {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"\{[A-Za-z_]\w*\}").expect("valid regex")).is_match(s)
}

/// Pairs the English and Chinese packs (raw JSON text) into a dictionary and rules.
pub fn build(en_json: &str, zh_json: &str) -> Result<Official, String> {
    let en: Pack = serde_json::from_str(en_json).map_err(|e| format!("en.json: {e}"))?;
    let zh: Pack = serde_json::from_str(zh_json).map_err(|e| format!("zh-CN.json: {e}"))?;
    Ok(build_from(&en, &zh))
}

fn build_from(en: &Pack, zh: &Pack) -> Official {
    let zh: HashMap<&str, &str> = zh.0.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    // English -> distinct Chinese spellings, in first-seen order.
    let mut plain: Vec<(String, Vec<String>)> = Vec::new();
    let mut plain_at: HashMap<String, usize> = HashMap::new();
    // pattern -> (replacement, index word, conflicting)
    let mut rules: Vec<(String, String, String, bool)> = Vec::new();
    let mut rule_at: HashMap<String, usize> = HashMap::new();
    let mut st = Stats::default();
    let mut add_plain = |k: &str, v: String, plain: &mut Vec<(String, Vec<String>)>| {
        let i = *plain_at.entry(k.to_string()).or_insert_with(|| {
            plain.push((k.to_string(), Vec::new()));
            plain.len() - 1
        });
        if !plain[i].1.contains(&v) {
            plain[i].1.push(v);
        }
    };
    let mut add_rule =
        |r: (String, String, String), rules: &mut Vec<(String, String, String, bool)>| match rule_at.get(&r.0) {
            Some(&i) => {
                if rules[i].1 != r.1 {
                    rules[i].3 = true;
                }
            }
            None => {
                rule_at.insert(r.0.clone(), rules.len());
                rules.push((r.0, r.1, r.2, false));
            }
        };
    for (id, e) in &en.0 {
        let z = zh.get(id.as_str()).copied().unwrap_or("");
        if e.is_empty() || z.is_empty() {
            continue;
        }
        st.messages += 1;
        if z == e
            || !e.chars().any(|c| c.is_ascii_alphabetic())
            || !has_cjk(z)
            || keeps_english(e)
            || SKIP.contains(&e.trim())
            || utf16_len(e) > 1000
        {
            st.skipped += 1;
            continue;
        }
        let res: Result<(), Fail> = (|| {
            if !e.contains(['{', '$']) {
                add_plain(e.trim(), informal(z.trim()), &mut plain);
                return Ok(());
            }
            if is_icu_choice(e) {
                let en_ast = parse_icu(&ph_to_icu(e))?;
                let zh_ast = parse_icu(&ph_to_icu(z))?;
                let mut n = 0;
                for v in variants(&en_ast, &HashMap::new(), None)? {
                    if let Some(r) = to_rule(&v.toks, &zh_variant(&zh_ast, &v.pick, None)?) {
                        add_rule(r, &mut rules);
                        n += 1;
                    }
                }
                if n == 0 {
                    st.skipped += 1;
                }
                return Ok(());
            }
            let toks = if has_icu_arg(e) { flat_toks(parse_icu(&ph_to_icu(e))?)? } else { ph_toks(e)? };
            let ztoks = if has_icu_arg(z) { flat_toks(parse_icu(&ph_to_icu(z))?)? } else { ph_toks(z)? };
            if toks.iter().all(|t| matches!(t, Tok::Text(_))) {
                // Only a `$` or `{` character in plain text (a price, say).
                add_plain(e.trim(), informal(z.trim()), &mut plain);
                return Ok(());
            }
            match to_rule(&toks, &ztoks) {
                Some(r) => add_rule(r, &mut rules),
                None => st.skipped += 1,
            }
            Ok(())
        })();
        if res.is_err() {
            st.skipped += 1;
        }
    }
    let mut dict = BTreeMap::new();
    for (k, set) in plain {
        if set.len() > 1 {
            // Two official translations of one English text (different meanings in different
            // places): whole-text replacement cannot tell them apart.
            st.ambiguous += 1;
            continue;
        }
        dict.insert(k, set.into_iter().next().unwrap_or_default());
    }
    let mut out = Vec::new();
    for (p, r, k, bad) in rules {
        if bad {
            st.ambiguous += 1;
            continue;
        }
        out.push((p, r, k));
    }
    st.plain = dict.len();
    st.rules = out.len();
    Official { v: String::new(), at: 0, dict, rules: out, stats: st }
}

/// Main-window dictionary and rules: ours (bundled or online, JSON text) win over the plugin
/// marketplace translations, which win over the official pack, whose rules come last with their
/// index words.
pub fn merge(
    dict: &str,
    rules: &str,
    market: Option<&BTreeMap<String, String>>,
    off: Option<&Official>,
) -> Result<(String, String), String> {
    let ours: BTreeMap<String, String> = serde_json::from_str(dict).map_err(|e| e.to_string())?;
    let mut d = off.map(|o| o.dict.clone()).unwrap_or_default();
    d.extend(market.into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
    d.extend(ours);
    let mut r: Vec<Value> = serde_json::from_str(rules).map_err(|e| e.to_string())?;
    r.extend(
        off.into_iter()
            .flat_map(|o| &o.rules)
            .map(|(p, rep, k)| Value::from(vec![p.as_str(), rep.as_str(), k.as_str()])),
    );
    Ok((serde_json::to_string(&d).map_err(|e| e.to_string())?, serde_json::to_string(&r).map_err(|e| e.to_string())?))
}

// ---------------------------------------------------------------- loading in the sidecar

/// Evaluated in a main window: the front-end version, and both packs unless the cached ones
/// (`have`) are of that version already. Only reads from this Antigravity, never the network.
pub fn catalog_expr(have: Option<&str>) -> String {
    let have = serde_json::to_string(&have).unwrap_or_else(|_| "null".into());
    format!(
        r#"(async (have) => {{
  const ver = () => {{
    const u = [...document.scripts].map((s) => s.src).find((x) => /\/main\.js\?v=/.test(x || ''));
    return u ? new URL(u).searchParams.get('v') || '' : '';
  }};
  // The main.js tag may not be there yet on a page that is still loading: wait up to 5 seconds.
  let v = ver();
  for (let i = 0; i < 10 && !v; i++) {{ await new Promise((r) => setTimeout(r, 500)); v = ver(); }}
  // Without a version nothing says the cached packs are current: read them again.
  if (v && v === have) return {{ v, same: true }};
  const q = v ? '?v=' + encodeURIComponent(v) : '';
  const get = async (p) => {{
    const c = new AbortController();
    const t = setTimeout(() => c.abort(), 20000);
    try {{
      const r = await fetch(p + q, {{ cache: 'no-cache', credentials: 'omit', referrerPolicy: 'no-referrer', signal: c.signal }});
      if (!r.ok) throw new Error(p + ' HTTP ' + r.status);
      const text = await r.text();
      if (text.length > 8 * 1024 * 1024) throw new Error(p + ' too large');
      return text;
    }} finally {{ clearTimeout(t); }}
  }};
  try {{ return {{ v, en: await get('/i18n/en.json'), zh: await get('/i18n/zh-CN.json') }}; }}
  catch (e) {{ return {{ v, err: String((e && e.message) || e).slice(0, 120) }}; }}
}})({have})"#
    )
}

#[derive(Default)]
struct Loader {
    plugin_data: Option<PathBuf>,
    busy: bool,
    err: String,
    retry_at: Option<Instant>,
}

fn loader() -> &'static Mutex<Loader> {
    static L: OnceLock<Mutex<Loader>> = OnceLock::new();
    L.get_or_init(Mutex::default)
}

/// Reads the cached pack from the plugin data directory (called once at startup).
pub fn init(plugin_data: &Path) -> Option<Arc<Official>> {
    if let Ok(mut l) = loader().lock() {
        l.plugin_data = Some(plugin_data.to_path_buf());
    }
    let text = std::fs::read_to_string(plugin_data.join(CACHE_FILE)).ok()?;
    let o: Official = serde_json::from_str(&text).ok()?;
    (!o.dict.is_empty() || !o.rules.is_empty()).then(|| Arc::new(o))
}

/// Claims the next read of the packs for one page; `false` while another page reads them or
/// after a failure, until [`RETRY_AFTER`] has passed.
pub fn try_claim() -> bool {
    let Ok(mut l) = loader().lock() else { return false };
    if l.busy || l.retry_at.is_some_and(|t| Instant::now() < t) {
        return false;
    }
    l.busy = true;
    true
}

/// What a page answered to [`catalog_expr`]: `Ok(Some(_))` for newly built packs, `Ok(None)` when
/// the cached ones are current, `Err` when the packs could not be read or built.
pub fn finish(answer: &Value) -> Result<Option<Official>, String> {
    let res = (|| {
        if !answer.is_object() {
            return Err("no answer from the page".to_string());
        }
        if answer["same"] == true {
            return Ok(None);
        }
        if let Some(e) = answer["err"].as_str() {
            return Err(e.chars().take(120).collect());
        }
        let (Some(en), Some(zh)) = (answer["en"].as_str(), answer["zh"].as_str()) else {
            return Err("no packs".to_string());
        };
        let t0 = Instant::now();
        let mut o = build(en, zh)?;
        if o.stats.plain + o.stats.rules < 50 {
            return Err("too few entries".to_string());
        }
        o.v = answer["v"].as_str().unwrap_or("").to_string();
        o.at = chrono::Utc::now().timestamp_millis();
        eprintln!(
            "[agy-statusline] official zh-CN pack (v={}): {} entries, {} rules, {} ambiguous, {} skipped ({} ms)",
            if o.v.is_empty() { "?" } else { &o.v },
            o.stats.plain,
            o.stats.rules,
            o.stats.ambiguous,
            o.stats.skipped,
            t0.elapsed().as_millis()
        );
        Ok(Some(o))
    })();
    if let Ok(mut l) = loader().lock() {
        l.busy = false;
        match &res {
            Ok(Some(o)) => {
                l.err.clear();
                l.retry_at = None;
                if let (Some(pd), Ok(s)) = (l.plugin_data.clone(), serde_json::to_string(o)) {
                    let _ = std::fs::create_dir_all(&pd);
                    let _ = crate::config::write_atomic(&pd.join(CACHE_FILE), &s);
                }
            }
            Ok(None) => {
                l.err.clear();
                l.retry_at = None;
            }
            Err(e) => {
                eprintln!("[agy-statusline] official zh-CN pack not loaded: {e}");
                l.err = e.clone();
                l.retry_at = Some(Instant::now() + RETRY_AFTER);
            }
        }
    }
    res
}

/// Releases a claim without an answer (the page went away).
pub fn release() {
    if let Ok(mut l) = loader().lock() {
        l.busy = false;
    }
}

/// The last error, for the side panel.
pub fn last_error() -> String {
    loader().lock().map(|l| l.err.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `[(en, zh)]` as two packs with numbered ids; `None` leaves the Chinese out.
    fn pack(pairs: &[(&str, Option<&str>)]) -> (Pack, Pack) {
        let (mut en, mut zh) = (Vec::new(), Vec::new());
        for (i, (e, z)) in pairs.iter().enumerate() {
            en.push(((i + 1).to_string(), e.to_string()));
            if let Some(z) = z {
                zh.push(((i + 1).to_string(), z.to_string()));
            }
        }
        (Pack(en), Pack(zh))
    }

    fn built(pairs: &[(&str, &str)]) -> Official {
        let p: Vec<(&str, Option<&str>)> = pairs.iter().map(|(e, z)| (*e, Some(*z))).collect();
        let (en, zh) = pack(&p);
        build_from(&en, &zh)
    }

    /// Applies the rules the way the translator does, with a JavaScript-compatible subset:
    /// named groups, `\k<name>` back references and `$<name>` / `$$` in replacements.
    fn apply(rules: &[(String, String, String)], t: &str) -> Option<String> {
        for (p, rep, _) in rules {
            // Rust's regex has no back references; the rules here have none.
            assert!(!p.contains("\\k<"), "test helper cannot run back references");
            let re = regex::Regex::new(&p.replace("(?<", "(?P<")).unwrap();
            if let Some(c) = re.captures(t) {
                let mut out = String::new();
                let mut it = rep.chars().peekable();
                while let Some(ch) = it.next() {
                    if ch != '$' {
                        out.push(ch);
                        continue;
                    }
                    match it.peek() {
                        Some('$') => {
                            it.next();
                            out.push('$');
                        }
                        Some('<') => {
                            it.next();
                            let name: String = it.by_ref().take_while(|&c| c != '>').collect();
                            out.push_str(c.name(&name).map_or("", |m| m.as_str()));
                        }
                        _ => out.push('$'),
                    }
                }
                return Some(out);
            }
        }
        None
    }

    #[test]
    fn plain_text_goes_into_the_dictionary_with_informal_you() {
        let (en, zh) = pack(&[
            ("Allow access to this resource?", Some("允许访问此资源吗？")),
            ("Your quota for this model is running low.", Some("您使用此模型的配额即将用完。")),
            ("Skill", Some("Skill")),
            ("MCP", Some("MCP")),
            ("Untranslated in zh", None),
        ]);
        let o = build_from(&en, &zh);
        assert_eq!(o.dict.len(), 2);
        assert_eq!(o.dict["Allow access to this resource?"], "允许访问此资源吗？");
        assert_eq!(o.dict["Your quota for this model is running low."], "你使用此模型的配额即将用完。");
        assert_eq!(o.stats.plain, 2);
    }

    #[test]
    fn feature_names_ambiguous_words_and_icon_names_stay_english() {
        let o = built(&[
            ("Export artifact", "导出产物"),
            ("Turbo mode", "极速模式"),
            ("New Coordinator", "新建协调者"),
            ("Swarm settings", "蜂群设置"),
            ("Plan", "计划"),
            ("System", "系统"),
            ("Robot", "机器人"),
            ("Export file", "导出文件"),
        ]);
        assert_eq!(o.dict.keys().collect::<Vec<_>>(), ["Export file"]);
    }

    #[test]
    fn two_official_translations_of_one_text_are_dropped() {
        let o = built(&[("Now", "现在"), ("Now", "当前"), ("Later", "稍后"), ("Later", "稍后")]);
        assert_eq!(o.dict.len(), 1);
        assert_eq!(o.dict["Later"], "稍后");
        assert_eq!(o.stats.ambiguous, 1);
    }

    #[test]
    fn placeholders_become_rules_matched_by_name_with_the_longest_word_as_index() {
        let o = built(&[
            (
                "Moved queued message to position $POSITION$ of $TOTAL$",
                "已将排队消息移至第 $POSITION$ 位（共 $TOTAL$ 条）",
            ),
            (
                "Couldn't load older messages, showing $CURRENT$ of $TOTAL$",
                "无法加载较早的消息，已显示 $CURRENT$ 条，共 $TOTAL$ 条",
            ),
            ("$TOTAL$ files changed in $NAME$", "$NAME$ 中有 $TOTAL$ 个文件已更改"),
            ("Price is $5 per month", "每月 $5"),
        ]);
        let r = &o.rules;
        assert_eq!(
            apply(r, "Moved queued message to position 2 of 7").as_deref(),
            Some("已将排队消息移至第 2 位（共 7 条）")
        );
        assert_eq!(
            apply(r, "Couldn't load older messages, showing 40 of 120").as_deref(),
            Some("无法加载较早的消息，已显示 40 条，共 120 条")
        );
        assert_eq!(apply(r, "3 files changed in my-app").as_deref(), Some("my-app 中有 3 个文件已更改"));
        assert_eq!(r[0].2, "position");
        assert_eq!(apply(r, "Moved queued message somewhere else"), None);
        assert_eq!(o.dict["Price is $5 per month"], "每月 $5");
    }

    #[test]
    fn loose_rules_are_dropped_and_marked_ones_kept() {
        let o = built(&[
            ("Open $NAME$", "打开“$NAME$”"),
            ("$SKILL_NAME$ added", "已添加“$SKILL_NAME$”"),
            ("Error: $DETAILS$", "错误：$DETAILS$"),
            ("Deleted \"$NAME$\".", "已删除“$NAME$”。"),
            ("{COUNT, plural, =1 {# comment} other {# comments}}", "{COUNT, plural, other {# 条评论}}"),
            ("$A$$B$ joined", "$A$$B$ 已加入"),
            ("$SIZE$ MB", "$SIZE$ MB"),
        ]);
        let r = &o.rules;
        assert_eq!(apply(r, "Open Settings"), None);
        assert_eq!(apply(r, "Update the docs added"), None);
        assert_eq!(apply(r, "Error: disk full").as_deref(), Some("错误：disk full"));
        assert_eq!(apply(r, "Deleted \"nightly\".").as_deref(), Some("已删除“nightly”。"));
        assert_eq!(apply(r, "1 comment").as_deref(), Some("1 条评论"));
        assert_eq!(apply(r, "1,234 comments").as_deref(), Some("1,234 条评论"));
        assert_eq!(apply(r, "ab joined"), None);
    }

    #[test]
    fn icu_plural_and_select_give_one_rule_per_branch() {
        let o = built(&[
            (
                "{COUNT, plural, =1 {Show {batchCount} more (# remaining)} other {Show {batchCount} more (# remaining)}}",
                "{COUNT, plural, =1 {再显示 {batchCount} 项（还剩 # 项）} other {再显示 {batchCount} 项（还剩 # 项）}}",
            ),
            (
                "{COUNT, plural, =1 {Message pending. Waiting for agent to stop.} other {Message pending. # messages pending. Waiting for agent to stop.}}",
                "{COUNT, plural, =1 {消息待发送。正在等待智能体停止。} other {消息待发送。共有 # 条待发送消息。正在等待智能体停止。}}",
            ),
            (
                "{COUNT, plural, one {# hidden host} other {# hidden hosts}}",
                "{COUNT, plural, other {# 台已隐藏的主机}}",
            ),
            (
                "{MODE, select, on {Sync is on for $NAME$} other {Sync is off for $NAME$}}",
                "{MODE, select, on {$NAME$ 已开启同步} other {$NAME$ 已关闭同步}}",
            ),
            ("{COUNT, plural, other {It''s # items}}", "{COUNT, plural, other {共 # 项}}"),
        ]);
        let r = &o.rules;
        assert_eq!(apply(r, "Show 20 more (35 remaining)").as_deref(), Some("再显示 20 项（还剩 35 项）"));
        assert_eq!(
            apply(r, "Message pending. Waiting for agent to stop.").as_deref(),
            Some("消息待发送。正在等待智能体停止。")
        );
        assert_eq!(
            apply(r, "Message pending. 3 messages pending. Waiting for agent to stop.").as_deref(),
            Some("消息待发送。共有 3 条待发送消息。正在等待智能体停止。")
        );
        assert_eq!(apply(r, "1 hidden host").as_deref(), Some("1 台已隐藏的主机"));
        assert_eq!(apply(r, "4 hidden hosts").as_deref(), Some("4 台已隐藏的主机"));
        assert_eq!(apply(r, "Sync is on for laptop").as_deref(), Some("laptop 已开启同步"));
        assert_eq!(apply(r, "Sync is off for laptop").as_deref(), Some("laptop 已关闭同步"));
        assert_eq!(apply(r, "It's 3 items"), None);
    }

    #[test]
    fn conflicting_rules_and_chinese_only_arguments_are_dropped() {
        let o = built(&[
            ("Waiting for $NAME$ to finish", "正在等待 $NAME$ 完成"),
            ("Waiting for $NAME$ to finish", "等待 $NAME$ 结束"),
            ("Connecting to the $HOST$ server", "正在连接 $HOST$ 服务器（$PORT$）"),
        ]);
        assert!(o.rules.is_empty());
        assert_eq!(o.stats.ambiguous, 1);
    }

    #[test]
    fn packs_keep_javascript_key_order() {
        let en: Pack = serde_json::from_str(
            r#"{"b": {"message": "B"}, "10": {"message": "Ten"}, "a": {"message": "A"}, "2": {"message": "Two"}}"#,
        )
        .unwrap();
        let ids: Vec<&str> = en.0.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(ids, ["2", "10", "b", "a"]);
        let built =
            build(r#"{"1": {"message": "Hello there", "placeholders": {}}}"#, r#"{"1": {"message": "你好"}}"#).unwrap();
        assert_eq!(built.dict["Hello there"], "你好");
    }

    #[test]
    fn merge_puts_ours_first_and_official_rules_last() {
        let mut off = Official::default();
        off.dict.insert("Settings".into(), "设定（官方）".into());
        off.dict.insert("New text".into(), "新文字".into());
        off.rules.push(("^x$".into(), "y".into(), "xx".into()));
        let (d, r) = merge(r#"{"Settings":"设置","Old":"旧"}"#, r#"[["^a$","b"]]"#, None, Some(&off)).unwrap();
        let d: BTreeMap<String, String> = serde_json::from_str(&d).unwrap();
        assert_eq!(d["Settings"], "设置");
        assert_eq!(d["New text"], "新文字");
        assert_eq!(d["Old"], "旧");
        assert_eq!(r, r#"[["^a$","b"],["^x$","y","xx"]]"#);
        // Marketplace translations sit between ours and the official pack, with or without it.
        let market = BTreeMap::from([
            ("Settings".to_string(), "市场".to_string()),
            ("New text".to_string(), "市场文字".to_string()),
            ("Read mail.".to_string(), "读邮件。".to_string()),
        ]);
        let get = |off: Option<&Official>| -> BTreeMap<String, String> {
            serde_json::from_str(&merge(r#"{"Settings":"设置"}"#, "[]", Some(&market), off).unwrap().0).unwrap()
        };
        let d = get(Some(&off));
        assert_eq!((d["Settings"].as_str(), d["New text"].as_str()), ("设置", "市场文字"));
        let d = get(None);
        assert_eq!((d.len(), d["Read mail."].as_str()), (3, "读邮件。"));
    }

    #[test]
    fn answers_from_the_page() {
        assert!(matches!(finish(&serde_json::json!({ "v": "1", "same": true })), Ok(None)));
        assert_eq!(
            finish(&serde_json::json!({ "v": "1", "err": "/i18n/en.json HTTP 404" })).unwrap_err(),
            "/i18n/en.json HTTP 404"
        );
        assert_eq!(finish(&serde_json::json!({ "v": "1", "en": "{}", "zh": "{}" })).unwrap_err(), "too few entries");
        assert!(finish(&Value::Null).is_err());
        let expr = catalog_expr(Some("abc"));
        assert!(expr.contains("})(\"abc\")") && expr.contains("/i18n/zh-CN.json"));
        assert!(catalog_expr(None).ends_with("})(null)"));
        // A page without a version yet is waited for, and never counts as the cached version.
        assert!(expr.contains("i < 10 && !v") && expr.contains("if (v && v === have)"));
    }
}
