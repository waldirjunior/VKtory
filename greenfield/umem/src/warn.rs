//! The warn sink and the slow-read counter.
//!
//! One place for a warning line to go: vkback sets the sink to its log writer (rule 11: no run
//! writes on a hot thread); before that, stderr. [`slow_read`] counts our own CPU reads of VRAM
//! and write-combined GTT per caller and warns once per caller per 5 s, so a title that reads its
//! own GPU memory through a slow path shows up in the log without flooding it.
//!
//! Thread: any caller's. The counter is under [`crate::lockwait`] (its waits are timed with the rest).

use std::sync::Mutex;

/// CPU reads of VRAM or write-combined GTT by our own code, per caller: bytes since the last
/// warning, when that was.
static SLOW_READS: Mutex<Vec<(&'static str, u64, Option<std::time::Instant>)>> = Mutex::new(Vec::new());
/// Where the warnings go (stderr until set).
static WARN_SINK: std::sync::OnceLock<Box<dyn Fn(&str) + Send + Sync>> = std::sync::OnceLock::new();

/// Sends the slow-read warnings to `f` (vkback: its log).
pub fn set_warn_sink(f: Box<dyn Fn(&str) + Send + Sync>) {
    let _ = WARN_SINK.set(f);
}

/// Counts `len` bytes of a CPU read of VRAM/GTT-WC by `caller`; warns once per caller per 5 s:
/// "CPU read of VRAM: X MB by <caller>". Returns the warning when one is due (tests).
pub fn slow_read(caller: &'static str, len: u64) -> Option<String> {
    let mut v = crate::lockwait::lock(&SLOW_READS).unwrap_or_else(|e| e.into_inner());
    let i = match v.iter().position(|e| e.0 == caller) {
        Some(i) => i,
        None => {
            v.push((caller, 0, None));
            v.len() - 1
        }
    };
    let e = &mut v[i];
    e.1 += len;
    let now = std::time::Instant::now();
    if e.2.is_some_and(|t| now.duration_since(t).as_secs() < 5) {
        return None;
    }
    let line = format!("WARN CPU read of VRAM: {:.1} MB by {caller} (VRAM/write-combined GTT reads at 0.02-0.16 GB/s)", e.1 as f64 / 1048576.0);
    e.1 = 0;
    e.2 = Some(now);
    drop(v);
    warn(&line);
    Some(line)
}

/// One line to the warn sink (vkback: its log), or stderr before one is set.
pub fn warn(line: &str) {
    match WARN_SINK.get() {
        Some(f) => f(line),
        None => eprintln!("{line}"),
    }
}

#[cfg(test)]
mod slow_read_tests {
    #[test]
    fn warns_once_per_caller_per_five_seconds() {
        assert!(super::slow_read("test caller a", 3 << 20).is_some_and(|l| l.contains("3.0 MB by test caller a")));
        assert!(super::slow_read("test caller a", 1 << 20).is_none());
        assert!(super::slow_read("test caller b", 1 << 20).is_some());
    }
}
