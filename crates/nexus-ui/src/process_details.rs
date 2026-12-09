//! Process details and history helpers (UX plan step 7c).
//!
//! The history ring buffer and its eviction are pure. The details lookup runs
//! `ps` on a worker thread, so the UI thread never waits for it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::{Arc, Mutex};

use nexus_core::ProcessKey;

/// Samples kept per process for the sparkline and the details pane.
pub const HISTORY_SAMPLES: usize = 60;

/// Pushes a value and drops the oldest one when the buffer is over `cap`.
/// Values that are not finite store as 0. Negative values store as 0.
pub fn push_bounded(buf: &mut VecDeque<f64>, value: f64, cap: usize) {
    let cap = cap.max(1);
    while buf.len() >= cap {
        buf.pop_front();
    }
    buf.push_back(if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    });
}

/// Pushes an `f32` value and drops the oldest one when the buffer is over `cap`.
/// Values that are not finite store as 0. Negative values store as 0.
pub fn push_bounded_f32(buf: &mut VecDeque<f32>, value: f64, cap: usize) {
    let cap = cap.max(1);
    while buf.len() >= cap {
        buf.pop_front();
    }
    buf.push_back(if value.is_finite() {
        value.max(0.0) as f32
    } else {
        0.0
    });
}

/// Removes every entry whose key is not in `live`. Returns how many it removed.
pub fn evict_missing<K: Eq + Hash, V>(map: &mut HashMap<K, V>, live: &HashSet<K>) -> usize {
    let before = map.len();
    map.retain(|k, _| live.contains(k));
    before - map.len()
}

/// What the details pane shows besides the live numbers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessDetails {
    pub user: Option<String>,
    pub started: Option<String>,
    pub command: Option<String>,
    /// Open file descriptors. Only where the count is cheap (Linux).
    pub open_files: Option<usize>,
    /// True when the PID is gone or now belongs to a different process.
    pub ended: bool,
}

fn take_token(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    Some((&s[..end], &s[end..]))
}

/// Parses one line of `ps -ww -p PID -o user= -o lstart= -o command=`.
/// `lstart` is always five words, such as `Mon Nov 23 10:00:00 2026`.
pub fn parse_ps_line(line: &str) -> Option<ProcessDetails> {
    let (user, mut rest) = take_token(line)?;
    let mut started = Vec::with_capacity(5);
    for _ in 0..5 {
        let (tok, r) = take_token(rest)?;
        started.push(tok);
        rest = r;
    }
    let command = rest.trim();
    Some(ProcessDetails {
        user: Some(user.to_string()),
        started: Some(started.join(" ")),
        command: if command.is_empty() {
            None
        } else {
            Some(command.to_string())
        },
        open_files: None,
        ended: false,
    })
}

/// Days from 1970-01-01 for a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses `Mon Nov 23 10:00:01 2026` (as printed by `ps` with `TZ=UTC`) to Unix seconds.
pub fn parse_lstart_utc(s: &str) -> Option<i64> {
    let mut it = s.split_whitespace();
    let _wd = it.next()?;
    let mon = it.next()?;
    let day: i64 = it.next()?.parse().ok()?;
    let hms = it.next()?;
    let year: i64 = it.next()?.parse().ok()?;
    let m = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|n| *n == mon)? as i64
        + 1;
    let mut t = hms.split(':');
    let (h, mi, sec): (i64, i64, i64) = (
        t.next()?.parse().ok()?,
        t.next()?.parse().ok()?,
        t.next()?.parse().ok()?,
    );
    Some(days_from_civil(year, m, day) * 86_400 + h * 3600 + mi * 60 + sec)
}

/// Largest gap, in seconds, between `ps` start time and the row's creation token that
/// still counts as the same process. A reused PID starts far later than this.
pub const START_TOLERANCE_SECS: i64 = 5;

/// True when `ps` start time and the row's creation token (microseconds since the Unix
/// epoch) name the same process. Unparseable start times do not match.
pub fn same_start(lstart_utc: &str, token_us: u64) -> bool {
    let Some(ps) = parse_lstart_utc(lstart_utc) else {
        return false;
    };
    let tok = i64::try_from(token_us / 1_000_000).unwrap_or(i64::MAX);
    (ps - tok).abs() <= START_TOLERANCE_SECS
}

/// Reads the details for one PID. Blocks, so call it off the UI thread.
#[cfg(unix)]
pub fn fetch_details(pid: i32, token_us: u64) -> ProcessDetails {
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut d = std::process::Command::new("ps")
        .env("TZ", "UTC")
        .env("LC_ALL", "C")
        .args([
            "-ww",
            "-p",
            &pid.to_string(),
            "-o",
            "user=",
            "-o",
            "lstart=",
            "-o",
            "command=",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            let text = String::from_utf8_lossy(&o.stdout).into_owned();
            text.lines().find_map(parse_ps_line)
        })
        .unwrap_or_default();
    if d.user.is_none()
        || !d
            .started
            .as_deref()
            .is_some_and(|s| same_start(s, token_us))
    {
        return ProcessDetails {
            ended: true,
            ..ProcessDetails::default()
        };
    }
    #[cfg(target_os = "linux")]
    {
        d.open_files = std::fs::read_dir(format!("/proc/{pid}/fd"))
            .ok()
            .map(|r| r.count());
    }
    d
}

/// No details source on this platform yet.
#[cfg(not(unix))]
pub fn fetch_details(_pid: i32, _token_us: u64) -> ProcessDetails {
    ProcessDetails::default()
}

/// Details by process, filled by worker threads. The UI thread only reads the map
/// and drains a small queue each frame.
#[derive(Default)]
pub struct DetailsCache {
    ready: HashMap<ProcessKey, ProcessDetails>,
    pending: HashSet<ProcessKey>,
    slot: Arc<Mutex<Vec<(ProcessKey, ProcessDetails)>>>,
}

impl DetailsCache {
    /// Moves finished lookups into the map.
    pub fn poll(&mut self) {
        let done: Vec<_> =
            std::mem::take(&mut *self.slot.lock().unwrap_or_else(|e| e.into_inner()));
        for (k, d) in done {
            self.pending.remove(&k);
            self.ready.insert(k, d);
        }
    }

    /// Starts a lookup when the key has none ready or running.
    pub fn request(&mut self, key: ProcessKey, ctx: &egui::Context) {
        if self.ready.contains_key(&key) || !self.pending.insert(key) {
            return;
        }
        let slot = Arc::clone(&self.slot);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let d = fetch_details(key.pid, key.creation_token_us);
            slot.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((key, d));
            ctx.request_repaint();
        });
    }

    pub fn get(&self, key: &ProcessKey) -> Option<&ProcessDetails> {
        self.ready.get(key)
    }

    /// Drops entries for processes that are gone.
    pub fn retain_live(&mut self, live: &HashSet<ProcessKey>) {
        evict_missing(&mut self.ready, live);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_never_exceeds_cap_and_drops_oldest() {
        let mut b = VecDeque::new();
        for i in 0..200 {
            push_bounded(&mut b, f64::from(i), HISTORY_SAMPLES);
            assert!(b.len() <= HISTORY_SAMPLES);
        }
        assert_eq!(b.len(), HISTORY_SAMPLES);
        assert_eq!(b.front().copied(), Some(140.0));
        assert_eq!(b.back().copied(), Some(199.0));
    }

    #[test]
    fn ring_buffer_cleans_bad_values_and_zero_cap_keeps_one() {
        let mut b = VecDeque::new();
        push_bounded(&mut b, f64::NAN, 3);
        push_bounded(&mut b, -5.0, 3);
        push_bounded(&mut b, f64::INFINITY, 3);
        assert_eq!(b.iter().copied().collect::<Vec<_>>(), vec![0.0, 0.0, 0.0]);
        push_bounded(&mut b, 7.0, 0);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0], 7.0);
    }

    #[test]
    fn eviction_removes_exited_and_keeps_live() {
        let mut m: HashMap<u32, VecDeque<f64>> = HashMap::new();
        for k in 1..=5 {
            m.insert(k, VecDeque::new());
        }
        let live: HashSet<u32> = [2, 4].into_iter().collect();
        assert_eq!(evict_missing(&mut m, &live), 3);
        let mut keys: Vec<u32> = m.keys().copied().collect();
        keys.sort_unstable();
        assert_eq!(keys, vec![2, 4]);
        assert_eq!(evict_missing(&mut m, &live), 0);
    }

    #[test]
    fn parses_ps_line_with_spaces_in_command() {
        let d = parse_ps_line(
            "josh Mon Nov 23 10:00:01 2026 /Applications/My App.app/Contents/MacOS/app --flag x\n",
        )
        .unwrap();
        assert_eq!(d.user.as_deref(), Some("josh"));
        assert_eq!(d.started.as_deref(), Some("Mon Nov 23 10:00:01 2026"));
        assert_eq!(
            d.command.as_deref(),
            Some("/Applications/My App.app/Contents/MacOS/app --flag x")
        );
    }

    #[test]
    fn short_or_empty_ps_lines_give_none() {
        assert!(parse_ps_line("").is_none());
        assert!(parse_ps_line("josh Mon Nov").is_none());
        let d = parse_ps_line("root Mon Nov 23 10:00:01 2026").unwrap();
        assert!(d.command.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn fetch_details_for_this_process_finds_a_command() {
        let pid = std::process::id() as i32;
        // First find this process's own start time through a lookup that cannot fail on it.
        let probe = std::process::Command::new("ps")
            .env("TZ", "UTC")
            .env("LC_ALL", "C")
            .args([
                "-ww",
                "-p",
                &pid.to_string(),
                "-o",
                "user=",
                "-o",
                "lstart=",
                "-o",
                "command=",
            ])
            .output()
            .unwrap();
        let line = String::from_utf8_lossy(&probe.stdout).into_owned();
        let started = parse_ps_line(&line).unwrap().started.unwrap();
        let token_us = u64::try_from(parse_lstart_utc(&started).unwrap()).unwrap() * 1_000_000;
        let d = fetch_details(pid, token_us);
        assert!(!d.ended);
        assert!(d.user.is_some());
        assert!(d.command.is_some());
        // A token from long ago models a reused PID: the details must not be shown.
        let stale = fetch_details(pid, 1_000_000);
        assert!(stale.ended);
        assert!(stale.command.is_none());
    }

    #[test]
    fn lstart_parses_to_unix_seconds() {
        assert_eq!(parse_lstart_utc("Thu Jan  1 00:00:00 1970"), Some(0));
        assert_eq!(
            parse_lstart_utc("Mon Nov 23 10:00:01 2026"),
            Some(1_795_428_001)
        );
        assert_eq!(parse_lstart_utc("garbage"), None);
    }

    #[test]
    fn same_start_accepts_close_and_rejects_reused_pid() {
        let tok = 1_795_428_001_500_000;
        assert!(same_start("Mon Nov 23 10:00:01 2026", tok));
        assert!(same_start("Mon Nov 23 10:00:04 2026", tok));
        assert!(!same_start("Mon Nov 23 11:00:01 2026", tok));
        assert!(!same_start("nonsense", tok));
    }
}
