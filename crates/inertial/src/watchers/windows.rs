use std::{
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::{
        FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    },
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE},
};

pub struct ModsWatcher {
    stop: HANDLE,
    thread: Option<JoinHandle<()>>,
}

struct ChangeHandle(HANDLE);

impl Drop for ChangeHandle {
    fn drop(&mut self) {
        unsafe {
            FindCloseChangeNotification(self.0);
        }
    }
}

impl ModsWatcher {
    pub fn start(path: &Path, callback: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let path: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let stop = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if stop.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let change = unsafe {
            FindFirstChangeNotificationW(
                path.as_ptr(),
                0,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
            )
        };
        if change == INVALID_HANDLE_VALUE {
            let error = std::io::Error::last_os_error().to_string();
            unsafe {
                CloseHandle(stop);
            }
            return Err(error);
        }
        let stop_value = stop as usize;
        let change_value = change as usize;
        let thread = thread::Builder::new()
            .name("inertial-mods".into())
            .spawn(move || {
                let change = ChangeHandle(change_value as HANDLE);
                let handles = [stop_value as HANDLE, change.0];
                let mut pending = false;
                loop {
                    let result = unsafe {
                        WaitForMultipleObjects(
                            2,
                            handles.as_ptr(),
                            0,
                            if pending { 150 } else { INFINITE },
                        )
                    };
                    if result == WAIT_OBJECT_0 {
                        break;
                    }
                    if result == WAIT_OBJECT_0 + 1 {
                        if unsafe { FindNextChangeNotification(change.0) } == 0 {
                            break;
                        }
                        pending = true;
                    } else if result == WAIT_TIMEOUT && pending {
                        callback();
                        pending = false;
                    } else {
                        break;
                    }
                }
            });
        match thread {
            Ok(thread) => Ok(Self {
                stop,
                thread: Some(thread),
            }),
            Err(error) => {
                unsafe {
                    FindCloseChangeNotification(change);
                    CloseHandle(stop);
                }
                Err(error.to_string())
            }
        }
    }
}

impl Drop for ModsWatcher {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::mpsc,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn notifies_changes_and_stops_without_idle_notifications() {
        let directory = std::env::temp_dir().join(format!(
            "inertial-mods-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let (sender, receiver) = mpsc::channel();
        let watcher = ModsWatcher::start(&directory, move || {
            let _ = sender.send(());
        })
        .unwrap();
        assert!(matches!(
            receiver.recv_timeout(Duration::from_millis(200)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        fs::write(directory.join("test.css"), "body { color: red; }").unwrap();
        receiver.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(
            receiver.recv_timeout(Duration::from_millis(250)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        let stopped = Instant::now();
        drop(watcher);
        assert!(stopped.elapsed() < Duration::from_secs(1));
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        fs::remove_file(directory.join("test.css")).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
