use super::{ProcSample, SystemSample};

// shortcut: macOS reports no per-process metrics yet, implement with libproc (proc_pid_rusage, proc_listchildpids, KERN_PROCARGS2) in M6
#[derive(Default)]
pub struct Sampler;

impl Sampler {
    pub fn new() -> Self {
        Self
    }

    pub fn sample(&mut self, pids: &[u32]) -> Vec<ProcSample> {
        pids.iter()
            .map(|&pid| ProcSample {
                pid,
                ..Default::default()
            })
            .collect()
    }

    pub fn children_of(_root: u32) -> Vec<(u32, String)> {
        Vec::new()
    }

    pub fn system() -> SystemSample {
        SystemSample::default()
    }
}
