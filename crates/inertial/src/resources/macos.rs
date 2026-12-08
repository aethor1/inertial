use crate::platform::NativeWindow;
use inertial_taskmgr::ProcSample;
use objc2::{msg_send, runtime::AnyObject};
use std::{ffi::c_int, sync::OnceLock};

pub use crate::platform::Observation as VisibilityWatcher;

#[derive(Default)]
pub struct Sampler(inertial_taskmgr::Sampler);

impl Sampler {
    pub fn sample(&mut self, pids: &[u32], _gpu: bool) -> Vec<ProcSample> {
        self.0.sample(pids)
    }
}

const PRIO_DARWIN_PROCESS: c_int = 4;
const PRIO_DARWIN_BG: c_int = 0x1000;

unsafe extern "C" {
    fn setpriority(which: c_int, who: u32, priority: c_int) -> c_int;
    fn mach_host_self() -> u32;
    fn host_statistics(host: u32, flavor: c_int, info: *mut u32, count: *mut u32) -> c_int;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
}

pub fn set_process_sleeping(pid: u32, sleeping: bool) -> Result<(), std::io::Error> {
    let priority = if sleeping { PRIO_DARWIN_BG } else { 0 };
    if unsafe { setpriority(PRIO_DARWIN_PROCESS, pid, priority) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn cpu_ticks() -> Option<(u64, u64)> {
    static HOST: OnceLock<u32> = OnceLock::new();
    let host = *HOST.get_or_init(|| unsafe { mach_host_self() });
    let mut ticks = [0u32; 4];
    let mut count = ticks.len() as u32;
    let status = unsafe { host_statistics(host, 3, ticks.as_mut_ptr(), &mut count) };
    (status == 0).then(|| (ticks[2] as u64, ticks.iter().map(|&t| t as u64).sum()))
}

#[derive(Default)]
pub struct IdleSystem {
    previous: Option<(u64, u64)>,
}

impl IdleSystem {
    pub fn sample(&mut self) -> bool {
        let Some((idle, total)) = cpu_ticks() else {
            self.previous = None;
            return false;
        };
        self.previous
            .replace((idle, total))
            .is_some_and(|(old_idle, old_total)| {
                let elapsed = total.wrapping_sub(old_total);
                elapsed > 0
                    && idle.wrapping_sub(old_idle) as f64 / elapsed as f64 >= 0.95
                    && unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) } >= 60.0
            })
    }
}

pub fn window_covered(window: NativeWindow) -> bool {
    if window.is_null() {
        return false;
    }
    unsafe {
        let window: *mut AnyObject = msg_send![window.cast::<AnyObject>(), window];
        if window.is_null() {
            return false;
        }
        let state: usize = msg_send![window, occlusionState];
        state & (1 << 1) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn priority(pid: u32) -> i32 {
        let out = Command::new("ps")
            .args(["-o", "pri=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
    }

    #[test]
    fn sleeping_process_runs_at_background_priority() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let normal = priority(child.id());
        set_process_sleeping(child.id(), true).unwrap();
        assert!(priority(child.id()) < normal);
        set_process_sleeping(child.id(), false).unwrap();
        assert_eq!(priority(child.id()), normal);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(set_process_sleeping(u32::MAX - 3, true).is_err());
    }

    #[test]
    fn idle_needs_two_samples_and_real_ticks() {
        let (idle, total) = cpu_ticks().unwrap();
        assert!(total > idle && idle > 0);
        let mut system = IdleSystem::default();
        assert!(!system.sample());
        assert!(system.previous.is_some());
        assert!(unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) } >= 0.0);
    }

    #[test]
    fn sampler_reports_memory() {
        let sample = Sampler::default()
            .sample(&[std::process::id()], false)
            .remove(0);
        assert!(sample.working_set > 0 && sample.private_bytes > 0);
    }
}
