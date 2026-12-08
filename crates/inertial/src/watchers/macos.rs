use std::{
    ffi::{c_char, c_void, CString},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr,
};

type Callback = Box<dyn Fn() + Send + Sync>;
type Object = *mut c_void;

#[repr(C)]
struct StreamContext {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    description: *const c_void,
}

type StreamCallback =
    extern "C" fn(Object, *mut c_void, usize, *mut c_void, *const u32, *const u64);

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        allocator: *const c_void,
        callback: StreamCallback,
        context: *const StreamContext,
        paths: *const c_void,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Object;
    fn FSEventStreamSetDispatchQueue(stream: Object, queue: Object);
    fn FSEventStreamStart(stream: Object) -> bool;
    fn FSEventStreamStop(stream: Object);
    fn FSEventStreamInvalidate(stream: Object);
    fn FSEventStreamRelease(stream: Object);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFArrayCreate(
        allocator: *const c_void,
        values: *const *const c_void,
        count: isize,
        callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRelease(value: *const c_void);
}

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: Object) -> Object;
    fn dispatch_sync_f(queue: Object, context: *mut c_void, work: extern "C" fn(*mut c_void));
    fn dispatch_release(object: Object);
}

const SINCE_NOW: u64 = u64::MAX;
const UTF8: u32 = 0x0800_0100;

extern "C" fn changed(
    _stream: Object,
    info: *mut c_void,
    _count: usize,
    _paths: *mut c_void,
    _flags: *const u32,
    _ids: *const u64,
) {
    unsafe { (*info.cast::<Callback>())() }
}

extern "C" fn drained(_context: *mut c_void) {}

pub struct ModsWatcher {
    stream: Object,
    queue: Object,
    callback: *mut Callback,
}

unsafe impl Send for ModsWatcher {}

impl ModsWatcher {
    pub fn start(path: &Path, callback: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
        let callback = Box::into_raw(Box::new(Box::new(callback) as Callback));
        unsafe {
            let text = CFStringCreateWithCString(ptr::null(), path.as_ptr(), UTF8);
            let paths = CFArrayCreate(ptr::null(), &text, 1, &kCFTypeArrayCallBacks);
            CFRelease(text);
            let context = StreamContext {
                version: 0,
                info: callback.cast(),
                retain: ptr::null(),
                release: ptr::null(),
                description: ptr::null(),
            };
            let stream =
                FSEventStreamCreate(ptr::null(), changed, &context, paths, SINCE_NOW, 0.15, 0);
            CFRelease(paths);
            if stream.is_null() {
                drop(Box::from_raw(callback));
                return Err("could not create an FSEvents stream".into());
            }
            let queue = dispatch_queue_create(c"inertial-mods".as_ptr(), ptr::null_mut());
            FSEventStreamSetDispatchQueue(stream, queue);
            let watcher = Self {
                stream,
                queue,
                callback,
            };
            if FSEventStreamStart(stream) {
                Ok(watcher)
            } else {
                Err("could not start the FSEvents stream".into())
            }
        }
    }
}

impl Drop for ModsWatcher {
    fn drop(&mut self) {
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
            dispatch_sync_f(self.queue, ptr::null_mut(), drained);
            dispatch_release(self.queue);
            drop(Box::from_raw(self.callback));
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
        receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        while receiver.recv_timeout(Duration::from_millis(400)).is_ok() {}
        fs::write(directory.join("test.css"), "body { color: blue; }").unwrap();
        receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        let stopped = Instant::now();
        drop(watcher);
        assert!(stopped.elapsed() < Duration::from_secs(1));
        assert!(matches!(
            receiver.try_recv(),
            Ok(()) | Err(mpsc::TryRecvError::Disconnected)
        ));
        assert!(matches!(
            receiver.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        fs::remove_file(directory.join("test.css")).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
