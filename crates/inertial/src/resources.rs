use crate::model::Model;
use inertial_sleep::SleepState;
use inertial_taskmgr::ProcSample;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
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

pub fn sleeping_pids(model: &Model, pids: &HashMap<String, u32>) -> HashSet<u32> {
    let mut asleep = HashMap::new();
    for (id, &pid) in pids {
        let sleeping = model.tab(id).is_some_and(|tab| {
            tab.sleep != SleepState::Live
                && model.state.active_tab.as_deref() != Some(id)
                && !model
                    .state
                    .split
                    .as_ref()
                    .is_some_and(|split| split.tab_ids.contains(id))
                && !tab.audible
                && !model.capturing.contains(id)
                && !model.agent_owned.contains(id)
        });
        *asleep.entry(pid).or_insert(true) &= sleeping;
    }
    asleep
        .into_iter()
        .filter_map(|(pid, sleeping)| (sleeping && pid != 0).then_some(pid))
        .collect()
}

pub fn hidden(visible: bool, covered: bool, media: bool, agent: bool) -> bool {
    !media && !agent && (!visible || covered)
}

pub struct SleepTick {
    changed_at: Instant,
    tick: u8,
}

impl SleepTick {
    pub fn new(now: Instant) -> Self {
        Self {
            changed_at: now,
            tick: 0,
        }
    }

    pub fn changed(&mut self, now: Instant) {
        self.changed_at = now;
    }

    pub fn sample_gpu(&mut self) -> bool {
        self.tick = (self.tick + 1) % 4;
        self.tick == 0
    }

    pub fn delay_ms(&self, now: Instant, idle: bool) -> i64 {
        if idle && now.saturating_duration_since(self.changed_at) >= Duration::from_secs(60) {
            60_000
        } else {
            15_000
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Split;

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

    #[test]
    fn every_owner_must_be_asleep_and_unprotected() {
        let mut model = Model::default();
        let a = model.new_tab("https://example.com/a", "home", false);
        let b = model.new_tab("https://example.com/b", "home", false);
        let mut pids = HashMap::from([(a.clone(), 10), (b.clone(), 10)]);
        for state in [
            SleepState::Throttled,
            SleepState::Frozen,
            SleepState::Discarded,
        ] {
            model.tab_mut(&a).unwrap().sleep = state;
            model.tab_mut(&b).unwrap().sleep = state;
            assert_eq!(sleeping_pids(&model, &pids), HashSet::from([10]));
            model.tab_mut(&b).unwrap().sleep = SleepState::Live;
            assert!(sleeping_pids(&model, &pids).is_empty());
        }
        model.tab_mut(&b).unwrap().sleep = SleepState::Frozen;
        model.tab_mut(&b).unwrap().audible = true;
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.tab_mut(&b).unwrap().audible = false;
        model.capturing.insert(b.clone());
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.capturing.clear();
        model.state.split = Some(Split {
            tab_ids: vec![b.clone()],
            layout: "row".into(),
            ratios: vec![1.0],
        });
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.state.split = None;
        model.state.active_tab = Some(b);
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.state.active_tab = None;
        pids.insert("ui".into(), 10);
        assert!(sleeping_pids(&model, &pids).is_empty());
        pids.remove("ui");
        pids.insert("glance".into(), 10);
        assert!(sleeping_pids(&model, &pids).is_empty());
    }

    #[test]
    fn unrelated_live_pid_does_not_block_sleeping_pid() {
        let mut model = Model::default();
        let a = model.new_tab("https://example.com/a", "home", false);
        model.tab_mut(&a).unwrap().sleep = SleepState::Frozen;
        let active = model.state.active_tab.clone().unwrap();
        let pids = HashMap::from([(a, 10), (active, 20)]);
        assert_eq!(sleeping_pids(&model, &pids), HashSet::from([10]));
        assert!(sleeping_pids(&model, &HashMap::new()).is_empty());
    }

    #[test]
    fn adaptive_tick_requires_a_quiet_minute_and_idle_system() {
        let start = Instant::now();
        let mut tick = SleepTick::new(start);
        assert_eq!(tick.delay_ms(start + Duration::from_secs(59), true), 15_000);
        assert_eq!(
            tick.delay_ms(start + Duration::from_secs(60), false),
            15_000
        );
        assert_eq!(tick.delay_ms(start + Duration::from_secs(60), true), 60_000);
        tick.changed(start + Duration::from_secs(61));
        assert_eq!(
            tick.delay_ms(start + Duration::from_secs(120), true),
            15_000
        );
        assert_eq!(
            tick.delay_ms(start + Duration::from_secs(121), true),
            60_000
        );
    }

    #[test]
    fn gpu_is_sampled_every_fourth_sleep_tick() {
        let mut tick = SleepTick::new(Instant::now());
        for _ in 0..100 {
            assert!(!tick.sample_gpu());
            assert!(!tick.sample_gpu());
            assert!(!tick.sample_gpu());
            assert!(tick.sample_gpu());
        }
    }

    #[test]
    fn covered_views_hide_but_media_and_agents_stay_running() {
        for visible in [false, true] {
            for covered in [false, true] {
                assert_eq!(hidden(visible, covered, false, false), !visible || covered);
                assert!(!hidden(visible, covered, true, false));
                assert!(!hidden(visible, covered, false, true));
            }
        }
    }
}
