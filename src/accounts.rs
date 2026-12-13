//! Account switches: which spending on this machine belongs to the account a weekly quota cycle
//! is for (ported from `agy-zh-pack` v2.0.29–v2.0.30 `lib/accounts.mjs`).
//!
//! Quotas are per Google account, but the conversation and `agy CLI` databases carry no account.
//! Dividing the whole cycle's spend by the current account's used fraction is meaningless once
//! another account was used in the same cycle, so after a switch the cap only uses what matches:
//! the spend in the periods the account was in use ÷ the used fraction added in those periods.
//!
//! When an account was in use comes from two places:
//! - desktop: every quota reading is recorded under its account (`quota-samples.json`). Two
//!   consecutive readings of this account with no other account seen in between delimit a period
//!   of this account; a gap in which another account was seen belongs to neither (the switch time
//!   is unknown);
//! - `agy CLI`: its log has an `applyAuthResult: email=…` line per sign-in. While the CLI is signed
//!   in to another account, CLI calls do not count. Emails are hashed in memory only (the same
//!   FNV-1a key as [`crate::usage::AccountInfo`]); nothing about them is stored or logged.

use crate::quota::same_period;
use crate::usage::fnv1a_hex;
use chrono::{Datelike, Local, TimeZone};
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// A CLI sign-in: (epoch ms, account key).
pub type Login = (i64, String);

/// A period in which the CLI was signed in to another account: `[from, to)`, `to = None` = until now.
pub type Off = (i64, Option<i64>);

/// After a switch, the current account must have added this much used fraction before a cap is
/// inferred: readings jitter by about half a point (64.24% → 63.78% seen upstream), so 1% gave
/// caps anywhere between $522 and $928.
pub const MIX_MIN_USED: f64 = 0.05;
/// Below this the cap is shown as rough.
pub const MIX_ROUGH_USED: f64 = 0.10;

pub fn acct_key(email: &str) -> String {
    fnv1a_hex(&email.trim().to_lowercase())
}

static LOGIN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[IWEF](\d\d)(\d\d) (\d\d):(\d\d):(\d\d)\.\d+ [^\n]*?\bapplyAuthResult: email=([^,\s@]+@[^,\s]+)")
        .expect("login regex")
});

/// Sign-ins in a CLI log. Log times are local and carry no year (`I1212 11:45:38.341238 …`): the
/// year is the file's modification year, or the one before for months after it (a log spanning
/// New Year).
pub fn parse_logins(text: &str, mtime_ms: i64) -> Vec<Login> {
    let Some(reference) = Local.timestamp_millis_opt(mtime_ms).single() else { return Vec::new() };
    let mut out = Vec::new();
    for c in LOGIN_RE.captures_iter(text) {
        let n = |i: usize| c[i].parse::<u32>().unwrap_or(0);
        let (mo, d, hh, mi, ss) = (n(1), n(2), n(3), n(4), n(5));
        let year = reference.year() - i32::from(mo > reference.month());
        let Some(t) = Local.with_ymd_and_hms(year, mo, d, hh, mi, ss).earliest() else { continue };
        out.push((t.timestamp_millis(), acct_key(&c[6])));
    }
    out
}

/// Periods within `[start, end]` in which the CLI was signed in to another account. Before the
/// first known sign-in the account is unknown and counted as this one.
pub fn cli_off(logins: &[Login], key: &str, start: i64, end: i64) -> Vec<Off> {
    let mut l: Vec<&Login> = logins.iter().collect();
    l.sort_by_key(|x| x.0);
    let mut out: Vec<Off> = Vec::new();
    for (i, (at, k)) in l.iter().map(|x| (x.0, &x.1)).enumerate() {
        if k == key {
            continue;
        }
        let a = start.max(at);
        let next = l.get(i + 1).map_or(i64::MAX, |x| x.0);
        if next <= a || a >= end {
            continue;
        }
        let b = (next < end).then_some(next);
        match out.last_mut() {
            Some(last) if last.1 == Some(a) => last.1 = b,
            _ => out.push((a, b)),
        }
    }
    out
}

/// A period of this account: `[from, to)` and the used fraction at both ends. `to` and `u1` are
/// `None` for a period lasting until now (the caller uses the latest reading).
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub from: i64,
    pub to: Option<i64>,
    pub u0: f64,
    pub u1: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub spans: Vec<Span>,
    pub off: Vec<Off>,
}

impl Mix {
    /// Whether a CLI call at `at` was made while the CLI was signed in to another account.
    pub fn cli_off_at(&self, at: i64) -> bool {
        self.off.iter().any(|&(a, b)| at >= a && b.is_none_or(|b| at < b))
    }
}

/// Inputs of [`account_spans`] for one account, one bucket and one cycle.
pub struct SpanInput<'a> {
    /// This account's readings of this bucket: (at, used, reset).
    pub mine: &'a [(i64, f64, i64)],
    /// When other accounts were seen.
    pub others: &'a [i64],
    pub logins: &'a [Login],
    pub key: &'a str,
    /// Cycle start, until when (now, or the cycle's end), and the cycle's reset time.
    pub start: i64,
    pub end: i64,
    pub reset: i64,
    /// Another account was seen in the daily records on days whose readings have expired (kept
    /// 8 days): until this account's first remaining reading, whose spend it was is unknown.
    pub day_other: bool,
}

/// `None`: only this account was seen in the cycle, so the whole cycle's spend counts as before.
pub fn account_spans(i: &SpanInput<'_>) -> Option<Mix> {
    let off = cli_off(i.logins, i.key, i.start, i.end);
    let mut seen: Vec<i64> = i.others.iter().copied().filter(|&t| t >= i.start && t <= i.end).collect();
    seen.sort_unstable();
    if seen.is_empty() && !i.day_other {
        return (!off.is_empty())
            .then(|| Mix { spans: vec![Span { from: i.start, to: None, u0: 0.0, u1: None }], off });
    }
    let mut list: Vec<(i64, f64)> = i
        .mine
        .iter()
        .filter(|x| x.0 >= i.start && x.0 <= i.end && same_period(x.2, i.reset))
        .map(|x| (x.0, x.1))
        .collect();
    list.sort_by_key(|x| x.0);
    let mut spans = Vec::new();
    // `j`: how many sightings of other accounts precede the previous reading.
    let (mut j, mut n) = (0, 0);
    // The cycle starts at 0% used; with an unknown stretch at the start, at the first reading.
    let mut cur = if i.day_other {
        let Some(&(t, used)) = list.first() else { return Some(Mix { spans: Vec::new(), off }) };
        n = seen.partition_point(|&s| s < t);
        j = n;
        Span { from: t, to: Some(t), u0: used, u1: Some(used) }
    } else {
        Span { from: i.start, to: Some(i.start), u0: 0.0, u1: Some(0.0) }
    };
    for (t, used) in list {
        while n < seen.len() && seen[n] < t {
            n += 1;
        }
        if n > j {
            spans.push(cur);
            cur = Span { from: t, to: Some(t), u0: used, u1: Some(used) };
        } else {
            cur.to = Some(t);
            cur.u1 = Some(used);
        }
        j = n;
    }
    if j == seen.len() {
        // No other account since the last reading: this period lasts until now.
        cur.to = None;
        cur.u1 = None;
    }
    spans.push(cur);
    spans.retain(|s| s.to.is_none_or(|to| to > s.from));
    Some(Mix { spans, off })
}

/// The used fraction a mix's periods added; open-ended periods end at `latest`.
pub fn mix_used(mix: &Mix, latest: f64) -> f64 {
    mix.spans.iter().map(|s| (s.u1.unwrap_or(latest) - s.u0).max(0.0)).sum()
}

// ---------------------------------------------------------------- CLI log reader

/// Logs not modified for this long are skipped (as long as quota readings are kept).
const LOG_KEEP_MS: i64 = 8 * 86_400_000;
const LOG_EVERY_MS: i64 = 30_000;
/// Re-read this much before the previous end in case it stopped mid-line.
const LOG_OVERLAP: u64 = 1024;
const LOG_READ_MAX: u64 = 32 * 1024 * 1024;

#[derive(Default)]
struct LogFile {
    size: u64,
    logins: Vec<Login>,
}

#[derive(Default)]
struct LoginCache {
    at_ms: i64,
    files: HashMap<String, LogFile>,
    list: Vec<Login>,
}

static LOGINS: LazyLock<Mutex<LoginCache>> = LazyLock::new(Mutex::default);

/// CLI sign-ins from `<cli dir>/log/cli-*.log`, read incrementally and at most every 30s.
pub fn cli_logins(cli_dir: &Path, now_ms: i64) -> Vec<Login> {
    LOGINS.lock().map(|mut c| c.refresh(cli_dir, now_ms)).unwrap_or_default()
}

impl LoginCache {
    fn refresh(&mut self, cli_dir: &Path, now_ms: i64) -> Vec<Login> {
        let c = self;
        if c.at_ms > 0 && now_ms - c.at_ms < LOG_EVERY_MS {
            return c.list.clone();
        }
        c.at_ms = now_ms;
        let Ok(rd) = std::fs::read_dir(cli_dir.join("log")) else {
            c.files.clear();
            c.list.clear();
            return Vec::new();
        };
        let mut names = Vec::new();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("cli-") && name.ends_with(".log") {
                names.push((name, e.path()));
            }
        }
        c.files.retain(|n, _| names.iter().any(|(m, _)| m == n));
        for (name, path) in names {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            if now_ms - mtime > LOG_KEEP_MS {
                continue;
            }
            let f = c.files.entry(name).or_default();
            let size = meta.len();
            if size == f.size {
                continue;
            }
            if size < f.size {
                *f = LogFile::default();
            }
            let from = f.size.saturating_sub(LOG_OVERLAP);
            let Some(buf) = read_from(&path, from, (size - from).min(LOG_READ_MAX)) else { continue };
            // Only complete lines: a line still being written could end mid-email. The rest is read
            // again next time.
            let Some(end) = buf.iter().rposition(|&b| b == b'\n').map(|i| i + 1) else { continue };
            for x in parse_logins(&String::from_utf8_lossy(&buf[..end]), mtime) {
                if !f.logins.contains(&x) {
                    f.logins.push(x);
                }
            }
            f.size = from + end as u64;
        }
        let mut list: Vec<Login> = c.files.values().flat_map(|f| f.logins.iter().cloned()).collect();
        list.sort();
        c.list = list.clone();
        list
    }
}

fn read_from(path: &Path, from: u64, len: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut buf = Vec::with_capacity(len as usize);
    f.take(len).read_to_end(&mut buf).ok()?;
    Some(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;
    const T: i64 = 1_765_000_000_000;

    fn input<'a>(mine: &'a [(i64, f64, i64)], others: &'a [i64], logins: &'a [Login]) -> SpanInput<'a> {
        SpanInput { mine, others, logins, key: "me", start: T, end: T + 100 * H, reset: T + 168 * H, day_other: false }
    }

    #[test]
    fn acct_key_matches_the_page_hash() {
        // Same FNV-1a as `AccountInfo::key` and upstream `acctKey`.
        assert_eq!(acct_key(" A@B.com "), fnv1a_hex("a@b.com"));
        assert_eq!(acct_key(""), "811c9dc5");
    }

    #[test]
    fn parses_cli_sign_ins_and_the_year_across_new_year() {
        let log = "I1212 11:45:38.341238 12 auth.go:88] applyAuthResult: email=Someone@Example.com, tier=pro\n\
                   I1212 11:46:00.000001 12 other.go:1] unrelated email=x@y.z\n\
                   W1231 23:59:59.1 7 auth.go:88] applyAuthResult: email=b@c.d\n";
        let mtime = Local.with_ymd_and_hms(2027, 1, 2, 0, 0, 0).unwrap().timestamp_millis();
        let l = parse_logins(log, mtime);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].1, acct_key("someone@example.com"));
        assert_eq!(l[0].0, Local.with_ymd_and_hms(2026, 12, 12, 11, 45, 38).unwrap().timestamp_millis());
        assert_eq!(l[1].0, Local.with_ymd_and_hms(2026, 12, 31, 23, 59, 59).unwrap().timestamp_millis());
        assert!(parse_logins("no sign-ins here", mtime).is_empty());
    }

    #[test]
    fn cli_logins_reads_only_complete_lines() {
        let dir = std::env::temp_dir().join(format!("agy-cli-logins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("log")).unwrap();
        let file = dir.join("log").join("cli-1.log");
        let line = "I1212 11:45:38.341238 12 auth.go:88] applyAuthResult: email=me@example.com, tier=pro\n";
        // Caught mid-write: the address is cut off and must not become a sign-in.
        std::fs::write(&file, &line[..line.find("@exa").unwrap() + 4]).unwrap();
        let now = Local::now().timestamp_millis();
        let mut c = LoginCache::default();
        assert!(c.refresh(&dir, now).is_empty());
        std::fs::write(&file, line).unwrap();
        let l = c.refresh(&dir, now + LOG_EVERY_MS);
        assert_eq!(l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), vec![acct_key("me@example.com").as_str()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_off_merges_other_account_periods() {
        let l = vec![
            (T + H, "other".into()),
            (T + 2 * H, "third".into()),
            (T + 3 * H, "me".into()),
            (T + 5 * H, "x".into()),
        ];
        assert_eq!(cli_off(&l, "me", T, T + 10 * H), vec![(T + H, Some(T + 3 * H)), (T + 5 * H, None)]);
        // Signed in elsewhere before the cycle started.
        let l = vec![(T - H, "other".into()), (T + H, "me".into())];
        assert_eq!(cli_off(&l, "me", T, T + 10 * H), vec![(T, Some(T + H))]);
        assert!(cli_off(&[(T, "me".into())], "me", T, T + H).is_empty());
    }

    #[test]
    fn single_account_cycles_keep_the_old_formula() {
        assert_eq!(account_spans(&input(&[(T + H, 0.1, T + 168 * H)], &[], &[])), None);
        // Readings expired but the daily records saw another account: no spans to go by.
        let i = SpanInput { day_other: true, ..input(&[], &[], &[]) };
        assert_eq!(account_spans(&i), Some(Mix { spans: vec![], off: vec![] }));
        // Only the CLI was elsewhere: the whole cycle, minus those CLI calls.
        let logins = vec![(T + H, "other".into()), (T + 2 * H, "me".into())];
        let m = account_spans(&input(&[], &[], &logins)).unwrap();
        assert_eq!(m.spans, vec![Span { from: T, to: None, u0: 0.0, u1: None }]);
        assert!(m.cli_off_at(T + H) && !m.cli_off_at(T + 2 * H));
    }

    #[test]
    fn splits_the_cycle_around_other_accounts() {
        let r = T + 168 * H;
        let mine = [
            (T + H, 0.02, r),
            (T + 2 * H, 0.05, r),
            (T + 10 * H, 0.40, r),
            (T + 11 * H, 0.45, r),
            (T + 12 * H, 0.47, r),
        ];
        // Another account was read between 2h and 10h.
        let m = account_spans(&input(&mine, &[T + 5 * H], &[])).unwrap();
        assert_eq!(
            m.spans,
            vec![
                Span { from: T, to: Some(T + 2 * H), u0: 0.0, u1: Some(0.05) },
                Span { from: T + 10 * H, to: None, u0: 0.40, u1: None },
            ]
        );
        // 5% before the switch, 10% after it (latest reading 50%).
        assert!((mix_used(&m, 0.50) - 0.15).abs() < 1e-9);
        // The other account was seen last: the period after the last reading is not ours.
        let m = account_spans(&input(&mine, &[T + 5 * H, T + 13 * H], &[])).unwrap();
        assert_eq!(m.spans[1], Span { from: T + 10 * H, to: Some(T + 12 * H), u0: 0.40, u1: Some(0.47) });
        // Another account was seen on days whose readings expired: the stretch before this
        // account's first remaining reading is not counted as its own.
        let i = SpanInput { day_other: true, ..input(&mine, &[T + 5 * H], &[]) };
        let m = account_spans(&i).unwrap();
        assert_eq!(m.spans[0], Span { from: T + H, to: Some(T + 2 * H), u0: 0.02, u1: Some(0.05) });
        let i = SpanInput { day_other: true, ..input(&mine, &[], &[]) };
        assert_eq!(account_spans(&i).unwrap().spans, vec![Span { from: T + H, to: None, u0: 0.02, u1: None }]);
        // Readings of an earlier period of the bucket are ignored.
        let stale = [(T + 20 * H, 0.9, r - 100 * H)];
        let m = account_spans(&input(&stale, &[T + 5 * H], &[])).unwrap();
        assert_eq!(m.spans, vec![]);
    }
}
