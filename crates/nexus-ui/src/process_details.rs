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
    })
}

/// Reads the details for one PID. Blocks, so call it off the UI thread.
#[cfg(unix)]
pub fn fetch_details(pid: i32) -> ProcessDetails {
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut d = std::process::Command::new("ps")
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
pub fn fetch_details(_pid: i32) -> ProcessDetails {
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
            let d = fetch_details(key.pid);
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
        let d = fetch_details(std::process::id() as i32);
        assert!(d.user.is_some());
        assert!(d.command.is_some());
    }
}
