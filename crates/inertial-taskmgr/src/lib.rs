use std::collections::HashMap;
use std::mem::size_of;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, UNICODE_STRING};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT, PDH_FMT_COUNTERVALUE_0, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
    PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::SystemInformation::{
    GetSystemTimeAsFileTime, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetProcessIoCounters, GetProcessTimes, OpenProcess,
    ALL_PROCESSOR_GROUPS, IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProcSample {
    pub pid: u32,
    pub cpu_pct: f32,
    pub working_set: u64,
    pub private_bytes: u64,
    pub gpu_dedicated: u64,
    pub gpu_shared: u64,
    pub gpu_engine_pct: f32,
    pub io_read_bps: u64,
    pub io_write_bps: u64,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemSample {
    pub on_battery: bool,
    pub battery_saver: bool,
    pub battery_pct: Option<u8>,
    pub mem_load_pct: u8,
    pub avail_phys_bytes: u64,
    pub total_phys_bytes: u64,
}

struct Prev {
    created: u64,
    cpu: u64,
    io: Option<(u64, u64)>,
    at: Instant,
}

pub struct Sampler {
    prev: HashMap<u32, Prev>,
    cores: f64,
    query: PDH_HQUERY,
    engine: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
}

unsafe impl Send for Sampler {}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn open(pid: u32) -> Option<Handle> {
    unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .ok()
            .map(Handle)
    }
}

fn ticks(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

fn created(pid: u32) -> Option<u64> {
    let h = open(pid)?;
    let (mut c, mut e, mut k, mut u) = Default::default();
    unsafe { GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u) }.ok()?;
    Some(ticks(c))
}

fn pid_of(instance: &str) -> Option<u32> {
    let rest = instance.strip_prefix("pid_")?;
    rest[..rest.find('_').unwrap_or(rest.len())].parse().ok()
}

fn counter_items(counter: PDH_HCOUNTER, fmt: PDH_FMT) -> Vec<(String, PDH_FMT_COUNTERVALUE_0)> {
    if counter.is_invalid() {
        return Vec::new();
    }
    unsafe {
        let (mut bytes, mut count) = (0u32, 0u32);
        if PdhGetFormattedCounterArrayW(counter, fmt, &mut bytes, &mut count, None) != PDH_MORE_DATA
        {
            return Vec::new();
        }
        let mut buf = vec![
            PDH_FMT_COUNTERVALUE_ITEM_W::default();
            bytes as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1
        ];
        if PdhGetFormattedCounterArrayW(
            counter,
            fmt,
            &mut bytes,
            &mut count,
            Some(buf.as_mut_ptr()),
        ) != 0
        {
            return Vec::new();
        }
        buf[..count as usize]
            .iter()
            .filter(|i| i.FmtValue.CStatus <= 1)
            .filter_map(|i| Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous)))
            .collect()
    }
}

pub fn kind_of(cmdline: &str) -> &'static str {
    let ty = cmdline
        .split_whitespace()
        .find_map(|a| a.trim_matches('"').strip_prefix("--type="));
    match ty {
        None => "browser",
        Some("gpu-process") => "gpu",
        Some("renderer") if cmdline.contains("--extension-process") => "extension",
        Some("renderer") => "tab",
        Some("utility") if cmdline.contains("network.mojom.NetworkService") => "network",
        Some(_) => "utility",
    }
}

fn cmdline(pid: u32) -> Option<String> {
    let h = open(pid)?;
    unsafe {
        let mut len = 0u32;
        let _ = NtQueryInformationProcess(
            h.0,
            ProcessCommandLineInformation,
            std::ptr::null_mut(),
            0,
            &mut len,
        );
        if (len as usize) < size_of::<UNICODE_STRING>() {
            return None;
        }
        let mut buf = vec![0u64; len as usize / 8 + 1];
        NtQueryInformationProcess(
            h.0,
            ProcessCommandLineInformation,
            buf.as_mut_ptr().cast(),
            len,
            &mut len,
        )
        .ok()
        .ok()?;
        let s = &*(buf.as_ptr() as *const UNICODE_STRING);
        if s.Buffer.is_null() {
            return Some(String::new());
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(
            s.Buffer.0,
            s.Length as usize / 2,
        )))
    }
}

impl Sampler {
    pub fn new() -> Self {
        let mut s = Sampler {
            prev: HashMap::new(),
            cores: unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1) as f64,
            query: PDH_HQUERY::default(),
            engine: PDH_HCOUNTER::default(),
            dedicated: PDH_HCOUNTER::default(),
            shared: PDH_HCOUNTER::default(),
        };
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut s.query) == 0 {
                PdhAddEnglishCounterW(
                    s.query,
                    w!("\\GPU Engine(*)\\Utilization Percentage"),
                    0,
                    &mut s.engine,
                );
                PdhAddEnglishCounterW(
                    s.query,
                    w!("\\GPU Process Memory(*)\\Dedicated Usage"),
                    0,
                    &mut s.dedicated,
                );
                PdhAddEnglishCounterW(
                    s.query,
                    w!("\\GPU Process Memory(*)\\Shared Usage"),
                    0,
                    &mut s.shared,
                );
                PdhCollectQueryData(s.query);
            }
        }
        s
    }

    fn gpu(&self) -> (HashMap<u32, f32>, HashMap<u32, u64>, HashMap<u32, u64>) {
        if self.query.is_invalid() || unsafe { PdhCollectQueryData(self.query) } != 0 {
            return Default::default();
        }
        let mut per_engine: HashMap<(u32, &str), f64> = HashMap::new();
        let engines = counter_items(self.engine, PDH_FMT_DOUBLE);
        for (name, v) in &engines {
            if let Some(pid) = pid_of(name) {
                let ty = name.rsplit_once("engtype_").map_or("", |(_, t)| t);
                *per_engine.entry((pid, ty)).or_default() += unsafe { v.doubleValue };
            }
        }
        let mut engine = HashMap::new();
        for ((pid, _), pct) in per_engine {
            let e: &mut f32 = engine.entry(pid).or_default();
            *e = e.max(pct.min(100.0) as f32);
        }
        let bytes = |counter| {
            let mut m: HashMap<u32, u64> = HashMap::new();
            for (name, v) in counter_items(counter, PDH_FMT_LARGE) {
                if let Some(pid) = pid_of(&name) {
                    *m.entry(pid).or_default() += unsafe { v.largeValue }.max(0) as u64;
                }
            }
            m
        };
        (engine, bytes(self.dedicated), bytes(self.shared))
    }

    pub fn sample(&mut self, pids: &[u32]) -> Vec<ProcSample> {
        let (engine, dedicated, shared) = self.gpu();
        let now = ticks(unsafe { GetSystemTimeAsFileTime() });
        let at = Instant::now();
        let mut prev = HashMap::new();
        let mut out = Vec::with_capacity(pids.len());
        for &pid in pids {
            let mut s = ProcSample {
                pid,
                gpu_engine_pct: engine.get(&pid).copied().unwrap_or(0.0),
                gpu_dedicated: dedicated.get(&pid).copied().unwrap_or(0),
                gpu_shared: shared.get(&pid).copied().unwrap_or(0),
                ..Default::default()
            };
            if let Some(h) = open(pid) {
                let (mut c, mut e, mut k, mut u) = Default::default();
                let mut io = IO_COUNTERS::default();
                let mut mem = PROCESS_MEMORY_COUNTERS_EX2 {
                    cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
                    ..Default::default()
                };
                let (times_ok, io_ok) = unsafe {
                    if GetProcessMemoryInfo(
                        h.0,
                        &mut mem as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
                        mem.cb,
                    )
                    .is_ok()
                    {
                        s.working_set = mem.WorkingSetSize as u64;
                        s.private_bytes = mem.PrivateUsage as u64;
                    }
                    (
                        GetProcessTimes(h.0, &mut c, &mut e, &mut k, &mut u).is_ok(),
                        GetProcessIoCounters(h.0, &mut io).is_ok(),
                    )
                };
                if times_ok {
                    let created = ticks(c);
                    let cpu = ticks(k) + ticks(u);
                    let io = io_ok.then_some((io.ReadTransferCount, io.WriteTransferCount));
                    s.uptime_secs = now.saturating_sub(created) / 10_000_000;
                    if let Some(p) = self.prev.get(&pid).filter(|p| p.created == created) {
                        let wall = at.duration_since(p.at).as_secs_f64();
                        if wall > 0.0 {
                            s.cpu_pct = (cpu.saturating_sub(p.cpu) as f64 / 1e5 / wall / self.cores)
                                .clamp(0.0, 100.0) as f32;
                            if let (Some((r, w)), Some((pr, pw))) = (io, p.io) {
                                s.io_read_bps = (r.saturating_sub(pr) as f64 / wall) as u64;
                                s.io_write_bps = (w.saturating_sub(pw) as f64 / wall) as u64;
                            }
                        }
                    }
                    prev.insert(
                        pid,
                        Prev {
                            created,
                            cpu,
                            io,
                            at,
                        },
                    );
                }
            }
            out.push(s);
        }
        self.prev = prev;
        out
    }

    pub fn children_of(root: u32) -> Vec<(u32, String)> {
        let mut procs = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return Vec::new();
            };
            let snap = Handle(snap);
            let mut e = PROCESSENTRY32W {
                dwSize: size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut ok = Process32FirstW(snap.0, &mut e).is_ok();
            while ok {
                procs.push((e.th32ProcessID, e.th32ParentProcessID));
                ok = Process32NextW(snap.0, &mut e).is_ok();
            }
        }
        let Some(root_created) = created(root) else {
            return Vec::new();
        };
        let mut found = vec![(root, root_created)];
        let mut i = 0;
        while i < found.len() {
            let (parent, parent_created) = found[i];
            for &(pid, ppid) in &procs {
                if ppid == parent && !found.iter().any(|f| f.0 == pid) {
                    if let Some(c) = created(pid).filter(|&c| c >= parent_created) {
                        found.push((pid, c));
                    }
                }
            }
            i += 1;
        }
        found
            .into_iter()
            .skip(1)
            .map(|(pid, _)| (pid, cmdline(pid).unwrap_or_default()))
            .collect()
    }

    pub fn system() -> SystemSample {
        let mut m = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mut p = SYSTEM_POWER_STATUS::default();
        let (mem, power) = unsafe {
            (
                GlobalMemoryStatusEx(&mut m).is_ok(),
                GetSystemPowerStatus(&mut p).is_ok(),
            )
        };
        SystemSample {
            on_battery: power && p.ACLineStatus == 0,
            battery_saver: power && p.SystemStatusFlag == 1,
            battery_pct: (power && p.BatteryLifePercent <= 100 && p.BatteryFlag & 128 == 0)
                .then_some(p.BatteryLifePercent),
            mem_load_pct: if mem { m.dwMemoryLoad as u8 } else { 0 },
            avail_phys_bytes: m.ullAvailPhys,
            total_phys_bytes: m.ullTotalPhys,
        }
    }
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        if !self.query.is_invalid() {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn kind_from_type_flag() {
        assert_eq!(kind_of(r#""C:\Inertial\inertial.exe" --flag"#), "browser");
        assert_eq!(kind_of("inertial.exe --type=gpu-process --foo"), "gpu");
        assert_eq!(
            kind_of("inertial.exe --type=renderer --renderer-client-id=4"),
            "tab"
        );
        assert_eq!(
            kind_of("inertial.exe --type=renderer --extension-process"),
            "extension"
        );
        assert_eq!(
            kind_of("inertial.exe --type=utility --utility-sub-type=network.mojom.NetworkService"),
            "network"
        );
        assert_eq!(
            kind_of("inertial.exe --type=utility --utility-sub-type=storage.mojom.StorageService"),
            "utility"
        );
        assert_eq!(kind_of("inertial.exe --type=crashpad-handler"), "utility");
    }

    #[test]
    fn parses_gpu_instance_pids() {
        assert_eq!(
            pid_of("pid_1234_luid_0x00000000_0x0000D1B6_phys_0_eng_0_engtype_3D"),
            Some(1234)
        );
        assert_eq!(pid_of("pid_88_luid_0x00000000_0x0000D1B6_phys_0"), Some(88));
        assert_eq!(pid_of("_Total"), None);
    }

    #[test]
    fn samples_current_process() {
        let me = std::process::id();
        let mut s = Sampler::new();
        let first = s.sample(&[me]);
        assert_eq!(first[0].cpu_pct, 0.0);
        let start = Instant::now();
        let mut x = 0u64;
        while start.elapsed().as_millis() < 300 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
        }
        std::hint::black_box(x);
        let r = &s.sample(&[me, u32::MAX - 3])[..];
        assert!(r[0].cpu_pct > 0.0 && r[0].cpu_pct <= 100.0, "{:?}", r[0]);
        assert!(r[0].working_set > 0 && r[0].private_bytes > 0);
        assert!(r[0].uptime_secs < 3600);
        assert_eq!(
            r[1],
            ProcSample {
                pid: u32::MAX - 3,
                ..Default::default()
            }
        );
    }

    #[test]
    fn finds_children_with_cmdline() {
        let mut child = Command::new("cmd")
            .args(["/k", "rem", "--type=utility"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let kids = Sampler::children_of(std::process::id());
        let me = created(std::process::id()).unwrap();
        assert!(kids
            .iter()
            .all(|(pid, _)| created(*pid).is_none_or(|c| c >= me)));
        assert!(Sampler::children_of(u32::MAX - 3).is_empty());
        child.kill().unwrap();
        child.wait().unwrap();
        let (_, cmd) = kids
            .iter()
            .find(|(pid, _)| *pid == child.id())
            .expect("child listed");
        assert!(cmd.contains("--type=utility"), "{cmd}");
        assert_eq!(kind_of(cmd), "utility");
    }

    #[test]
    fn system_memory_and_power() {
        let s = Sampler::system();
        assert!((1..=100).contains(&s.mem_load_pct));
        assert!(s.total_phys_bytes > s.avail_phys_bytes && s.avail_phys_bytes > 0);
        assert!(s.battery_pct.is_none_or(|p| p <= 100));
    }
}
