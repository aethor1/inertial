use crate::platform::NativeWindow;
use inertial_taskmgr::ProcSample;

// shortcut: macOS samplers return empty metrics, implement CPU and memory with proc_pid_rusage in M6
#[derive(Default)]
pub struct Sampler;

impl Sampler {
    pub fn sample(&mut self, pids: &[u32], _gpu: bool) -> Vec<ProcSample> {
        pids.iter()
            .map(|&pid| ProcSample {
                pid,
                ..Default::default()
            })
            .collect()
    }
}

// shortcut: renderer priority is not lowered on macOS, try setpriority(PRIO_DARWIN_PROCESS, PRIO_DARWIN_BG) in M5
pub fn set_process_sleeping(_pid: u32, _sleeping: bool) -> Result<(), std::io::Error> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[derive(Default)]
pub struct IdleSystem(());

impl IdleSystem {
    pub fn sample(&mut self) -> bool {
        false
    }
}

pub struct VisibilityWatcher;

// shortcut: window occlusion is not tracked on macOS, observe NSWindowDidChangeOcclusionStateNotification in M3
pub fn window_covered(_window: NativeWindow) -> bool {
    false
}
