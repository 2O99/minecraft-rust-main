//! CPU profiles: where the game's threads run and at what priority, picked
//! in the launcher ("CPU Optimization") and passed as `--cpuProfile`.
//!
//! The client has one thread that bounds the frame rate (the game thread:
//! ticks, the world and the GUI drawn, the frame submitted), the GPU
//! driver's threads it feeds, and background workers (chunk meshing; in
//! single player chunk generation and population too) whose work only
//! shows when chunks load. A profile keeps the workers off the cores the
//! game thread needs:
//!
//! - **Intel hybrid** (12th gen and later, P- and E-cores): the process,
//!   so the game thread and the driver threads it starts, runs on the
//!   P-cores; the chunk workers run on the E-cores, one per E-core thread.
//!   Windows 10 has no Thread Director support, so without this the game
//!   thread can land on an E-core.
//! - **AMD X3D** (Ryzen with 3D V-Cache): on a CPU with two CCDs (one with
//!   the extra cache), the whole process runs on the CCD with the largest
//!   L3, as AMD's chipset driver does for games, so the game thread keeps
//!   the cache and never talks across CCDs; the workers fit in what is
//!   left of that CCD. A single-CCD part only gets the priorities.
//! - Both: the game thread above normal priority and the workers below it,
//!   so another program or a worker never takes the game thread's core,
//!   and Windows' power throttling (EcoQoS) turned off for the process.
//! - **Default**: nothing is changed.
//! - **Auto** picks one of the three from the CPU found.
//!
//! CPU Sets (`SetProcessDefaultCpuSets`, `SetThreadSelectedCpuSets`) are
//! used rather than affinity masks: the system still moves a thread off a
//! set when it must, and nothing outlives the process.

use std::sync::OnceLock;

/// The profile asked for in the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CpuProfile {
    Auto,
    AmdX3d,
    IntelHybrid,
    Default,
}

impl CpuProfile {
    /// In the launcher's order.
    pub const ALL: [CpuProfile; 4] = [
        CpuProfile::Auto,
        CpuProfile::AmdX3d,
        CpuProfile::IntelHybrid,
        CpuProfile::Default,
    ];

    /// The name in `launcher.json` and on the command line.
    pub fn as_str(self) -> &'static str {
        match self {
            CpuProfile::Auto => "auto",
            CpuProfile::AmdX3d => "x3d",
            CpuProfile::IntelHybrid => "intel",
            CpuProfile::Default => "default",
        }
    }

    pub fn parse(s: &str) -> Option<CpuProfile> {
        CpuProfile::ALL
            .into_iter()
            .find(|p| p.as_str().eq_ignore_ascii_case(s.trim()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    Intel,
    Amd,
    Other,
}

/// One logical processor, as `GetSystemCpuSetInformation` lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cpu {
    /// The CPU Set id the CPU Set calls take.
    pub id: u32,
    pub group: u16,
    /// Within its group.
    pub index: u8,
    /// The physical core (shared by SMT siblings).
    pub core: u8,
    /// Higher is faster: the P-cores of a hybrid CPU.
    pub efficiency_class: u8,
}

/// An L3 cache and the CPU Set ids that share it (a CCD on Ryzen).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct L3 {
    pub bytes: u32,
    pub cpus: Vec<u32>,
}

/// The CPU as the profiles see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topology {
    pub vendor: Vendor,
    /// CPUID's brand string, e.g. "Intel(R) Core(TM) i5-14600KF".
    pub brand: String,
    pub cpus: Vec<Cpu>,
    pub l3: Vec<L3>,
}

impl Topology {
    /// More than one efficiency class: a hybrid CPU.
    pub fn is_hybrid(&self) -> bool {
        let mut classes = self.cpus.iter().map(|c| c.efficiency_class);
        let first = classes.next();
        classes.any(|c| Some(c) != first)
    }

    /// The fastest class's CPUs (all of them on a CPU that isn't hybrid),
    /// and the rest.
    pub fn performance_split(&self) -> (Vec<&Cpu>, Vec<&Cpu>) {
        let top = self.cpus.iter().map(|c| c.efficiency_class).max();
        self.cpus
            .iter()
            .partition(|c| Some(c.efficiency_class) == top)
    }

    /// Physical cores among `cpus`.
    pub fn cores(cpus: &[&Cpu]) -> usize {
        let mut seen: Vec<(u16, u8)> = cpus.iter().map(|c| (c.group, c.core)).collect();
        seen.sort_unstable();
        seen.dedup();
        seen.len()
    }

    /// Several L3 caches of different sizes: one CCD has 3D V-Cache.
    pub fn has_uneven_l3(&self) -> bool {
        self.l3.len() > 1 && self.l3.iter().any(|c| c.bytes != self.l3[0].bytes)
    }

    /// The L3 the X3D profile keeps the game on: the largest, the first
    /// of equals.
    pub fn largest_l3(&self) -> Option<&L3> {
        self.l3
            .iter()
            .rev()
            .max_by_key(|c| c.bytes)
            .filter(|c| !c.cpus.is_empty())
    }

    /// What "Automatic" means on this CPU.
    pub fn auto_profile(&self) -> CpuProfile {
        match self.vendor {
            Vendor::Intel if self.is_hybrid() => CpuProfile::IntelHybrid,
            Vendor::Amd
                if self.brand.to_ascii_uppercase().contains("X3D") || self.has_uneven_l3() =>
            {
                CpuProfile::AmdX3d
            }
            _ => CpuProfile::Default,
        }
    }
}

/// `SetThreadPriority`'s values.
pub const PRIORITY_ABOVE_NORMAL: i32 = 1;
pub const PRIORITY_BELOW_NORMAL: i32 = -1;

/// What a profile does on a given CPU. `None` leaves the system's choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// As asked for.
    pub asked: CpuProfile,
    /// As applied: `Auto` resolved, and a profile that has nothing to do
    /// on this CPU's kind (X3D on an Intel CPU...) kept as asked: it still
    /// sets the priorities.
    pub profile: CpuProfile,
    /// `SetProcessDefaultCpuSets`: every thread without its own.
    pub process_cpus: Option<Vec<u32>>,
    /// The game thread's.
    pub main_cpus: Option<Vec<u32>>,
    /// The chunk workers'.
    pub worker_cpus: Option<Vec<u32>>,
    pub main_priority: Option<i32>,
    pub worker_priority: Option<i32>,
    /// How many chunk workers to start (`None`: one per hardware thread
    /// but two).
    pub worker_threads: Option<usize>,
    /// Opt out of power throttling (EcoQoS).
    pub no_power_throttling: bool,
}

impl Plan {
    /// What `asked` does on `topo`.
    pub fn resolve(asked: CpuProfile, topo: &Topology) -> Plan {
        let profile = match asked {
            CpuProfile::Auto => topo.auto_profile(),
            p => p,
        };
        let mut plan = Plan {
            asked,
            profile,
            process_cpus: None,
            main_cpus: None,
            worker_cpus: None,
            main_priority: None,
            worker_priority: None,
            worker_threads: None,
            no_power_throttling: false,
        };
        if profile == CpuProfile::Default {
            return plan;
        }
        plan.main_priority = Some(PRIORITY_ABOVE_NORMAL);
        plan.worker_priority = Some(PRIORITY_BELOW_NORMAL);
        plan.no_power_throttling = true;
        match profile {
            CpuProfile::IntelHybrid if topo.is_hybrid() => {
                let (p, e) = topo.performance_split();
                let p: Vec<u32> = p.iter().map(|c| c.id).collect();
                let e: Vec<u32> = e.iter().map(|c| c.id).collect();
                plan.process_cpus = Some(p.clone());
                plan.main_cpus = Some(p);
                // Two E-core threads at least, or the workers share the
                // P-cores (below the game thread's priority).
                if e.len() >= 2 {
                    plan.worker_threads = Some(e.len());
                    plan.worker_cpus = Some(e);
                }
            }
            CpuProfile::AmdX3d if topo.l3.len() > 1 => {
                if let Some(ccd) = topo.largest_l3() {
                    plan.process_cpus = Some(ccd.cpus.clone());
                    plan.main_cpus = Some(ccd.cpus.clone());
                    plan.worker_cpus = Some(ccd.cpus.clone());
                    plan.worker_threads = Some(ccd.cpus.len().saturating_sub(2).max(2));
                }
            }
            _ => {}
        }
        plan
    }
}

static PLAN: OnceLock<Plan> = OnceLock::new();

/// The plan [`install`] applied, if it ran.
pub fn plan() -> Option<&'static Plan> {
    PLAN.get()
}

/// How many chunk workers to start: the plan's, else `default`.
pub fn worker_threads(default: usize) -> usize {
    plan().and_then(|p| p.worker_threads).unwrap_or(default)
}

/// Detect the CPU, resolve `asked` and apply it to the process and the
/// calling thread (the game thread). Once per process; later calls return
/// the first plan.
pub fn install(asked: CpuProfile) -> &'static Plan {
    PLAN.get_or_init(|| {
        let topo = detect();
        let plan = Plan::resolve(asked, &topo);
        let applied = apply_process(&plan) & apply_main_thread(&plan);
        tracing::info!(
            "CPU profile {} -> {:?} on {} ({} logical processors, {} L3): game thread on {} CPU sets, {} worker threads{}",
            asked.as_str(),
            plan.profile,
            topo.brand,
            topo.cpus.len(),
            topo.l3.len(),
            match current_thread_cpus().len() {
                0 => "all".to_string(),
                n => n.to_string(),
            },
            plan.worker_threads
                .map_or("default".to_string(), |n| n.to_string()),
            if applied { "" } else { "; some settings were refused" },
        );
        plan
    })
}

/// Called first thing on each chunk worker thread: its CPUs and priority.
pub fn on_worker_start() {
    if let Some(plan) = plan() {
        let mut ok = true;
        if let Some(ids) = &plan.worker_cpus {
            ok &= sys::set_thread_cpus(ids);
        }
        if let Some(p) = plan.worker_priority {
            ok &= sys::set_thread_priority(p);
        }
        if !ok {
            tracing::warn!("couldn't apply the CPU profile to a worker thread");
        }
        tracing::debug!(
            "{:?} on {} CPU sets",
            std::thread::current().name(),
            current_thread_cpus().len()
        );
    }
}

fn apply_process(plan: &Plan) -> bool {
    let mut ok = true;
    if let Some(ids) = &plan.process_cpus {
        ok &= sys::set_process_cpus(ids);
    }
    if plan.no_power_throttling {
        ok &= sys::disable_power_throttling();
    }
    ok
}

fn apply_main_thread(plan: &Plan) -> bool {
    let mut ok = true;
    if let Some(ids) = &plan.main_cpus {
        ok &= sys::set_thread_cpus(ids);
    }
    if let Some(p) = plan.main_priority {
        ok &= sys::set_thread_priority(p);
    }
    ok
}

/// The CPU this runs on.
pub fn detect() -> Topology {
    let (vendor, brand) = cpuid::vendor_and_brand();
    let (cpus, l3) = sys::topology();
    Topology {
        vendor,
        brand,
        cpus,
        l3,
    }
}

/// The calling thread's selected CPU Sets (empty: none, it runs on the
/// process default).
pub fn current_thread_cpus() -> Vec<u32> {
    sys::thread_cpus()
}

mod cpuid {
    use super::Vendor;

    #[cfg(target_arch = "x86_64")]
    pub fn vendor_and_brand() -> (Vendor, String) {
        use std::arch::x86_64::__cpuid;
        let regs = |leaf: u32| {
            #[allow(unused_unsafe)]
            let r = unsafe { __cpuid(leaf) };
            r
        };
        let r = regs(0);
        let mut id = Vec::with_capacity(12);
        for w in [r.ebx, r.edx, r.ecx] {
            id.extend_from_slice(&w.to_le_bytes());
        }
        let vendor = match &id[..] {
            b"GenuineIntel" => Vendor::Intel,
            b"AuthenticAMD" => Vendor::Amd,
            _ => Vendor::Other,
        };
        let mut brand = Vec::with_capacity(48);
        if regs(0x8000_0000).eax >= 0x8000_0004 {
            for leaf in 0x8000_0002..=0x8000_0004u32 {
                let r = regs(leaf);
                for w in [r.eax, r.ebx, r.ecx, r.edx] {
                    brand.extend_from_slice(&w.to_le_bytes());
                }
            }
        }
        let brand = String::from_utf8_lossy(&brand)
            .trim_matches(|c: char| c == '\0' || c.is_whitespace())
            .to_string();
        (vendor, brand)
    }

    #[cfg(not(target_arch = "x86_64"))]
    pub fn vendor_and_brand() -> (Vendor, String) {
        (Vendor::Other, String::new())
    }
}

#[cfg(windows)]
mod sys {
    use super::{Cpu, L3};
    use windows_sys::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, GetSystemCpuSetInformation, RelationCache,
        SYSTEM_CPU_SET_INFORMATION, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, GetThreadSelectedCpuSets,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessDefaultCpuSets,
        SetProcessInformation, SetThreadPriority, SetThreadSelectedCpuSets,
    };

    /// `CpuSetInformation`.
    const CPU_SET_INFORMATION: i32 = 0;

    /// A buffer filled by a Win32 call that says how large it must be.
    /// `u64`s keep it aligned for the structures read from it.
    fn sized_buffer(fill: impl Fn(*mut u8, &mut u32) -> bool) -> Option<Vec<u8>> {
        let mut len = 0u32;
        fill(std::ptr::null_mut(), &mut len);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        if !fill(buf.as_mut_ptr().cast(), &mut len) {
            return None;
        }
        let bytes: Vec<u8> = buf
            .iter()
            .flat_map(|w| w.to_ne_bytes())
            .take(len as usize)
            .collect();
        Some(bytes)
    }

    pub fn topology() -> (Vec<Cpu>, Vec<L3>) {
        let mut cpus = Vec::new();
        let sets = sized_buffer(|p, len| unsafe {
            GetSystemCpuSetInformation(p.cast(), *len, len, GetCurrentProcess(), 0) != 0
        });
        if let Some(buf) = &sets {
            let mut at = 0;
            while at + 8 <= buf.len() {
                // SAFETY: a record starts at `at` and `buf` holds `Size`
                // bytes of it; read unaligned since records pack.
                let rec: SYSTEM_CPU_SET_INFORMATION = unsafe {
                    let mut r = SYSTEM_CPU_SET_INFORMATION::default();
                    let n = (buf.len() - at).min(size_of::<SYSTEM_CPU_SET_INFORMATION>());
                    std::ptr::copy_nonoverlapping(
                        buf.as_ptr().add(at),
                        (&raw mut r).cast::<u8>(),
                        n,
                    );
                    r
                };
                if rec.Size == 0 {
                    break;
                }
                if rec.Type == CPU_SET_INFORMATION {
                    // SAFETY: `CpuSet` is the union's only member.
                    let c = unsafe { rec.Anonymous.CpuSet };
                    cpus.push(Cpu {
                        id: c.Id,
                        group: c.Group,
                        index: c.LogicalProcessorIndex,
                        core: c.CoreIndex,
                        efficiency_class: c.EfficiencyClass,
                    });
                }
                at += rec.Size as usize;
            }
        }
        let mut l3 = Vec::new();
        let caches = sized_buffer(|p, len| unsafe {
            GetLogicalProcessorInformationEx(RelationCache, p.cast(), len) != 0
        });
        if let Some(buf) = &caches {
            let mut at = 0;
            while at + 8 <= buf.len() {
                // SAFETY: as above.
                let rec: SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX = unsafe {
                    let mut r = SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX::default();
                    let n =
                        (buf.len() - at).min(size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>());
                    std::ptr::copy_nonoverlapping(
                        buf.as_ptr().add(at),
                        (&raw mut r).cast::<u8>(),
                        n,
                    );
                    r
                };
                if rec.Size == 0 {
                    break;
                }
                if rec.Relationship == RelationCache {
                    // SAFETY: the relationship says which member it is.
                    let c = unsafe { rec.Anonymous.Cache };
                    if c.Level == 3 {
                        // SAFETY: `GroupMask` is the first group's mask; a
                        // cache across processor groups (none on a desktop
                        // CPU) is counted in its first group only.
                        let g = unsafe { c.Anonymous.GroupMask };
                        let ids = cpus
                            .iter()
                            .filter(|cpu| {
                                cpu.group == g.Group
                                    && (cpu.index as u32) < usize::BITS
                                    && g.Mask >> cpu.index & 1 == 1
                            })
                            .map(|cpu| cpu.id)
                            .collect();
                        l3.push(L3 {
                            bytes: c.CacheSize,
                            cpus: ids,
                        });
                    }
                }
                at += rec.Size as usize;
            }
        }
        (cpus, l3)
    }

    pub fn set_process_cpus(ids: &[u32]) -> bool {
        unsafe {
            SetProcessDefaultCpuSets(GetCurrentProcess(), ids.as_ptr(), ids.len() as u32) != 0
        }
    }

    pub fn set_thread_cpus(ids: &[u32]) -> bool {
        unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), ids.as_ptr(), ids.len() as u32) != 0 }
    }

    pub fn thread_cpus() -> Vec<u32> {
        let mut ids = vec![0u32; 256];
        let mut n = 0u32;
        let ok = unsafe {
            GetThreadSelectedCpuSets(
                GetCurrentThread(),
                ids.as_mut_ptr(),
                ids.len() as u32,
                &mut n,
            )
        };
        if ok == 0 {
            return Vec::new();
        }
        ids.truncate(n as usize);
        ids
    }

    pub fn set_thread_priority(p: i32) -> bool {
        unsafe { SetThreadPriority(GetCurrentThread(), p) != 0 }
    }

    /// Execution-speed throttling turned off (the process asks for
    /// "HighQoS"), whatever the power plan or the window's state.
    pub fn disable_power_throttling() -> bool {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0,
        };
        unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                (&raw const state).cast(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            ) != 0
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use super::{Cpu, L3};

    pub fn topology() -> (Vec<Cpu>, Vec<L3>) {
        (Vec::new(), Vec::new())
    }
    pub fn set_process_cpus(_: &[u32]) -> bool {
        false
    }
    pub fn set_thread_cpus(_: &[u32]) -> bool {
        false
    }
    pub fn thread_cpus() -> Vec<u32> {
        Vec::new()
    }
    pub fn set_thread_priority(_: i32) -> bool {
        false
    }
    pub fn disable_power_throttling() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu(id: u32, core: u8, class: u8) -> Cpu {
        Cpu {
            id,
            group: 0,
            index: id as u8,
            core,
            efficiency_class: class,
        }
    }

    /// An i5-14600KF: 6 P-cores with two threads each, 8 E-cores.
    fn raptor_lake() -> Topology {
        let mut cpus = Vec::new();
        for i in 0..12 {
            cpus.push(cpu(256 + i, (i / 2) as u8, 1));
        }
        for i in 12..20 {
            cpus.push(cpu(256 + i, (i - 6) as u8, 0));
        }
        let ids = cpus.iter().map(|c| c.id).collect();
        Topology {
            vendor: Vendor::Intel,
            brand: "Intel(R) Core(TM) i5-14600KF".into(),
            cpus,
            l3: vec![L3 {
                bytes: 24 << 20,
                cpus: ids,
            }],
        }
    }

    /// A 7950X3D: two 8-core CCDs, the second with 96 MB of L3.
    fn dual_ccd_x3d() -> Topology {
        let cpus: Vec<Cpu> = (0..32).map(|i| cpu(256 + i, (i / 2) as u8, 0)).collect();
        let ccd = |r: std::ops::Range<u32>| r.map(|i| 256 + i).collect::<Vec<_>>();
        Topology {
            vendor: Vendor::Amd,
            brand: "AMD Ryzen 9 7950X3D 16-Core Processor".into(),
            cpus,
            l3: vec![
                L3 {
                    bytes: 32 << 20,
                    cpus: ccd(0..16),
                },
                L3 {
                    bytes: 96 << 20,
                    cpus: ccd(16..32),
                },
            ],
        }
    }

    fn single_ccd(brand: &str) -> Topology {
        let cpus: Vec<Cpu> = (0..16).map(|i| cpu(256 + i, (i / 2) as u8, 0)).collect();
        let ids = cpus.iter().map(|c| c.id).collect();
        Topology {
            vendor: Vendor::Amd,
            brand: brand.into(),
            cpus,
            l3: vec![L3 {
                bytes: 96 << 20,
                cpus: ids,
            }],
        }
    }

    #[test]
    fn names_round_trip() {
        for p in CpuProfile::ALL {
            assert_eq!(CpuProfile::parse(p.as_str()), Some(p));
        }
        assert_eq!(CpuProfile::parse(" X3D "), Some(CpuProfile::AmdX3d));
        assert_eq!(CpuProfile::parse("turbo"), None);
    }

    #[test]
    fn auto_picks_by_cpu() {
        assert_eq!(raptor_lake().auto_profile(), CpuProfile::IntelHybrid);
        assert_eq!(dual_ccd_x3d().auto_profile(), CpuProfile::AmdX3d);
        assert_eq!(
            single_ccd("AMD Ryzen 7 7800X3D 8-Core Processor").auto_profile(),
            CpuProfile::AmdX3d
        );
        assert_eq!(
            single_ccd("AMD Ryzen 7 7700X 8-Core Processor").auto_profile(),
            CpuProfile::Default
        );
        let mut skylake = raptor_lake();
        for c in &mut skylake.cpus {
            c.efficiency_class = 0;
        }
        assert_eq!(skylake.auto_profile(), CpuProfile::Default);
    }

    #[test]
    fn intel_puts_the_game_on_p_cores_and_workers_on_e_cores() {
        let t = raptor_lake();
        let plan = Plan::resolve(CpuProfile::Auto, &t);
        assert_eq!(plan.profile, CpuProfile::IntelHybrid);
        let p: Vec<u32> = (256..268).collect();
        let e: Vec<u32> = (268..276).collect();
        assert_eq!(plan.process_cpus.as_ref(), Some(&p));
        assert_eq!(plan.main_cpus.as_ref(), Some(&p));
        assert_eq!(plan.worker_cpus.as_ref(), Some(&e));
        assert_eq!(plan.worker_threads, Some(8));
        assert_eq!(plan.main_priority, Some(PRIORITY_ABOVE_NORMAL));
        assert_eq!(plan.worker_priority, Some(PRIORITY_BELOW_NORMAL));
        assert!(plan.no_power_throttling);
        let (pc, ec) = t.performance_split();
        assert_eq!((Topology::cores(&pc), Topology::cores(&ec)), (6, 8));
    }

    #[test]
    fn x3d_keeps_the_process_on_the_cache_ccd() {
        let plan = Plan::resolve(CpuProfile::Auto, &dual_ccd_x3d());
        assert_eq!(plan.profile, CpuProfile::AmdX3d);
        let ccd: Vec<u32> = (272..288).collect();
        assert_eq!(plan.process_cpus.as_ref(), Some(&ccd));
        assert_eq!(plan.worker_cpus.as_ref(), Some(&ccd));
        assert_eq!(plan.worker_threads, Some(14));
        // One CCD: nothing to move, the priorities only.
        let one = Plan::resolve(CpuProfile::AmdX3d, &single_ccd("AMD Ryzen 7 9800X3D"));
        assert_eq!(one.process_cpus, None);
        assert_eq!(one.worker_threads, None);
        assert_eq!(one.main_priority, Some(PRIORITY_ABOVE_NORMAL));
    }

    #[test]
    fn default_and_mismatched_profiles() {
        let d = Plan::resolve(CpuProfile::Default, &raptor_lake());
        assert_eq!(d.profile, CpuProfile::Default);
        assert_eq!(
            (d.process_cpus, d.main_priority, d.worker_threads),
            (None, None, None)
        );
        assert!(!d.no_power_throttling);
        // X3D asked on an Intel CPU with one L3: priorities, no CPU Sets.
        let x = Plan::resolve(CpuProfile::AmdX3d, &raptor_lake());
        assert_eq!(x.profile, CpuProfile::AmdX3d);
        assert_eq!(x.process_cpus, None);
        assert_eq!(x.main_priority, Some(PRIORITY_ABOVE_NORMAL));
        // Intel asked on a CPU that isn't hybrid: the same.
        let i = Plan::resolve(CpuProfile::IntelHybrid, &dual_ccd_x3d());
        assert_eq!(i.process_cpus, None);
        assert_eq!(i.worker_priority, Some(PRIORITY_BELOW_NORMAL));
    }

    /// This machine's CPU: detection finds every logical processor, and a
    /// thread's CPU Sets read back as set.
    #[cfg(windows)]
    #[test]
    fn detects_this_cpu_and_applies_cpu_sets() {
        let t = detect();
        let n = std::thread::available_parallelism().map_or(0, |n| n.get());
        assert_eq!(t.cpus.len(), n, "{t:?}");
        assert!(!t.l3.is_empty(), "{t:?}");
        let covered: usize = t.l3.iter().map(|c| c.cpus.len()).sum();
        assert_eq!(covered, n);
        let plan = Plan::resolve(CpuProfile::Auto, &t);
        eprintln!(
            "{} -> {:?}, hybrid {}, L3 {:?}",
            t.brand,
            plan.profile,
            t.is_hybrid(),
            t.l3.iter()
                .map(|c| (c.bytes >> 20, c.cpus.len()))
                .collect::<Vec<_>>()
        );
        // On a thread of its own, so the test harness's isn't changed.
        let first = t.cpus[0].id;
        let got = std::thread::spawn(move || {
            assert!(current_thread_cpus().is_empty());
            assert!(sys::set_thread_cpus(&[first]));
            assert!(sys::set_thread_priority(PRIORITY_BELOW_NORMAL));
            current_thread_cpus()
        })
        .join()
        .unwrap();
        assert_eq!(got, vec![first]);
    }
}
