//! The memory the game may use, picked in the launcher ("Memory (RAM)")
//! and passed as `--maxMemory <MB>`.
//!
//! The Java client's launchers set the JVM's heap (`-Xmx`/`-Xms`). The port
//! has no JVM and no heap: it allocates from the system like any native
//! program, so there is nothing to grow before it runs. What the setting
//! does instead:
//!
//! - It is the game's `maxMemory`: the F3 screen's "of …MB" and the
//!   CheatBreaker Memory Usage mod measure against it (without it, a
//!   quarter of the physical memory, the JVM's default maximum heap).
//! - On Windows the process's working set gets a soft minimum of half of
//!   it and a soft maximum of all of it (`SetProcessWorkingSetSizeEx`): the
//!   memory manager keeps that much of the game in RAM rather than paging it
//!   out when other programs want memory (fewer stutters), and trims it
//!   back towards the maximum when memory runs short. Both are hints, never
//!   hard limits: the game is never refused memory and never crashes for
//!   going over.

use std::sync::atomic::{AtomicU64, Ordering};

const MB: u64 = 1024 * 1024;

/// The least the launcher offers.
pub const MIN_MB: u64 = 1024;
/// The launcher's `-` and `+` move by this much.
pub const STEP_MB: u64 = 512;
/// Left for the system and the GPU driver: the most offered is the
/// physical memory less this.
pub const RESERVED_MB: u64 = 2048;

/// The range the launcher offers on a machine with `physical_mb` of memory:
/// from [`MIN_MB`] to the physical memory less [`RESERVED_MB`], in whole
/// steps (never less than the minimum).
pub fn range(physical_mb: u64) -> (u64, u64) {
    let max = physical_mb.saturating_sub(RESERVED_MB) / STEP_MB * STEP_MB;
    (MIN_MB, max.max(MIN_MB))
}

/// What the launcher starts at: a quarter of the physical memory (the
/// JVM's default maximum heap), at least 2 GB, in the range.
pub fn default_mb(physical_mb: u64) -> u64 {
    clamp((physical_mb / 4).max(2048), physical_mb)
}

/// `mb` rounded to a step and put in the range.
pub fn clamp(mb: u64, physical_mb: u64) -> u64 {
    let (min, max) = range(physical_mb);
    let stepped = (mb + STEP_MB / 2) / STEP_MB * STEP_MB;
    stepped.clamp(min, max)
}

/// The physical memory, in megabytes (0 when it cannot be read).
pub fn physical_mb() -> u64 {
    physical_bytes().unwrap_or(0) / MB
}

#[cfg(windows)]
pub fn physical_bytes() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the status is plain data with its length set, as the call
    // requires.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullTotalPhys)
    }
}

#[cfg(not(windows))]
pub fn physical_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: u64 = line["MemTotal:".len()..]
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// The `--maxMemory` given, in bytes; 0 when none was.
static MAX_BYTES: AtomicU64 = AtomicU64::new(0);

/// The game's `maxMemory`, in bytes: `--maxMemory`, or a quarter of the
/// physical memory.
pub fn max_bytes() -> u64 {
    match MAX_BYTES.load(Ordering::Relaxed) {
        0 => {
            static QUARTER: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
            *QUARTER.get_or_init(|| physical_bytes().unwrap_or(0) / 4)
        }
        b => b,
    }
}

/// Applies `--maxMemory` (in MB) to the process; `None` changes nothing.
pub fn install(max_mb: Option<u64>) {
    let Some(mb) = max_mb.filter(|&mb| mb > 0) else {
        return;
    };
    MAX_BYTES.store(mb * MB, Ordering::Relaxed);
    set_working_set(mb * MB);
}

#[cfg(windows)]
fn set_working_set(max: u64) {
    use windows_sys::Win32::System::Memory::{
        QUOTA_LIMITS_HARDWS_MAX_DISABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE,
        SetProcessWorkingSetSizeEx,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    // SAFETY: the pseudo-handle of this process, and sizes only; failing
    // (not enough memory free for the minimum) leaves the defaults.
    unsafe {
        SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            max / 2,
            max,
            QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_DISABLE,
        );
    }
}

#[cfg(not(windows))]
fn set_working_set(_max: u64) {}

/// `--maxMemory`'s value: whole megabytes, at least [`MIN_MB`] / 2 so a
/// typo like `4` (meant as GB) is refused rather than starving the game.
pub fn parse_mb(s: &str) -> Option<u64> {
    s.trim().parse::<u64>().ok().filter(|&mb| mb >= MIN_MB / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_leaves_room_for_the_system() {
        assert_eq!(range(16 * 1024), (1024, 14 * 1024));
        assert_eq!(range(8 * 1024), (1024, 6 * 1024));
        // 7.9 GB reported: whole steps only.
        assert_eq!(range(8090), (1024, 6 * 1024 - 512));
        // A small or unreadable machine still offers the minimum.
        assert_eq!(range(2048), (1024, 1024));
        assert_eq!(range(0), (1024, 1024));
    }

    #[test]
    fn the_default_is_a_quarter_of_the_memory() {
        assert_eq!(default_mb(16 * 1024), 4096);
        assert_eq!(default_mb(32 * 1024), 8192);
        assert_eq!(default_mb(8 * 1024), 2048);
        assert_eq!(default_mb(4 * 1024), 2048);
        assert_eq!(default_mb(0), 1024);
    }

    #[test]
    fn values_are_stepped_and_kept_in_range() {
        assert_eq!(clamp(3000, 16 * 1024), 3072);
        assert_eq!(clamp(100, 16 * 1024), 1024);
        assert_eq!(clamp(64 * 1024, 16 * 1024), 14 * 1024);
    }

    #[test]
    fn max_memory_is_whole_megabytes() {
        assert_eq!(parse_mb("4096"), Some(4096));
        assert_eq!(parse_mb(" 2048 "), Some(2048));
        assert_eq!(parse_mb("4"), None);
        assert_eq!(parse_mb("4G"), None);
        assert_eq!(parse_mb("-1"), None);
    }
}
