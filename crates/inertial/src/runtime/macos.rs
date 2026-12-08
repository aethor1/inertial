use super::{later, Content, ContentDelegate};
use crate::resources::VisibilityWatcher;
use cef::*;
use std::{cell::RefCell, collections::HashMap};

pub(super) const DO_CLOSE: i32 = 1;

pub(super) type OsEvent<'a> = *mut u8;

thread_local! { static BOUNDS: RefCell<HashMap<i32, (Browser, Rect)>> = RefCell::new(HashMap::new()); }

fn view_of(browser: &Browser) -> Option<View> {
    browser_view_get_for_browser(Some(&mut browser.clone())).map(|view| View::from(&view))
}

pub(super) fn create(window: &Window, client: &mut Client, url: &str, rect: &Rect) -> bool {
    let mut delegate = ContentDelegate::new();
    let Some(view) = browser_view_create(
        Some(client),
        Some(&CefString::from(url)),
        Some(&BrowserSettings::default()),
        None,
        None,
        Some(&mut delegate),
    ) else {
        return false;
    };
    let mut child = View::from(&view);
    child.set_visible(0);
    window.add_child_view(Some(&mut child));
    child.set_bounds(Some(rect));
    true
}

// shortcut: popups open as plain tabs without window.opener, host them through BrowserViewDelegate::on_popup_browser_view_created when opener-based sign-in flows need it
pub(super) fn popup_info(_info: &WindowInfo, _parent: &Window, _rect: &Rect) -> Option<WindowInfo> {
    None
}

pub(super) fn visibility_watcher() -> std::io::Result<VisibilityWatcher> {
    Ok(VisibilityWatcher::start(
        "NSWindowDidChangeOcclusionStateNotification",
        || later(0, |core| core.update_window_visibility()),
    ))
}

pub(super) fn show_child(host: &BrowserHost, visible: bool) {
    if let Some(view) = host.browser().and_then(|browser| view_of(&browser)) {
        view.set_visible(visible as i32);
    }
}

pub(super) fn position(entry: &Content, bounds: Option<&Rect>, _scale: f32) {
    if let Some(rect) = bounds {
        BOUNDS.with(|map| {
            map.borrow_mut().insert(
                entry.browser.identifier(),
                (entry.browser.clone(), rect.clone()),
            )
        });
        if let Some(view) = view_of(&entry.browser) {
            view.set_bounds(Some(rect));
        }
    }
}

pub(super) fn relayout() {
    let entries: Vec<_> = BOUNDS.with(|map| map.borrow().values().cloned().collect());
    for (browser, rect) in entries {
        if let Some(view) = view_of(&browser) {
            view.set_bounds(Some(&rect));
        }
    }
}

pub(super) fn detach_child(browser: &Browser) {
    BOUNDS.with(|map| map.borrow_mut().remove(&browser.identifier()));
    if let Some(mut view) = view_of(browser) {
        if let Some(window) = view.window() {
            window.remove_child_view(Some(&mut view));
        }
    }
}
