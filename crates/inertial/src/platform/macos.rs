use super::data_dir;
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use cef::library_loader::LibraryLoader;
use cef::ImplWindow;
use objc2::{
    class, define_class, extern_methods, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol, Sel},
    sel, ClassType, DefinedClass, MainThreadMarker,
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
    open_urls: fn(Vec<String>),
) -> Result<(), String> {
    let _ = QUIT.set(quit);
    let _ = TOGGLE_SIDEBAR.set(toggle_sidebar);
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

// shortcut: power state is not read on macOS, use IOPSCopyPowerSourcesInfo and NSProcessInfo.lowPowerModeEnabled in M5
pub fn power() -> Value {
    json!({"onBattery": false, "batterySaver": false, "percent": null})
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

pub struct MemoryWatcher;

// shortcut: no memory-pressure events on macOS yet, use DISPATCH_SOURCE_TYPE_MEMORYPRESSURE in M5
pub fn watch_low_memory(_callback: impl Fn() + Send + 'static) -> Result<MemoryWatcher, String> {
    Ok(MemoryWatcher)
}

pub struct PowerNotifications;

impl PowerNotifications {
    pub fn start(_window: NativeWindow, _callback: impl Fn() + 'static) -> Result<Self, String> {
        Err("power notifications are not available on macOS yet".into())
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
