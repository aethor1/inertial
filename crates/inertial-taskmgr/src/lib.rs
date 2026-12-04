use std::collections::HashMap;
use std::mem::size_of;
use std::time::Instant;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, UNICODE_STRING};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::{
    PdhAddCounterW, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
    PdhExpandWildCardPathW, PdhGetCounterInfoW, PdhGetFormattedCounterValue, PdhOpenQueryW,
    PdhRemoveCounter, PDH_COUNTER_INFO_W, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PDH_FMT_LARGE,
    PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PDH_REFRESHCOUNTERS,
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
    paths: [Vec<u16>; 3],
    path_buffer: Vec<u16>,
    pids: Vec<u32>,
    next_pids: Vec<u32>,
    counters: Vec<GpuCounter>,
    engines: Vec<GpuEngine>,
    gpu: HashMap<u32, Gpu>,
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

struct Counter(PDH_HCOUNTER);

impl Drop for Counter {
    fn drop(&mut self) {
        unsafe { PdhRemoveCounter(self.0) };
    }
}

#[derive(Clone, Copy)]
enum Metric {
    Engine(usize),
    Dedicated,
    Shared,
}

struct GpuCounter {
    handle: Counter,
    pid: u32,
    metric: Metric,
}

struct GpuEngine {
    pid: u32,
    kind: String,
    value: f64,
}

#[derive(Default)]
struct Gpu {
    engine: f32,
    dedicated: u64,
    shared: u64,
}

fn localized_path(query: PDH_HQUERY, path: PCWSTR) -> Vec<u16> {
    unsafe {
        let mut counter = PDH_HCOUNTER::default();
        if PdhAddEnglishCounterW(query, path, 0, &mut counter) != 0 {
            return Vec::new();
        }
        let counter = Counter(counter);
        let mut bytes = 0;
        if PdhGetCounterInfoW(counter.0, false, &mut bytes, None) != PDH_MORE_DATA {
            return Vec::new();
        }
        let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
        let info = buffer.as_mut_ptr().cast::<PDH_COUNTER_INFO_W>();
        if PdhGetCounterInfoW(counter.0, false, &mut bytes, Some(info)) != 0 {
            return Vec::new();
        }
        (*info)
            .szFullPath
            .as_wide()
            .iter()
            .copied()
            .chain(Some(0))
            .collect()
    }
}

fn expanded_paths<'a>(path: &[u16], buffer: &'a mut Vec<u16>) -> &'a [u16] {
    for _ in 0..3 {
        let mut chars = 0;
        unsafe {
            let path = PCWSTR(path.as_ptr());
            if PdhExpandWildCardPathW(PCWSTR::null(), path, None, &mut chars, PDH_REFRESHCOUNTERS)
                != PDH_MORE_DATA
            {
                return &[];
            }
            buffer.resize(chars as usize, 0);
            match PdhExpandWildCardPathW(
                PCWSTR::null(),
                path,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut chars,
                0,
            ) {
                0 => return &buffer[..chars as usize],
                PDH_MORE_DATA => continue,
                _ => return &[],
            }
        }
    }
    &[]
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
            paths: Default::default(),
            path_buffer: Vec::new(),
            pids: Vec::new(),
            next_pids: Vec::new(),
            counters: Vec::new(),
            engines: Vec::new(),
            gpu: HashMap::new(),
        };
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut s.query) == 0 {
                s.paths = [
                    localized_path(s.query, w!("\\GPU Engine(*)\\Utilization Percentage")),
                    localized_path(s.query, w!("\\GPU Process Memory(*)\\Dedicated Usage")),
                    localized_path(s.query, w!("\\GPU Process Memory(*)\\Shared Usage")),
                ];
            }
        }
        s
    }

    fn refresh_gpu(&mut self, pids: &[u32]) {
        self.next_pids.clear();
        self.next_pids.extend_from_slice(pids);
        self.next_pids.sort_unstable();
        self.next_pids.dedup();
        if self.next_pids == self.pids {
            return;
        }
        std::mem::swap(&mut self.pids, &mut self.next_pids);
        self.prev
            .retain(|pid, _| self.pids.binary_search(pid).is_ok());
        self.counters.clear();
        self.engines.clear();
        self.gpu.clear();
        self.gpu
            .extend(self.pids.iter().map(|&pid| (pid, Gpu::default())));
        if self.query.is_invalid() || self.pids.is_empty() {
            return;
        }
        for (metric, path) in self.paths.iter().enumerate() {
            if path.is_empty() {
                continue;
            }
            let paths = expanded_paths(path, &mut self.path_buffer);
            let mut offset = 0;
            while offset < paths.len() && paths[offset] != 0 {
                let length = paths[offset..].iter().position(|&c| c == 0).unwrap();
                let path = &paths[offset..offset + length];
                let name = String::from_utf16_lossy(path);
                if let Some((_, instance)) = name.split_once('(') {
                    if let Some(pid) = pid_of(instance).filter(|pid| self.gpu.contains_key(pid)) {
                        let mut handle = PDH_HCOUNTER::default();
                        if unsafe {
                            PdhAddCounterW(self.query, PCWSTR(path.as_ptr()), 0, &mut handle)
                        } == 0
                        {
                            let metric = match metric {
                                0 => {
                                    let kind = instance
                                        .rsplit_once("engtype_")
                                        .map_or("", |(_, kind)| kind.split(')').next().unwrap());
                                    let index = self
                                        .engines
                                        .iter()
                                        .position(|e| e.pid == pid && e.kind == kind)
                                        .unwrap_or_else(|| {
                                            self.engines.push(GpuEngine {
                                                pid,
                                                kind: kind.to_owned(),
                                                value: 0.0,
                                            });
                                            self.engines.len() - 1
                                        });
                                    Metric::Engine(index)
                                }
                                1 => Metric::Dedicated,
                                _ => Metric::Shared,
                            };
                            self.counters.push(GpuCounter {
                                handle: Counter(handle),
                                pid,
                                metric,
                            });
                        }
                    }
                }
                offset += length + 1;
            }
        }
        if !self.counters.is_empty() {
            unsafe { PdhCollectQueryData(self.query) };
        }
    }

    fn gpu(&mut self) {
        for gpu in self.gpu.values_mut() {
            *gpu = Gpu::default();
        }
        for engine in &mut self.engines {
            engine.value = 0.0;
        }
        if self.counters.is_empty() || unsafe { PdhCollectQueryData(self.query) } != 0 {
            return;
        }
        for counter in &self.counters {
            let mut value = PDH_FMT_COUNTERVALUE::default();
            let format = match counter.metric {
                Metric::Engine(_) => PDH_FMT_DOUBLE,
                _ => PDH_FMT_LARGE,
            };
            if unsafe { PdhGetFormattedCounterValue(counter.handle.0, format, None, &mut value) }
                != 0
                || value.CStatus > 1
            {
                continue;
            }
            match counter.metric {
                Metric::Engine(index) => {
                    self.engines[index].value += unsafe { value.Anonymous.doubleValue }
                }
                Metric::Dedicated => {
                    self.gpu.get_mut(&counter.pid).unwrap().dedicated +=
                        unsafe { value.Anonymous.largeValue }.max(0) as u64
                }
                Metric::Shared => {
                    self.gpu.get_mut(&counter.pid).unwrap().shared +=
                        unsafe { value.Anonymous.largeValue }.max(0) as u64
                }
            }
        }
        for engine in &self.engines {
            let gpu = self.gpu.get_mut(&engine.pid).unwrap();
            gpu.engine = gpu.engine.max(engine.value.min(100.0) as f32);
        }
    }

    pub fn sample(&mut self, pids: &[u32]) -> Vec<ProcSample> {
        self.refresh_gpu(pids);
        self.gpu();
        let now = ticks(unsafe { GetSystemTimeAsFileTime() });
        let at = Instant::now();
        let mut out = Vec::with_capacity(pids.len());
        for &pid in pids {
            let gpu = &self.gpu[&pid];
            let mut s = ProcSample {
                pid,
                gpu_engine_pct: gpu.engine,
                gpu_dedicated: gpu.dedicated,
                gpu_shared: gpu.shared,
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
                    self.prev.insert(
                        pid,
                        Prev {
                            created,
                            cpu,
                            io,
                            at,
                        },
                    );
                } else {
                    self.prev.remove(&pid);
                }
            } else {
                self.prev.remove(&pid);
            }
            out.push(s);
        }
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
        self.counters.clear();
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
    fn live_gpu_counters_are_reused_until_the_pid_set_changes() {
        let mut sampler = Sampler::new();
        let mut buffer = Vec::new();
        let mut pids = vec![std::process::id()];
        for path in &sampler.paths {
            if path.is_empty() {
                continue;
            }
            for path in expanded_paths(path, &mut buffer).split(|&c| c == 0) {
                let path = String::from_utf16_lossy(path);
                if let Some(pid) = path.split_once('(').and_then(|(_, name)| pid_of(name)) {
                    pids.push(pid);
                }
            }
        }
        pids.sort_unstable();
        pids.dedup();
        let query = sampler.query;
        let rows = sampler.sample(&pids);
        assert_eq!(rows.len(), pids.len());
        let handles: Vec<_> = sampler.counters.iter().map(|c| c.handle.0).collect();
        let engines = sampler
            .counters
            .iter()
            .filter(|c| matches!(c.metric, Metric::Engine(_)))
            .count();
        let dedicated = sampler
            .counters
            .iter()
            .filter(|c| matches!(c.metric, Metric::Dedicated))
            .count();
        let shared = sampler
            .counters
            .iter()
            .filter(|c| matches!(c.metric, Metric::Shared))
            .count();
        let memory: u64 = rows
            .iter()
            .map(|row| row.gpu_dedicated + row.gpu_shared)
            .sum();
        eprintln!("live GPU: {engines} engine, {dedicated} dedicated, {shared} shared counters; {memory} bytes");
        if dedicated + shared > 0 {
            assert!(memory > 0);
        }
        pids.reverse();
        pids.push(pids[0]);
        for _ in 0..3 {
            sampler.sample(&pids);
            assert_eq!(sampler.query, query);
            assert_eq!(
                sampler
                    .counters
                    .iter()
                    .map(|c| c.handle.0)
                    .collect::<Vec<_>>(),
                handles
            );
        }
        sampler.sample(&[std::process::id()]);
        assert!(sampler.counters.iter().all(|c| c.pid == std::process::id()));
        sampler.sample(&[]);
        assert!(sampler.counters.is_empty());
        assert!(sampler.engines.is_empty());
        assert!(sampler.prev.is_empty());
        assert_eq!(sampler.query, query);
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
