//! `ModuleMemoryUsage`: how much of the memory the game may use is in use.
//!
//! Java shows `(totalMemory - freeMemory) * 100 / maxMemory` of its heap.
//! The port has no heap: it shows the memory the process holds for itself
//! (its private bytes) against a quarter of the physical memory, the JVM's
//! default maximum heap.

use super::simple::{self, Exclusion, Java, Kind, View};
use crate::cb::module::Module;
use crate::cb::setting::Settings;
use std::any::Any;

/// The Memory Usage mod's own state: none.
pub struct MemoryUsage;

/// `used * 100L / max`, as Java's long arithmetic does it.
pub fn usage(used: u64, max: u64) -> i64 {
    if max == 0 {
        return 0;
    }
    (used as i128 * 100 / max as i128) as i64
}

/// The percentage the mod shows now.
pub fn percent() -> i64 {
    usage(used_bytes().unwrap_or(0), max_bytes())
}

/// The debug screen's memory: in use (`totalMemory - freeMemory`), held
/// (`totalMemory`: the larger of the private bytes and the working set)
/// and the most (`maxMemory`).
pub fn debug_memory() -> (u64, u64, u64) {
    let (used, held) = counters().unwrap_or((0, 0));
    (used, held.max(used), max_bytes())
}

fn used_bytes() -> Option<u64> {
    counters().map(|(used, _)| used)
}

/// What `Runtime.maxMemory` would be: a quarter of the physical memory.
fn max_bytes() -> u64 {
    static MAX: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| physical_bytes().unwrap_or(0) / 4)
}

/// The process's private bytes and its working set.
#[cfg(windows)]
fn counters() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the counters are plain data, and the call writes at most `cb`
    // bytes into them.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut c as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            c.cb,
        );
        (ok != 0).then_some((c.PrivateUsage as u64, c.WorkingSetSize as u64))
    }
}

#[cfg(windows)]
fn physical_bytes() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: the status is plain data with its length set, as the call
    // requires.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0).then_some(m.ullTotalPhys)
    }
}

/// A `/proc` field in kilobytes, as bytes.
#[cfg(not(windows))]
fn proc_kb(file: &str, field: &str) -> Option<u64> {
    let text = std::fs::read_to_string(file).ok()?;
    let line = text.lines().find(|l| l.starts_with(field))?;
    let kb: u64 = line[field.len()..]
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    Some(kb * 1024)
}

#[cfg(not(windows))]
fn counters() -> Option<(u64, u64)> {
    let used = proc_kb("/proc/self/status", "RssAnon:")?;
    Some((used, proc_kb("/proc/self/status", "VmRSS:").unwrap_or(used)))
}

#[cfg(not(windows))]
fn physical_bytes() -> Option<u64> {
    proc_kb("/proc/meminfo", "MemTotal:")
}

impl Kind for MemoryUsage {
    fn exclusion(&self) -> Exclusion {
        Exclusion {
            min: 0,
            def: 50,
            max: 100,
        }
    }

    fn default_format(&self) -> &'static str {
        "%LABEL%: %VALUE%"
    }

    fn value(&mut self, s: &Settings, _v: &View<'_>) -> Java<Option<String>> {
        let memory = percent();
        if simple::excluded(s, memory as i32) {
            return Ok(None);
        }
        Ok(Some(format!("{memory}%")))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("Mem".into())
    }

    fn preview_string(&mut self, _s: &Settings, _v: &View<'_>) -> String {
        format!("{}%", percent())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleMemoryUsage()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::MEMORY_USAGE, "[Mem: 19%]", MemoryUsage);
    m.description = "Displays how much memory the game is using.";
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(names(&m), base_names(&[], &[], &[]));
        let s = &m.settings;
        assert_eq!(s.get(simple::HIDDEN_VALUE).value, Value::Int(50));
        assert_eq!(
            (
                s.get(simple::HIDDEN_VALUE).min.clone(),
                s.get(simple::HIDDEN_VALUE).max.clone()
            ),
            (Some(Value::Int(0)), Some(Value::Int(100)))
        );
        assert_eq!(s.str(simple::FORMAT_BACKGROUND), "%LABEL%: %VALUE%");
        assert_eq!(s.str(simple::FORMAT_NO_BACKGROUND), "[%LABEL%: %VALUE%]");
        assert_eq!(m.description, "Displays how much memory the game is using.");
    }

    #[test]
    fn usage_is_a_whole_percentage() {
        assert_eq!(usage(0, 100), 0);
        assert_eq!(usage(199, 1000), 19);
        assert_eq!(usage(1 << 40, 1 << 39), 200);
        assert_eq!(usage(5, 0), 0);
    }

    #[test]
    fn value_reads_the_process() {
        let m = module();
        let info = HudInfo::default();
        let v = view(&info);
        let mut mem = MemoryUsage;
        let value = mem.value(&m.settings, &v).unwrap().unwrap();
        assert!(value.ends_with('%'), "{value}");
        assert!(
            value.trim_end_matches('%').parse::<i64>().is_ok(),
            "{value}"
        );
        #[cfg(windows)]
        assert!(used_bytes().is_some_and(|b| b > 0) && max_bytes() > 0);
        assert_eq!(mem.label(&m.settings, &v), Ok("Mem".into()));
    }
}
