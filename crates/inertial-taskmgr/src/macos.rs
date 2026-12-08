use super::{ProcSample, SystemSample};
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::mem::size_of;
use std::ptr::null;
use std::time::Instant;

struct Prev {
    started: u64,
    cpu: u64,
    io: (u64, u64),
    at: Instant,
}

pub struct Sampler {
    prev: HashMap<u32, Prev>,
    cores: f64,
}

fn rusage(pid: u32) -> Option<libc::rusage_info_v4> {
    let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    let status = unsafe {
        libc::proc_pid_rusage(
            pid as c_int,
            libc::RUSAGE_INFO_V4,
            (&mut info as *mut libc::rusage_info_v4).cast(),
        )
    };
    (status == 0).then_some(info)
}

fn nanos(ticks: u64) -> u64 {
    static TIMEBASE: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();
    let (numer, denom) = *TIMEBASE.get_or_init(|| {
        let mut info = [0u32; 2];
        unsafe { mach_timebase_info(info.as_mut_ptr()) };
        if info[1] == 0 {
            (1, 1)
        } else {
            (info[0] as u64, info[1] as u64)
        }
    });
    (ticks as u128 * numer as u128 / denom as u128) as u64
}

fn cmdline(pid: u32) -> Option<String> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as c_int];
    let mut size = 0usize;
    let query = |buffer: *mut c_void, size: &mut usize, mib: &mut [c_int; 3]| unsafe {
        libc::sysctl(mib.as_mut_ptr(), 3, buffer, size, std::ptr::null_mut(), 0) == 0
    };
    if !query(std::ptr::null_mut(), &mut size, &mut mib) || size < size_of::<c_int>() {
        return None;
    }
    let mut buffer = vec![0u8; size];
    if !query(buffer.as_mut_ptr().cast(), &mut size, &mut mib) {
        return None;
    }
    buffer.truncate(size);
    let argc = c_int::from_ne_bytes(buffer.get(..4)?.try_into().ok()?).max(0) as usize;
    let mut rest = &buffer[4..];
    let exec_end = rest.iter().position(|&b| b == 0)?;
    rest = &rest[exec_end..];
    let start = rest.iter().position(|&b| b != 0)?;
    let args: Vec<_> = rest[start..]
        .split(|&b| b == 0)
        .take(argc)
        .map(String::from_utf8_lossy)
        .collect();
    Some(args.join(" "))
}

fn child_pids(parent: u32) -> Vec<u32> {
    let mut pids = vec![0 as c_int; 256];
    loop {
        let bytes = (pids.len() * size_of::<c_int>()) as c_int;
        let count =
            unsafe { libc::proc_listchildpids(parent as c_int, pids.as_mut_ptr().cast(), bytes) };
        if count < 0 {
            return Vec::new();
        }
        if (count as usize) < pids.len() {
            pids.truncate(count as usize);
            return pids
                .into_iter()
                .filter(|&p| p > 0)
                .map(|p| p as u32)
                .collect();
        }
        pids.resize(pids.len() * 2, 0);
    }
}

fn sysctl_value<T: Copy + Default>(name: &CStr) -> Option<T> {
    let mut value = T::default();
    let mut size = size_of::<T>();
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut value as *mut T).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0 && size == size_of::<T>()).then_some(value)
}

type CFTypeRef = *const c_void;

unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(info: *mut u32) -> c_int;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: CFTypeRef);
    fn CFArrayGetCount(array: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, value: *mut c_void) -> bool;
    fn CFStringCreateWithCString(
        allocator: CFTypeRef,
        text: *const c_char,
        encoding: u32,
    ) -> CFTypeRef;
    fn CFStringGetCString(text: CFTypeRef, buffer: *mut c_char, size: isize, encoding: u32)
        -> bool;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
    fn IOPSCopyPowerSourcesList(blob: CFTypeRef) -> CFTypeRef;
    fn IOPSGetPowerSourceDescription(blob: CFTypeRef, source: CFTypeRef) -> CFTypeRef;
    fn IOPSGetProvidingPowerSourceType(blob: CFTypeRef) -> CFTypeRef;
}

const UTF8: u32 = 0x0800_0100;

struct Owned(CFTypeRef);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn cf_string(text: &CStr) -> Owned {
    Owned(unsafe { CFStringCreateWithCString(null(), text.as_ptr(), UTF8) })
}

fn cf_equals(value: CFTypeRef, text: &str) -> bool {
    let mut buffer = [0 as c_char; 64];
    !value.is_null()
        && unsafe { CFStringGetCString(value, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) }
        && unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_bytes() == text.as_bytes()
}

fn cf_int(dictionary: CFTypeRef, key: &CStr) -> Option<i32> {
    let key = cf_string(key);
    let number = unsafe { CFDictionaryGetValue(dictionary, key.0) };
    let mut value = 0i32;
    (!number.is_null() && unsafe { CFNumberGetValue(number, 3, (&mut value as *mut i32).cast()) })
        .then_some(value)
}

fn battery() -> (bool, Option<u8>) {
    unsafe {
        let blob = Owned(IOPSCopyPowerSourcesInfo());
        if blob.0.is_null() {
            return (false, None);
        }
        let on_battery = cf_equals(IOPSGetProvidingPowerSourceType(blob.0), "Battery Power");
        let list = Owned(IOPSCopyPowerSourcesList(blob.0));
        if list.0.is_null() {
            return (on_battery, None);
        }
        let percent = (0..CFArrayGetCount(list.0)).find_map(|i| {
            let description =
                IOPSGetPowerSourceDescription(blob.0, CFArrayGetValueAtIndex(list.0, i));
            if description.is_null() {
                return None;
            }
            let current = cf_int(description, c"Current Capacity")?;
            let max = cf_int(description, c"Max Capacity").filter(|&m| m > 0)?;
            Some((current.clamp(0, max) * 100 / max) as u8)
        });
        (on_battery, percent)
    }
}

impl Sampler {
    pub fn new() -> Self {
        Sampler {
            prev: HashMap::new(),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f64,
        }
    }

    pub fn sample(&mut self, pids: &[u32]) -> Vec<ProcSample> {
        self.prev.retain(|pid, _| pids.contains(pid));
        let now = unsafe { mach_absolute_time() };
        let at = Instant::now();
        let mut out = Vec::with_capacity(pids.len());
        for &pid in pids {
            let mut s = ProcSample {
                pid,
                ..Default::default()
            };
            let Some(info) = rusage(pid) else {
                self.prev.remove(&pid);
                out.push(s);
                continue;
            };
            s.working_set = info.ri_resident_size;
            s.private_bytes = info.ri_phys_footprint;
            s.uptime_secs = nanos(now.saturating_sub(info.ri_proc_start_abstime)) / 1_000_000_000;
            let cpu = nanos(info.ri_user_time + info.ri_system_time);
            let io = (info.ri_diskio_bytesread, info.ri_diskio_byteswritten);
            if let Some(p) = self
                .prev
                .get(&pid)
                .filter(|p| p.started == info.ri_proc_start_abstime)
            {
                let wall = at.duration_since(p.at).as_secs_f64();
                if wall > 0.0 {
                    s.cpu_pct = (cpu.saturating_sub(p.cpu) as f64 / 1e7 / wall / self.cores)
                        .clamp(0.0, 100.0) as f32;
                    s.io_read_bps = (io.0.saturating_sub(p.io.0) as f64 / wall) as u64;
                    s.io_write_bps = (io.1.saturating_sub(p.io.1) as f64 / wall) as u64;
                }
            }
            self.prev.insert(
                pid,
                Prev {
                    started: info.ri_proc_start_abstime,
                    cpu,
                    io,
                    at,
                },
            );
            out.push(s);
        }
        out
    }

    pub fn children_of(root: u32) -> Vec<(u32, String)> {
        let mut found = vec![root];
        let mut i = 0;
        while i < found.len() {
            for pid in child_pids(found[i]) {
                if !found.contains(&pid) {
                    found.push(pid);
                }
            }
            i += 1;
        }
        found
            .into_iter()
            .skip(1)
            .map(|pid| (pid, cmdline(pid).unwrap_or_default()))
            .collect()
    }

    pub fn system() -> SystemSample {
        let total = sysctl_value::<u64>(c"hw.memsize").unwrap_or(0);
        let free_pct =
            sysctl_value::<c_int>(c"kern.memorystatus_level").map(|l| l.clamp(0, 100) as u64);
        let (on_battery, battery_pct) = battery();
        SystemSample {
            on_battery,
            battery_saver: objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled(),
            battery_pct,
            mem_load_pct: free_pct.map_or(0, |f| 100 - f as u8),
            avail_phys_bytes: free_pct.map_or(0, |f| total / 100 * f),
            total_phys_bytes: total,
        }
    }
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind_of;
    use std::process::{Command, Stdio};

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
        let floor = 20.0 / s.cores as f32;
        assert!(r[0].cpu_pct > floor && r[0].cpu_pct <= 100.0, "{:?}", r[0]);
        assert!(r[0].working_set > 0 && r[0].private_bytes > 0);
        assert!(r[0].uptime_secs < 3600);
        assert_eq!(
            r[1],
            ProcSample {
                pid: u32::MAX - 3,
                ..Default::default()
            }
        );
        assert_eq!(s.prev.len(), 1);
    }

    #[test]
    fn finds_children_with_cmdline() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "read line", "--type=utility"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let kids = Sampler::children_of(std::process::id());
        assert!(Sampler::children_of(u32::MAX - 3).is_empty());
        child.kill().unwrap();
        child.wait().unwrap();
        let (_, cmd) = kids
            .iter()
            .find(|(pid, _)| *pid == child.id())
            .expect("child listed");
        assert!(
            cmd.starts_with("/bin/sh -c read line --type=utility"),
            "{cmd}"
        );
        assert_eq!(kind_of(cmd), "utility");
    }

    #[test]
    fn system_memory_and_power() {
        let s = Sampler::system();
        assert!((1..=100).contains(&s.mem_load_pct));
        assert!(s.total_phys_bytes > s.avail_phys_bytes && s.avail_phys_bytes > 0);
        assert!(s.battery_pct.is_none_or(|p| p <= 100));
        assert!(!s.on_battery || s.battery_pct.is_some());
    }
}
