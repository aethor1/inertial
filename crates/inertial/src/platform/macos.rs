use super::data_dir;
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use cef::library_loader::LibraryLoader;
use cef::ImplWindow;
use objc2::{
    class, define_class, extern_methods, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol, Sel},
    sel, AllocAnyThread, ClassType, DefinedClass, MainThreadMarker,
};
use objc2_app_kit::{NSApp, NSApplication, NSEvent};
use objc2_foundation::NSString;
use serde_json::{json, Value};
use std::{
    cell::Cell,
    env,
    ffi::c_void,
    fs::{self, File, TryLockError},
    io,
    os::{
        fd::AsRawFd,
        unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::{LazyLock, OnceLock},
    time::Instant,
};

pub type NativeWindow = *mut c_void;

const FRAMEWORK: &str = "Chromium Embedded Framework.framework";
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static QUIT: OnceLock<fn()> = OnceLock::new();
static TOGGLE_SIDEBAR: OnceLock<fn()> = OnceLock::new();
static OPEN_SETTINGS: OnceLock<fn()> = OnceLock::new();
static OPEN_URLS: OnceLock<fn(Vec<String>)> = OnceLock::new();

pub fn native(window: &cef::Window) -> NativeWindow {
    window.window_handle()
}

pub fn load_cef() -> Result<LibraryLoader, String> {
    LazyLock::force(&START);
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let macos = exe.parent().unwrap_or(Path::new("."));
    let helper = !macos.join("../Frameworks").join(FRAMEWORK).exists();
    let framework = macos
        .join(if helper { "../../.." } else { "../Frameworks" })
        .join(FRAMEWORK);
    if !framework.exists() {
        return Err(format!(
            "{} not found: run Inertial from Inertial.app (scripts/package-mac.sh)",
            framework.display()
        ));
    }
    let loader = LibraryLoader::new(&exe, helper);
    if loader.load() {
        Ok(loader)
    } else {
        Err("could not load the Chromium Embedded Framework".into())
    }
}

#[derive(Default)]
pub struct Ivars {
    handling: Cell<Bool>,
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[name = "InertialApplication"]
    #[ivars = Ivars]
    struct InertialApplication;

    impl InertialApplication {
        #[unsafe(method(sendEvent:))]
        unsafe fn send_event(&self, event: &NSEvent) {
            let was = self.ivars().handling.get().as_bool();
            if !was {
                self.ivars().handling.set(Bool::YES);
            }
            let _: () = msg_send![super(self), sendEvent: event];
            if !was {
                self.ivars().handling.set(Bool::NO);
            }
        }

        #[unsafe(method(toggleSidebar:))]
        unsafe fn toggle_sidebar(&self, _sender: Option<&AnyObject>) {
            if let Some(toggle) = TOGGLE_SIDEBAR.get() {
                toggle();
            }
        }

        #[unsafe(method(openSettings:))]
        unsafe fn open_settings(&self, _sender: Option<&AnyObject>) {
            if let Some(open) = OPEN_SETTINGS.get() {
                open();
            }
        }

        #[unsafe(method(terminate:))]
        unsafe fn terminate(&self, _sender: Option<&AnyObject>) {
            if let Some(quit) = QUIT.get() {
                quit();
            }
        }
    }

    unsafe impl CrAppControlProtocol for InertialApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn _set_handling_send_event(&self, handling: Bool) {
            self.ivars().handling.set(handling);
        }
    }

    unsafe impl CrAppProtocol for InertialApplication {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn _is_handling_send_event(&self) -> Bool {
            self.ivars().handling.get()
        }
    }

    unsafe impl CefAppProtocol for InertialApplication {}
);

define_class!(
    #[unsafe(super(objc2::runtime::NSObject))]
    #[name = "InertialAppDelegate"]
    struct AppDelegate;

    impl AppDelegate {
        #[unsafe(method(application:openURLs:))]
        unsafe fn open_urls(&self, _app: &AnyObject, urls: &AnyObject) {
            let count: usize = msg_send![urls, count];
            let list = (0..count)
                .filter_map(|index| {
                    let url: *mut AnyObject = msg_send![urls, objectAtIndex: index];
                    let text: *mut NSString = msg_send![url, absoluteString];
                    text.as_ref().map(|text| text.to_string())
                })
                .collect();
            if let Some(open) = OPEN_URLS.get() {
                open(list);
            }
        }
    }
);

impl InertialApplication {
    extern_methods! {
        #[unsafe(method(sharedApplication))]
        fn shared_application() -> Retained<Self>;
    }
}

pub fn setup_app(
    quit: fn(),
    toggle_sidebar: fn(),
    open_settings: fn(),
    open_urls: fn(Vec<String>),
) -> Result<(), String> {
    let _ = QUIT.set(quit);
    let _ = TOGGLE_SIDEBAR.set(toggle_sidebar);
    let _ = OPEN_SETTINGS.set(open_settings);
    let _ = OPEN_URLS.set(open_urls);
    let _ = InertialApplication::shared_application();
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let app = NSApp(mtm);
    if !app.isKindOfClass(InertialApplication::class()) {
        return Err("NSApplication was created before Inertial's application class".into());
    }
    unsafe {
        install_menu(&app);
        let delegate: Retained<AppDelegate> = msg_send![AppDelegate::class(), new];
        let _: () = msg_send![&*app, setDelegate: &*delegate];
        std::mem::forget(delegate);
    }
    Ok(())
}

const COMMAND: usize = 1 << 20;
const OPTION: usize = 1 << 19;

unsafe fn menu(title: &str) -> *mut AnyObject {
    let menu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
    msg_send![menu, initWithTitle: &*NSString::from_str(title)]
}

unsafe fn item(menu: *mut AnyObject, title: &str, action: Option<Sel>, key: &str, mask: usize) {
    let item: *mut AnyObject = msg_send![class!(NSMenuItem), alloc];
    let item: *mut AnyObject = msg_send![item, initWithTitle: &*NSString::from_str(title), action: action, keyEquivalent: &*NSString::from_str(key)];
    if !key.is_empty() {
        let _: () = msg_send![item, setKeyEquivalentModifierMask: mask];
    }
    let _: () = msg_send![menu, addItem: item];
}

unsafe fn separator(menu: *mut AnyObject) {
    let item: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
    let _: () = msg_send![menu, addItem: item];
}

unsafe fn submenu(bar: *mut AnyObject, menu: *mut AnyObject) {
    let holder: *mut AnyObject = msg_send![class!(NSMenuItem), new];
    let _: () = msg_send![holder, setSubmenu: menu];
    let _: () = msg_send![bar, addItem: holder];
}

unsafe fn install_menu(app: &NSApplication) {
    let bar = menu("");
    let application = menu("Inertial");
    item(
        application,
        "About Inertial",
        Some(sel!(orderFrontStandardAboutPanel:)),
        "",
        0,
    );
    separator(application);
    item(
        application,
        "Settings\u{2026}",
        Some(sel!(openSettings:)),
        ",",
        COMMAND,
    );
    separator(application);
    item(
        application,
        "Hide Inertial",
        Some(sel!(hide:)),
        "h",
        COMMAND,
    );
    item(
        application,
        "Hide Others",
        Some(sel!(hideOtherApplications:)),
        "h",
        COMMAND | OPTION,
    );
    item(
        application,
        "Show All",
        Some(sel!(unhideAllApplications:)),
        "",
        0,
    );
    separator(application);
    item(
        application,
        "Quit Inertial",
        Some(sel!(terminate:)),
        "q",
        COMMAND,
    );
    submenu(bar, application);
    let edit = menu("Edit");
    item(edit, "Undo", Some(sel!(undo:)), "z", COMMAND);
    item(edit, "Redo", Some(sel!(redo:)), "Z", COMMAND);
    separator(edit);
    item(edit, "Cut", Some(sel!(cut:)), "x", COMMAND);
    item(edit, "Copy", Some(sel!(copy:)), "c", COMMAND);
    item(edit, "Paste", Some(sel!(paste:)), "v", COMMAND);
    item(edit, "Select All", Some(sel!(selectAll:)), "a", COMMAND);
    submenu(bar, edit);
    let view = menu("View");
    item(
        view,
        "Toggle Sidebar",
        Some(sel!(toggleSidebar:)),
        "c",
        COMMAND | OPTION,
    );
    submenu(bar, view);
    let window = menu("Window");
    item(
        window,
        "Minimize",
        Some(sel!(performMiniaturize:)),
        "m",
        COMMAND,
    );
    item(window, "Zoom", Some(sel!(performZoom:)), "", 0);
    submenu(bar, window);
    let _: () = msg_send![app, setMainMenu: bar];
    let _: () = msg_send![app, setWindowsMenu: window];
}

fn support_dir() -> PathBuf {
    env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support"))
        .unwrap_or_else(env::temp_dir)
}

pub fn chrome_user_data_dir() -> PathBuf {
    if let Some(dir) = env::var_os("INERTIAL_CHROME_USER_DATA").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    support_dir().join("Google").join("Chrome")
}

// shortcut: managed Chrome policies are not read on macOS, read /Library/Managed Preferences/com.google.Chrome.plist if managed installs matter
pub fn chrome_extension_forcelist() -> Vec<String> {
    Vec::new()
}

pub fn mods_dir() -> PathBuf {
    support_dir().join("Inertial").join("mods")
}

pub struct SingleInstance {
    _lock: File,
}

impl SingleInstance {
    pub fn acquire() -> Result<Option<Self>, String> {
        let data = data_dir();
        fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data.join("instance.lock"))
            .map_err(|e| e.to_string())?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _lock: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.to_string()),
        }
    }
}

pub fn bring_to_front(window: NativeWindow) {
    if window.is_null() {
        return;
    }
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, activateIgnoringOtherApps: true];
        let window: *mut AnyObject = msg_send![window.cast::<AnyObject>(), window];
        if !window.is_null() {
            let _: () = msg_send![window, makeKeyAndOrderFront: std::ptr::null_mut::<AnyObject>()];
        }
    }
}

// shortcut: a second launch that cannot reach the launch socket just exits, activate the running app through NSRunningApplication if that case shows up
pub fn focus_existing_window() {}

pub fn register_gpu_preference() -> Result<(), String> {
    Ok(())
}

pub fn power() -> Value {
    let system = inertial_taskmgr::Sampler::system();
    json!({"onBattery": system.on_battery, "batterySaver": system.battery_saver, "percent": system.battery_pct})
}

// shortcut: measured from the start of run(), not process creation, use proc_pidinfo start time when boot numbers are compared across platforms
pub fn process_age_ms() -> u64 {
    START.elapsed().as_millis() as u64
}

pub fn terminate(pid: u32) -> Result<(), String> {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    if unsafe { kill(pid as i32, 9) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

type Callback = Box<dyn Fn() + Send + Sync>;

define_class!(
    #[unsafe(super(objc2::runtime::NSObject))]
    #[name = "InertialObserver"]
    #[ivars = Callback]
    struct Observer;

    impl Observer {
        #[unsafe(method(notify:))]
        fn notify(&self, _note: Option<&AnyObject>) {
            (self.ivars())();
        }
    }
);

pub struct Observation(Retained<Observer>);

impl Observation {
    pub fn start(name: &str, callback: impl Fn() + Send + Sync + 'static) -> Self {
        let observer = Observer::alloc().set_ivars(Box::new(callback) as Callback);
        let observer: Retained<Observer> = unsafe { msg_send![super(observer), init] };
        unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![center, addObserver: &*observer, selector: sel!(notify:), name: &*NSString::from_str(name), object: std::ptr::null_mut::<AnyObject>()];
        }
        Self(observer)
    }
}

impl Drop for Observation {
    fn drop(&mut self) {
        unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![center, removeObserver: &*self.0];
        }
    }
}

type Object = *mut c_void;

unsafe extern "C" {
    static _dispatch_source_type_memorypressure: u8;
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> Object;
    fn dispatch_source_create(kind: *const u8, handle: usize, mask: usize, queue: Object)
        -> Object;
    fn dispatch_set_context(object: Object, context: *mut c_void);
    fn dispatch_source_set_event_handler_f(source: Object, handler: extern "C" fn(*mut c_void));
    fn dispatch_source_set_cancel_handler_f(source: Object, handler: extern "C" fn(*mut c_void));
    fn dispatch_resume(object: Object);
    fn dispatch_source_cancel(source: Object);
    fn dispatch_release(object: Object);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFRunLoopGetMain() -> *const c_void;
    fn CFRunLoopAddSource(run_loop: *const c_void, source: *const c_void, mode: *const c_void);
    fn CFRunLoopSourceInvalidate(source: *const c_void);
    fn CFRelease(value: *const c_void);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSNotificationCreateRunLoopSource(
        callback: extern "C" fn(*mut c_void),
        context: *mut c_void,
    ) -> *const c_void;
}

extern "C" fn call(context: *mut c_void) {
    unsafe { (*context.cast::<Callback>())() }
}

extern "C" fn free(context: *mut c_void) {
    drop(unsafe { Box::from_raw(context.cast::<Callback>()) });
}

const MEMORY_WARN: usize = 0x02;
const MEMORY_CRITICAL: usize = 0x04;

pub struct MemoryWatcher(Object);

unsafe impl Send for MemoryWatcher {}

pub fn watch_low_memory(
    callback: impl Fn() + Send + Sync + 'static,
) -> Result<MemoryWatcher, String> {
    unsafe {
        let source = dispatch_source_create(
            &_dispatch_source_type_memorypressure,
            0,
            MEMORY_WARN | MEMORY_CRITICAL,
            dispatch_get_global_queue(0, 0),
        );
        if source.is_null() {
            return Err("could not create a memory pressure source".into());
        }
        let context = Box::into_raw(Box::new(Box::new(callback) as Callback));
        dispatch_set_context(source, context.cast());
        dispatch_source_set_event_handler_f(source, call);
        dispatch_source_set_cancel_handler_f(source, free);
        dispatch_resume(source);
        Ok(MemoryWatcher(source))
    }
}

impl Drop for MemoryWatcher {
    fn drop(&mut self) {
        unsafe {
            dispatch_source_cancel(self.0);
            dispatch_release(self.0);
        }
    }
}

pub struct PowerNotifications {
    source: *const c_void,
    context: *mut Callback,
    _low_power: Observation,
}

impl PowerNotifications {
    pub fn start(
        _window: NativeWindow,
        callback: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let callback = std::sync::Arc::new(callback);
        let low_power = {
            let callback = callback.clone();
            Observation::start("NSProcessInfoPowerStateDidChangeNotification", move || {
                callback()
            })
        };
        let context = Box::into_raw(Box::new(Box::new(move || callback()) as Callback));
        let source = unsafe { IOPSNotificationCreateRunLoopSource(call, context.cast()) };
        if source.is_null() {
            free(context.cast());
            return Err("IOPSNotificationCreateRunLoopSource failed".into());
        }
        unsafe { CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes) };
        Ok(Self {
            source,
            context,
            _low_power: low_power,
        })
    }
}

impl Drop for PowerNotifications {
    fn drop(&mut self) {
        unsafe {
            CFRunLoopSourceInvalidate(self.source);
            CFRelease(self.source);
        }
        free(self.context.cast());
    }
}

pub fn bind_socket(path: &Path) -> io::Result<UnixListener> {
    if UnixStream::connect(path).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("{} is already served", path.display()),
        ));
    }
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

pub fn peer_is_current_user(stream: &UnixStream) -> bool {
    unsafe extern "C" {
        fn getpeereid(fd: i32, uid: *mut u32, gid: *mut u32) -> i32;
        fn getuid() -> u32;
    }
    let (mut uid, mut gid) = (u32::MAX, u32::MAX);
    unsafe { getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) == 0 && uid == getuid() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn post(name: &str) {
        unsafe {
            let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![center, postNotificationName: &*NSString::from_str(name), object: std::ptr::null_mut::<AnyObject>()];
        }
    }

    #[test]
    fn observation_calls_back_until_dropped() {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let observation = Observation::start("InertialTestNotification", move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        post("InertialTestNotification");
        post("InertialOtherNotification");
        assert_eq!(count.load(Ordering::SeqCst), 1);
        drop(observation);
        post("InertialTestNotification");
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(Arc::strong_count(&count), 1);
    }

    #[test]
    fn power_and_memory_watchers_start_and_stop() {
        let power = power();
        assert!(power["onBattery"].is_boolean() && power["batterySaver"].is_boolean());
        assert!(power["percent"].as_u64().is_none_or(|p| p <= 100));
        drop(PowerNotifications::start(std::ptr::null_mut(), || {}).unwrap());
        drop(watch_low_memory(|| {}).unwrap());
    }
}
