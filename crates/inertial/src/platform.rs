use serde_json::{json, Value};
use std::{env, ffi::OsStr, os::windows::ffi::OsStrExt, path::PathBuf, ptr};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE},
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        Registry::{
            RegCloseKey, RegCreateKeyExW, RegQueryValueExW, RegSetValueExW, HKEY_CURRENT_USER,
            KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        },
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{CreateMutexW, ReleaseMutex},
    },
    UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE},
};

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn data_dir() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("Inertial")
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
            "Local\\Inertial-{}",
            inertial_cli::current_user_sid().map_err(|e| e.to_string())?
        ));
        unsafe {
            let handle = CreateMutexW(ptr::null(), 1, name.as_ptr());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                let title = wide("Inertial");
                let window = FindWindowW(ptr::null(), title.as_ptr());
                if !window.is_null() {
                    ShowWindow(window, SW_RESTORE);
                    SetForegroundWindow(window);
                }
                return Ok(None);
            }
            Ok(Some(Self(handle)))
        }
    }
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

pub fn system_memory() -> (u8, u64, u64) {
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return (0, 0, 0);
    }
    (
        status.dwMemoryLoad as u8,
        status.ullAvailPhys,
        status.ullTotalPhys,
    )
}

pub fn trace_exceptions() {
    unsafe extern "system" fn exception(info: *mut windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
        if (*(*info).ExceptionRecord).ExceptionCode != 0xc0000005u32 as i32 {
            return 0;
        }
        let name = wide("libcef.dll");
        let base = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(name.as_ptr()) as usize;
        let mut frames = [ptr::null_mut(); 64];
        let count = windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), ptr::null_mut());
        eprintln!("NATIVE EXCEPTION base={base:x} address={:p}", (*(*info).ExceptionRecord).ExceptionAddress);
        for frame in &frames[..count as usize] {
            eprintln!("FRAME {:p} cef-rva={:x}", *frame, (*frame as usize).wrapping_sub(base));
        }
        0
    }
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler(1, Some(exception)); }
}
