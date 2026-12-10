use super::data_dir;
use cef::ImplWindow;
use serde_json::{json, Value};
use std::{
    env,
    ffi::OsStr,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HANDLE, HWND, LPARAM, LRESULT,
        WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
    },
    System::{
        Memory::{CreateMemoryResourceNotification, LowMemoryResourceNotification},
        Power::{
            GetSystemPowerStatus, RegisterPowerSettingNotification,
            UnregisterPowerSettingNotification, HPOWERNOTIFY, SYSTEM_POWER_STATUS,
        },
        Registry::{
            RegCloseKey, RegCreateKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
            RegSetValueExW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_READ,
            KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        },
        SystemInformation::GetSystemTimeAsFileTime,
        SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_POWER_SAVING_STATUS},
        Threading::{
            CreateEventW, CreateMutexW, GetCurrentProcess, GetProcessTimes, OpenProcess,
            ReleaseMutex, SetEvent, TerminateProcess, WaitForMultipleObjects, WaitForSingleObject,
            INFINITE, PROCESS_TERMINATE,
        },
    },
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, DEVICE_NOTIFY_WINDOW_HANDLE,
            SW_RESTORE, SW_SHOW, WM_NCDESTROY, WM_POWERBROADCAST,
        },
    },
};

pub type NativeWindow = HWND;

pub fn native(window: &cef::Window) -> NativeWindow {
    window.window_handle().0.cast()
}

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn chrome_user_data_dir() -> PathBuf {
    if let Some(dir) = env::var_os("INERTIAL_CHROME_USER_DATA").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("Google")
        .join("Chrome")
        .join("User Data")
}

pub fn chrome_extension_forcelist() -> Vec<String> {
    let subkey = wide("Software\\Policies\\Google\\Chrome\\ExtensionInstallForcelist");
    let mut ids = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        unsafe {
            let mut key = ptr::null_mut();
            if RegOpenKeyExW(hive, subkey.as_ptr(), 0, KEY_READ, &mut key) != 0 {
                continue;
            }
            let mut index = 0u32;
            loop {
                let mut name = [0u16; 256];
                let mut name_len = name.len() as u32;
                let mut kind = 0u32;
                let mut data = [0u16; 1024];
                let mut data_bytes = (data.len() * 2) as u32;
                let status = RegEnumValueW(
                    key,
                    index,
                    name.as_mut_ptr(),
                    &mut name_len,
                    ptr::null_mut(),
                    &mut kind,
                    data.as_mut_ptr().cast(),
                    &mut data_bytes,
                );
                if status != 0 {
                    break;
                }
                index += 1;
                if kind == REG_SZ {
                    let units = (data_bytes as usize) / 2;
                    let slice = &data[..units.min(data.len())];
                    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                    let text = String::from_utf16_lossy(&slice[..end]);
                    if let Some(id) = text
                        .split(';')
                        .next()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        ids.push(id.to_owned());
                    }
                }
            }
            RegCloseKey(key);
        }
    }
    ids.sort();
    ids.dedup();
    ids
}

pub fn mods_dir() -> PathBuf {
    env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("Inertial")
        .join("mods")
}

pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire() -> Result<Option<Self>, String> {
        let name = wide(format!(
            "Local\\Inertial-{}-{}",
            inertial_cli::current_user_sid().map_err(|e| e.to_string())?,
            inertial_cli::profile_key(&data_dir()).map_err(|e| e.to_string())?
        ));
        unsafe {
            let handle = CreateMutexW(ptr::null(), 1, name.as_ptr());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return Ok(None);
            }
            Ok(Some(Self(handle)))
        }
    }
}

pub fn bring_to_front(window: HWND) {
    if window.is_null() {
        return;
    }
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        } else {
            ShowWindow(window, SW_SHOW);
        }
        SetForegroundWindow(window);
    }
}

pub fn focus_existing_window() {
    let title = wide("Inertial");
    let window = unsafe { FindWindowW(ptr::null(), title.as_ptr()) };
    bring_to_front(window);
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

pub fn register_gpu_preference() -> Result<(), String> {
    let executable = env::current_exe().map_err(|e| e.to_string())?;
    let name = wide(executable.as_os_str());
    let path = wide("Software\\Microsoft\\DirectX\\UserGpuPreferences");
    let desired = wide("GpuPreference=1;");
    unsafe {
        let mut key = ptr::null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            ptr::null(),
            &mut key,
            ptr::null_mut(),
        );
        if status != 0 {
            return Err(std::io::Error::from_raw_os_error(status as i32).to_string());
        }
        let mut existing = [0u16; 64];
        let mut size = std::mem::size_of_val(&existing) as u32;
        let mut kind = 0;
        let status = RegQueryValueExW(
            key,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            existing.as_mut_ptr().cast(),
            &mut size,
        );
        let correct = status == 0
            && kind == REG_SZ
            && size as usize == desired.len() * 2
            && existing.get(..desired.len()) == Some(desired.as_slice());
        let status = if correct {
            0
        } else {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                desired.as_ptr().cast(),
                (desired.len() * 2) as u32,
            )
        };
        RegCloseKey(key);
        if status == 0 {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(status as i32).to_string())
        }
    }
}

pub fn power() -> Value {
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return json!({"onBattery": false, "batterySaver": false, "percent": null});
    }
    json!({
        "onBattery": status.ACLineStatus == 0,
        "batterySaver": status.SystemStatusFlag & 1 != 0,
        "percent": if status.BatteryLifePercent <= 100 { Some(status.BatteryLifePercent) } else { None }
    })
}

pub fn process_age_ms() -> u64 {
    let ticks = |time: FILETIME| (time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64;
    unsafe {
        let mut created: FILETIME = std::mem::zeroed();
        let mut unused: [FILETIME; 3] = std::mem::zeroed();
        let [exited, kernel, user] = &mut unused;
        if GetProcessTimes(GetCurrentProcess(), &mut created, exited, kernel, user) == 0 {
            return 0;
        }
        let mut now: FILETIME = std::mem::zeroed();
        GetSystemTimeAsFileTime(&mut now);
        ticks(now).saturating_sub(ticks(created)) / 10_000
    }
}

pub fn terminate(pid: u32) -> Result<(), String> {
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if process.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let ok = TerminateProcess(process, 1);
        let error = std::io::Error::last_os_error();
        CloseHandle(process);
        if ok == 0 {
            return Err(error.to_string());
        }
    }
    Ok(())
}

pub struct MemoryWatcher {
    stop: HANDLE,
    thread: Option<std::thread::JoinHandle<()>>,
}

pub fn watch_low_memory(callback: impl Fn() + Send + 'static) -> Result<MemoryWatcher, String> {
    let handle = unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let stop = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if stop.is_null() {
        let error = std::io::Error::last_os_error().to_string();
        unsafe {
            CloseHandle(handle);
        }
        return Err(error);
    }
    let notification = unsafe { OwnedHandle::from_raw_handle(handle) };
    let stop_value = stop as usize;
    let thread = std::thread::Builder::new()
        .name("inertial-memory".into())
        .spawn(move || {
            let handles = [stop_value as HANDLE, notification.as_raw_handle()];
            while unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) }
                == WAIT_OBJECT_0 + 1
            {
                callback();
                if unsafe { WaitForSingleObject(handles[0], 15000) } != WAIT_TIMEOUT {
                    break;
                }
            }
        });
    match thread {
        Ok(thread) => Ok(MemoryWatcher {
            stop,
            thread: Some(thread),
        }),
        Err(error) => {
            unsafe {
                CloseHandle(stop);
            }
            Err(error.to_string())
        }
    }
}

impl Drop for MemoryWatcher {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.stop);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe {
            CloseHandle(self.stop);
        }
    }
}

pub struct PowerNotifications {
    window: HWND,
    handles: Vec<HPOWERNOTIFY>,
    _callback: Box<Box<dyn Fn()>>,
}

unsafe extern "system" fn power_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if message == WM_POWERBROADCAST {
        let callback = &*(data as *const Box<dyn Fn()>);
        callback();
    } else if message == WM_NCDESTROY {
        RemoveWindowSubclass(window, Some(power_message), id);
    }
    DefSubclassProc(window, message, wparam, lparam)
}

impl PowerNotifications {
    pub fn start(window: HWND, callback: impl Fn() + 'static) -> Result<Self, String> {
        let callback: Box<Box<dyn Fn()>> = Box::new(Box::new(callback));
        unsafe {
            if SetWindowSubclass(
                window,
                Some(power_message),
                1,
                callback.as_ref() as *const Box<dyn Fn()> as usize,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        let mut listener = Self {
            window,
            handles: Vec::new(),
            _callback: callback,
        };
        for guid in [&GUID_ACDC_POWER_SOURCE, &GUID_POWER_SAVING_STATUS] {
            let handle = unsafe {
                RegisterPowerSettingNotification(window, guid, DEVICE_NOTIFY_WINDOW_HANDLE)
            };
            if handle == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            listener.handles.push(handle);
        }
        Ok(listener)
    }
}

impl Drop for PowerNotifications {
    fn drop(&mut self) {
        unsafe {
            for handle in &self.handles {
                UnregisterPowerSettingNotification(*handle);
            }
            RemoveWindowSubclass(self.window, Some(power_message), 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, HWND_MESSAGE, PBT_APMPOWERSTATUSCHANGE,
    };

    #[test]
    fn profile_keys_normalize_paths_and_separate_profiles() {
        let dir = env::temp_dir().join(format!("inertial-profile-key-{}", std::process::id()));
        let profile = dir.join("Profile");
        let other = dir.join("Other");
        let key = inertial_cli::profile_key(&profile).unwrap();
        assert_eq!(key.len(), 16);
        assert_eq!(key, inertial_cli::profile_key(&profile).unwrap());
        assert_eq!(
            key,
            inertial_cli::profile_key(&PathBuf::from(format!(
                "{}\\",
                profile.to_string_lossy().to_uppercase()
            )))
            .unwrap()
        );
        assert_eq!(
            key,
            inertial_cli::profile_key(&profile.join(".").join("..").join("Profile")).unwrap()
        );
        assert_ne!(key, inertial_cli::profile_key(&other).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn memory_watcher_stops_while_idle_or_in_cooldown() {
        let watcher = watch_low_memory(|| {}).unwrap();
        let start = std::time::Instant::now();
        drop(watcher);
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn power_listener_receives_window_events_and_unsubscribes() {
        let class = wide("STATIC");
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert!(!window.is_null());
        let (tx, rx) = std::sync::mpsc::channel();
        let listener = PowerNotifications::start(window, move || {
            let _ = tx.send(());
        })
        .unwrap();
        unsafe {
            SendMessageW(
                window,
                WM_POWERBROADCAST,
                PBT_APMPOWERSTATUSCHANGE as usize,
                0,
            );
        }
        rx.try_recv().unwrap();
        drop(listener);
        unsafe {
            SendMessageW(
                window,
                WM_POWERBROADCAST,
                PBT_APMPOWERSTATUSCHANGE as usize,
                0,
            );
        }
        assert!(matches!(
            rx.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));
        unsafe {
            DestroyWindow(window);
        }
    }
}
