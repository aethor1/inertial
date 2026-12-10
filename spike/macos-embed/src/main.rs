mod mac;

use cef::{args::Args, *};
use objc2::{class, msg_send, runtime::AnyObject};
use objc2_foundation::NSString;
use std::{
    cell::RefCell,
    sync::{Arc, LazyLock, Mutex},
    time::Instant,
};

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn log(line: impl AsRef<str>) {
    println!("[spike {:>6} ms] {}", START.elapsed().as_millis(), line.as_ref());
}

fn env_is(name: &str, value: &str) -> bool {
    std::env::var(name).as_deref() == Ok(value)
}

fn chrome_window() -> bool {
    env_is("SPIKE_WINDOW_STYLE", "chrome")
}

fn chrome_tabs() -> bool {
    !env_is("SPIKE_TAB_STYLE", "alloy")
}

fn overlay_host() -> bool {
    env_is("SPIKE_TAB_HOST", "overlay")
}

fn hold() -> bool {
    env_is("SPIKE_HOLD", "1")
}

struct Tab {
    name: String,
    view: BrowserView,
    overlay: Option<OverlayController>,
    rect: Rect,
    detached: bool,
}

#[derive(Default)]
struct Spike {
    window: Option<Window>,
    ui: Option<BrowserView>,
    window_gone: bool,
    tabs: Vec<Tab>,
    open: usize,
}

thread_local! { static S: RefCell<Spike> = RefCell::new(Spike::default()); }

fn window() -> Option<Window> {
    S.with(|s| s.borrow().window.clone())
}

fn tab_parts(name: &str) -> Option<(BrowserView, Option<OverlayController>)> {
    S.with(|s| {
        s.borrow()
            .tabs
            .iter()
            .find(|t| t.name == name)
            .map(|t| (t.view.clone(), t.overlay.clone()))
    })
}

fn browser_of(name: &str) -> Option<Browser> {
    if name == "ui" {
        return S.with(|s| s.borrow().ui.clone()).and_then(|v| v.browser());
    }
    tab_parts(name).and_then(|(v, _)| v.browser())
}

fn maybe_quit() {
    let (gone, open) = S.with(|s| (s.borrow().window_gone, s.borrow().open));
    if gone && open == 0 {
        log("all browsers closed and window gone, quitting message loop");
        quit_message_loop();
    }
}

type Job = Box<dyn FnOnce() + Send>;

wrap_task! {
    struct Later { job: Arc<Mutex<Option<Job>>> }
    impl Task {
        fn execute(&self) {
            let job = self.job.lock().unwrap().take();
            if let Some(job) = job { job(); }
        }
    }
}

fn later(ms: i64, job: impl FnOnce() + Send + 'static) {
    let mut task = Later::new(Arc::new(Mutex::new(Some(Box::new(job) as Job))));
    post_delayed_task(ThreadId::UI, Some(&mut task), ms);
}

fn style_name(style: RuntimeStyle) -> &'static str {
    if style == RuntimeStyle::CHROME {
        "CHROME"
    } else if style == RuntimeStyle::ALLOY {
        "ALLOY"
    } else {
        "DEFAULT"
    }
}

fn rect_str(r: &Rect) -> String {
    format!("({},{} {}x{})", r.x, r.y, r.width, r.height)
}

fn r(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn log_menu() {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let menu: *mut AnyObject = msg_send![&*app, mainMenu];
        if menu.is_null() {
            log("main menu: none");
            return;
        }
        let count: isize = msg_send![&*menu, numberOfItems];
        let mut titles = Vec::new();
        for i in 0..count {
            let item: *mut AnyObject = msg_send![&*menu, itemAtIndex: i];
            let title: *mut NSString = msg_send![&*item, title];
            let sub: *mut AnyObject = msg_send![&*item, submenu];
            let subcount: isize = if sub.is_null() {
                0
            } else {
                msg_send![&*sub, numberOfItems]
            };
            titles.push(format!("{}({subcount})", (*title).to_string()));
        }
        log(format!("main menu: {count} items {titles:?}"));
    }
}

fn ns_window_count() -> usize {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let windows: *mut AnyObject = msg_send![&*app, windows];
        msg_send![&*windows, count]
    }
}

const UI_URL: &str = "data:text/html,<body style='margin:0;background:rgb(40,40,48);color:white;font:15px -apple-system'><div style='width:240px;padding:12px'><b>UI VIEW</b><br>Alloy BrowserView<br><input id=ui placeholder='ui input' style='margin-top:8px;width:210px;font-size:15px'><br><a href='about:blank' style='color:white'>ui link</a></div></body>";

fn tab_url(name: &str, color: &str) -> String {
    let how = format!(
        "{} {} BrowserView",
        if overlay_host() { "overlay" } else { "child" },
        if chrome_tabs() { "Chrome-style" } else { "Alloy-style" }
    );
    format!("data:text/html,<body style='margin:0;padding:16px;background:{color};color:white;font:22px -apple-system'><b>TAB {name}</b><br>{how}<br><input placeholder='tab {name} input' style='font-size:18px;margin-top:10px'></body>")
}

fn create_tab(name: &str, color: &str, rect: Rect) {
    let Some(w) = window() else {
        log("create_tab: no window");
        return;
    };
    let mut client = SpikeClient::new(name.to_string());
    let mut delegate = TabViewDelegate::new();
    let Some(view) = browser_view_create(
        Some(&mut client),
        Some(&CefString::from(tab_url(name, color).as_str())),
        Some(&BrowserSettings::default()),
        None,
        None,
        Some(&mut delegate),
    ) else {
        log(format!("FAIL browser_view_create for {name}"));
        return;
    };
    S.with(|s| {
        let mut s = s.borrow_mut();
        s.open += 1;
        s.tabs.push(Tab {
            name: name.to_string(),
            view: view.clone(),
            overlay: None,
            rect: rect.clone(),
            detached: false,
        });
    });
    let mut as_view = View::from(&view);
    if overlay_host() {
        let Some(controller) = w.add_overlay_view(Some(&mut as_view), DockingMode::CUSTOM, 1)
        else {
            log(format!("FAIL add_overlay_view for {name}"));
            return;
        };
        controller.set_bounds(Some(&rect));
        controller.set_visible(1);
        S.with(|s| {
            if let Some(t) = s.borrow_mut().tabs.iter_mut().find(|t| t.name == name) {
                t.overlay = Some(controller);
            }
        });
    } else {
        w.add_child_view(Some(&mut as_view));
        as_view.set_bounds(Some(&rect));
    }
    log(format!("create tab {name} at {}", rect_str(&rect)));
}

fn tab_bounds(name: &str) -> String {
    match tab_parts(name) {
        Some((view, Some(controller))) => format!(
            "overlay bounds={} visible={} drawn={} view_visible={}",
            rect_str(&controller.bounds()),
            controller.is_visible(),
            controller.is_drawn(),
            View::from(&view).is_visible()
        ),
        Some((view, None)) => {
            let v = View::from(&view);
            format!(
                "child bounds={} visible={} drawn={}",
                rect_str(&v.bounds()),
                v.is_visible(),
                v.is_drawn()
            )
        }
        None => "missing".into(),
    }
}

fn set_tab_bounds(name: &str, rect: Rect) {
    S.with(|s| {
        if let Some(t) = s.borrow_mut().tabs.iter_mut().find(|t| t.name == name) {
            t.rect = rect.clone();
        }
    });
    match tab_parts(name) {
        Some((_, Some(controller))) => controller.set_bounds(Some(&rect)),
        Some((view, None)) => View::from(&view).set_bounds(Some(&rect)),
        None => {}
    }
}

fn set_tab_visible(name: &str, visible: bool) {
    match tab_parts(name) {
        Some((_, Some(controller))) => controller.set_visible(visible as i32),
        Some((view, None)) => View::from(&view).set_visible(visible as i32),
        None => {}
    }
}

fn detach(name: &str) {
    let found = S.with(|s| {
        let mut s = s.borrow_mut();
        let index = s.tabs.iter().position(|t| t.name == name && !t.detached)?;
        let tab = s.tabs.remove(index);
        Some((tab.view, tab.overlay))
    });
    match found {
        Some((_, Some(controller))) => {
            controller.destroy();
            log(format!("{name} overlay destroyed after do_close"));
        }
        Some((view, None)) => {
            if let Some(w) = window() {
                w.remove_child_view(Some(&mut View::from(&view)));
                log(format!("{name} child view removed after do_close"));
            }
        }
        None => {}
    }
}

fn readback(name: &str) {
    if let Some(frame) = browser_of(name).and_then(|b| b.main_frame()) {
        let js = "document.title='value:['+document.querySelector('input').value+'] page_focus='+document.hasFocus()+' active='+document.activeElement.tagName";
        frame.execute_java_script(Some(&CefString::from(js)), None, 0);
    }
}

fn step_start() {
    log(format!(
        "config: window={} tabs={} host={} hold={}",
        if chrome_window() { "CHROME" } else { "ALLOY" },
        if chrome_tabs() { "CHROME" } else { "ALLOY" },
        if overlay_host() { "overlay" } else { "child" },
        hold()
    ));
    create_tab("A", "rgb(200,40,40)", r(260, 40, 340, 300));
    create_tab("B", "rgb(40,80,200)", r(620, 40, 340, 300));
    later(3000, step_inspect);
}

fn step_inspect() {
    for name in ["ui", "A", "B"] {
        let style = browser_of(name)
            .and_then(|b| b.host())
            .map(|h| style_name(h.runtime_style()));
        log(format!("{name} actual runtime style: {style:?}"));
    }
    log(format!("A {}", tab_bounds("A")));
    log(format!("B {}", tab_bounds("B")));
    log(format!("NSApp windows: {}", ns_window_count()));
    set_tab_bounds("A", r(260, 360, 340, 280));
    log(format!("A after set_bounds(260,360 340x280): {}", tab_bounds("A")));
    set_tab_visible("B", false);
    log(format!("B after hide: {}", tab_bounds("B")));
    set_tab_visible("B", true);
    log(format!("B after show: {}", tab_bounds("B")));
    later(1500, step_close_b);
}

fn step_close_b() {
    log("closing B with close_browser(1)");
    if let Some(host) = browser_of("B").and_then(|b| b.host()) {
        host.close_browser(1);
    }
    later(2500, step_after_close);
}

fn step_after_close() {
    log(format!(
        "after closing B: window valid={} B={}",
        window().map(|w| w.is_valid()).unwrap_or(0),
        tab_bounds("B")
    ));
    create_tab("C", "rgb(30,150,70)", r(620, 40, 340, 300));
    if std::env::var_os("SPIKE_EXT").is_some() {
        if let Some(frame) = browser_of("C").and_then(|b| b.main_frame()) {
            frame.load_url(Some(&CefString::from("https://example.com/")));
            log("C navigating to https://example.com/ for the extension check");
        }
    }
    later(4000, || {
        let style = browser_of("C")
            .and_then(|b| b.host())
            .map(|h| style_name(h.runtime_style()));
        log(format!("C actual runtime style: {style:?} {}", tab_bounds("C")));
        log_menu();
        if hold() {
            log("SCRIPTED CHECKS DONE, holding for interactive checks");
            watch();
        } else {
            log("SCRIPTED CHECKS DONE, closing the window in 1 s");
            later(1000, request_quit);
        }
    });
}

fn watch() {
    if window().is_none() {
        return;
    }
    for name in ["ui", "A", "C"] {
        readback(name);
    }
    later(1500, watch);
}

pub fn request_quit() {
    if let Some(w) = window() {
        w.close();
    } else {
        quit_message_loop();
    }
}

wrap_client! {
    struct SpikeClient { name: String }
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(SpikeLife::new(self.name.clone())) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(SpikeKeys::new(self.name.clone())) }
        fn focus_handler(&self) -> Option<FocusHandler> { Some(SpikeFocus::new(self.name.clone())) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(SpikeLoad::new(self.name.clone())) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(SpikeDisplay::new(self.name.clone())) }
    }
}

wrap_display_handler! {
    struct SpikeDisplay { name: String }
    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(|t| t.to_string()).unwrap_or_default();
            if title.starts_with("value:") || title.starts_with("EXT") || (self.name == "C" && !title.starts_with("data:")) {
                log(format!("{} input {}", self.name, title));
            }
        }
    }
}

wrap_life_span_handler! {
    struct SpikeLife { name: String }
    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser else { return };
            let style = browser.host().map(|h| style_name(h.runtime_style())).unwrap_or("?");
            log(format!("{} on_after_created id={} style={style}", self.name, browser.identifier()));
        }
        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            if self.name == "ui" {
                log("ui do_close -> 0");
                return 0;
            }
            if env_is("SPIKE_DOCLOSE", "0") {
                log(format!("{} do_close -> 0", self.name));
                return 0;
            }
            let name = self.name.clone();
            later(0, move || detach(&name));
            log(format!("{} do_close -> 1, detaching view", self.name));
            1
        }
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            log(format!("{} on_before_close", self.name));
            let name = self.name.clone();
            let removed = S.with(|s| {
                let mut s = s.borrow_mut();
                s.open = s.open.saturating_sub(1);
                let index = s.tabs.iter().position(|t| t.name == name);
                index.map(|i| s.tabs.remove(i))
            });
            if let Some(tab) = removed {
                match tab.overlay {
                    Some(controller) => controller.destroy(),
                    None if !tab.detached => {
                        if let Some(w) = window() {
                            w.remove_child_view(Some(&mut View::from(&tab.view)));
                        }
                    }
                    None => {}
                }
                log(format!("{} removed from window (was detached: {})", self.name, tab.detached));
            }
            maybe_quit();
        }
    }
}

wrap_keyboard_handler! {
    struct SpikeKeys { name: String }
    impl KeyboardHandler {
        fn on_pre_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os: *mut u8, _shortcut: Option<&mut i32>) -> i32 {
            if let Some(e) = event {
                if e.type_ == KeyEventType::RAWKEYDOWN || e.type_ == KeyEventType::KEYDOWN {
                    log(format!("{} key down windows_key_code={} modifiers={}", self.name, e.windows_key_code, e.modifiers));
                }
            }
            0
        }
    }
}

wrap_focus_handler! {
    struct SpikeFocus { name: String }
    impl FocusHandler {
        fn on_got_focus(&self, _browser: Option<&mut Browser>) {
            log(format!("{} got focus", self.name));
        }
    }
}

wrap_load_handler! {
    struct SpikeLoad { name: String }
    impl LoadHandler {
        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, status: i32) {
            if frame.is_some_and(|f| f.is_main() != 0) {
                log(format!("{} load end status={status}", self.name));
            }
        }
    }
}

wrap_browser_view_delegate! {
    struct UiDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_browser_view_delegate! {
    struct TabViewDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { if chrome_tabs() { RuntimeStyle::CHROME } else { RuntimeStyle::ALLOY } }
    }
}

wrap_window_delegate! {
    struct MainWindow { ui: BrowserView }
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size { Size { width: 1000, height: 700 } }
        fn on_layout_changed(&self, _view: Option<&mut View>, new_bounds: Option<&Rect>) {
            if let Some(bounds) = new_bounds {
                let ui = r(0, 0, bounds.width, bounds.height);
                View::from(&self.ui).set_bounds(Some(&ui));
                let tabs: Vec<(BrowserView, Rect)> = S.with(|s| s.borrow().tabs.iter().filter(|t| t.overlay.is_none() && !t.detached).map(|t| (t.view.clone(), t.rect.clone())).collect());
                for (view, rect) in &tabs {
                    View::from(view).set_bounds(Some(rect));
                }
                log(format!("window layout {} -> ui bounds {}, re-applied {} tab rects", rect_str(bounds), rect_str(&ui), tabs.len()));
            }
        }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(window) = window else { return };
            window.set_title(Some(&CefString::from("Inertial mac spike")));
            let mut view = View::from(&self.ui);
            window.add_child_view(Some(&mut view));
            window.show();
            let w = window.clone();
            S.with(|s| s.borrow_mut().window = Some(w));
            later(800, step_start);
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            log("window destroyed");
            S.with(|s| {
                let mut s = s.borrow_mut();
                s.window = None;
                s.window_gone = true;
            });
            maybe_quit();
        }
        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            let views: Vec<BrowserView> = S.with(|s| s.borrow().tabs.iter().map(|t| t.view.clone()).collect());
            log(format!("can_close: closing {} tabs", views.len()));
            for view in views {
                if let Some(host) = view.browser().and_then(|b| b.host()) { host.close_browser(1); }
            }
            self.ui.browser().and_then(|b| b.host()).map(|h| h.try_close_browser()).unwrap_or(1)
        }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle {
            if chrome_window() { RuntimeStyle::CHROME } else { RuntimeStyle::ALLOY }
        }
    }
}

wrap_browser_process_handler! {
    struct SpikeProcess;
    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            log("context initialized");
            let mut client = SpikeClient::new("ui".to_string());
            let mut delegate = UiDelegate::new();
            let Some(view) = browser_view_create(Some(&mut client), Some(&CefString::from(UI_URL)), Some(&BrowserSettings::default()), None, None, Some(&mut delegate)) else {
                log("FAIL browser_view_create");
                quit_message_loop();
                return;
            };
            S.with(|s| {
                let mut s = s.borrow_mut();
                s.open += 1;
                s.ui = Some(view.clone());
            });
            let mut delegate = MainWindow::new(view);
            if window_create_top_level(Some(&mut delegate)).is_none() {
                log("FAIL window_create_top_level");
                quit_message_loop();
            }
        }
    }
}

wrap_app! {
    struct SpikeApp;
    impl App {
        fn on_before_command_line_processing(&self, process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            let browser = process_type.map(|p| p.to_string().is_empty()).unwrap_or(true);
            if let (true, Some(line), Some(dir)) = (browser, command_line, std::env::var_os("SPIKE_EXT")) {
                line.append_switch_with_value(Some(&CefString::from("load-extension")), Some(&CefString::from(dir.to_string_lossy().as_ref())));
                log(format!("--load-extension={}", dir.to_string_lossy()));
            }
        }
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> { Some(SpikeProcess::new()) }
    }
}

fn main() {
    LazyLock::force(&START);
    let args = Args::new();
    let loader = library_loader::LibraryLoader::new(&std::env::current_exe().unwrap(), false);
    assert!(loader.load());
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    mac::setup();
    let mut app = SpikeApp::new();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if code >= 0 {
        std::process::exit(code);
    }
    let cache = std::env::temp_dir().join("inertial-mac-spike");
    let cache = CefString::from(cache.to_string_lossy().as_ref());
    let settings = Settings {
        no_sandbox: 1,
        root_cache_path: cache.clone(),
        cache_path: cache,
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    ) != 1
    {
        log("FAIL cef initialize");
        std::process::exit(1);
    }
    log("cef initialized");
    run_message_loop();
    log("message loop exited");
    shutdown();
    log("shutdown done");
    drop(loader);
}
