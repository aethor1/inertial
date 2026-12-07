use inertial_taskmgr::ProcSample;
use std::{collections::HashMap, time::Instant};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, RECT},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        Gdi::{
            CombineRgn, CreateRectRgn, DeleteObject, GetWindowRgn, OffsetRgn, SetRectRgn,
            NULLREGION, RGN_DIFF,
        },
    },
    System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        SystemInformation::GetTickCount,
        Threading::{
            GetActiveProcessorCount, GetProcessTimes, GetSystemTimes, OpenProcess,
            ProcessMemoryPriority, ProcessPowerThrottling, SetProcessInformation,
            ALL_PROCESSOR_GROUPS, MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_LOW,
            MEMORY_PRIORITY_NORMAL, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
        },
    },
    UI::{
        Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK, WINEVENTPROC},
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::{
            GetWindow, GetWindowLongW, GetWindowRect, IsIconic, IsWindowVisible,
            EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_UNCLOAKED,
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, GWL_EXSTYLE, GW_HWNDPREV,
            WINEVENT_OUTOFCONTEXT, WS_EX_LAYERED, WS_EX_TRANSPARENT,
        },
    },
};

struct PreviousSample {
    created: u64,
    cpu: u64,
    at: Instant,
    gpu: (u64, u64, f32),
}

#[derive(Default)]
pub struct Sampler {
    full: Option<inertial_taskmgr::Sampler>,
    previous: HashMap<u32, PreviousSample>,
}

impl Sampler {
    pub fn sample(&mut self, pids: &[u32], gpu: bool) -> Vec<ProcSample> {
        let mut full: HashMap<_, _> = if gpu {
            self.full
                .get_or_insert_with(inertial_taskmgr::Sampler::new)
                .sample(pids)
                .into_iter()
                .map(|sample| (sample.pid, sample))
                .collect()
        } else {
            HashMap::new()
        };
        let cores = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1) as f64;
        let mut previous = HashMap::with_capacity(pids.len());
        let samples = pids
            .iter()
            .map(|&pid| {
                let mut sample = full.remove(&pid).unwrap_or(ProcSample {
                    pid,
                    ..Default::default()
                });
                unsafe {
                    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if process.is_null() {
                        return sample;
                    }
                    if !gpu {
                        let mut memory = PROCESS_MEMORY_COUNTERS_EX {
                            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                            ..std::mem::zeroed()
                        };
                        if GetProcessMemoryInfo(
                            process,
                            (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX)
                                .cast::<PROCESS_MEMORY_COUNTERS>(),
                            memory.cb,
                        ) != 0
                        {
                            sample.working_set = memory.WorkingSetSize as u64;
                            sample.private_bytes = memory.PrivateUsage as u64;
                        }
                    }
                    let (mut created, mut exited, mut kernel, mut user): (
                        FILETIME,
                        FILETIME,
                        FILETIME,
                        FILETIME,
                    ) = std::mem::zeroed();
                    let ok =
                        GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
                    CloseHandle(process);
                    if ok == 0 {
                        return sample;
                    }
                    let ticks = |v: FILETIME| {
                        (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime)
                    };
                    let created = ticks(created);
                    let cpu = ticks(kernel).saturating_add(ticks(user));
                    let at = Instant::now();
                    if let Some(old) = self.previous.get(&pid).filter(|old| old.created == created)
                    {
                        let elapsed = at.duration_since(old.at).as_secs_f64();
                        if elapsed > 0.0 {
                            sample.cpu_pct =
                                (cpu.saturating_sub(old.cpu) as f64 / 100_000.0 / elapsed / cores)
                                    .clamp(0.0, 100.0) as f32;
                        }
                        if !gpu {
                            (
                                sample.gpu_dedicated,
                                sample.gpu_shared,
                                sample.gpu_engine_pct,
                            ) = old.gpu;
                        }
                    }
                    previous.insert(
                        pid,
                        PreviousSample {
                            created,
                            cpu,
                            at,
                            gpu: (
                                sample.gpu_dedicated,
                                sample.gpu_shared,
                                sample.gpu_engine_pct,
                            ),
                        },
                    );
                }
                sample
            })
            .collect();
        self.previous = previous;
        samples
    }
}

pub fn set_process_sleeping(pid: u32, sleeping: bool) -> Result<(), std::io::Error> {
    unsafe {
        let process = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let power = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if sleeping {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let memory = MEMORY_PRIORITY_INFORMATION {
            MemoryPriority: if sleeping {
                MEMORY_PRIORITY_LOW
            } else {
                MEMORY_PRIORITY_NORMAL
            },
        };
        let power_ok = SetProcessInformation(
            process,
            ProcessPowerThrottling,
            (&power as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of_val(&power) as u32,
        );
        let power_error = std::io::Error::last_os_error();
        let memory_ok = SetProcessInformation(
            process,
            ProcessMemoryPriority,
            (&memory as *const MEMORY_PRIORITY_INFORMATION).cast(),
            size_of_val(&memory) as u32,
        );
        let memory_error = std::io::Error::last_os_error();
        CloseHandle(process);
        if power_ok == 0 {
            return Err(power_error);
        }
        if memory_ok == 0 {
            return Err(memory_error);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct IdleSystem {
    previous: Option<(u64, u64)>,
}

impl IdleSystem {
    pub fn sample(&mut self) -> bool {
        unsafe {
            let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) =
                std::mem::zeroed();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
                self.previous = None;
                return false;
            }
            let ticks =
                |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
            let idle = ticks(idle);
            let total = ticks(kernel).saturating_add(ticks(user));
            let previous = self.previous.replace((idle, total));
            let mut input = LASTINPUTINFO {
                cbSize: size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            previous.is_some_and(|(old_idle, old_total)| {
                let elapsed = total.saturating_sub(old_total);
                elapsed > 0
                    && idle.saturating_sub(old_idle) as f64 / elapsed as f64 >= 0.95
                    && GetLastInputInfo(&mut input) != 0
                    && GetTickCount().wrapping_sub(input.dwTime) >= 60_000
            })
        }
    }
}

pub struct VisibilityWatcher(Vec<HWINEVENTHOOK>);

impl VisibilityWatcher {
    pub fn start(callback: WINEVENTPROC) -> Result<Self, std::io::Error> {
        let mut watcher = Self(Vec::new());
        for (first, last) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_CLOAKED),
            (EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let hook = unsafe {
                SetWinEventHook(
                    first,
                    last,
                    std::ptr::null_mut(),
                    callback,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            if hook.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            watcher.0.push(hook);
        }
        Ok(watcher)
    }
}

impl Drop for VisibilityWatcher {
    fn drop(&mut self) {
        for hook in &self.0 {
            unsafe {
                UnhookWinEvent(*hook);
            }
        }
    }
}

pub fn window_covered(window: HWND) -> bool {
    unsafe {
        if IsIconic(window) != 0 || IsWindowVisible(window) == 0 {
            return true;
        }
        let mut bounds: RECT = std::mem::zeroed();
        if GetWindowRect(window, &mut bounds) == 0 {
            return false;
        }
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut bounds as *mut RECT).cast(),
            size_of_val(&bounds) as u32,
        );
        let remaining = CreateRectRgn(bounds.left, bounds.top, bounds.right, bounds.bottom);
        let cover = CreateRectRgn(0, 0, 0, 0);
        if remaining.is_null() || cover.is_null() {
            DeleteObject(remaining);
            DeleteObject(cover);
            return false;
        }
        let mut above = GetWindow(window, GW_HWNDPREV);
        let mut covered = false;
        while !above.is_null() {
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                above,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of_val(&cloaked) as u32,
            );
            if IsWindowVisible(above) != 0
                && IsIconic(above) == 0
                && cloaked == 0
                && GetWindowLongW(above, GWL_EXSTYLE) as u32 & (WS_EX_LAYERED | WS_EX_TRANSPARENT)
                    == 0
            {
                let mut rect: RECT = std::mem::zeroed();
                if GetWindowRect(above, &mut rect) != 0 {
                    if GetWindowRgn(above, cover) > 0 {
                        OffsetRgn(cover, rect.left, rect.top);
                    } else {
                        DwmGetWindowAttribute(
                            above,
                            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                            (&mut rect as *mut RECT).cast(),
                            size_of_val(&rect) as u32,
                        );
                        SetRectRgn(cover, rect.left, rect.top, rect.right, rect.bottom);
                    }
                    if CombineRgn(remaining, remaining, cover, RGN_DIFF) == NULLREGION {
                        covered = true;
                        break;
                    }
                }
            }
            above = GetWindow(above, GW_HWNDPREV);
        }
        DeleteObject(cover);
        DeleteObject(remaining);
        covered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_and_ram_sampling_does_not_initialize_gpu_and_retains_cached_gpu() {
        let pid = std::process::id();
        let mut sampler = Sampler::default();
        let sample = sampler.sample(&[pid], false).remove(0);
        assert!(sampler.full.is_none());
        assert!(sample.working_set > 0);
        assert!(sample.private_bytes > 0);
        sampler.previous.get_mut(&pid).unwrap().gpu = (123, 456, 7.0);
        let sample = sampler.sample(&[pid], false).remove(0);
        assert_eq!(
            (
                sample.gpu_dedicated,
                sample.gpu_shared,
                sample.gpu_engine_pct
            ),
            (123, 456, 7.0)
        );
        assert!(sample.cpu_pct.is_finite());
        assert!(sampler.full.is_none());
        sampler.previous.get_mut(&pid).unwrap().created = 0;
        let sample = sampler.sample(&[pid], false).remove(0);
        assert_eq!(
            (
                sample.gpu_dedicated,
                sample.gpu_shared,
                sample.gpu_engine_pct
            ),
            (0, 0, 0.0)
        );
        sampler.sample(&[], false);
        assert!(sampler.previous.is_empty());
    }

    #[test]
    fn windows_priorities_are_applied_and_restored() {
        use std::{
            os::windows::process::CommandExt,
            process::{Command, Stdio},
        };
        use windows_sys::Win32::System::Threading::{
            GetProcessInformation, CREATE_NO_WINDOW, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 60"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let result = std::panic::catch_unwind(|| {
            for sleeping in [true, false] {
                set_process_sleeping(child.id(), sleeping).unwrap();
                unsafe {
                    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, child.id());
                    assert!(!process.is_null());
                    let mut power = PROCESS_POWER_THROTTLING_STATE {
                        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                        ControlMask: 0,
                        StateMask: 0,
                    };
                    let mut memory: MEMORY_PRIORITY_INFORMATION = std::mem::zeroed();
                    let power_ok = GetProcessInformation(
                        process,
                        ProcessPowerThrottling,
                        (&mut power as *mut PROCESS_POWER_THROTTLING_STATE).cast(),
                        size_of_val(&power) as u32,
                    );
                    let power_error = std::io::Error::last_os_error();
                    let memory_ok = GetProcessInformation(
                        process,
                        ProcessMemoryPriority,
                        (&mut memory as *mut MEMORY_PRIORITY_INFORMATION).cast(),
                        size_of_val(&memory) as u32,
                    );
                    CloseHandle(process);
                    assert_ne!(power_ok, 0, "{power_error}");
                    assert_ne!(memory_ok, 0);
                    assert_eq!(
                        power.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED != 0,
                        sleeping
                    );
                    assert_eq!(
                        memory.MemoryPriority,
                        if sleeping {
                            MEMORY_PRIORITY_LOW
                        } else {
                            MEMORY_PRIORITY_NORMAL
                        }
                    );
                }
            }
        });
        let _ = child.kill();
        child.wait().unwrap();
        result.unwrap();
    }

    #[test]
    #[ignore = "creates real topmost desktop windows; run with --ignored on an idle desktop"]
    fn windows_coverage_requires_the_whole_window() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SW_HIDE, WS_POPUP,
        };
        struct TestWindow(HWND);
        impl TestWindow {
            fn new(x: i32, width: i32) -> Self {
                let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
                let window = unsafe {
                    CreateWindowExW(
                        0,
                        class.as_ptr(),
                        std::ptr::null(),
                        WS_POPUP,
                        x,
                        200,
                        width,
                        100,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null(),
                    )
                };
                assert!(!window.is_null());
                unsafe {
                    SetWindowPos(
                        window,
                        HWND_TOPMOST,
                        x,
                        200,
                        width,
                        100,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                Self(window)
            }
        }
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        let target = TestWindow::new(200, 100);
        assert!(!window_covered(target.0));
        let left = TestWindow::new(200, 50);
        assert!(!window_covered(target.0));
        let right = TestWindow::new(250, 50);
        assert!(window_covered(target.0));
        drop(right);
        assert!(!window_covered(target.0));
        drop(left);
        unsafe {
            ShowWindow(target.0, SW_HIDE);
        }
        assert!(window_covered(target.0));
    }
}
