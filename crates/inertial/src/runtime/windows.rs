use super::{later, Content};
use crate::resources::VisibilityWatcher;
use cef::*;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetParent, SetWindowPos, ShowWindow, HWND_TOP, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    WS_EX_NOACTIVATE, WS_VISIBLE,
};

static VISIBILITY_PENDING: AtomicBool = AtomicBool::new(false);

pub(super) const DO_CLOSE: i32 = 0;

pub(super) type OsEvent<'a> = Option<&'a mut cef::sys::MSG>;

pub(super) fn create(window: &Window, client: &mut Client, url: &str, rect: &Rect) -> bool {
    let info = hidden_child(
        WindowInfo {
            runtime_style: RuntimeStyle::CHROME,
            ..Default::default()
        },
        window,
        rect,
    );
    browser_host_create_browser(
        Some(&info),
        Some(client),
        Some(&CefString::from(url)),
        Some(&BrowserSettings::default()),
        None,
        None,
    ) != 0
}

pub(super) fn popup_info(info: &WindowInfo, parent: &Window, rect: &Rect) -> Option<WindowInfo> {
    Some(hidden_child(info.clone(), parent, rect))
}

pub(super) fn visibility_watcher() -> std::io::Result<VisibilityWatcher> {
    VisibilityWatcher::start(Some(visibility_event))
}

pub(super) fn relayout() {}

fn hidden_child(info: WindowInfo, parent: &Window, rect: &Rect) -> WindowInfo {
    let mut info = info.set_as_child(parent.window_handle(), rect);
    info.style &= !WS_VISIBLE;
    info.ex_style |= WS_EX_NOACTIVATE;
    info
}

pub(super) fn show_child(host: &BrowserHost, visible: bool) {
    unsafe {
        ShowWindow(
            host.window_handle().0.cast(),
            if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
        );
    }
}

unsafe extern "system" fn visibility_event(
    _hook: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    window: windows_sys::Win32::Foundation::HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if !matches!(
        event,
        EVENT_SYSTEM_FOREGROUND | EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND
    ) && (object != OBJID_WINDOW
        || window.is_null()
        || !matches!(
            event,
            EVENT_OBJECT_DESTROY
                | EVENT_OBJECT_SHOW
                | EVENT_OBJECT_HIDE
                | EVENT_OBJECT_REORDER
                | EVENT_OBJECT_LOCATIONCHANGE
                | EVENT_OBJECT_CLOAKED
                | EVENT_OBJECT_UNCLOAKED
        )
        || (event != EVENT_OBJECT_DESTROY && GetAncestor(window, GA_ROOT) != window))
    {
        return;
    }
    if !VISIBILITY_PENDING.swap(true, Ordering::AcqRel) {
        later(100, |core| {
            VISIBILITY_PENDING.store(false, Ordering::Release);
            core.update_window_visibility();
        });
    }
}

pub(super) fn position(entry: &Content, bounds: Option<&Rect>, scale: f32) {
    if let Some(host) = entry.browser.host() {
        unsafe {
            let window = host.window_handle().0.cast();
            if let Some(rect) = bounds {
                SetWindowPos(
                    window,
                    HWND_TOP,
                    (rect.x as f32 * scale).round() as i32,
                    (rect.y as f32 * scale).round() as i32,
                    (rect.width.max(1) as f32 * scale).round() as i32,
                    (rect.height.max(1) as f32 * scale).round() as i32,
                    SWP_NOACTIVATE,
                );
            }
        }
    }
}

pub(super) fn detach_child(browser: &Browser) {
    if let Some(host) = browser.host() {
        // shortcut: CEF forwards native child close to the root HWND, remove detachment when child close is fixed upstream
        unsafe {
            let window = host.window_handle().0.cast();
            ShowWindow(window, SW_HIDE);
            SetParent(window, std::ptr::null_mut());
        }
    }
}
