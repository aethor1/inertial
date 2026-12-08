use crate::{
    agent, agent_scripts, extensions, launch,
    model::Model,
    pages, platform, resources, scheme,
    sleep_hooks::{self, SleepHost},
    watchers::ModsWatcher,
};
use cef::{wrapper::message_router::*, *};
use inertial_cli::protocol::{Request as AgentRequest, Response as AgentResponse};
use inertial_sleep::{Action, History, Policy, SleepState, System};
use inertial_taskmgr::{kind_of, ProcSample, Sampler, SystemSample};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, LazyLock, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "macos")]
use self::macos as host;
#[cfg(windows)]
use self::windows as host;

const PRIMARY: u32 = if cfg!(target_os = "macos") { 128 } else { 4 };
const PAGE_KEYS: bool = cfg!(target_os = "macos");
const HISTORY_KEY: (i32, u32) = if cfg!(target_os = "macos") {
    (89, PRIMARY)
} else {
    (72, PRIMARY)
};
const DOWNLOADS_KEY: (i32, u32) = if cfg!(target_os = "macos") {
    (76, PRIMARY | 8)
} else {
    (74, PRIMARY)
};

fn page_key(key: i32, modifiers: u32) -> bool {
    PAGE_KEYS
        && modifiers & PRIMARY != 0
        && (matches!(key, 48 | 70 | 71 | 80 | 96 | 107 | 109 | 187 | 189)
            || (key == 73 && modifiers & 8 != 0))
}

fn panel_shortcut(key: i32, modifiers: u32) -> Option<&'static str> {
    let held = modifiers & (PRIMARY | 2 | 8);
    if (key, held) == HISTORY_KEY {
        Some("history")
    } else if (key, held) == DOWNLOADS_KEY {
        Some("downloads")
    } else {
        None
    }
}

thread_local! { static CORE: RefCell<Option<Core>> = const { RefCell::new(None) }; }
thread_local! { static DOWNLOAD_CALLBACKS: RefCell<HashMap<u32, DownloadItemCallback>> = RefCell::new(HashMap::new()); }
static ROUTER: OnceLock<Arc<BrowserSideRouter>> = OnceLock::new();
static STOPPED: AtomicBool = AtomicBool::new(false);
static NET: LazyLock<Mutex<HashMap<String, (u64, u64)>>> = LazyLock::new(Default::default);

#[cfg(not(test))]
type Job = Box<dyn FnOnce(&mut Core) + Send>;
type SampleJob = Box<dyn FnOnce(&mut Core, &Metrics) + Send>;

struct Metrics {
    children: Vec<(u32, String)>,
    samples: HashMap<u32, ProcSample>,
    system: SystemSample,
    net: HashMap<String, (u64, u64)>,
}

#[derive(Default)]
struct SaveDebounce {
    generation: u64,
    pending: Option<u64>,
}

impl SaveDebounce {
    fn changed(&mut self) -> (u64, bool) {
        self.generation += 1;
        let first = self.pending.is_none();
        self.pending.get_or_insert(self.generation);
        (self.generation, first)
    }

    fn take(&mut self, generation: u64, maximum: bool) -> bool {
        let due = if maximum {
            self.pending == Some(generation)
        } else {
            generation == self.generation
        };
        due && self.pending.take().is_some()
    }
}

fn sampling_needed(sleep_enabled: bool, taskmgr: bool) -> bool {
    sleep_enabled || taskmgr
}

#[cfg(not(test))]
wrap_task! {
    struct UiTask { job: Arc<Mutex<Option<Job>>> }
    impl Task {
        fn execute(&self) {
            if let Some(job) = self.job.lock().unwrap().take() {
                CORE.with(|cell| { if let Some(core) = cell.borrow_mut().as_mut() { job(core); } });
            }
        }
    }
}

fn later(delay: i64, job: impl FnOnce(&mut Core) + Send + 'static) {
    if STOPPED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(test)]
    {
        let _ = (delay, job);
    }
    #[cfg(not(test))]
    {
        let mut task = UiTask::new(Arc::new(Mutex::new(Some(Box::new(job)))));
        if delay == 0 {
            post_task(ThreadId::UI, Some(&mut task));
        } else {
            post_delayed_task(ThreadId::UI, Some(&mut task), delay);
        }
    }
}

fn router() -> Arc<BrowserSideRouter> {
    ROUTER
        .get_or_init(|| BrowserSideRouter::new(MessageRouterConfig::default()))
        .clone()
}

struct Bridge;
impl BrowserSideHandler for Bridge {
    fn on_query_str(
        &self,
        browser: Option<Browser>,
        frame: Option<Frame>,
        _query: i64,
        request: &str,
        _persistent: bool,
        callback: Arc<Mutex<dyn BrowserSideCallback>>,
    ) -> bool {
        if request.len() > 1_048_576 {
            callback.lock().unwrap().failure(413, "request too large");
            return true;
        }
        let value = match serde_json::from_str::<Value>(request) {
            Ok(value) => value,
            Err(error) => {
                callback.lock().unwrap().failure(400, &error.to_string());
                return true;
            }
        };
        let main = frame.as_ref().is_some_and(|frame| frame.is_main() != 0);
        let frame_id = frame
            .as_ref()
            .map(|frame| CefString::from(&frame.identifier()).to_string())
            .unwrap_or_default();
        let url = frame
            .map(|f| CefString::from(&f.url()).to_string())
            .unwrap_or_default();
        let kind = scheme::page_kind(&url);
        let trusted = kind.is_some();
        let alt = value["cmd"] == "internal.altclick";
        let page = alt || value["cmd"] == "internal.audible" || value["cmd"] == "internal.form";
        if !trusted && !page {
            callback.lock().unwrap().failure(403, "untrusted origin");
            return true;
        }
        let identifier = browser.as_ref().map(|b| b.identifier());
        later(0, move |core| {
            let ui = core
                .ui
                .as_ref()
                .and_then(|view| view.browser())
                .is_some_and(|browser| Some(browser.identifier()) == identifier);
            let content = core
                .content
                .iter()
                .find(|(_, entry)| {
                    Some(entry.browser.identifier()) == identifier
                        && !core
                            .lifecycle
                            .is_closing_browser(entry.browser.identifier())
                })
                .map(|(id, _)| id.clone());
            if !bridge_allowed(
                value["cmd"].as_str().unwrap_or(""),
                ui,
                kind.as_deref(),
                main,
                content.is_some(),
            ) {
                callback.lock().unwrap().failure(403, "untrusted frame");
                return;
            }
            if alt {
                let visible = content.as_deref().is_some_and(|id| {
                    core.model.state.active_tab.as_deref() == Some(id)
                        || core
                            .model
                            .state
                            .split
                            .as_ref()
                            .is_some_and(|split| split.tab_ids.iter().any(|t| t == id))
                });
                if !visible {
                    callback.lock().unwrap().failure(403, "background tab");
                    return;
                }
                let target = value["url"].as_str().unwrap_or("");
                let opener = content
                    .as_deref()
                    .and_then(|id| core.model.tab(id))
                    .map(|tab| tab.url.clone())
                    .unwrap_or_default();
                if !page_request_url_allowed(target, &opener) {
                    callback.lock().unwrap().failure(403, "disallowed url");
                    return;
                }
                match core.command(&json!({"cmd":"glance.open","url":target})) {
                    Ok(reply) => callback.lock().unwrap().success_str(&reply.to_string()),
                    Err(error) => callback.lock().unwrap().failure(400, &error),
                }
            } else if page {
                let result = match content {
                    Some(id) => {
                        let signal = value["cmd"].as_str().unwrap_or("");
                        core.set_page_signal(
                            identifier.unwrap_or_default(),
                            frame_id,
                            signal,
                            &id,
                            value["on"] == true,
                        )
                    }
                    None => Ok(json!({})),
                };
                match result {
                    Ok(reply) => callback.lock().unwrap().success_str(&reply.to_string()),
                    Err(error) => callback.lock().unwrap().failure(400, &error),
                }
            } else {
                core.bridge_command(value, browser, frame_id, callback);
            }
        });
        true
    }
}

const BLOCKED_SWITCHES: &[&str] = &[
    "browser-subprocess-path",
    "renderer-cmd-prefix",
    "gpu-launcher",
    "utility-cmd-prefix",
    "plugin-launcher",
    "ppapi-plugin-launcher",
    "remote-debugging-port",
    "remote-debugging-pipe",
    "remote-debugging-address",
    "remote-allow-origins",
    "load-extension",
    "disable-extensions-except",
    "disable-web-security",
    "allow-file-access-from-files",
    "allow-running-insecure-content",
    "ignore-certificate-errors",
    "proxy-server",
    "proxy-pac-url",
    "host-rules",
    "host-resolver-rules",
    "js-flags",
    "single-process",
];

fn page_request_url_allowed(url: &str, opener: &str) -> bool {
    if url.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return false;
    }
    let starts = |s: &str, prefix: &str| {
        s.get(..prefix.len())
            .is_some_and(|h| h.eq_ignore_ascii_case(prefix))
    };
    if starts(url, "http://") || starts(url, "https://") || url.eq_ignore_ascii_case("about:blank")
    {
        return true;
    }
    starts(url, "file:///") && starts(opener, "file:///")
}

fn opener_url(browser: Option<&Browser>) -> String {
    browser
        .and_then(|b| b.main_frame())
        .map(|f| CefString::from(&f.url()).to_string())
        .unwrap_or_default()
}

fn bridge_allowed(cmd: &str, ui: bool, page: Option<&str>, main: bool, content: bool) -> bool {
    let trusted = page.is_some();
    if matches!(
        cmd,
        "internal.altclick" | "internal.audible" | "internal.form"
    ) {
        return content;
    }
    if !main {
        return false;
    }
    match cmd {
        "internal.ready" | "internal.painted" => ui && trusted,
        cmd if cmd.starts_with("internal.") => false,
        "taskmgr.subscribe"
        | "taskmgr.kill"
        | "tab.sleep"
        | "tab.wake"
        | "tab.new"
        | "tab.activate"
        | "nav.go"
        | "nav.back"
        | "nav.forward"
        | "nav.reload"
        | "mods.list"
        | "extensions.list"
        | "extensions.toggle"
        | "extensions.remove"
        | "extensions.loadUnpacked"
        | "extensions.import"
        | "agent.status"
        | "agent.toggle" => {
            trusted && (ui || (content && page.is_some_and(|page| scheme::page_allows(page, cmd))))
        }
        _ => ui && trusted,
    }
}

#[derive(Clone)]
struct AgentReply {
    tx: mpsc::Sender<AgentResponse>,
    cmd: String,
    tab: Option<String>,
    ts: u64,
}

impl AgentReply {
    fn new(tx: mpsc::Sender<AgentResponse>, cmd: String, tab: Option<String>, ts: u64) -> Self {
        Self { tx, cmd, tab, ts }
    }

    fn with_tab(mut self, tab: String) -> Self {
        if self.tab.is_none() {
            self.tab = Some(tab);
        }
        self
    }

    fn send(self, core: &mut Core, response: AgentResponse) {
        let tab = self.tab.or_else(|| {
            response
                .result
                .as_ref()
                .and_then(|v| v.get("tab").and_then(Value::as_str))
                .map(str::to_owned)
        });
        core.agent_log.push(pages::AgentCommandEntry {
            ts: self.ts,
            cmd: self.cmd,
            tab,
            ok: Some(response.ok),
        });
        core.emit_agent_status();
        let _ = self.tx.send(response);
    }
}

struct Content {
    browser: Browser,
    registration: Option<Registration>,
    restore_scroll: Option<[f64; 2]>,
}
struct Pending {
    reply: AgentReply,
    kind: String,
    tab: String,
    timeout_ms: u64,
    retry: Option<(AgentRequest, std::time::Instant, u64)>,
}

struct PendingCreation {
    generation: u64,
    initial_url: String,
    pending_url: Option<String>,
    canceled: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum EnsureAction {
    Ready,
    Defer,
    Create(u64),
}

#[derive(Debug, PartialEq, Eq)]
enum CreatedAction {
    Attach { pending_url: Option<String> },
    CloseChild,
    CloseHost,
    Ignore,
}

#[derive(Debug, PartialEq, Eq)]
struct ClosedAction {
    removed_active: bool,
    requested: bool,
    should_recreate: bool,
}

#[derive(Default)]
struct Lifecycle {
    ui_pending: bool,
    next_generation: u64,
    active_ids: HashMap<String, i32>,
    browsers: HashSet<i32>,
    creating: HashMap<String, PendingCreation>,
    closing: HashMap<i32, String>,
    recreate: HashSet<String>,
}

impl Lifecycle {
    fn is_closing_browser(&self, identifier: i32) -> bool {
        self.closing.contains_key(&identifier)
    }
    fn is_closing_id(&self, id: &str) -> bool {
        self.closing.values().any(|owner| owner == id)
    }
    fn live_browser_id(&self, id: &str) -> Option<i32> {
        self.active_ids
            .get(id)
            .copied()
            .filter(|identifier| !self.closing.contains_key(identifier))
    }
    fn is_current_browser(&self, id: &str, identifier: Option<i32>) -> bool {
        identifier.is_some() && self.live_browser_id(id) == identifier
    }
    fn creating_ids(&self) -> impl Iterator<Item = &str> {
        self.creating.keys().map(String::as_str)
    }
    fn can_quit(&self) -> bool {
        self.browsers.is_empty() && self.creating.is_empty() && !self.ui_pending
    }
    fn begin_ensure(&mut self, id: &str, url: &str) -> EnsureAction {
        if self.live_browser_id(id).is_some() {
            self.recreate.remove(id);
            return EnsureAction::Ready;
        }
        if self.is_closing_id(id) {
            self.recreate.insert(id.to_owned());
            return EnsureAction::Defer;
        }
        if let Some(pending) = self.creating.get(id) {
            if pending.canceled {
                self.recreate.insert(id.to_owned());
            } else {
                self.recreate.remove(id);
            }
            return EnsureAction::Defer;
        }
        self.recreate.remove(id);
        self.next_generation += 1;
        let generation = self.next_generation;
        self.creating.insert(
            id.to_owned(),
            PendingCreation {
                generation,
                initial_url: url.to_owned(),
                pending_url: None,
                canceled: false,
            },
        );
        EnsureAction::Create(generation)
    }
    fn abort_create(&mut self, id: &str, generation: u64) {
        if self
            .creating
            .get(id)
            .is_some_and(|pending| pending.generation == generation)
        {
            self.creating.remove(id);
        }
    }
    fn queue_navigation(&mut self, id: &str, url: &str) {
        if let Some(pending) = self.creating.get_mut(id) {
            if !pending.canceled && (pending.pending_url.is_some() || pending.initial_url != url) {
                pending.pending_url = Some(url.to_owned());
            }
        }
    }
    fn cancel_creation(&mut self, id: &str) {
        self.recreate.remove(id);
        if let Some(pending) = self.creating.get_mut(id) {
            pending.canceled = true;
            pending.pending_url = None;
        }
    }
    fn cancel_all_creations(&mut self) {
        self.recreate.clear();
        for pending in self.creating.values_mut() {
            pending.canceled = true;
            pending.pending_url = None;
        }
    }
    fn begin_close(&mut self, id: &str) -> Option<i32> {
        self.cancel_creation(id);
        let identifier = self.active_ids.get(id).copied()?;
        if let std::collections::hash_map::Entry::Vacant(e) = self.closing.entry(identifier) {
            e.insert(id.to_owned());
            Some(identifier)
        } else {
            None
        }
    }
    fn mark_closing(&mut self, identifier: i32, owner: &str) -> bool {
        if let std::collections::hash_map::Entry::Vacant(e) = self.closing.entry(identifier) {
            e.insert(owner.to_owned());
            true
        } else {
            false
        }
    }
    fn on_after_created(
        &mut self,
        id: &str,
        generation: u64,
        identifier: i32,
        app_closing: bool,
        exists: bool,
    ) -> CreatedAction {
        self.browsers.insert(identifier);
        if id == "ui" {
            self.ui_pending = false;
        }
        if self
            .creating
            .get(id)
            .is_some_and(|pending| pending.generation == generation)
        {
            let pending = self.creating.remove(id).unwrap();
            if app_closing || pending.canceled || !exists {
                self.closing.insert(identifier, id.to_owned());
                CreatedAction::CloseChild
            } else {
                self.active_ids.insert(id.to_owned(), identifier);
                CreatedAction::Attach {
                    pending_url: pending.pending_url,
                }
            }
        } else if app_closing {
            self.closing.insert(identifier, id.to_owned());
            CreatedAction::CloseHost
        } else if id != "ui" && id != "external" {
            self.closing.insert(identifier, id.to_owned());
            CreatedAction::CloseChild
        } else {
            CreatedAction::Ignore
        }
    }
    fn on_before_close(
        &mut self,
        id: &str,
        identifier: i32,
        app_closing: bool,
        tab_wants_live: bool,
    ) -> ClosedAction {
        self.browsers.remove(&identifier);
        let requested = self.closing.remove(&identifier).is_some();
        let removed_active = self.active_ids.get(id) == Some(&identifier);
        if removed_active {
            self.active_ids.remove(id);
        }
        let still_closing = self.is_closing_id(id);
        let wanted = self.recreate.contains(id) || (tab_wants_live && requested);
        let should_recreate = !app_closing
            && !still_closing
            && wanted
            && !self.active_ids.contains_key(id)
            && !self.creating.contains_key(id);
        if !still_closing {
            self.recreate.remove(id);
        }
        ClosedAction {
            removed_active,
            requested,
            should_recreate,
        }
    }
}

fn wake_if_protected(host: &mut impl SleepHost, id: &str) -> bool {
    if host
        .model()
        .tab(id)
        .is_some_and(|tab| matches!(tab.sleep, SleepState::Throttled | SleepState::Frozen))
    {
        sleep_hooks::apply(host, Action::Wake(id.into())).is_ok()
    } else {
        false
    }
}

fn wake_for_agent(host: &mut impl SleepHost, id: &str) -> Result<(), String> {
    let sleep = host.model().tab(id).ok_or("unknown tab")?.sleep;
    if sleep != SleepState::Live {
        sleep_hooks::apply(host, Action::Wake(id.to_owned()))
    } else {
        host.create_browser(id)
    }
}

fn handle_media_access(host: &mut impl SleepHost, id: &str, capturing: bool) -> bool {
    if capturing {
        host.model_mut().capturing.insert(id.to_owned());
        wake_if_protected(host, id)
    } else {
        host.model_mut().capturing.remove(id);
        false
    }
}

struct Core {
    model: Model,
    data: PathBuf,
    window: Option<Window>,
    ui: Option<BrowserView>,
    content: HashMap<String, Content>,
    lifecycle: Lifecycle,
    popups: HashMap<(i32, i32), (String, u64)>,
    scroll_captures: HashMap<i32, (String, i32)>,
    page_signals: HashSet<(i32, String, String)>,
    rect: Rect,
    overlay_open: bool,
    split_rects: HashMap<String, Rect>,
    glance_rect: Option<Rect>,
    state_pending: bool,
    save_debounce: SaveDebounce,
    ready: bool,
    closing: bool,
    credentials: Option<agent::Credentials>,
    agent_generation: u64,
    pipe: Option<agent::AgentServer>,
    launch_pipe: Option<launch::LaunchServer>,
    mods_watcher: Option<ModsWatcher>,
    power_notifications: Option<platform::PowerNotifications>,
    memory_watcher: Option<platform::MemoryWatcher>,
    pending: HashMap<i32, Pending>,
    next_cdp: i32,
    taskmgr_subscribers: HashSet<(i32, String)>,
    taskmgr_generation: u64,
    pending_tab_closes: HashSet<String>,
    confirmed_tab_closes: HashSet<i32>,
    window_close_pending: bool,
    window_close_queue: Vec<String>,
    window_close_current: Option<i32>,
    window_close_dialog_open: bool,
    window_close_generation: u64,
    window_close_deadline: Option<Instant>,
    power: Value,
    mods: Value,
    browsers: HashMap<i32, Browser>,
    downloads: HashMap<String, HashSet<u32>>,
    download_ids: HashMap<u32, String>,
    downloads_emitted: Option<Instant>,
    history: History,
    history_writable: bool,
    history_dirty: bool,
    sampler: Option<resources::Sampler>,
    sleep_tick: resources::SleepTick,
    sleep_generation: u64,
    sleep_delay: i64,
    idle_system: resources::IdleSystem,
    sleeping_pids: HashSet<u32>,
    visibility_watcher: Option<resources::VisibilityWatcher>,
    window_covered: bool,
    view_hidden: HashMap<String, (bool, bool)>,
    sampler_thread: Option<std::thread::JoinHandle<()>>,
    sample_jobs: Vec<SampleJob>,
    pids: HashMap<String, u32>,
    children: HashSet<u32>,
    net_prev: HashMap<String, (u64, u64, Instant)>,
    sleeping_placeholders: HashSet<String>,
    error_tabs: HashSet<String>,
    agent_log: pages::CommandLog,
}

impl Core {
    fn new(model: Model, data: PathBuf) -> Self {
        Self {
            history: History::default(),
            history_writable: false,
            history_dirty: false,
            sampler: None,
            sleep_tick: resources::SleepTick::new(Instant::now()),
            sleep_generation: 0,
            sleep_delay: 15000,
            idle_system: resources::IdleSystem::default(),
            sleeping_pids: HashSet::new(),
            visibility_watcher: None,
            window_covered: false,
            view_hidden: HashMap::new(),
            sampler_thread: None,
            sample_jobs: Vec::new(),
            pids: HashMap::new(),
            children: HashSet::new(),
            net_prev: HashMap::new(),
            sleeping_placeholders: HashSet::new(),
            error_tabs: HashSet::new(),
            agent_log: pages::CommandLog::default(),
            model,
            data,
            window: None,
            ui: None,
            content: HashMap::new(),
            lifecycle: Lifecycle::default(),
            popups: HashMap::new(),
            scroll_captures: HashMap::new(),
            page_signals: HashSet::new(),
            rect: Rect {
                x: 260,
                y: 50,
                width: 1000,
                height: 750,
            },
            overlay_open: false,
            split_rects: HashMap::new(),
            glance_rect: None,
            state_pending: false,
            save_debounce: SaveDebounce::default(),
            ready: false,
            closing: false,
            credentials: None,
            agent_generation: 0,
            pipe: None,
            launch_pipe: None,
            mods_watcher: None,
            power_notifications: None,
            memory_watcher: None,
            pending: HashMap::new(),
            next_cdp: 1,
            taskmgr_subscribers: HashSet::new(),
            taskmgr_generation: 0,
            pending_tab_closes: HashSet::new(),
            confirmed_tab_closes: HashSet::new(),
            window_close_pending: false,
            window_close_queue: Vec::new(),
            window_close_current: None,
            window_close_dialog_open: false,
            window_close_generation: 0,
            window_close_deadline: None,
            power: Value::Null,
            mods: Value::Null,
            browsers: HashMap::new(),
            downloads: HashMap::new(),
            download_ids: HashMap::new(),
            downloads_emitted: None,
        }
    }
    fn emit_to_frame(&self, frame: &Frame, event: &str, data: &Value) {
        let js = format!(
            "window.__inertialEmit && window.__inertialEmit({}, {})",
            json!(event),
            data
        );
        frame.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
    }
    fn emit(&self, event: &str, data: &Value) {
        let mut frames: Vec<_> = self
            .ui
            .as_ref()
            .filter(|_| {
                !self
                    .view_hidden
                    .get("ui")
                    .is_some_and(|(hidden, _)| *hidden)
            })
            .and_then(|v| v.browser())
            .and_then(|b| b.main_frame())
            .into_iter()
            .collect();
        if !matches!(event, "mods" | "focusUrl") {
            for entry in self.content.values() {
                if let Some(frame) = entry.browser.main_frame() {
                    let url = CefString::from(&frame.url()).to_string();
                    if scheme::page_kind(&url)
                        .is_some_and(|page| scheme::page_receives(&page, event))
                    {
                        frames.push(frame);
                    }
                }
            }
        }
        for frame in frames {
            self.emit_to_frame(&frame, event, data);
        }
    }
    fn settings_unpacked(&self) -> Vec<String> {
        extensions::read_settings_unpacked(&self.data, &self.model.state.settings)
    }
    fn extensions_json(&self) -> Value {
        serde_json::to_value(extensions::list_for_ui(
            &self.data,
            &self.settings_unpacked(),
        ))
        .unwrap_or_else(|_| json!([]))
    }
    fn emit_extensions(&self) -> Value {
        let list = self.extensions_json();
        self.emit("extensions", &list);
        list
    }
    fn agent_status_json(&self) -> Value {
        let windows: Vec<Value> = self
            .model
            .state
            .tabs
            .iter()
            .filter(|tab| {
                tab.workspace == crate::model::AGENTS || self.model.agent_owned.contains(&tab.id)
            })
            .map(|tab| {
                json!({
                    "tabId": tab.id,
                    "title": tab.title,
                    "url": tab.url,
                })
            })
            .collect();
        let pipe = if self.model.state.agent_enabled && self.pipe.is_some() {
            self.credentials
                .as_ref()
                .map(|c| c.pipe_name())
                .unwrap_or("")
        } else {
            ""
        };
        json!({
            "enabled": self.model.state.agent_enabled,
            "pipe": pipe,
            "windows": windows,
            "commands": self.agent_log.entries(),
        })
    }
    fn emit_agent_status(&self) -> Value {
        let status = self.agent_status_json();
        self.emit("agent", &status);
        status
    }
    fn remove_from_settings_unpacked(&mut self, id: &str, removed_path: Option<&Path>) -> bool {
        let Some(items) = self
            .model
            .state
            .settings
            .get_mut("unpackedExtensions")
            .and_then(Value::as_array_mut)
        else {
            return false;
        };
        let target_clean = removed_path.map(|p| extensions::clean_path(p).to_ascii_lowercase());
        let before = items.len();
        items.retain(|value| {
            let Some(path) = value.as_str() else {
                return true;
            };
            if extensions::unpacked_id(Path::new(path)) == id {
                return false;
            }
            if let Some(target) = &target_clean {
                if extensions::clean_path(Path::new(path)).to_ascii_lowercase() == *target {
                    return false;
                }
            }
            true
        });
        items.len() != before
    }
    fn changed(&mut self) {
        self.sleep_tick.changed(Instant::now());
        if self.ready && self.sleep_delay != 15000 {
            self.sleep_delay = 15000;
            self.schedule_sleep();
        }
        self.reconcile_priorities();
        self.update_view_visibility();
        if !self.state_pending {
            self.state_pending = true;
            later(16, |core| {
                core.state_pending = false;
                core.refresh_host_state();
                core.emit("state", &serde_json::to_value(&core.model.state).unwrap());
            });
        }
        let (generation, first) = self.save_debounce.changed();
        later(1000, move |core| core.save_session(generation, false));
        if first {
            later(5000, move |core| core.save_session(generation, true));
        }
    }
    fn save_session(&mut self, generation: u64, maximum: bool) {
        if self.save_debounce.take(generation, maximum) {
            if let Err(error) = self.model.save(&self.data) {
                eprintln!("save session: {error}");
            }
        }
    }
    fn browser(&self, id: &str) -> Option<Browser> {
        self.content
            .get(id)
            .filter(|entry| {
                !self
                    .lifecycle
                    .is_closing_browser(entry.browser.identifier())
            })
            .map(|entry| entry.browser.clone())
    }
    fn current_browser(&self, id: &str, identifier: Option<i32>) -> bool {
        self.lifecycle.is_current_browser(id, identifier)
    }
    fn clear_frame_signals(&mut self, id: &str, identifier: i32, frame: Option<&str>) {
        self.page_signals.retain(|(browser, source, _)| {
            *browser != identifier || frame.is_some_and(|frame| source != frame)
        });
        let audible = self
            .page_signals
            .iter()
            .any(|(browser, _, signal)| *browser == identifier && signal == "internal.audible");
        let unsaved = self
            .page_signals
            .iter()
            .any(|(browser, _, signal)| *browser == identifier && signal == "internal.form");
        if let Some(tab) = self.model.tab_mut(id) {
            tab.audible = audible;
        }
        if unsaved {
            self.model.unsaved.insert(id.into());
        } else {
            self.model.unsaved.remove(id);
        }
    }
    fn set_page_signal(
        &mut self,
        identifier: i32,
        frame_id: String,
        signal: &str,
        tab_id: &str,
        on: bool,
    ) -> Result<Value, String> {
        let key = (identifier, frame_id, signal.to_owned());
        if on {
            self.page_signals.insert(key);
        } else {
            self.page_signals.remove(&key);
        }
        let active = self
            .page_signals
            .iter()
            .any(|(browser, _, cmd)| *browser == identifier && cmd == signal);
        self.command(&json!({"cmd":signal,"id":tab_id,"on":active}))
    }
    fn set_taskmgr_subscription(&mut self, subscriber: (i32, String), on: bool) {
        let was_active = !self.taskmgr_subscribers.is_empty();
        let inserted = if on {
            self.taskmgr_subscribers.insert(subscriber)
        } else {
            self.taskmgr_subscribers.remove(&subscriber);
            false
        };
        let now_active = !self.taskmgr_subscribers.is_empty();
        if now_active != was_active {
            self.taskmgr_generation += 1;
            if now_active {
                self.emit_taskmgr();
                let generation = self.taskmgr_generation;
                later(1000, move |core| core.taskmgr_tick(generation));
            }
        } else if inserted {
            self.emit_taskmgr();
        }
    }
    fn clear_taskmgr_subscribers(&mut self, browser_id: i32, frame_id: Option<&str>) {
        let was_active = !self.taskmgr_subscribers.is_empty();
        self.taskmgr_subscribers.retain(|(browser, frame)| {
            *browser != browser_id || frame_id.is_some_and(|source| frame != source)
        });
        if was_active && self.taskmgr_subscribers.is_empty() {
            self.taskmgr_generation += 1;
        }
    }
    fn should_graceful_close(&self, id: &str) -> bool {
        id != "glance"
            && !self.sleeping_placeholders.contains(id)
            && !self.error_tabs.contains(id)
            && !self.model.agent_owned.contains(id)
            && !self
                .model
                .tab(id)
                .is_some_and(|tab| tab.sleep == SleepState::Frozen)
    }
    fn confirm_browser_close(&mut self, id: &str, identifier: i32) {
        self.lifecycle.mark_closing(identifier, id);
        if self.pending_tab_closes.remove(id) {
            self.confirmed_tab_closes.insert(identifier);
        }
    }
    fn ordered_window_close_tabs(&self) -> Vec<String> {
        let mut ordered = Vec::new();
        let active = self.model.state.active_tab.as_deref();
        for tab in &self.model.state.tabs {
            if self.should_graceful_close(&tab.id)
                && self.lifecycle.live_browser_id(&tab.id).is_some()
                && self.model.unsaved.contains(&tab.id)
            {
                ordered.push(tab.id.clone());
            }
        }
        if let Some(id) = active {
            if self.should_graceful_close(id)
                && self.lifecycle.live_browser_id(id).is_some()
                && !ordered.iter().any(|existing| existing == id)
            {
                ordered.push(id.to_owned());
            }
        }
        for tab in &self.model.state.tabs {
            if self.should_graceful_close(&tab.id)
                && self.lifecycle.live_browser_id(&tab.id).is_some()
                && !ordered.iter().any(|existing| existing == &tab.id)
            {
                ordered.push(tab.id.clone());
            }
        }
        ordered
    }
    fn cancel_window_close(&mut self) {
        self.window_close_pending = false;
        self.window_close_queue.clear();
        self.window_close_current = None;
        self.window_close_dialog_open = false;
        self.window_close_deadline = None;
        self.window_close_generation += 1;
    }
    fn finish_window_close(&mut self) {
        self.cancel_window_close();
        self.close_all();
        if let Some(window) = self.window.clone() {
            window.close();
        }
    }
    fn arm_window_close_timeout(&mut self) {
        self.window_close_generation += 1;
        self.window_close_deadline = Some(Instant::now() + Duration::from_millis(1500));
        let generation = self.window_close_generation;
        later(1500, move |core| core.timeout_window_close(generation));
    }
    fn mark_window_close_dialog(&mut self, identifier: i32) {
        if self.window_close_pending && self.window_close_current == Some(identifier) {
            self.window_close_dialog_open = true;
        }
    }
    fn on_window_close_confirmed(&mut self, identifier: i32) -> bool {
        if !self.window_close_pending || self.window_close_current != Some(identifier) {
            return false;
        }
        self.window_close_current = None;
        if std::mem::take(&mut self.window_close_dialog_open) {
            self.arm_window_close_timeout();
        }
        true
    }
    fn timeout_window_close(&mut self, generation: u64) {
        if !self.window_close_pending
            || self.closing
            || generation != self.window_close_generation
            || self.window_close_dialog_open
        {
            return;
        }
        self.finish_window_close();
    }
    fn begin_window_close(&mut self) -> Option<Browser> {
        self.window_close_queue = self.ordered_window_close_tabs();
        let Some(browser) = self.pop_next_window_close_browser() else {
            self.cancel_window_close();
            return None;
        };
        self.window_close_pending = true;
        self.window_close_dialog_open = false;
        self.arm_window_close_timeout();
        Some(browser)
    }
    fn pop_next_window_close_browser(&mut self) -> Option<Browser> {
        while !self.window_close_queue.is_empty() {
            let id = self.window_close_queue.remove(0);
            if let Some(browser) = self.browser(&id) {
                self.restore_priority(&id);
                self.window_close_current = Some(browser.identifier());
                return Some(browser);
            }
        }
        self.window_close_current = None;
        None
    }
    fn advance_window_close(&mut self) -> Option<Browser> {
        if !self.window_close_pending {
            return None;
        }
        if self
            .window_close_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.finish_window_close();
            return None;
        }
        if let Some(browser) = self.pop_next_window_close_browser() {
            return Some(browser);
        }
        self.finish_window_close();
        None
    }
    fn create_browser_at(&mut self, id: &str, url: &str) -> Result<(), String> {
        if self.closing {
            return Err("browser is closing".into());
        }
        let window = self.window.as_ref().ok_or("window not ready")?;
        match self.lifecycle.begin_ensure(id, url) {
            EnsureAction::Ready | EnsureAction::Defer => Ok(()),
            EnsureAction::Create(generation) => {
                let mut client = BrowserClient::new(id.to_owned(), generation);
                if !host::create(window, &mut client, url, &self.rect) {
                    self.lifecycle.abort_create(id, generation);
                    return Err("create Chrome browser failed".into());
                }
                Ok(())
            }
        }
    }
    fn ensure(&mut self, id: &str) -> Result<(), String> {
        if self.closing {
            return Err("browser is closing".into());
        }
        let url = if id == "glance" {
            self.model
                .state
                .glance
                .as_ref()
                .map(|g| g.url.clone())
                .ok_or("glance is closed")?
        } else {
            self.model.tab(id).ok_or("unknown tab")?.url.clone()
        };
        self.sleeping_placeholders.remove(id);
        self.error_tabs.remove(id);
        self.create_browser_at(id, &url)
    }
    fn ensure_sleeping(&mut self, id: &str) -> Result<(), String> {
        if self.closing {
            return Err("browser is closing".into());
        }
        let tab = self.model.tab(id).ok_or("unknown tab")?;
        let url = pages::sleeping_url(&tab.url, &tab.title, &tab.favicon, &tab.id);
        self.sleeping_placeholders.insert(id.to_owned());
        self.create_browser_at(id, &url)
    }
    fn close_content(&mut self, id: &str) {
        self.restore_priority(id);
        self.pending_tab_closes.remove(id);
        self.pids.remove(id);
        self.view_hidden.remove(id);
        if let Some(identifier) = self.lifecycle.begin_close(id) {
            self.clear_taskmgr_subscribers(identifier, None);
            if let Some(entry) = self
                .content
                .get(id)
                .filter(|entry| entry.browser.identifier() == identifier)
            {
                close_child(&entry.browser);
            }
        }
    }
    fn finish_discard(&mut self, message: i32, scroll: Option<[f64; 2]>) {
        let Some((id, identifier)) = self.scroll_captures.remove(&message) else {
            return;
        };
        if !self.current_browser(&id, Some(identifier))
            || !self
                .model
                .tab(&id)
                .is_some_and(|tab| tab.sleep == SleepState::Discarded)
        {
            return;
        }
        if let Some(scroll) = scroll.filter(|point| point.iter().all(|v| v.is_finite())) {
            self.model.tab_mut(&id).unwrap().scroll = scroll;
        }
        self.close_content(&id);
        self.changed();
    }
    fn sync(&mut self) -> Result<(), String> {
        if self.closing {
            return Ok(());
        }
        let canceled: Vec<_> = self
            .lifecycle
            .creating_ids()
            .filter(|id| {
                (*id == "glance" && self.model.state.glance.is_none())
                    || (*id != "glance" && self.model.tab(id).is_none())
            })
            .map(str::to_owned)
            .collect();
        for id in canceled {
            self.lifecycle.cancel_creation(&id);
        }
        let removed: Vec<_> = self
            .content
            .keys()
            .filter(|id| id.as_str() != "glance" && self.model.tab(id).is_none())
            .cloned()
            .collect();
        for id in removed {
            self.close_content(&id);
        }
        let visible = if let Some(split) = &self.model.state.split {
            split.tab_ids.clone()
        } else {
            self.model.state.active_tab.iter().cloned().collect()
        };
        let stale_placeholders: Vec<_> = self
            .sleeping_placeholders
            .iter()
            .filter(|id| !visible.contains(id))
            .cloned()
            .collect();
        for id in stale_placeholders {
            self.sleeping_placeholders.remove(&id);
            self.close_content(&id);
        }
        for id in &visible {
            if self
                .model
                .tab(id)
                .is_some_and(|tab| tab.sleep == SleepState::Discarded)
            {
                self.ensure_sleeping(id)?;
            } else {
                self.ensure(id)?;
            }
        }
        let layout = self
            .model
            .state
            .split
            .as_ref()
            .map(|s| s.layout.as_str())
            .unwrap_or("row");
        let ratios = self
            .model
            .state
            .split
            .as_ref()
            .map(|s| s.ratios.clone())
            .unwrap_or_default();
        let boxes = split_rects(&self.rect, visible.len(), layout, &ratios);
        let scale = self
            .window
            .as_ref()
            .and_then(|w| w.display())
            .map(|d| d.device_scale_factor())
            .unwrap_or(1.0);
        let glance_open = self.model.state.glance.is_some();
        for (id, entry) in &self.content {
            if id == "glance"
                || self
                    .lifecycle
                    .is_closing_browser(entry.browser.identifier())
            {
                continue;
            }
            let index = visible.iter().position(|v| v == id);
            let bounds = resolve_pane_bounds(
                id,
                index,
                &boxes,
                &self.split_rects,
                self.overlay_open,
                glance_open,
            );
            host::position(entry, bounds.as_ref(), scale);
        }
        if glance_open {
            self.ensure("glance")?;
            if let Some(entry) = self.content.get("glance").filter(|entry| {
                !self
                    .lifecycle
                    .is_closing_browser(entry.browser.identifier())
            }) {
                let bounds = resolve_glance_bounds(
                    &self.rect,
                    self.glance_rect.as_ref(),
                    self.overlay_open,
                    true,
                );
                host::position(entry, bounds.as_ref(), scale);
            }
        } else {
            self.close_content("glance");
        }
        self.update_view_visibility();
        self.reconcile_priorities();
        Ok(())
    }
    fn reconcile_priorities(&mut self) {
        let desired = resources::sleeping_pids(&self.model, &self.pids);
        let known: HashSet<_> = self.pids.values().copied().collect();
        let changed: Vec<_> = self
            .sleeping_pids
            .symmetric_difference(&desired)
            .copied()
            .collect();
        for pid in changed {
            let sleeping = desired.contains(&pid);
            if !known.contains(&pid) {
                self.sleeping_pids.remove(&pid);
            } else if resources::set_process_sleeping(pid, sleeping).is_ok() {
                if sleeping {
                    self.sleeping_pids.insert(pid);
                } else {
                    self.sleeping_pids.remove(&pid);
                }
            }
        }
    }
    fn restore_priority(&mut self, id: &str) {
        if let Some(&pid) = self.pids.get(id) {
            if self.sleeping_pids.contains(&pid)
                && resources::set_process_sleeping(pid, false).is_ok()
            {
                self.sleeping_pids.remove(&pid);
            }
        }
    }
    fn media_running(&self, id: &str, browser: &Browser) -> bool {
        self.model.tab(id).is_some_and(|tab| tab.audible)
            || self.model.capturing.contains(id)
            || self.page_signals.iter().any(|(identifier, _, signal)| {
                *identifier == browser.identifier() && signal == "internal.audible"
            })
    }
    fn update_window_visibility(&mut self) {
        if self.closing {
            return;
        }
        let covered = self
            .window
            .as_ref()
            .is_some_and(|window| resources::window_covered(platform::native(window)));
        if covered != self.window_covered {
            self.window_covered = covered;
            self.sleep_tick.changed(Instant::now());
            if self.ready && self.sleep_delay != 15000 {
                self.sleep_delay = 15000;
                self.schedule_sleep();
            }
            self.update_view_visibility();
            if !covered {
                self.emit("state", &serde_json::to_value(&self.model.state).unwrap());
                self.emit("power", &self.power);
                self.emit("mods", &self.mods);
                if !self.taskmgr_subscribers.is_empty() {
                    self.emit_taskmgr();
                }
            }
        }
    }
    fn view_visibility(&self, id: &str, media: bool) -> (bool, bool) {
        let glance_open = self.model.state.glance.is_some();
        let visible = if id == "ui" {
            true
        } else if id == "glance" {
            glance_open
        } else if let Some(split) = &self.model.state.split {
            split.tab_ids.iter().any(|tab| tab == id)
        } else {
            self.model.state.active_tab.as_deref() == Some(id)
        };
        let obscured = if id == "ui" {
            false
        } else if id == "glance" {
            self.overlay_open
        } else {
            self.overlay_open || glance_open
        };
        let hidden = resources::hidden(
            visible,
            self.window_covered,
            media,
            self.model.agent_owned.contains(id),
        );
        let native_visible = visible && !obscured && !hidden;
        (hidden, native_visible)
    }
    fn update_view_visibility(&mut self) {
        if self.closing {
            return;
        }
        let mut views: Vec<_> = self
            .content
            .iter()
            .filter(|(_, entry)| {
                !self
                    .lifecycle
                    .is_closing_browser(entry.browser.identifier())
            })
            .map(|(id, entry)| (id.clone(), entry.browser.clone()))
            .collect();
        if let Some(browser) = self.ui.as_ref().and_then(|view| view.browser()) {
            views.push(("ui".into(), browser));
        }
        for (id, browser) in views {
            let (hidden, native_visible) =
                self.view_visibility(&id, self.media_running(&id, &browser));
            if self.view_hidden.get(&id) == Some(&(hidden, native_visible)) {
                continue;
            }
            if let Some(host) = browser.host() {
                if id == "ui" {
                    if hidden
                        || self
                            .view_hidden
                            .get(&id)
                            .is_some_and(|(was_hidden, _)| *was_hidden)
                    {
                        let message = serde_json::to_vec(&json!({"id":1,"method":"Page.setWebLifecycleState","params":{"state":if hidden {"frozen"} else {"active"}}})).unwrap();
                        if host.send_dev_tools_message(Some(&message)) == 0 {
                            continue;
                        }
                    }
                    if let Some(view) = &self.ui {
                        view.set_visible(!hidden as i32);
                    }
                } else {
                    host::show_child(&host, native_visible);
                }
                host.was_hidden(hidden as i32);
                self.view_hidden.insert(id, (hidden, native_visible));
            }
        }
    }
    fn bridge_command(
        &mut self,
        value: Value,
        browser: Option<Browser>,
        frame_id: String,
        callback: Arc<Mutex<dyn BrowserSideCallback>>,
    ) {
        if self.closing {
            callback.lock().unwrap().failure(400, "browser is closing");
            return;
        }
        let cmd = value["cmd"].as_str().unwrap_or("");
        if cmd == "taskmgr.subscribe" {
            let on = value["on"].as_bool().unwrap_or(false);
            let subscriber = (
                browser.as_ref().map(|b| b.identifier()).unwrap_or(0),
                frame_id,
            );
            self.set_taskmgr_subscription(subscriber, on);
            callback.lock().unwrap().success_str("{}");
            return;
        }
        if cmd == "extensions.loadUnpacked" && value.get("path").and_then(Value::as_str).is_none() {
            let host = browser.and_then(|b| b.host()).or_else(|| {
                self.ui
                    .as_ref()
                    .and_then(|v| v.browser())
                    .and_then(|b| b.host())
            });
            let Some(host) = host else {
                callback
                    .lock()
                    .unwrap()
                    .failure(400, "browser host not ready");
                return;
            };
            let mut picker = FolderPicker::new(Arc::new(Mutex::new(Some(callback))));
            host.run_file_dialog(
                FileDialogMode::OPEN_FOLDER,
                Some(&CefString::from("Select unpacked extension folder")),
                None,
                None,
                Some(&mut picker),
            );
            return;
        }
        if cmd == "extensions.import" {
            let data = self.data.clone();
            let chrome = platform::chrome_user_data_dir();
            let forcelist = platform::chrome_extension_forcelist();
            let thread_cb = callback.clone();
            let spawned = std::thread::Builder::new()
                .name("inertial-import".into())
                .spawn(move || {
                    let result = extensions::import_default_chrome(&chrome, &data, &forcelist);
                    later(0, move |core| match result {
                        Ok(imported) => {
                            let list = core.emit_extensions();
                            let reply = json!({
                                "ok": true,
                                "imported": imported.len(),
                                "restartRequired": true,
                                "extensions": list,
                            });
                            thread_cb.lock().unwrap().success_str(&reply.to_string());
                        }
                        Err(error) => thread_cb.lock().unwrap().failure(400, &error),
                    });
                });
            if let Err(error) = spawned {
                callback.lock().unwrap().failure(400, &error.to_string());
            }
            return;
        }
        match self.command(&value) {
            Ok(reply) => callback.lock().unwrap().success_str(&reply.to_string()),
            Err(error) => callback.lock().unwrap().failure(400, &error),
        }
    }
    fn command(&mut self, value: &Value) -> Result<Value, String> {
        if self.closing {
            return Err("browser is closing".into());
        }
        let cmd = value["cmd"].as_str().ok_or("missing cmd")?;
        if !cmd.starts_with("internal.") && cmd != "ui.layout" {
            self.cancel_window_close();
        }
        let id = value["id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| self.model.state.active_tab.clone())
            .unwrap_or_default();
        let before = self.model.state.active_tab.clone();
        match cmd {
            "internal.ready" => {
                if !self.ready {
                    log_line(
                        &self.data,
                        &format!("boot ui-loaded {}", platform::process_age_ms()),
                    );
                }
                self.emit("state", &serde_json::to_value(&self.model.state).unwrap());
                if !self.ready {
                    if let Some(frame) = self
                        .ui
                        .as_ref()
                        .and_then(|v| v.browser())
                        .and_then(|b| b.main_frame())
                    {
                        frame.execute_java_script(Some(&CefString::from("(()=>{let sent=false;const painted=()=>{if(!sent){sent=true;window.cefQuery({request:JSON.stringify({cmd:'internal.painted'}),onSuccess:()=>{},onFailure:()=>{}})}};requestAnimationFrame(()=>requestAnimationFrame(painted));setTimeout(painted,1000)})()")), None, 0);
                    }
                } else {
                    self.emit("mods", &self.mods);
                    self.emit("power", &self.power);
                }
                return Ok(json!({}));
            }
            "internal.painted" => {
                if !self.ready {
                    log_line(&self.data, &format!("ready {}", platform::process_age_ms()));
                }
                self.start_services();
                self.emit("mods", &self.mods);
                self.emit("power", &self.power);
                return Ok(json!({}));
            }
            "internal.audible" | "internal.form" => {
                let on = value["on"].as_bool().unwrap_or(false);
                if cmd == "internal.audible" {
                    if let Some(tab) = self.model.tab_mut(&id) {
                        tab.audible = on;
                    } else if id != "glance" {
                        return Err("unknown tab".into());
                    }
                } else if on {
                    self.model.unsaved.insert(id.clone());
                } else {
                    self.model.unsaved.remove(&id);
                }
                if on {
                    self.wake_protected(&id);
                }
                self.changed();
                return Ok(json!({}));
            }
            "extensions.list" => {
                return Ok(self.emit_extensions());
            }
            "extensions.toggle" => {
                let ext_id = value["id"].as_str().ok_or("missing id")?;
                let enabled = value["enabled"].as_bool().ok_or("missing enabled")?;
                let unpacked = self.settings_unpacked();
                extensions::toggle(&self.data, ext_id, enabled, &unpacked)?;
                if !enabled && self.remove_from_settings_unpacked(ext_id, None) {
                    self.changed();
                }
                let list = self.emit_extensions();
                return Ok(json!({"ok": true, "restartRequired": true, "extensions": list}));
            }
            "extensions.remove" => {
                let ext_id = value["id"].as_str().ok_or("missing id")?;
                let removed = extensions::remove(&self.data, ext_id)?;
                let removed_path = removed.as_ref().map(|(entry, _)| entry.path.as_path());
                let removed_settings = self.remove_from_settings_unpacked(ext_id, removed_path);
                if removed.is_none() && !removed_settings {
                    return Err(format!("unknown extension: {ext_id}"));
                }
                if removed_settings {
                    self.changed();
                }
                let list = self.emit_extensions();
                return Ok(json!({"ok": true, "restartRequired": true, "extensions": list}));
            }
            "extensions.loadUnpacked" => {
                let path = value["path"].as_str().ok_or("missing path")?;
                let entry = extensions::add_unpacked(&self.data, Path::new(path))?;
                let list = self.emit_extensions();
                return Ok(json!({
                    "ok": true,
                    "restartRequired": true,
                    "extension": entry,
                    "extensions": list,
                }));
            }
            "extensions.import" => {
                let imported = extensions::import_default_chrome(
                    &platform::chrome_user_data_dir(),
                    &self.data,
                    &platform::chrome_extension_forcelist(),
                )?;
                let list = self.emit_extensions();
                return Ok(json!({
                    "ok": true,
                    "imported": imported.len(),
                    "restartRequired": true,
                    "extensions": list,
                }));
            }
            "history.query" => {
                let text = value["text"].as_str().unwrap_or("");
                let limit = value["limit"].as_u64().unwrap_or(300).min(1000) as usize;
                return Ok(json!(self.model.query_history(text, limit)));
            }
            "downloads.list" => {
                return Ok(json!(self.model.downloads));
            }
            "downloads.cancel" => {
                let id = value["id"].as_str().ok_or("missing id")?;
                let key = self
                    .download_ids
                    .iter()
                    .find(|(_, ours)| ours.as_str() == id)
                    .map(|(key, _)| *key)
                    .ok_or("download is not running")?;
                DOWNLOAD_CALLBACKS.with(|callbacks| {
                    if let Some(callback) = callbacks.borrow().get(&key) {
                        callback.cancel();
                    }
                });
                return Ok(json!({}));
            }
            "downloads.open" | "downloads.show" => {
                let (path, complete) =
                    self.download_path(value["id"].as_str().ok_or("missing id")?)?;
                let reveal = cmd == "downloads.show";
                if (!reveal && !complete) || !path.is_file() {
                    return Err("download file is not available".into());
                }
                platform::open_path(&path, reveal).map_err(|e| e.to_string())?;
                return Ok(json!({}));
            }
            "downloads.clear" => {
                self.model.command(value)?;
                self.emit_downloads();
                self.changed();
                return Ok(json!({}));
            }
            "agent.status" => {
                return Ok(self.emit_agent_status());
            }
            "ui.layout" => {
                if let Some(rect) = value.get("contentRect") {
                    self.rect = Rect {
                        x: number(rect, "x", 260),
                        y: number(rect, "y", 50),
                        width: number(rect, "width", 1000).max(1),
                        height: number(rect, "height", 750).max(1),
                    };
                }
                if let Some(compact) = value["compact"].as_bool() {
                    self.model.state.compact = compact;
                }
                if let Some(open) = value["overlayOpen"].as_bool() {
                    self.overlay_open = open;
                }
                if let Some(map) = value.get("splitRects").and_then(Value::as_object) {
                    self.split_rects.clear();
                    for (tab_id, rect) in map {
                        if let Some(parsed) = parse_rect(rect) {
                            self.split_rects.insert(tab_id.clone(), parsed);
                        }
                    }
                }
                if let Some(glance) = value.get("glanceRect") {
                    self.glance_rect = parse_rect(glance);
                }
            }
            "tab.close" => {
                let target = value["id"].as_str().ok_or("missing or invalid id")?;
                if self.model.tab(target).is_none() {
                    return Err("unknown tab".into());
                }
                if self.should_graceful_close(target) {
                    if let Some(browser) = self.browser(target) {
                        self.restore_priority(target);
                        self.pending_tab_closes.insert(target.to_owned());
                        if let Some(host) = browser.host() {
                            host.close_browser(0);
                        }
                        return Ok(json!({}));
                    }
                }
                self.pending_tab_closes.remove(target);
                self.sleeping_placeholders.remove(target);
                self.model.close_tab(target)?;
            }
            "tab.sleep" => {
                sleep_hooks::apply(self, Action::Discard(id.clone()))?;
            }
            "tab.wake" => {
                if self.sleeping_placeholders.remove(&id) {
                    if let Some(tab) = self.model.tab_mut(&id) {
                        tab.sleep = SleepState::Live;
                        tab.last_active = crate::model::now_ms();
                    }
                    self.close_content(&id);
                    self.ensure(&id)?;
                } else {
                    sleep_hooks::apply(self, Action::Wake(id.clone()))?;
                }
            }
            "nav.back" | "nav.forward" | "nav.reload" => {
                let browser = self.browser(&id).ok_or("tab has no browser")?;
                match cmd {
                    "nav.back" => browser.go_back(),
                    "nav.forward" => browser.go_forward(),
                    _ => {
                        if self.error_tabs.remove(&id) {
                            let url = self.model.tab(&id).ok_or("unknown tab")?.url.clone();
                            if let Some(frame) = browser.main_frame() {
                                frame.load_url(Some(&CefString::from(url.as_str())));
                            }
                        } else {
                            browser.reload();
                        }
                    }
                }
            }
            "nav.go" => {
                self.model.command(value)?;
                if let Some(entry) = self.content.get_mut(&id) {
                    entry.restore_scroll = None;
                }
                let was_placeholder = self.sleeping_placeholders.remove(&id);
                self.error_tabs.remove(&id);
                if was_placeholder {
                    if let Some(tab) = self.model.tab_mut(&id) {
                        tab.sleep = SleepState::Live;
                    }
                    self.close_content(&id);
                    self.ensure(&id)?;
                } else {
                    wake_for_agent(self, &id)?;
                    let url = self.model.tab(&id).ok_or("unknown tab")?.url.clone();
                    if let Some(frame) = self.browser(&id).and_then(|b| b.main_frame()) {
                        frame.load_url(Some(&CefString::from(url.as_str())));
                    } else {
                        self.lifecycle.queue_navigation(&id, &url);
                    }
                }
            }
            "glance.open" => {
                self.close_content("glance");
                self.model.command(value)?;
            }
            "mods.list" => {
                if !self.ready {
                    return Ok(json!({}));
                }
                self.update_mods();
                self.emit("mods", &self.mods);
                return Ok(json!({}));
            }
            "mods.toggle" => {
                self.model.command(value)?;
                self.update_mods();
                self.emit("mods", &self.mods);
            }
            "taskmgr.subscribe" => {
                let on = value["on"].as_bool().unwrap_or(false);
                self.set_taskmgr_subscription((0, String::new()), on);
                return Ok(json!({}));
            }
            "taskmgr.kill" => {
                let pid = value["pid"]
                    .as_u64()
                    .and_then(|pid| u32::try_from(pid).ok())
                    .ok_or("invalid pid")?;
                if !self.children.contains(&pid) || self.pids.get("ui") == Some(&pid) {
                    return Err("not a killable Inertial child process".into());
                }
                platform::terminate(pid)?;
                let owned: Vec<_> = self
                    .pids
                    .iter()
                    .filter(|(_, p)| **p == pid)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in owned {
                    self.close_content(&id);
                    if let Some(tab) = self.model.tab_mut(&id) {
                        tab.sleep = SleepState::Discarded;
                        tab.loading = false;
                    }
                }
            }
            "tab.mute" | "tab.zoom" | "tab.print" | "tab.devtools" | "tab.find" => {
                let host = self
                    .browser(&id)
                    .and_then(|browser| browser.host())
                    .ok_or("tab is not loaded")?;
                match cmd {
                    "tab.mute" => {
                        host.set_audio_muted((host.is_audio_muted() == 0) as i32);
                        if let Some(tab) = self.model.tab_mut(&id) {
                            tab.muted = host.is_audio_muted() != 0;
                        }
                    }
                    "tab.zoom" => host.zoom(match value["dir"].as_str() {
                        Some("in") => ZoomCommand::IN,
                        Some("out") => ZoomCommand::OUT,
                        _ => ZoomCommand::RESET,
                    }),
                    "tab.print" => host.print(),
                    "tab.find" => match value["text"].as_str().filter(|text| !text.is_empty()) {
                        Some(text) => host.find(
                            Some(&CefString::from(text)),
                            value["forward"].as_bool().unwrap_or(true) as i32,
                            0,
                            value["next"].as_bool().unwrap_or(false) as i32,
                        ),
                        None => host.stop_finding(1),
                    },
                    _ if host.has_dev_tools() != 0 => host.close_dev_tools(),
                    _ => host.show_dev_tools(None, None, None, None),
                }
            }
            _ => {
                self.model.command(value)?;
            }
        }
        if cmd == "agent.toggle" || (cmd == "settings.set" && value["key"] == "agentEnabled") {
            self.reconcile_agent()?;
        }
        self.sync()?;
        if self.model.state.active_tab != before || matches!(cmd, "tab.activate" | "split.open") {
            let visible: Vec<_> = self
                .model
                .state
                .split
                .as_ref()
                .map(|s| s.tab_ids.clone())
                .unwrap_or_else(|| self.model.state.active_tab.iter().cloned().collect());
            for id in visible {
                if self.sleeping_placeholders.contains(&id)
                    || self
                        .model
                        .tab(&id)
                        .is_some_and(|tab| tab.sleep == SleepState::Discarded)
                {
                    continue;
                }
                let _ = self.cdp(
                    &id,
                    "Page.setWebLifecycleState",
                    json!({"state":"active"}),
                    None,
                );
                if let Some(tab) = self.model.tab_mut(&id) {
                    tab.sleep = SleepState::Live;
                }
            }
        }
        if cmd == "tab.activate" || cmd == "tab.wake" {
            if let Some(host) = self.browser(&id).and_then(|b| b.host()) {
                host.set_focus(1);
            }
        }
        if self.model.state.active_tab != before {
            if let Some(tab) = self
                .model
                .state
                .active_tab
                .as_deref()
                .and_then(|id| self.model.tab(id))
            {
                self.history
                    .record_activation(&sleep_hooks::host_of(&tab.url), now_secs());
                self.history_dirty = true;
            }
        }
        self.changed();
        Ok(json!({}))
    }
    fn with_sample(&mut self, gpu: bool, job: SampleJob) -> bool {
        if self.closing || !self.ready {
            return false;
        }
        self.sample_jobs.push(job);
        if self.sample_jobs.len() > 1 {
            return true;
        }
        let sampler = self.sampler.take();
        let root = std::process::id();
        let spawned = std::thread::Builder::new()
            .name("inertial-sampler".into())
            .spawn(move || {
                let mut sampler = sampler.unwrap_or_default();
                let children = Sampler::children_of(root);
                let pids: Vec<u32> = std::iter::once(root)
                    .chain(children.iter().map(|(pid, _)| *pid))
                    .collect();
                let samples = sampler
                    .sample(&pids, gpu)
                    .into_iter()
                    .map(|sample| (sample.pid, sample))
                    .collect();
                let system = Sampler::system();
                later(0, move |core| {
                    if let Some(thread) = core.sampler_thread.take() {
                        let _ = thread.join();
                    }
                    core.sampler = Some(sampler);
                    core.children = children.iter().map(|(pid, _)| *pid).collect();
                    let metrics = Metrics {
                        net: core.net_rates(),
                        children,
                        samples,
                        system,
                    };
                    for job in std::mem::take(&mut core.sample_jobs) {
                        job(core, &metrics);
                    }
                });
            });
        match spawned {
            Ok(thread) => {
                self.sampler_thread = Some(thread);
                true
            }
            Err(_) => {
                self.sample_jobs.clear();
                false
            }
        }
    }
    fn net_rates(&mut self) -> HashMap<String, (u64, u64)> {
        let now = Instant::now();
        let totals = {
            let mut net = NET.lock().unwrap();
            net.retain(|id, _| self.model.tab(id).is_some());
            net.clone()
        };
        self.net_prev.retain(|id, _| totals.contains_key(id));
        totals
            .into_iter()
            .map(|(id, (rx, tx))| {
                let (old_rx, old_tx, at) = self
                    .net_prev
                    .insert(id.clone(), (rx, tx, now))
                    .unwrap_or((rx, tx, now));
                let secs = now.duration_since(at).as_secs_f64();
                let rate = |new: u64, old: u64| {
                    if secs > 0.0 {
                        (new.saturating_sub(old) as f64 / secs) as u64
                    } else {
                        0
                    }
                };
                (id, (rate(rx, old_rx), rate(tx, old_tx)))
            })
            .collect()
    }
    fn owners(&self) -> HashMap<u32, Vec<(String, String, SleepState)>> {
        let mut owners: HashMap<u32, Vec<_>> = HashMap::new();
        for tab in &self.model.state.tabs {
            if let Some(pid) = self.pids.get(&tab.id) {
                owners.entry(*pid).or_default().push((
                    tab.id.clone(),
                    tab.title.clone(),
                    tab.sleep,
                ));
            }
        }
        owners
    }
    fn policy(&self) -> Option<Policy> {
        let aggressiveness = match self.model.state.settings["sleepAggressiveness"].as_str() {
            Some("off") => return None,
            Some("relaxed") => 0.3,
            Some("aggressive") => 0.7,
            _ => 0.5,
        };
        Some(Policy {
            aggressiveness,
            ..Policy::default()
        })
    }
    fn sleep_tick(&mut self) {
        if self.closing {
            return;
        }
        if !sampling_needed(
            self.policy().is_some(),
            !self.taskmgr_subscribers.is_empty(),
        ) {
            self.sleep_delay = 15000;
            self.schedule_sleep();
            return;
        }
        let gpu = self.sleep_tick.sample_gpu();
        if !self.with_sample(
            gpu,
            Box::new(|core, metrics| {
                core.run_policy(metrics);
                let idle = core.idle_system.sample() && metrics.system.mem_load_pct < 80;
                core.sleep_delay = core.sleep_tick.delay_ms(Instant::now(), idle);
                core.schedule_sleep();
            }),
        ) {
            self.sleep_delay = 15000;
            self.schedule_sleep();
        }
    }
    fn schedule_sleep(&mut self) {
        self.sleep_generation += 1;
        let generation = self.sleep_generation;
        later(self.sleep_delay, move |core| {
            if !core.closing && generation == core.sleep_generation {
                core.sleep_tick();
            }
        });
    }
    fn run_policy(&mut self, metrics: &Metrics) {
        let Some(policy) = self.policy().filter(|_| !self.closing) else {
            return;
        };
        let s = &metrics.system;
        let battery_saver = match self.model.state.settings["batterySaverBehaviour"].as_str() {
            Some("always") => true,
            Some("never") => false,
            _ => s.battery_saver,
        };
        let system = System {
            on_battery: s.on_battery,
            battery_saver,
            battery_pct: s.battery_pct,
            mem_load_pct: s.mem_load_pct,
            avail_phys_bytes: s.avail_phys_bytes,
            total_phys_bytes: s.total_phys_bytes,
        };
        let mut snapshot = sleep_hooks::gather_signals(self, system);
        for tab in &mut snapshot.tabs {
            if tab.state != SleepState::Discarded {
                tab.renderer = self.pids.get(&tab.id).copied();
            }
            if let Some(sample) = self
                .pids
                .get(&tab.id)
                .and_then(|pid| metrics.samples.get(pid))
            {
                tab.cpu_pct = sample.cpu_pct;
                tab.private_bytes = sample.private_bytes;
                tab.gpu_bytes = sample.gpu_dedicated.saturating_add(sample.gpu_shared);
            }
            if let Some((rx, tx)) = metrics.net.get(&tab.id) {
                tab.net_bytes_per_sec = rx.saturating_add(*tx);
            }
        }
        let actions = policy.decide(&snapshot, &mut self.history);
        if self.history_dirty {
            self.history_dirty = false;
            self.save_history();
        }
        if actions.is_empty() {
            return;
        }
        for action in actions {
            let _ = sleep_hooks::apply(self, action);
        }
        let _ = self.sync();
        self.changed();
    }
    fn save_history(&self) {
        if !self.history_writable {
            return;
        }
        if let Ok(value) = serde_json::to_value(&self.history) {
            if let Err(error) =
                crate::model::atomic_json(&self.data.join("sleep-history.json"), &value)
            {
                eprintln!("save sleep history: {error}");
            }
        }
    }
    fn start_services(&mut self) {
        if self.ready || self.closing {
            return;
        }
        self.ready = true;
        if let Err(error) = self.model.load_settings(&self.data) {
            eprintln!("load settings: {error}");
        }
        if std::env::var_os("INERTIAL_AGENT").is_some_and(|value| value == "1") {
            self.model.state.agent_enabled = true;
        }
        match crate::model::load_json(&self.data.join("sleep-history.json")) {
            Ok(history) => {
                self.history = history.unwrap_or_default();
                self.history_writable = true;
            }
            Err(error) => eprintln!("load sleep history: {error}"),
        }
        if let Err(error) = platform::register_gpu_preference() {
            eprintln!("GPU preference: {error}");
        }
        self.power = platform::power();
        let directory = platform::mods_dir();
        self.mods_watcher = match std::fs::create_dir_all(&directory)
            .map_err(|error| error.to_string())
            .and_then(|_| {
                ModsWatcher::start(&directory, || {
                    later(0, |core| {
                        if !core.closing {
                            core.update_mods();
                        }
                    })
                })
            }) {
            Ok(watcher) => Some(watcher),
            Err(error) => {
                eprintln!("mods watcher: {error}");
                None
            }
        };
        self.update_mods();
        self.power_notifications = match self
            .window
            .as_ref()
            .ok_or_else(|| "window not ready".to_string())
            .and_then(|window| {
                platform::PowerNotifications::start(platform::native(window), || {
                    later(0, |core| core.refresh_power())
                })
            }) {
            Ok(listener) => Some(listener),
            Err(error) => {
                eprintln!("power notifications: {error}");
                None
            }
        };
        if self.power_notifications.is_none() {
            // shortcut: power changes poll every 30 seconds if window notifications are unavailable, remove fallback when notifications are guaranteed
            later(30000, |core| core.power_tick());
        }
        if let Err(error) = self.reconcile_agent() {
            eprintln!("agent pipe: {error}");
        }
        self.schedule_sleep();
        match host::visibility_watcher() {
            Ok(watcher) => self.visibility_watcher = Some(watcher),
            Err(error) => eprintln!("visibility notifications: {error}"),
        }
        self.update_window_visibility();
        match platform::watch_low_memory(|| later(0, |core| core.sleep_tick())) {
            Ok(watcher) => self.memory_watcher = Some(watcher),
            Err(error) => eprintln!("memory notifications: {error}"),
        }
        self.emit_extensions();
        self.emit_agent_status();
        self.changed();
    }
    fn reconcile_agent(&mut self) -> Result<(), String> {
        if !self.model.state.agent_enabled || self.closing {
            if self.pipe.is_some() {
                self.agent_generation += 1;
                self.pipe.take();
                if let Some(credentials) = self.credentials.take() {
                    credentials.remove();
                }
                let drained: Vec<_> = self.pending.drain().map(|(_, p)| p).collect();
                for pending in drained {
                    pending
                        .reply
                        .send(self, AgentResponse::failure("agent control is off"));
                }
            }
            self.emit_agent_status();
            return Ok(());
        }
        if self.ready && self.pipe.is_none() {
            self.agent_generation += 1;
            let generation = self.agent_generation;
            let credentials = self.credentials.insert(agent::Credentials::new()?);
            self.pipe = Some(agent::start(credentials, move |request, reply| {
                later(0, move |core| {
                    let cmd = request.cmd.clone();
                    let tab = request
                        .args
                        .get("tab")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let agent_reply = AgentReply::new(reply, cmd, tab, crate::model::now_ms());
                    if core.closing || generation != core.agent_generation {
                        agent_reply.send(core, AgentResponse::failure("agent control is off"));
                    } else {
                        core.agent_command(request, agent_reply);
                    }
                });
            })?);
            self.emit_agent_status();
        }
        Ok(())
    }
    fn stop_services(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.agent_generation += 1;
        self.pipe.take();
        if let Some(credentials) = self.credentials.take() {
            credentials.remove();
        }
        self.launch_pipe.take();
        self.mods_watcher.take();
        self.power_notifications.take();
        self.memory_watcher.take();
        self.visibility_watcher.take();
        if let Some(thread) = self.sampler_thread.take() {
            let _ = thread.join();
        }
        self.sample_jobs.clear();
        let drained: Vec<_> = self.pending.drain().map(|(_, p)| p).collect();
        for pending in drained {
            pending
                .reply
                .send(self, AgentResponse::failure("browser is closing"));
        }
    }
    fn close_all(&mut self) {
        if !self.closing {
            self.stop_services();
            if let Err(error) = self.model.save(&self.data) {
                eprintln!("save session: {error}");
            }
            self.save_history();
        }
        if self
            .view_hidden
            .remove("ui")
            .is_some_and(|(hidden, _)| hidden)
        {
            if let Some(host) = self
                .ui
                .as_ref()
                .and_then(|view| view.browser())
                .and_then(|browser| browser.host())
            {
                let message = serde_json::to_vec(&json!({
                    "id": 1,
                    "method": "Page.setWebLifecycleState",
                    "params": {"state": "active"}
                }))
                .unwrap();
                let _ = host.send_dev_tools_message(Some(&message));
                host.was_hidden(0);
            }
        }
        self.lifecycle.cancel_all_creations();
        let ids: Vec<_> = self.content.keys().cloned().collect();
        for id in ids {
            self.close_content(&id);
        }
        for (identifier, browser) in &self.browsers {
            if self.lifecycle.mark_closing(*identifier, "") {
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
            }
        }
    }
    fn open_external_urls(&mut self, urls: Vec<String>) {
        if self.closing {
            return;
        }
        if self.window.is_none() {
            self.model.open_launch_urls(&urls);
            return;
        }
        for url in urls {
            let _ = self.command(&json!({"cmd": "tab.new", "url": url}));
        }
        if let Some(window) = &self.window {
            platform::bring_to_front(platform::native(window));
            window.activate();
        }
    }
    fn wake_protected(&mut self, id: &str) -> bool {
        wake_if_protected(self, id)
    }
    fn update_address(&mut self, id: &str, url: String) -> bool {
        if pages::is_transient_url(&url) {
            return false;
        }
        self.error_tabs.remove(id);
        self.sleeping_placeholders.remove(id);
        if id == "glance" {
            if let Some(glance) = &mut self.model.state.glance {
                glance.url = url;
                return true;
            }
            return false;
        }
        let Some(tab) = self.model.tab_mut(id) else {
            return false;
        };
        tab.url = url.clone();
        if !self.model.agent_owned.contains(id) {
            self.model.record_visit(&url, "");
        }
        true
    }
    fn emit_downloads(&mut self) {
        self.downloads_emitted = Some(Instant::now());
        self.emit("downloads", &json!(self.model.downloads));
    }
    fn download_path(&self, id: &str) -> Result<(PathBuf, bool), String> {
        let download = self
            .model
            .downloads
            .iter()
            .find(|d| d.id == id)
            .ok_or("unknown download")?;
        Ok((PathBuf::from(&download.path), download.state == "complete"))
    }
    fn focus_split_tab(&mut self, id: &str) -> bool {
        if self.model.agent_owned.contains(id) {
            return false;
        }
        let in_split = self
            .model
            .state
            .split
            .as_ref()
            .is_some_and(|split| split.tab_ids.iter().any(|tab| tab == id));
        if !in_split || self.model.state.active_tab.as_deref() == Some(id) {
            return false;
        }
        self.model.activate(id).is_ok()
    }
    fn update_mods(&mut self) {
        let directory = platform::mods_dir();
        let _ = std::fs::create_dir_all(&directory);
        let mut mods = Vec::new();
        if let Ok(files) = std::fs::read_dir(directory) {
            for entry in files.flatten() {
                if entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("css"))
                {
                    if let Ok(css) = std::fs::read_to_string(entry.path()) {
                        let file = entry.file_name().to_string_lossy().into_owned();
                        let enabled = self
                            .model
                            .state
                            .settings
                            .get("mods")
                            .and_then(|mods| mods.get(&file))
                            .and_then(Value::as_bool)
                            .unwrap_or(true);
                        mods.push(json!({"file":file,"enabled":enabled,"css":css}));
                    }
                }
            }
        }
        mods.sort_by_key(|value| value["file"].as_str().unwrap_or("").to_owned());
        let mods = Value::Array(mods);
        if mods != self.mods {
            self.mods = mods;
            self.emit("mods", &self.mods);
        }
    }
    fn refresh_host_state(&mut self) {
        for (id, entry) in &self.content {
            if self
                .lifecycle
                .is_closing_browser(entry.browser.identifier())
            {
                continue;
            }
            if let (Some(tab), Some(host)) = (self.model.tab_mut(id), entry.browser.host()) {
                tab.muted = host.is_audio_muted() != 0;
                if host.has_dev_tools() != 0 {
                    self.model.devtools.insert(id.clone());
                } else {
                    self.model.devtools.remove(id);
                }
            }
        }
    }
    fn refresh_power(&mut self) {
        if self.closing {
            return;
        }
        let power = platform::power();
        if power != self.power {
            self.sleep_tick.changed(Instant::now());
            self.power = power;
            self.emit("power", &self.power);
            self.sleep_tick();
        }
    }
    fn power_tick(&mut self) {
        if self.closing || self.power_notifications.is_some() {
            return;
        }
        self.refresh_power();
        later(30000, |core| core.power_tick());
    }
    fn taskmgr_tick(&mut self, generation: u64) {
        if self.closing
            || self.taskmgr_subscribers.is_empty()
            || generation != self.taskmgr_generation
        {
            return;
        }
        self.emit_taskmgr();
        later(1000, move |core| core.taskmgr_tick(generation));
    }
    fn emit_taskmgr(&mut self) {
        if self.window_covered || self.taskmgr_subscribers.is_empty() {
            return;
        }
        self.with_sample(
            true,
            Box::new(|core, metrics| {
                if !core.taskmgr_subscribers.is_empty() && !core.closing {
                    let snapshot = core.task_snapshot(metrics);
                    core.emit("taskmgr", &snapshot);
                }
            }),
        );
    }
    fn task_snapshot(&self, metrics: &Metrics) -> Value {
        task_snapshot(
            std::process::id(),
            metrics,
            &self.owners(),
            self.pids.get("ui").copied(),
        )
    }
}

impl Core {
    fn cdp(
        &mut self,
        id: &str,
        method: &str,
        params: Value,
        pending: Option<Pending>,
    ) -> Result<(), String> {
        let Some(host) = self.browser(id).and_then(|browser| browser.host()) else {
            if let Some(pending) = pending {
                pending
                    .reply
                    .send(self, AgentResponse::failure("browser is not ready"));
            }
            return Err("browser is not ready".into());
        };
        let Some(entry) = self.content.get_mut(id) else {
            if let Some(pending) = pending {
                pending
                    .reply
                    .send(self, AgentResponse::failure("unknown tab"));
            }
            return Err("unknown tab".into());
        };
        if entry.registration.is_none() {
            let mut observer = DevTools::new();
            entry.registration = host.add_dev_tools_message_observer(Some(&mut observer));
        }
        let message_id = self.next_cdp;
        self.next_cdp = self.next_cdp.checked_add(1).unwrap_or(1);
        let message =
            serde_json::to_vec(&json!({"id":message_id,"method":method,"params":params})).unwrap();
        let timeout = pending.as_ref().map(|p| p.timeout_ms);
        if let Some(pending) = pending {
            self.pending.insert(message_id, pending);
        }
        if host.send_dev_tools_message(Some(&message)) == 0 {
            if let Some(pending) = self.pending.remove(&message_id) {
                pending
                    .reply
                    .send(self, AgentResponse::failure("DevTools rejected request"));
            }
            return Err("DevTools rejected request".into());
        }
        if let Some(timeout) = timeout {
            later(timeout.min(i64::MAX as u64) as i64, move |core| {
                if let Some(pending) = core.pending.remove(&message_id) {
                    pending
                        .reply
                        .send(core, AgentResponse::failure("DevTools request timed out"));
                }
            });
        }
        Ok(())
    }
    fn agent_command(&mut self, request: AgentRequest, reply: AgentReply) {
        let timeout = if request.cmd == "waitFor" {
            request
                .args
                .get("timeoutMs")
                .and_then(Value::as_u64)
                .unwrap_or(10000)
        } else {
            14000
        };
        let Some(deadline) = std::time::Instant::now().checked_add(Duration::from_millis(timeout))
        else {
            reply.send(self, AgentResponse::failure("timeoutMs is out of range"));
            return;
        };
        self.agent_dispatch(request, reply, deadline, self.agent_generation);
    }
    fn agent_dispatch(
        &mut self,
        request: AgentRequest,
        reply: AgentReply,
        deadline: std::time::Instant,
        generation: u64,
    ) {
        if self.closing || generation != self.agent_generation {
            reply.send(self, AgentResponse::failure("agent control is off"));
            return;
        }
        let mut retry = request.clone();
        let args = Value::Object(request.args);
        let mut reply_slot = Some(reply);
        let result = (|| -> Result<Option<Value>, String> {
            if !self.model.state.agent_enabled {
                return Err("agent control is off".into());
            }
            match request.cmd.as_str() {
                "tabs" => return Ok(Some(serde_json::to_value(&self.model.state.tabs).unwrap())),
                "bookmarks" => return Ok(Some(json!(self.model.state.bookmarks))),
                "history" => {
                    let text = args["query"].as_str().unwrap_or("");
                    let limit = args["limit"].as_u64().unwrap_or(50).min(1000) as usize;
                    return Ok(Some(json!(self.model.query_history(text, limit))));
                }
                "downloads" => return Ok(Some(json!(self.model.downloads))),
                "state" => return Ok(Some(serde_json::to_value(&self.model.state).unwrap())),
                "bridge" => {
                    let command = &args["command"];
                    if command["cmd"]
                        .as_str()
                        .is_none_or(|cmd| cmd.starts_with("internal."))
                    {
                        return Err("bridge needs a UI command object".into());
                    }
                    return Ok(Some(self.command(command)?));
                }
                "taskmgr" => {
                    let reply = reply_slot.take().unwrap();
                    self.with_sample(
                        true,
                        Box::new(move |core, metrics| {
                            let snap = core.task_snapshot(metrics);
                            reply.send(core, AgentResponse::success(snap));
                        }),
                    );
                    return Ok(None);
                }
                "quit" => {
                    later(50, |core| {
                        core.close_all();
                        if let Some(window) = core.window.clone() {
                            window.close();
                        }
                    });
                    return Ok(Some(json!({"quitting":true})));
                }
                "open" => {
                    let url = args["url"].as_str().ok_or("missing url")?;
                    let id = self.model.new_tab(url, crate::model::AGENTS, true);
                    if let Some(tab) = self.model.tab_mut(&id) {
                        tab.sleep = SleepState::Live;
                    }
                    self.ensure(&id)?;
                    self.changed();
                    return Ok(Some(json!({"tab":id})));
                }
                "close" if args["allAgent"] == true => {
                    let ids: Vec<_> = self.model.agent_owned.iter().cloned().collect();
                    for id in ids {
                        self.model.close_tab(&id)?;
                        self.close_content(&id);
                    }
                    self.changed();
                    return Ok(Some(json!({"closed":true})));
                }
                _ => {}
            }
            let id = args["tab"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| self.model.state.active_tab.clone())
                .ok_or("no active tab")?;
            retry.args.insert("tab".into(), json!(id));
            if let Some(reply) = reply_slot.take() {
                reply_slot = Some(reply.with_tab(id.clone()));
            }
            if self.model.tab(&id).is_none() {
                return Err("unknown tab".into());
            }
            if request.cmd == "close" {
                self.model.close_tab(&id)?;
                self.close_content(&id);
                self.sync()?;
                self.changed();
                return Ok(Some(json!({"closed":id})));
            }
            if self.sleeping_placeholders.remove(&id) {
                self.close_content(&id);
            }
            wake_for_agent(self, &id)?;
            if self.browser(&id).is_none() {
                if std::time::Instant::now() >= deadline {
                    return Err("browser creation timed out".into());
                }
                let reply = reply_slot.take().unwrap();
                later(30, move |core| {
                    core.agent_dispatch(retry, reply, deadline, generation)
                });
                return Ok(None);
            }
            if request.cmd == "goto" {
                self.command(&json!({"cmd":"nav.go","id":id,"url":args["url"]}))?;
                return Ok(Some(json!({"tab":id})));
            }
            let remaining = deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_millis()
                .min(u64::MAX as u128) as u64;
            let make_pending = |reply: AgentReply| Pending {
                reply,
                kind: request.cmd.clone(),
                tab: id.clone(),
                timeout_ms: if request.cmd == "waitFor" {
                    remaining.saturating_add(1000)
                } else {
                    remaining.clamp(1, 14000)
                },
                retry: if matches!(
                    request.cmd.as_str(),
                    "see" | "eval" | "click" | "type" | "scroll" | "waitFor"
                ) {
                    Some((retry, deadline, generation))
                } else {
                    None
                },
            };
            if request.cmd == "shot" {
                let pending = make_pending(reply_slot.take().unwrap());
                self.cdp(
                    &id,
                    "Page.captureScreenshot",
                    json!({"format":"png","captureBeyondViewport":false}),
                    Some(pending),
                )?;
                return Ok(None);
            }
            if request.cmd == "cdp" {
                let method = args["method"].as_str().ok_or("missing method")?;
                let params = args.get("params").cloned().unwrap_or(json!({}));
                let pending = make_pending(reply_slot.take().unwrap());
                self.cdp(&id, method, params, Some(pending))?;
                return Ok(None);
            }
            if request.cmd == "key" {
                let key = args["key"].as_str().ok_or("missing key")?;
                self.cdp(
                    &id,
                    "Input.dispatchKeyEvent",
                    agent_scripts::key_params(key, false),
                    None,
                )?;
                let pending = make_pending(reply_slot.take().unwrap());
                self.cdp(
                    &id,
                    "Input.dispatchKeyEvent",
                    agent_scripts::key_params(key, true),
                    Some(pending),
                )?;
                return Ok(None);
            }
            let js = match request.cmd.as_str() {
                "see" => agent_scripts::see(
                    args["maxChars"].as_u64().unwrap_or(6000).min(1_000_000) as usize,
                    args["interactive"].as_bool().unwrap_or(false),
                ),
                "eval" => args["js"].as_str().ok_or("missing js")?.to_owned(),
                "click" => agent_scripts::click(args["index"].as_u64().ok_or("missing index")?),
                "type" => agent_scripts::type_text(
                    args["index"].as_u64().ok_or("missing index")?,
                    args["text"].as_str().ok_or("missing text")?,
                ),
                "scroll" => agent_scripts::scroll(args["dy"].as_i64().ok_or("missing dy")?),
                "waitFor" => agent_scripts::wait_for(
                    args["selector"].as_str().ok_or("missing selector")?,
                    remaining,
                ),
                _ => return Err("unknown agent command".into()),
            };
            let pending = make_pending(reply_slot.take().unwrap());
            self.cdp(&id, "Runtime.evaluate", json!({"expression":js,"returnByValue":true,"awaitPromise":true,"userGesture":true}), Some(pending))?;
            Ok(None)
        })();
        match result {
            Ok(Some(value)) => {
                if let Some(reply) = reply_slot {
                    reply.send(self, AgentResponse::success(value));
                }
            }
            Err(error) => {
                if let Some(reply) = reply_slot {
                    reply.send(self, AgentResponse::failure(error));
                }
            }
            Ok(None) => {}
        }
    }
    fn focus_ui(&self) {
        if let Some(host) = self
            .ui
            .as_ref()
            .and_then(|v| v.browser())
            .and_then(|b| b.host())
        {
            host.set_focus(1);
        }
    }
    fn shortcut(&mut self, key: i32, modifiers: u32) {
        let ctrl = modifiers & PRIMARY != 0;
        let shift = modifiers & 2 != 0;
        let alt = modifiers & 8 != 0;
        let active = self.model.state.active_tab.clone().unwrap_or_default();
        if let Some(panel) = panel_shortcut(key, modifiers) {
            self.emit("openPanel", &json!({ "panel": panel }));
            return;
        }
        let command = match key {
            27 if shift => json!({"cmd":"tab.new","url":"inertial://taskmanager"}),
            70 if PAGE_KEYS && ctrl => {
                self.focus_ui();
                self.emit("find", &json!({}));
                return;
            }
            71 if PAGE_KEYS && ctrl => {
                self.emit("find", &json!({"next": true, "forward": !shift}));
                return;
            }
            80 if PAGE_KEYS && ctrl => json!({"cmd":"tab.print","id":active}),
            73 if PAGE_KEYS && ctrl && alt => json!({"cmd":"tab.devtools","id":active}),
            107 | 187 if PAGE_KEYS && ctrl => json!({"cmd":"tab.zoom","id":active,"dir":"in"}),
            109 | 189 if PAGE_KEYS && ctrl => json!({"cmd":"tab.zoom","id":active,"dir":"out"}),
            48 | 96 if PAGE_KEYS && ctrl => json!({"cmd":"tab.zoom","id":active,"dir":"reset"}),
            27 if self.model.state.glance.is_some() => json!({"cmd":"glance.close"}),
            221 if ctrl => json!({"cmd":"workspace.next"}),
            219 if ctrl => json!({"cmd":"workspace.prev"}),
            84 if ctrl && shift => {
                let _ = self.model.reopen();
                let _ = self.sync();
                self.changed();
                return;
            }
            84 if ctrl => json!({"cmd":"tab.new"}),
            87 if ctrl => json!({"cmd":"tab.close","id":active}),
            68 if ctrl => json!({"cmd":"bookmark.toggle","tabId":active}),
            76 if ctrl => {
                self.focus_ui();
                self.emit("focusUrl", &json!({}));
                return;
            }
            67 if ctrl && alt => json!({"cmd":"compact.toggle"}),
            83 if ctrl && alt => {
                let tabs: Vec<_> = self
                    .model
                    .state
                    .tabs
                    .iter()
                    .filter(|t| t.workspace == self.model.state.active_workspace)
                    .map(|t| t.id.clone())
                    .collect();
                if tabs.len() < 2 {
                    return;
                }
                let index = tabs.iter().position(|t| t == &active).unwrap_or(0);
                json!({"cmd":"split.open","tabIds":[active,tabs[(index + 1) % tabs.len()]],"layout":"row"})
            }
            9 if modifiers & 4 != 0 => {
                let tabs: Vec<_> = self
                    .model
                    .state
                    .tabs
                    .iter()
                    .filter(|t| t.workspace == self.model.state.active_workspace)
                    .map(|t| t.id.clone())
                    .collect();
                if tabs.is_empty() {
                    return;
                }
                let index = tabs.iter().position(|t| t == &active).unwrap_or(0);
                let index = if shift {
                    (index + tabs.len() - 1) % tabs.len()
                } else {
                    (index + 1) % tabs.len()
                };
                json!({"cmd":"tab.activate","id":tabs[index]})
            }
            49..=57 if ctrl => {
                let Some(workspace) = self
                    .model
                    .state
                    .workspaces
                    .iter()
                    .filter(|w| w.id != crate::model::AGENTS)
                    .nth((key - 49) as usize)
                else {
                    return;
                };
                json!({"cmd":"workspace.switch","id":workspace.id})
            }
            _ => return,
        };
        let _ = self.command(&command);
    }
}

impl SleepHost for Core {
    fn refresh_signals(&mut self) {
        self.refresh_host_state();
    }
    fn model(&self) -> &Model {
        &self.model
    }
    fn model_mut(&mut self) -> &mut Model {
        &mut self.model
    }
    fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<(), String> {
        if !hidden {
            self.restore_priority(id);
        }
        let media = self
            .browser(id)
            .is_some_and(|browser| self.media_running(id, &browser));
        let hidden = resources::hidden(
            !hidden,
            self.window_covered,
            media,
            self.model.agent_owned.contains(id),
        );
        if let Some(host) = self.browser(id).and_then(|b| b.host()) {
            host.was_hidden(hidden as i32);
            self.view_hidden.remove(id);
        }
        Ok(())
    }
    fn lifecycle(&mut self, id: &str, state: &str) -> Result<(), String> {
        self.cdp(
            id,
            "Page.setWebLifecycleState",
            json!({"state":state}),
            None,
        )
    }
    fn purge_memory(&mut self, id: &str) -> Result<(), String> {
        self.cdp(id, "HeapProfiler.collectGarbage", json!({}), None)
    }
    fn close_browser(&mut self, id: &str) -> Result<(), String> {
        let Some(browser) = self.browser(id) else {
            self.close_content(id);
            return Ok(());
        };
        if self
            .model
            .tab(id)
            .is_some_and(|tab| tab.sleep == SleepState::Frozen)
        {
            let _ = self.lifecycle(id, "active");
        }
        let message = self.next_cdp;
        self.scroll_captures
            .insert(message, (id.into(), browser.identifier()));
        if self
            .cdp(
                id,
                "Runtime.evaluate",
                json!({"expression":"[window.scrollX,window.scrollY]","returnByValue":true}),
                None,
            )
            .is_err()
        {
            self.scroll_captures.remove(&message);
            self.close_content(id);
        } else {
            later(1000, move |core| core.finish_discard(message, None));
        }
        Ok(())
    }
    fn create_browser(&mut self, id: &str) -> Result<(), String> {
        self.ensure(id)
    }
}

wrap_dev_tools_message_observer! {
    struct DevTools;
    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, id: i32, success: i32, result: Option<&[u8]>) {
            let result = result.and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok()).unwrap_or(Value::Null);
            later(0, move |core| {
                if core.scroll_captures.contains_key(&id) {
                    let scroll = (success != 0)
                        .then(|| serde_json::from_value(result["result"]["value"].clone()).ok())
                        .flatten();
                    core.finish_discard(id, scroll);
                    return;
                }
                if let Some(pending) = core.pending.remove(&id) {
                    if success == 0 && (no_execution_context(&result) || (pending.kind == "waitFor" && navigation_context_lost(&result))) {
                        if let Some((request, deadline, generation)) = pending.retry.as_ref() {
                            if std::time::Instant::now() < *deadline {
                                let request = request.clone(); let deadline = *deadline; let generation = *generation; let reply = pending.reply.clone();
                                later(50, move |core| core.agent_dispatch(request, reply, deadline, generation));
                                return;
                            }
                        }
                    }
                    let response = if success == 0 { AgentResponse::failure(result.to_string()) }
                    else if result.get("exceptionDetails").is_some() { AgentResponse::failure(result["exceptionDetails"].to_string()) }
                    else {
                        let value = match pending.kind.as_str() {
                            "shot" => json!({"tab":pending.tab,"data":result["data"]}),
                            "cdp" | "key" => result,
                            _ => result["result"].get("value").cloned().unwrap_or(Value::Null),
                        };
                        AgentResponse::success(value)
                    };
                    pending.reply.send(core, response);
                }
            });
        }
    }
}

type PickerCallback = Arc<Mutex<Option<Arc<Mutex<dyn BrowserSideCallback>>>>>;

wrap_run_file_dialog_callback! {
    struct FolderPicker { callback: PickerCallback }
    impl RunFileDialogCallback {
        fn on_file_dialog_dismissed(&self, file_paths: Option<&mut CefStringList>) {
            let selected = file_paths
                .and_then(|paths| paths.clone().into_iter().next())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty());
            let Some(callback) = self.callback.lock().unwrap().take() else {
                return;
            };
            later(0, move |core| {
                let Some(path) = selected else {
                    callback
                        .lock()
                        .unwrap()
                        .success_str(&json!({"canceled": true}).to_string());
                    return;
                };
                match extensions::add_unpacked(&core.data, Path::new(&path)) {
                    Ok(entry) => {
                        let list = core.emit_extensions();
                        let reply = json!({
                            "ok": true,
                            "restartRequired": true,
                            "extension": entry,
                            "extensions": list,
                        });
                        callback.lock().unwrap().success_str(&reply.to_string());
                    }
                    Err(error) => callback.lock().unwrap().failure(400, &error),
                }
            });
        }
    }
}

fn log_line(data: &Path, line: &str) {
    use std::io::Write;
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("inertial.log"))
        .and_then(|mut log| writeln!(log, "{line}"));
}

const BRIDGE_HOOKS: &str = "(()=>{if(typeof window.cefQuery!=='function'||window.inertial)return;const l=new Map();window.inertial={send(m){return new Promise((res,rej)=>{window.cefQuery({request:JSON.stringify(m),onSuccess:t=>res(t?JSON.parse(t):null),onFailure:(c,e)=>rej(new Error(e||String(c)))})}).catch(e=>{console.warn('inertial',m&&m.cmd,e.message);return null})},on(e,h){if(typeof h!=='function')return()=>{};if(!l.has(e))l.set(e,new Set());l.get(e).add(h);return()=>l.get(e).delete(h)}};window.__inertialEmit=(e,d)=>{for(const h of l.get(e)||[]){try{h(d)}catch(err){console.error(err)}}};window.inertial.on('focusUrl',()=>document.getElementById('url-bar-btn')?.click())})()";

fn no_execution_context(result: &Value) -> bool {
    result["message"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase()
        .contains("cannot find default execution context")
}
fn navigation_context_lost(result: &Value) -> bool {
    let message = result["message"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    message.contains("execution context was destroyed")
        || message.contains("cannot find context with specified id")
        || message.contains("inspected target navigated")
}

const PAGE_HOOKS: &str = "(()=>{const q=m=>window.cefQuery&&window.cefQuery({request:JSON.stringify(m),onSuccess:()=>{},onFailure:()=>{}});let a=false,f=false;const ms=new Set(),cs=new Set(),seen=new WeakSet(),df=new Set(),cm=new WeakMap();document.addEventListener('click',e=>{const l=e.target.closest&&e.target.closest('a[href]');if(e.altKey&&l){e.preventDefault();e.stopImmediatePropagation();q({cmd:'internal.altclick',url:l.href})}},true);const playing=m=>!m.paused&&!m.ended&&!m.muted&&m.volume>0;const s=()=>{for(const m of [...ms])if(!playing(m))ms.delete(m);for(const c of [...cs])if(c.state!=='running')cs.delete(c);const p=ms.size>0||cs.size>0||[...document.querySelectorAll('audio,video')].some(playing);if(p!==a){a=p;q({cmd:'internal.audible',on:p})}};const wm=m=>{if(!m||seen.has(m))return;seen.add(m);const u=()=>{if(playing(m))ms.add(m);else ms.delete(m);s()};for(const t of ['play','playing','pause','ended','volumechange','emptied'])m.addEventListener(t,u);u()};for(const t of ['play','playing','pause','ended','volumechange','emptied'])document.addEventListener(t,e=>{if(e.target&&typeof e.target.paused==='boolean')wm(e.target);s()},true);if(typeof HTMLMediaElement==='function'&&HTMLMediaElement.prototype){const op=HTMLMediaElement.prototype.play;if(typeof op==='function'){HTMLMediaElement.prototype.play=function(){wm(this);const r=op.apply(this,arguments);if(r&&typeof r.then==='function')r.then(()=>wm(this),()=>s());else s();return r}}}const wc=c=>{if(!c||seen.has(c))return;seen.add(c);const u=()=>{if(c.state==='running')cs.add(c);else cs.delete(c);s()};if(typeof c.addEventListener==='function')c.addEventListener('statechange',u);u()};for(const k of ['AudioContext','webkitAudioContext']){const C=window[k];if(typeof C==='function'){let W=cm.get(C);if(!W){W=new Proxy(C,{construct(t,args,nt){const c=Reflect.construct(t,args,nt);wc(c);return c}});cm.set(C,W)}try{window[k]=W}catch(_){}}}const AC=window.AudioContext||window.webkitAudioContext;if(AC&&AC.prototype&&typeof AC.prototype.resume==='function'){const or=AC.prototype.resume;AC.prototype.resume=function(){wc(this);const r=or.apply(this,arguments);if(r&&typeof r.then==='function')r.then(()=>wc(this),()=>s());return r}}const sf=()=>{const on=df.size>0;if(on!==f){f=on;q({cmd:'internal.form',on})}};document.addEventListener('input',e=>{if(e.isTrusted){df.add(e.target&&e.target.form?e.target.form:document);sf()}},true);document.addEventListener('reset',e=>{if(!e.defaultPrevented){df.delete(e.target);sf()}},false)})()";

fn now_secs() -> u64 {
    crate::model::now_ms() / 1000
}

fn task_snapshot(
    root: u32,
    metrics: &Metrics,
    owners: &HashMap<u32, Vec<(String, String, SleepState)>>,
    ui: Option<u32>,
) -> Value {
    let fields = [
        "cpu",
        "workingSet",
        "privateBytes",
        "gpuDedicated",
        "gpuShared",
        "gpuEngine",
        "ioRead",
        "ioWrite",
        "netRx",
        "netTx",
    ];
    let mut totals = [0.0f64; 10];
    let mut rows = Vec::new();
    let processes = std::iter::once((root, "")).chain(
        metrics
            .children
            .iter()
            .map(|(pid, cmd)| (*pid, cmd.as_str())),
    );
    for (pid, cmd) in processes {
        let sample = metrics.samples.get(&pid).cloned().unwrap_or_default();
        let tabs = owners.get(&pid).filter(|tabs| !tabs.is_empty());
        let kind = match (pid == root, Some(pid) == ui, kind_of(cmd)) {
            (true, _, _) => "browser",
            (_, true, _) => "ui",
            (_, _, "browser") => "utility",
            (_, _, kind) => kind,
        };
        let name = match kind {
            "browser" => "Inertial".to_string(),
            "ui" => "Inertial UI".into(),
            "gpu" => "GPU process".into(),
            "network" => "Network service".into(),
            "extension" => "Extension".into(),
            "tab" => tabs
                .map(|tabs| {
                    tabs.iter()
                        .map(|t| t.1.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Renderer".into()),
            _ => "Utility".into(),
        };
        let mut row = json!({
            "pid": pid, "name": name, "kind": kind,
            "cpu": sample.cpu_pct, "workingSet": sample.working_set, "privateBytes": sample.private_bytes,
            "gpuDedicated": sample.gpu_dedicated, "gpuShared": sample.gpu_shared, "gpuEngine": sample.gpu_engine_pct,
            "ioRead": sample.io_read_bps, "ioWrite": sample.io_write_bps, "uptimeSec": sample.uptime_secs,
        });
        if let (Some(tabs), "tab") = (tabs, kind) {
            let (rx, tx) = tabs
                .iter()
                .filter_map(|t| metrics.net.get(&t.0))
                .fold((0u64, 0u64), |(a, b), (rx, tx)| {
                    (a.saturating_add(*rx), b.saturating_add(*tx))
                });
            row["tabId"] = json!(tabs[0].0);
            row["tabIds"] = json!(tabs.iter().map(|t| &t.0).collect::<Vec<_>>());
            row["sleep"] = json!(tabs[0].2);
            row["netRx"] = json!(rx);
            row["netTx"] = json!(tx);
        }
        for (total, field) in totals.iter_mut().zip(fields) {
            *total += row[field].as_f64().unwrap_or(0.0);
        }
        rows.push(row);
    }
    let totals: serde_json::Map<_, _> = fields
        .iter()
        .zip(totals)
        .map(|(field, total)| (field.to_string(), json!(total)))
        .collect();
    json!({"rows": rows, "totals": totals})
}

fn number(value: &Value, key: &str, default: i32) -> i32 {
    value[key]
        .as_f64()
        .filter(|n| n.is_finite())
        .map(|n| n.clamp(-32000.0, 32000.0) as i32)
        .unwrap_or(default)
}

fn parse_rect(value: &Value) -> Option<Rect> {
    let x = value.get("x")?.as_f64().filter(|n| n.is_finite())?;
    let y = value.get("y")?.as_f64().filter(|n| n.is_finite())?;
    let width = value.get("width")?.as_f64().filter(|n| n.is_finite())?;
    let height = value.get("height")?.as_f64().filter(|n| n.is_finite())?;
    let width = width.clamp(-32000.0, 32000.0) as i32;
    let height = height.clamp(-32000.0, 32000.0) as i32;
    (width > 0 && height > 0).then(|| Rect {
        x: x.clamp(-32000.0, 32000.0) as i32,
        y: y.clamp(-32000.0, 32000.0) as i32,
        width,
        height,
    })
}

fn resolve_pane_bounds(
    id: &str,
    index: Option<usize>,
    fallback: &[Rect],
    reported: &HashMap<String, Rect>,
    overlay_open: bool,
    glance_open: bool,
) -> Option<Rect> {
    if overlay_open || glance_open {
        return None;
    }
    let index = index?;
    if fallback.len() > 1 {
        if let Some(rect) = reported.get(id) {
            return Some(rect.clone());
        }
    }
    fallback.get(index).cloned()
}

fn resolve_glance_bounds(
    content_rect: &Rect,
    reported: Option<&Rect>,
    overlay_open: bool,
    glance_open: bool,
) -> Option<Rect> {
    if !glance_open || overlay_open {
        return None;
    }
    if let Some(rect) = reported {
        return Some(rect.clone());
    }
    let inset = 36.min(content_rect.width / 8).min(content_rect.height / 8);
    let header = 38;
    Some(Rect {
        x: content_rect.x + inset,
        y: content_rect.y + inset + header,
        width: (content_rect.width - inset * 2).max(1),
        height: (content_rect.height - inset * 2 - header).max(1),
    })
}

fn close_child(browser: &Browser) {
    host::detach_child(browser);
    if let Some(host) = browser.host() {
        host.close_browser(1);
    }
}

fn split_rects(rect: &Rect, count: usize, layout: &str, ratios: &[f64]) -> Vec<Rect> {
    if count == 0 {
        return Vec::new();
    }
    let mut result = Vec::new();
    let weights: Vec<_> = (0..count)
        .map(|i| {
            ratios
                .get(i)
                .copied()
                .filter(|n| n.is_finite() && *n > 0.0)
                .unwrap_or(1.0)
        })
        .collect();
    let total: f64 = weights.iter().sum();
    if layout == "grid" {
        if count == 1 {
            return vec![rect.clone()];
        }
        let columns = if count == 3 {
            weights[0] / (weights[0] + weights[1])
        } else {
            (weights[0] + weights.get(2).copied().unwrap_or(0.0)) / total
        };
        let rows = if count > 2 {
            (weights[0] + weights[1]) / total
        } else {
            1.0
        };
        let left = (rect.width as f64 * columns.clamp(0.18, 0.82)).round() as i32;
        let top = if count > 2 {
            (rect.height as f64 * rows.clamp(0.18, 0.82)).round() as i32
        } else {
            rect.height
        };
        return (0..count)
            .map(|i| {
                let lower = i >= 2;
                let full = count == 3 && i == 2;
                let right = i % 2 != 0;
                Rect {
                    x: rect.x + if right { left } else { 0 },
                    y: rect.y + if lower { top } else { 0 },
                    width: if full {
                        rect.width
                    } else if right {
                        rect.width - left
                    } else {
                        left
                    },
                    height: if lower { rect.height - top } else { top },
                }
            })
            .collect();
    }
    let mut offset = 0;
    let mut cumulative = 0.0;
    for (i, weight) in weights.iter().enumerate() {
        let extent = if layout == "column" {
            rect.height
        } else {
            rect.width
        };
        cumulative += weight;
        let end = if i == count - 1 {
            extent
        } else {
            (extent as f64 * cumulative / total).round() as i32
        };
        let size = end - offset;
        result.push(if layout == "column" {
            Rect {
                x: rect.x,
                y: rect.y + offset,
                width: rect.width,
                height: size,
            }
        } else {
            Rect {
                x: rect.x + offset,
                y: rect.y,
                width: size,
                height: rect.height,
            }
        });
        offset = end;
    }
    result
}

wrap_app! {
    struct InertialApp { renderer: RenderProcessHandler, extensions: Arc<Mutex<Vec<String>>> }
    impl App {
        fn on_before_command_line_processing(&self, process: Option<&CefString>, command: Option<&mut CommandLine>) {
            if let Some(command) = command {
                if process.map(CefString::to_string).unwrap_or_default().is_empty() {
                    for switch in BLOCKED_SWITCHES {
                        command.remove_switch(Some(&CefString::from(*switch)));
                    }
                }
                // shortcut: CEF 158 actor UI dereferences missing tab metadata, remove GlicActorUi after the upstream child-browser fix
                command.append_switch_with_value(Some(&CefString::from("disable-features")), Some(&CefString::from("Translate,MediaRouter,OptimizationHints,InterestFeedContentSuggestions,CalculateNativeWinOcclusion,GlicActorUi,SpareRendererForSitePerProcess,BackForwardCache,UseEcoQoSForBackgroundProcess,Prerender2,NoStatePrefetch")));
                command.append_switch(Some(&CefString::from("disable-background-networking")));
                command.append_switch_with_value(Some(&CefString::from("enable-features")), Some(&CefString::from("IntensiveWakeUpThrottling")));
                command.append_switch(Some(&CefString::from("process-per-site")));
                // shortcut: on macOS cookies use Chromium's fixed mock-keychain key so ad-hoc signed builds stop asking for Keychain access, remove once builds are Developer ID signed
                #[cfg(target_os = "macos")]
                command.append_switch(Some(&CefString::from("use-mock-keychain")));
                let extensions = self.extensions.lock().unwrap();
                if !extensions.is_empty() { command.append_switch_with_value(Some(&CefString::from("load-extension")), Some(&CefString::from(extensions.join(",").as_str()))); }
            }
        }
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(registrar) = registrar { #[allow(clippy::unnecessary_cast)] let options = (SchemeOptions::STANDARD.get_raw() | SchemeOptions::DISPLAY_ISOLATED.get_raw() | SchemeOptions::SECURE.get_raw() | SchemeOptions::CORS_ENABLED.get_raw() | SchemeOptions::FETCH_ENABLED.get_raw()) as i32; registrar.add_custom_scheme(Some(&CefString::from("inertial")), options); }
        }
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> { Some(BrowserProcess::new()) }
        fn render_process_handler(&self) -> Option<RenderProcessHandler> { Some(self.renderer.clone()) }
    }
}

wrap_render_process_handler! {
    struct Renderer { router: Arc<RendererSideRouter> }
    impl RenderProcessHandler {
        fn on_context_created(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, context: Option<&mut V8Context>) {
            self.router.on_context_created(browser.cloned(), frame.as_deref().cloned(), context.cloned());
            if let Some(frame) = frame {
                if frame.is_main() != 0 {
                    if let Some(mut message) = process_message_create(Some(&CefString::from("inertial.pid"))) {
                        if let Some(args) = message.argument_list() { args.set_int(0, std::process::id() as i32); }
                        frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
                    }
                }
                let url = CefString::from(&frame.url()).to_string();
                if frame.is_main() != 0 && scheme::is_trusted_url(&url) {
                    frame.execute_java_script(Some(&CefString::from(BRIDGE_HOOKS)), None, 0);
                } else if !url.starts_with("inertial://") {
                    frame.execute_java_script(Some(&CefString::from(PAGE_HOOKS)), None, 0);
                }
            }
        }
        fn on_context_released(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, context: Option<&mut V8Context>) {
            if let Some(frame) = frame.as_deref() {
                if let Some(mut message) = process_message_create(Some(&CefString::from("inertial.frame.closed"))) {
                    frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
                }
            }
            self.router.on_context_released(browser.cloned(), frame.cloned(), context.cloned());
        }
        fn on_process_message_received(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, process: ProcessId, message: Option<&mut ProcessMessage>) -> i32 { self.router.on_process_message_received(browser.cloned(), frame.cloned(), Some(process), message.cloned()) as i32 }
    }
}

wrap_browser_process_handler! {
    struct BrowserProcess;
    impl BrowserProcessHandler {
        fn default_client(&self) -> Option<Client> { Some(BrowserClient::new("external".into(), 0)) }
        fn on_context_initialized(&self) {
            scheme::register();
            router().add_handler(Arc::new(Bridge), false);
            CORE.with(|cell| { if let Some(core) = cell.borrow_mut().as_mut() { core.lifecycle.ui_pending = true; } });
            let mut client = BrowserClient::new("ui".into(), 0);
            let mut delegate = ContentDelegate::new();
            let Some(view) = browser_view_create(Some(&mut client), Some(&CefString::from("inertial://ui/index.html")), Some(&BrowserSettings::default()), None, None, Some(&mut delegate)) else {
                CORE.with(|cell| { if let Some(core) = cell.borrow_mut().as_mut() { core.lifecycle.ui_pending = false; } });
                quit_message_loop(); return;
            };
            CORE.with(|cell| { if let Some(core) = cell.borrow_mut().as_mut() { core.ui = Some(view.clone()); } });
            let mut delegate = MainWindow::new(view);
            if window_create_top_level(Some(&mut delegate)).is_none() {
                later(0, |core| {
                    core.lifecycle.ui_pending = false;
                    core.ui = None;
                    core.close_all();
                    if core.lifecycle.can_quit() { quit_message_loop(); }
                });
            }
        }
    }
}

wrap_browser_view_delegate! {
    struct ContentDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
        fn delegate_for_popup_browser_view(&self, _view: Option<&mut BrowserView>, _settings: Option<&BrowserSettings>, _client: Option<&mut Client>, is_devtools: i32) -> Option<BrowserViewDelegate> {
            (is_devtools == 0 && cfg!(target_os = "macos")).then(ContentDelegate::new)
        }
        fn on_popup_browser_view_created(&self, view: Option<&mut BrowserView>, popup: Option<&mut BrowserView>, is_devtools: i32) -> i32 {
            if is_devtools != 0 || !cfg!(target_os = "macos") { return 0; }
            let (Some(view), Some(popup)) = (view, popup) else { return 0; };
            let Some(window) = View::from(&*view).window() else { return 0; };
            let mut child = View::from(&*popup);
            child.set_visible(0);
            window.add_child_view(Some(&mut child));
            1
        }
    }
}

wrap_window_delegate! {
    struct MainWindow { ui: BrowserView }
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size { Size { width: 1280, height: 820 } }
        fn on_layout_changed(&self, _view: Option<&mut View>, _bounds: Option<&Rect>) { host::relayout(); }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            if let Some(window) = window {
                window.set_title(Some(&CefString::from("Inertial")));
                window.set_to_fill_layout();
                let mut view = View::from(&self.ui);
                window.add_child_view(Some(&mut view));
                window.show();
                let window = window.clone();
                later(0, move |core| { log_line(&core.data, &format!("boot window {}", platform::process_age_ms())); core.window = Some(window); let _ = core.sync(); core.changed(); });
            }
        }
        fn on_window_bounds_changed(&self, window: Option<&mut Window>, _bounds: Option<&Rect>) {
            if let Some(window) = window {
                let bounds = window.bounds();
                later(0, move |core| {
                    if !core.ready { core.rect.width = (bounds.width - core.rect.x).max(1); core.rect.height = (bounds.height - core.rect.y).max(1); let _ = core.sync(); }
                });
            }
        }
        fn on_window_closing(&self, _window: Option<&mut Window>) {
            later(0, |core| core.close_all());
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            later(0, |core| { core.close_all(); core.window = None; if core.lifecycle.can_quit() { quit_message_loop(); } });
        }
        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            let next_browser = CORE.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return None;
                };
                let core = guard.as_mut()?;
                if core.closing {
                    return None;
                }
                if let Some(browser) = core.begin_window_close() {
                    Some(browser)
                } else {
                    core.close_all();
                    None
                }
            });
            if let Some(browser) = next_browser {
                if let Some(host) = browser.host() {
                    host.close_browser(0);
                }
                return 0;
            }
            self.ui.browser().and_then(|b| b.host()).map(|h| h.try_close_browser()).unwrap_or(1)
        }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_client! {
    struct BrowserClient { id: String, generation: u64 }
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(LifeSpan::new(self.id.clone(), self.generation)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Loading::new(self.id.clone())) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Display::new(self.id.clone())) }
        fn focus_handler(&self) -> Option<FocusHandler> {
            (self.id != "ui" && self.id != "external")
                .then(|| Focus::new(self.id.clone()))
        }
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            (self.id != "ui" && self.id != "external" && self.id != "glance").then(JsDialog::new)
        }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { (self.id != "external").then(|| Keyboard::new(self.id.clone())) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Navigation::new(self.id.clone())) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(Downloads::new(self.id.clone())) }
        fn find_handler(&self) -> Option<FindHandler> { Some(Finder::new(self.id.clone())) }
        fn on_process_message_received(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, process: ProcessId, message: Option<&mut ProcessMessage>) -> i32 {
            if message.as_ref().is_some_and(|message| CefString::from(&message.name()).to_string() == "inertial.frame.closed") {
                let identifier = browser.as_deref().map(|browser| browser.identifier());
                let source = frame.as_deref().map(|frame| CefString::from(&frame.identifier()).to_string());
                let id = self.id.clone();
                later(0, move |core| {
                    if let (Some(identifier), Some(source)) = (identifier, source) {
                        core.clear_taskmgr_subscribers(identifier, Some(&source));
                        if core.current_browser(&id, Some(identifier)) {
                            core.clear_frame_signals(&id, identifier, Some(&source));
                            core.changed();
                        }
                    }
                });
                return 1;
            }
            if let Some(pid) = message.as_ref().filter(|m| CefString::from(&m.name()).to_string() == "inertial.pid").map(|m| m.argument_list().map(|a| a.int(0) as u32).unwrap_or(0)) {
                let id = self.id.clone();
                let identifier = browser.as_deref().map(|browser| browser.identifier());
                later(0, move |core| {
                    let valid = if id == "ui" {
                        core.ui.as_ref().and_then(|view| view.browser()).is_some_and(|browser| Some(browser.identifier()) == identifier)
                    } else {
                        core.current_browser(&id, identifier)
                    };
                    if valid { if core.pids.get(&id) != Some(&pid) { core.restore_priority(&id); } core.pids.insert(id, pid); core.reconcile_priorities(); }
                });
                return 1;
            }
            router().on_process_message_received(browser.cloned(), frame.cloned(), process, message.cloned()) as i32
        }
    }
}

wrap_resource_request_handler! {
    struct NetCounter { id: String }
    impl ResourceRequestHandler {
        fn on_before_resource_load(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _request: Option<&mut Request>, _callback: Option<&mut Callback>) -> ReturnValue { ReturnValue::CONTINUE }
        fn on_resource_load_complete(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, _response: Option<&mut Response>, _status: UrlrequestStatus, received: i64) {
            let mut sent = 0u64;
            if let Some(data) = request.and_then(|r| r.post_data()) {
                let mut elements = Vec::new();
                data.elements(Some(&mut elements));
                sent = elements.iter().flatten().map(|e| e.bytes_count() as u64).sum();
            }
            let mut net = NET.lock().unwrap();
            let entry = net.entry(self.id.clone()).or_default();
            entry.0 = entry.0.saturating_add(received.max(0) as u64);
            entry.1 = entry.1.saturating_add(sent);
        }
    }
}

wrap_download_handler! {
    struct Downloads { id: String }
    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>) -> i32 { (self.id != "ui") as i32 }
        fn on_before_download(&self, browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, name: Option<&CefString>, callback: Option<&mut BeforeDownloadCallback>) -> i32 {
            if let Some(item) = item { track_download(&self.id, browser, item); }
            let (Some(callback), Some(name)) = (callback, name) else { return 0; };
            let dir = platform::downloads_dir();
            if std::fs::create_dir_all(&dir).is_err() { return 0; }
            let path = download_target(&dir, &name.to_string());
            callback.cont(Some(&CefString::from(path.to_string_lossy().as_ref())), 0);
            1
        }
        fn on_download_updated(&self, browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, callback: Option<&mut DownloadItemCallback>) {
            if let Some(item) = item {
                let key = item.id();
                DOWNLOAD_CALLBACKS.with(|callbacks| {
                    let mut callbacks = callbacks.borrow_mut();
                    match callback {
                        Some(callback) if item.is_in_progress() != 0 => { callbacks.insert(key, callback.clone()); }
                        _ => { callbacks.remove(&key); }
                    }
                });
                track_download(&self.id, browser, item);
            }
        }
    }
}

fn download_target(dir: &Path, suggested: &str) -> PathBuf {
    let name = Path::new(suggested)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
        .unwrap_or("download");
    let base = Path::new(name);
    let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let extension = base
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    let mut candidate = dir.join(name);
    let mut n = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({n}){extension}"));
        n += 1;
    }
    candidate
}

fn track_download(id: &str, browser: Option<&mut Browser>, item: &DownloadItem) {
    let id = id.to_owned();
    let identifier = browser.map(|browser| browser.identifier());
    let download = item.id();
    let active = item.is_in_progress() != 0;
    let path = CefString::from(&item.full_path()).to_string();
    let name = Path::new(&path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| CefString::from(&item.suggested_file_name()).to_string());
    let entry = crate::model::Download {
        id: String::new(),
        url: CefString::from(&item.url()).to_string(),
        path,
        name,
        received: item.received_bytes(),
        total: item.total_bytes(),
        state: if item.is_complete() != 0 {
            "complete"
        } else if item.is_canceled() != 0 {
            "canceled"
        } else if item.is_interrupted() != 0 {
            "interrupted"
        } else {
            "progress"
        }
        .into(),
        time: crate::model::now_ms(),
    };
    later(0, move |core| {
        let ours = core
            .download_ids
            .entry(download)
            .or_insert_with(|| crate::model::id("download"))
            .clone();
        let time = core
            .model
            .downloads
            .iter()
            .find(|d| d.id == ours)
            .map_or(entry.time, |d| d.time);
        let changed = core.model.upsert_download(crate::model::Download {
            id: ours,
            time,
            ..entry
        });
        if changed {
            core.emit_downloads();
            core.changed();
        } else if core
            .downloads_emitted
            .is_none_or(|at| at.elapsed() >= Duration::from_millis(250))
        {
            core.emit_downloads();
        }
        if !core.current_browser(&id, identifier) || core.model.tab(&id).is_none() {
            return;
        }
        let downloads = core.downloads.entry(id.clone()).or_default();
        if active {
            downloads.insert(download);
        } else {
            downloads.remove(&download);
        }
        if downloads.is_empty() {
            core.downloads.remove(&id);
            core.model.downloading.remove(&id);
        } else {
            core.model.downloading.insert(id.clone());
            if core.wake_protected(&id) {
                core.changed();
            }
        }
    });
}

wrap_life_span_handler! {
    struct LifeSpan { id: String, generation: u64 }
    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser.cloned() else { return; };
            let id = self.id.clone();
            let generation = self.generation;
            later(0, move |core| {
                let identifier = browser.identifier();
                core.browsers.insert(identifier, browser.clone());
                let exists = (id == "glance" && core.model.state.glance.is_some())
                    || (id != "glance" && core.model.tab(&id).is_some());
                match core
                    .lifecycle
                    .on_after_created(&id, generation, identifier, core.closing, exists)
                {
                    CreatedAction::Attach { pending_url } => {
                        if let (Some(url), Some(frame)) = (pending_url, browser.main_frame()) {
                            if CefString::from(&frame.url()).to_string() != url {
                                frame.load_url(Some(&CefString::from(url.as_str())));
                            }
                        }
                        core.popups.retain(|_, (tab, _)| tab != &id);
                        let restore_scroll = core.model.tab(&id).map(|tab| tab.scroll).filter(|scroll| *scroll != [0.0; 2]);
                        core.content.insert(id, Content { browser, registration: None, restore_scroll });
                        let _ = core.sync();
                        core.changed();
                    }
                    CreatedAction::CloseChild => close_child(&browser),
                    CreatedAction::CloseHost => {
                        if let Some(host) = browser.host() {
                            host.close_browser(1);
                        }
                    }
                    CreatedAction::Ignore => {}
                }
            });
        }
        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            if self.id != "ui" && self.id != "external" {
                if let Some(browser) = browser.as_deref() {
                    host::detach_child(browser);
                    let identifier = browser.identifier();
                    let id = self.id.clone();
                    let advance = CORE.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(core) = guard.as_mut() {
                                core.confirm_browser_close(&id, identifier);
                                return Some(core.on_window_close_confirmed(identifier));
                            }
                        }
                        None
                    });
                    match advance {
                        Some(true) => {
                            later(0, |core| {
                                if let Some(next) = core.advance_window_close() {
                                    if let Some(host) = next.host() {
                                        host.close_browser(0);
                                    }
                                }
                            });
                        }
                        Some(false) => {}
                        None => {
                            later(0, move |core| {
                                core.confirm_browser_close(&id, identifier);
                                if core.on_window_close_confirmed(identifier) {
                                    if let Some(next) = core.advance_window_close() {
                                        if let Some(host) = next.host() {
                                            host.close_browser(0);
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
            }
            if self.id != "ui" && self.id != "external" { host::DO_CLOSE } else { 0 }
        }
        fn on_before_close(&self, browser: Option<&mut Browser>) {
            router().on_before_close(browser.as_deref().cloned());
            let id = self.id.clone();
            let Some(identifier) = browser.map(|b| b.identifier()) else { return; };
            later(0, move |core| {
                core.browsers.remove(&identifier);
                let aborted: Vec<_> = core.popups.keys().filter(|(opener, _)| *opener == identifier).copied().collect();
                for key in aborted {
                    if let Some((tab, generation)) = core.popups.remove(&key) {
                        core.lifecycle.abort_create(&tab, generation);
                        let _ = core.model.close_tab(&tab);
                    }
                }
                core.page_signals.retain(|(browser, _, _)| *browser != identifier);
                core.clear_taskmgr_subscribers(identifier, None);
                let confirmed_close = core.confirmed_tab_closes.remove(&identifier)
                    | core.pending_tab_closes.remove(&id);
                let tab_wants_live = !confirmed_close
                    && core
                        .model
                        .tab(&id)
                        .is_some_and(|tab| tab.sleep != SleepState::Discarded);
                let closed = core.lifecycle.on_before_close(
                    &id,
                    identifier,
                    core.closing || core.window_close_pending,
                    tab_wants_live,
                );
                if closed.removed_active {
                    core.restore_priority(&id);
                    core.view_hidden.remove(&id);
                    core.content.remove(&id);
                    core.pids.remove(&id);
                    core.downloads.remove(&id);
                    core.sleeping_placeholders.remove(&id);
                    core.error_tabs.remove(&id);
                    core.model.downloading.remove(&id);
                    core.model.capturing.remove(&id);
                    core.model.devtools.remove(&id);
                    core.model.unsaved.remove(&id);
                    if let Some(tab) = core.model.tab_mut(&id) {
                        if !closed.should_recreate {
                            tab.loading = false;
                        }
                        tab.audible = false;
                        if !closed.requested {
                            tab.sleep = SleepState::Discarded;
                        }
                    }
                }
                if confirmed_close {
                    let _ = core.model.close_tab(&id);
                }
                if id == "ui" {
                    core.ui = None;
                    core.close_all();
                }
                if core.closing {
                    if core.lifecycle.can_quit() {
                        quit_message_loop();
                    }
                } else if core.window_close_pending {
                    if core.on_window_close_confirmed(identifier) {
                        if let Some(next) = core.advance_window_close() {
                            if let Some(host) = next.host() {
                                host.close_browser(0);
                            }
                        }
                    }
                } else {
                    if closed.should_recreate {
                        let _ = core.ensure(&id);
                    }
                    let _ = core.sync();
                    core.changed();
                }
            });
        }
        fn on_before_popup(&self, browser: Option<&mut Browser>, _frame: Option<&mut Frame>, popup_id: i32, url: Option<&CefString>, _name: Option<&CefString>, disposition: WindowOpenDisposition, _gesture: i32, _features: Option<&PopupFeatures>, window: Option<&mut WindowInfo>, client: Option<&mut Option<Client>>, _settings: Option<&mut BrowserSettings>, _extra: Option<&mut Option<DictionaryValue>>, _no_js: Option<&mut i32>) -> i32 {
            if self.id == "external" { return 0; }
            let url = url.map(CefString::to_string).unwrap_or_default();
            let url = if url.is_empty() { "about:blank".to_owned() } else { url };
            if self.id != "ui" && !page_request_url_allowed(&url, &opener_url(browser.as_deref())) { return 1; }
            CORE.with(|cell| {
                let Ok(mut slot) = cell.try_borrow_mut() else { return 1; };
                let Some(core) = slot.as_mut().filter(|core| !core.closing) else { return 1; };
                let (Some(browser), Some(window), Some(client), Some(parent)) = (browser, window, client, core.window.as_ref()) else { return 1; };
                if !core.current_browser(&self.id, Some(browser.identifier())) { return 1; }
                let foreground = disposition != WindowOpenDisposition::NEW_BACKGROUND_TAB;
                let opener = if self.id == "glance" { core.model.state.active_tab.as_deref().unwrap_or(&self.id) } else { &self.id };
                let opener = opener.to_owned();
                let Ok(id) = core.model.new_child_tab(&opener, &url, foreground) else { return 1; };
                let Some(info) = host::popup_info(window, parent, &core.rect) else {
                    later(0, |core| { let _ = core.sync(); core.changed(); });
                    return 1;
                };
                let EnsureAction::Create(generation) = core.lifecycle.begin_ensure(&id, &url) else { return 1; };
                *window = info;
                *client = Some(BrowserClient::new(id.clone(), generation));
                core.popups.insert((browser.identifier(), popup_id), (id, generation));
                0
            })
        }
        fn on_before_popup_aborted(&self, browser: Option<&mut Browser>, popup_id: i32) {
            let Some(identifier) = browser.map(|browser| browser.identifier()) else { return; };
            later(0, move |core| {
                if let Some((id, generation)) = core.popups.remove(&(identifier, popup_id)) {
                    core.lifecycle.abort_create(&id, generation);
                    let _ = core.model.close_tab(&id);
                    let _ = core.sync();
                    core.changed();
                }
            });
        }
    }
}

wrap_load_handler! {
    struct Loading { id: String }
    impl LoadHandler {
        fn on_loading_state_change(&self, browser: Option<&mut Browser>, loading: i32, _back: i32, _forward: i32) {
            let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| { if !core.current_browser(&id, identifier) { return; }
                if let Some(tab) = core.model.tab_mut(&id) { tab.loading = loading != 0; core.changed(); } });
        }
        fn on_load_start(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition: TransitionType) {
            let main = frame.as_ref().is_some_and(|frame| frame.is_main() != 0);
            let source = frame.as_deref().map(|frame| CefString::from(&frame.identifier()).to_string());
            let url = frame.as_deref().map(|frame| CefString::from(&frame.url()).to_string()).unwrap_or_default();
            let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if !core.current_browser(&id, identifier) { return; }
                if main && !pages::is_transient_url(&url) {
                    core.error_tabs.remove(&id);
                    core.sleeping_placeholders.remove(&id);
                }
                if let Some(identifier) = identifier {
                    core.clear_taskmgr_subscribers(identifier, if main { None } else { source.as_deref() });
                    core.clear_frame_signals(&id, identifier, if main { None } else { source.as_deref() });
                }
            });
        }
        fn on_load_end(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _status: i32) {
            if !frame.as_ref().is_some_and(|f| f.is_main() != 0) {
                return;
            }
            let Some(frame) = frame else { return; };
            let url = CefString::from(&frame.url()).to_string();
            if self.id != "ui" && !pages::is_transient_url(&url) {
                let id = self.id.clone();
                let identifier = browser.as_deref().map(|b| b.identifier());
                let frame = frame.clone();
                later(0, move |core| {
                    if !core.current_browser(&id, identifier) { return; }
                    if let Some(scroll) = core.content.get_mut(&id).and_then(|entry| entry.restore_scroll.take()) {
                        let js = format!("window.scrollTo({},{})", scroll[0], scroll[1]);
                        frame.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
                    }
                });
            }
            if !scheme::is_trusted_url(&url) {
                return;
            }
            if self.id == "ui" {
                later(0, |core| {
                    let _ = core.command(&json!({"cmd": "internal.ready"}));
                });
                return;
            }
            let id = self.id.clone();
            let identifier = browser.map(|b| b.identifier());
            let frame = frame.clone();
            later(0, move |core| {
                if !core.current_browser(&id, identifier) {
                    return;
                }
                core.emit_to_frame(
                    &frame,
                    "state",
                    &serde_json::to_value(&core.model.state).unwrap(),
                );
                if !core.power.is_null() {
                    core.emit_to_frame(&frame, "power", &core.power);
                }
            });
        }
        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            _error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            if self.id == "ui" || self.id == "external" {
                return;
            }
            let Some(frame) = frame else { return; };
            if frame.is_main() == 0 {
                return;
            }
            let failed = failed_url.map(CefString::to_string).unwrap_or_default();
            let code = error_code.get_raw();
            if !pages::should_show_error(code, &failed) {
                return;
            }
            let id = self.id.clone();
            let identifier = browser.map(|b| b.identifier());
            let target = pages::error_url(&code.to_string(), &failed, &id);
            let frame = frame.clone();
            later(0, move |core| {
                if !core.current_browser(&id, identifier) {
                    return;
                }
                core.error_tabs.insert(id);
                frame.load_url(Some(&CefString::from(target.as_str())));
            });
        }
    }
}

wrap_find_handler! {
    struct Finder { id: String }
    impl FindHandler {
        fn on_find_result(&self, _browser: Option<&mut Browser>, _identifier: i32, count: i32, _rect: Option<&Rect>, active: i32, final_update: i32) {
            if final_update == 0 { return; }
            let id = self.id.clone();
            later(0, move |core| core.emit("findResult", &json!({"id": id, "count": count, "active": active})));
        }
    }
}

wrap_display_handler! {
    struct Display { id: String }
    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(CefString::to_string).unwrap_or_default(); let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if !core.current_browser(&id, identifier) { return; }
                if core.sleeping_placeholders.contains(&id) || core.error_tabs.contains(&id) { return; }
                if id == "glance" { if let Some(glance) = &mut core.model.state.glance { glance.title = title; } }
                else if let Some(tab) = core.model.tab_mut(&id) {
                    tab.title = title.clone();
                    let url = tab.url.clone();
                    if !core.model.agent_owned.contains(&id) { core.model.update_visit_title(&url, &title); }
                }
                core.changed();
            });
        }
        fn on_address_change(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if !frame.is_some_and(|f| f.is_main() != 0) { return; }
            let url = url.map(CefString::to_string).unwrap_or_default(); let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if !core.current_browser(&id, identifier) { return; }
                if core.update_address(&id, url) {
                    core.changed();
                }
            });
        }
        fn on_media_access_change(&self, browser: Option<&mut Browser>, video: i32, audio: i32) {
            let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if !core.current_browser(&id, identifier) { return; }
                if handle_media_access(core, &id, video != 0 || audio != 0) {
                    core.changed();
                }
                core.reconcile_priorities();
                core.update_view_visibility();
            });
        }
        fn on_favicon_urlchange(&self, browser: Option<&mut Browser>, urls: Option<&mut CefStringList>) {
            let icon = urls.and_then(|urls| urls.clone().into_iter().next()).map(|s| s.to_string()).unwrap_or_default(); let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if !core.current_browser(&id, identifier) { return; }
                if core.sleeping_placeholders.contains(&id) || core.error_tabs.contains(&id) { return; }
                if let Some(tab) = core.model.tab_mut(&id) { tab.favicon = icon; core.changed(); }
            });
        }
    }
}

wrap_jsdialog_handler! {
    struct JsDialog;
    impl JsdialogHandler {
        fn on_before_unload_dialog(
            &self,
            browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: i32,
            _callback: Option<&mut JsdialogCallback>,
        ) -> i32 {
            if let Some(identifier) = browser.map(|b| b.identifier()) {
                let marked = CORE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(core) = guard.as_mut() {
                            core.mark_window_close_dialog(identifier);
                            return true;
                        }
                    }
                    false
                });
                if !marked {
                    later(0, move |core| core.mark_window_close_dialog(identifier));
                }
            }
            0
        }
    }
}

wrap_focus_handler! {
    struct Focus { id: String }
    impl FocusHandler {
        fn on_set_focus(&self, _browser: Option<&mut Browser>, _source: FocusSource) -> i32 {
            CORE.with(|cell| {
                cell.try_borrow().ok().and_then(|slot| slot.as_ref().map(|core| {
                    core.model.agent_owned.contains(&self.id)
                        || (core.model.state.active_tab.as_ref() != Some(&self.id)
                            && !core.model.state.split.as_ref().is_some_and(|split| split.tab_ids.contains(&self.id)))
                })).unwrap_or(false) as i32
            })
        }
        fn on_got_focus(&self, browser: Option<&mut Browser>) {
            let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if core.current_browser(&id, identifier) && core.focus_split_tab(&id) {
                    core.changed();
                }
            });
        }
    }
}

wrap_keyboard_handler! {
    struct Keyboard { id: String }
    impl KeyboardHandler {
        fn on_pre_key_event(&self, browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os: host::OsEvent<'_>, shortcut: Option<&mut i32>) -> i32 {
            let Some(event) = event else { return 0; };
            if event.type_ != KeyEventType::RAWKEYDOWN && event.type_ != KeyEventType::KEYDOWN { return 0; }
            let key = event.windows_key_code; let modifiers = event.modifiers;
            let handled = (modifiers & PRIMARY != 0 && matches!(key, 49..=57 | 68 | 76 | 84 | 87 | 219 | 221)) || (modifiers & 4 != 0 && key == 9) || panel_shortcut(key, modifiers).is_some() || (modifiers & (PRIMARY | 8) == PRIMARY | 8 && matches!(key, 67 | 83)) || page_key(key, modifiers) || (key == 27 && (modifiers & 2 != 0 || CORE.with(|cell| cell.try_borrow().ok().is_some_and(|core| core.as_ref().is_some_and(|core| core.model.state.glance.is_some())))));
            if !handled { return 0; }
            if let Some(shortcut) = shortcut { *shortcut = 1; }
            let id = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if id != "ui" && id != "glance" && core.current_browser(&id, identifier) {
                    core.focus_split_tab(&id);
                }
                core.shortcut(key, modifiers);
            }); 1
        }
    }
}

wrap_request_handler! {
    struct Navigation { id: String }
    impl RequestHandler {
        fn on_before_browse(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, request: Option<&mut Request>, _gesture: i32, _redirect: i32) -> i32 {
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            if self.id == "ui" {
                if !url.starts_with("inertial://ui/") { return 1; }
            } else if scheme::is_shell_url(&url) {
                return 1;
            }
            router().on_before_browse(browser.cloned(), frame.cloned()); 0
        }
        fn on_render_process_terminated(&self, browser: Option<&mut Browser>, status: TerminationStatus, _code: i32, _error: Option<&CefString>) {
            let identifier = browser.as_deref().map(|browser| browser.identifier());
            router().on_render_process_terminated(browser.cloned());
            let id = self.id.clone();
            let crashed = matches!(
                status,
                TerminationStatus::ABNORMAL_TERMINATION
                    | TerminationStatus::PROCESS_CRASHED
                    | TerminationStatus::PROCESS_OOM
            );
            later(0, move |core| {
                if let Some(identifier) = identifier {
                    core.clear_taskmgr_subscribers(identifier, None);
                }
                if id == "ui" || core.current_browser(&id, identifier) {
                    core.pids.remove(&id);
                }
                if crashed
                    && id != "ui"
                    && id != "external"
                    && !core.closing
                    && core.current_browser(&id, identifier)
                {
                    if let Some(tab) = core.model.tab(&id) {
                        let target = pages::error_url("crash", &tab.url, &id);
                        if let Some(frame) = core.browser(&id).and_then(|b| b.main_frame()) {
                            core.error_tabs.insert(id);
                            frame.load_url(Some(&CefString::from(target.as_str())));
                        }
                    }
                }
            });
        }
        fn resource_request_handler(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _request: Option<&mut Request>, _navigation: i32, _download: i32, _initiator: Option<&CefString>, _disable: Option<&mut i32>) -> Option<ResourceRequestHandler> {
            // shortcut: per-tab network counts completed response bodies and upload bodies only, switch to CDP Network events if streaming or header bytes matter
            (self.id != "ui").then(|| NetCounter::new(self.id.clone()))
        }
        fn on_open_urlfrom_tab(&self, browser: Option<&mut Browser>, _frame: Option<&mut Frame>, url: Option<&CefString>, disposition: WindowOpenDisposition, _gesture: i32) -> i32 {
            if self.id == "external" { return 0; }
            let url = url.map(CefString::to_string).unwrap_or_default();
            if self.id != "ui" && !page_request_url_allowed(&url, &opener_url(browser.as_deref())) { return 1; }
            let opener = self.id.clone();
            let identifier = browser.map(|browser| browser.identifier());
            later(0, move |core| {
                if !core.current_browser(&opener, identifier) { return; }
                let foreground = disposition != WindowOpenDisposition::NEW_BACKGROUND_TAB;
                let parent = if opener == "glance" { core.model.state.active_tab.as_deref().unwrap_or(&opener) } else { &opener };
                let parent = parent.to_owned();
                if let Ok(id) = core.model.new_child_tab(&parent, &url, foreground) {
                    let _ = core.ensure(&id);
                    let _ = core.sync();
                    core.changed();
                }
            }); 1
        }
    }
}

#[cfg(target_os = "macos")]
fn toggle_sidebar() {
    later(0, |core| core.shortcut(67, PRIMARY | 8));
}

#[cfg(target_os = "macos")]
fn open_settings() {
    later(0, |core| {
        core.focus_ui();
        core.emit("openPanel", &json!({ "panel": "settings" }));
    });
}

#[cfg(target_os = "macos")]
fn open_urls(urls: Vec<String>) {
    let urls: Vec<String> = urls
        .iter()
        .filter_map(|url| launch::normalize_url(url))
        .collect();
    later(0, move |core| core.open_external_urls(urls));
}

#[cfg(target_os = "macos")]
fn quit() {
    later(0, |core| match core.window.clone() {
        Some(window) => window.close(),
        None => quit_message_loop(),
    });
}

pub fn run() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let _library = platform::load_cef()?;
    let entry_ms = platform::process_age_ms();
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = cef::args::Args::new();
    let renderer = Renderer::new(RendererSideRouter::new(MessageRouterConfig::default()));
    let extensions = Arc::new(Mutex::new(Vec::new()));
    let mut app = InertialApp::new(renderer, extensions.clone());
    let exit = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if exit >= 0 {
        std::process::exit(exit);
    }
    #[cfg(target_os = "macos")]
    platform::setup_app(quit, toggle_sidebar, open_settings, open_urls)?;
    let browser_ms = platform::process_age_ms();
    let launch_urls = launch::launch_urls();
    let Some(_instance) = platform::SingleInstance::acquire()? else {
        if launch::forward(&launch_urls).is_err() {
            platform::focus_existing_window();
        }
        return Ok(());
    };
    let data = platform::data_dir();
    std::fs::create_dir_all(data.join("profile")).map_err(|e| e.to_string())?;
    let mut model = Model::load(&data);
    model.open_launch_urls(&launch_urls);
    if std::env::var_os("INERTIAL_AGENT").is_some_and(|value| value == "1") {
        model.state.agent_enabled = true;
    }
    // shortcut: CEF 158 Chrome runtime removed CefRequestContext::LoadExtension so enabled extension paths are collected for --load-extension before cef::initialize(), upgrade to post-first-paint runtime loading if CEF restores an extension API
    let unpacked = extensions::read_settings_unpacked(&data, &model.state.settings);
    let (load_paths, warnings) = extensions::collect_startup_paths(&data, &unpacked);
    for warning in warnings {
        eprintln!("{warning}");
        log_line(&data, &warning);
    }
    *extensions.lock().unwrap() = load_paths;
    log_line(
        &data,
        &format!(
            "boot entry {entry_ms} browser {browser_ms} pre-init {}",
            platform::process_age_ms()
        ),
    );
    CORE.with(|cell| *cell.borrow_mut() = Some(Core::new(model, data.clone())));
    let profile = CefString::from(data.join("profile").to_string_lossy().as_ref());
    // shortcut: single executable runs without the CEF bootstrap sandbox, enable sandbox when packaging bootstrap support
    let settings = Settings {
        no_sandbox: 1,
        root_cache_path: profile.clone(),
        cache_path: profile,
        persist_session_cookies: 1,
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    ) == 0
    {
        return Err("CEF initialization failed".into());
    }
    log_line(
        &data,
        &format!("boot cef-init {}", platform::process_age_ms()),
    );
    match launch::start(|urls, done| {
        later(0, move |core| {
            core.open_external_urls(urls);
            let _ = done.send(());
        });
    }) {
        Ok(server) => {
            CORE.with(|cell| {
                if let Some(core) = cell.borrow_mut().as_mut() {
                    core.launch_pipe = Some(server);
                }
            });
        }
        Err(error) => eprintln!("launch pipe: {error}"),
    }
    run_message_loop();
    CORE.with(|cell| {
        if let Some(core) = cell.borrow_mut().as_mut() {
            core.stop_services();
            let _ = core.model.save(&core.data);
            core.save_history();
        }
        *cell.borrow_mut() = None;
    });
    STOPPED.store(true, Ordering::Release);
    shutdown();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_targets_stay_in_the_folder_and_get_unique_names() {
        let dir = std::env::temp_dir().join(format!("inertial-downloads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(download_target(&dir, "report.pdf"), dir.join("report.pdf"));
        std::fs::write(dir.join("report.pdf"), b"x").unwrap();
        std::fs::write(dir.join("report (1).pdf"), b"x").unwrap();
        assert_eq!(
            download_target(&dir, "report.pdf"),
            dir.join("report (2).pdf")
        );
        assert_eq!(
            download_target(&dir, "../../escape.txt"),
            dir.join("escape.txt")
        );
        assert_eq!(download_target(&dir, ""), dir.join("download"));
        assert_eq!(download_target(&dir, ".."), dir.join("download"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn panel_shortcuts_follow_each_platform() {
        assert_eq!(
            panel_shortcut(HISTORY_KEY.0, HISTORY_KEY.1),
            Some("history")
        );
        assert_eq!(
            panel_shortcut(DOWNLOADS_KEY.0, DOWNLOADS_KEY.1),
            Some("downloads")
        );
        assert_eq!(panel_shortcut(HISTORY_KEY.0, HISTORY_KEY.1 | 2), None);
        assert_eq!(panel_shortcut(76, PRIMARY), None);
    }

    #[test]
    fn page_keys_are_ours_only_on_macos() {
        let mac = cfg!(target_os = "macos");
        assert_eq!(page_key(80, PRIMARY), mac);
        assert_eq!(page_key(187, PRIMARY | 2), mac);
        assert_eq!(page_key(73, PRIMARY | 8), mac);
        assert!(!page_key(73, PRIMARY));
        assert_eq!(page_key(70, PRIMARY), mac);
        assert_eq!(page_key(71, PRIMARY | 2), mac);
        assert!(!page_key(80, 0));
        assert!(!page_key(49, PRIMARY));
    }

    #[test]
    fn session_save_has_a_maximum_delay_under_continuous_changes() {
        let mut debounce = SaveDebounce::default();
        let (first, schedule_maximum) = debounce.changed();
        assert!(schedule_maximum);
        let mut stale = first;
        for _ in 0..10000 {
            let (generation, schedule_maximum) = debounce.changed();
            assert!(!schedule_maximum);
            assert!(!debounce.take(stale, false));
            stale = generation;
        }
        assert!(debounce.take(first, true));
        assert!(!debounce.take(stale, false));
        let (next, schedule_maximum) = debounce.changed();
        assert!(schedule_maximum);
        assert!(!debounce.take(first, true));
        assert!(debounce.take(next, true));
    }

    #[test]
    fn session_save_keeps_the_quiet_period_before_the_maximum() {
        let mut debounce = SaveDebounce::default();
        let (first, _) = debounce.changed();
        let (second, _) = debounce.changed();
        assert!(!debounce.take(first, false));
        assert!(debounce.take(second, false));
        let (next, schedule_maximum) = debounce.changed();
        assert!(schedule_maximum);
        assert!(!debounce.take(first, true));
        assert!(debounce.take(next, false));
    }

    #[test]
    fn resources_are_sampled_only_for_sleep_or_task_manager() {
        assert!(!sampling_needed(false, false));
        assert!(sampling_needed(true, false));
        assert!(sampling_needed(false, true));
        assert!(sampling_needed(true, true));
    }

    #[test]
    fn pending_scroll_capture_cannot_discard_a_woken_or_replaced_browser() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        let tab = core.model.state.active_tab.clone().unwrap();
        core.lifecycle.active_ids.insert(tab.clone(), 7);
        core.scroll_captures.insert(1, (tab.clone(), 7));
        core.finish_discard(1, Some([0.0, 1000.0]));
        assert_eq!(core.model.tab(&tab).unwrap().sleep, SleepState::Live);
        assert_eq!(core.model.tab(&tab).unwrap().scroll, [0.0; 2]);
        assert!(core.scroll_captures.is_empty());
        core.model.tab_mut(&tab).unwrap().sleep = SleepState::Discarded;
        core.lifecycle.active_ids.insert(tab.clone(), 8);
        core.scroll_captures.insert(2, (tab.clone(), 7));
        core.finish_discard(2, Some([0.0, 1000.0]));
        assert_eq!(core.lifecycle.live_browser_id(&tab), Some(8));
        assert_eq!(core.model.tab(&tab).unwrap().scroll, [0.0; 2]);
        assert!(core.scroll_captures.is_empty());
    }
    #[test]
    fn page_urls_reject_privileged_schemes_and_controls() {
        for url in [
            "file://host/share",
            "file:///C:/secret",
            "chrome://inducebrowsercrashforrealz",
            "chrome-extension://id/",
            "data:text/html,hi",
            "view-source:https://example.com",
            "devtools://devtools",
            "i\tnertial://agents",
            "\u{1}inertial://extensions",
            "java\r\nscript:alert(1)",
            "https://example.com/\t",
            "\nhttps://example.com",
            " https://example.com",
        ] {
            assert!(
                !page_request_url_allowed(url, "https://example.com/"),
                "{url:?}"
            );
        }
        assert!(page_request_url_allowed("HTTPS://example.com/path", ""));
        assert!(page_request_url_allowed(
            "file:///C:/a.html",
            "file:///C:/b.html"
        ));
        assert!(!page_request_url_allowed(
            "file://host/share",
            "file:///C:/b.html"
        ));
        assert!(!page_request_url_allowed(
            "file:///C:/a.html",
            "https://example.com/"
        ));
        assert!(page_request_url_allowed("about:blank", ""));
    }
    #[test]
    fn bridge_restricts_internal_commands_to_their_browser_and_frame() {
        assert!(bridge_allowed(
            "internal.painted",
            true,
            Some("ui"),
            true,
            false
        ));
        assert!(!bridge_allowed(
            "internal.painted",
            false,
            Some("taskmanager"),
            true,
            true
        ));
        assert!(bridge_allowed("internal.form", false, None, false, true));
        assert!(!bridge_allowed(
            "internal.form",
            true,
            Some("ui"),
            false,
            false
        ));
        assert!(bridge_allowed("internal.form", false, None, true, true));
        assert!(!bridge_allowed("internal.form", false, None, true, false));
        assert!(bridge_allowed(
            "taskmgr.kill",
            false,
            Some("taskmanager"),
            true,
            true
        ));
        assert!(!bridge_allowed("taskmgr.kill", false, None, true, true));
        assert!(!bridge_allowed("tab.close", true, Some("ui"), false, false));
        assert!(bridge_allowed("ui.layout", true, Some("ui"), true, false));
        assert!(!bridge_allowed(
            "ui.layout",
            false,
            Some("taskmanager"),
            true,
            true
        ));
        assert!(!bridge_allowed(
            "glance.open",
            false,
            Some("taskmanager"),
            true,
            true
        ));
        assert!(!bridge_allowed(
            "settings.set",
            false,
            Some("taskmanager"),
            true,
            true
        ));
        assert!(!bridge_allowed(
            "tab.close",
            false,
            Some("taskmanager"),
            true,
            true
        ));
        assert!(!bridge_allowed(
            "taskmgr.kill",
            false,
            Some("newtab"),
            true,
            true
        ));
        assert!(!bridge_allowed(
            "extensions.loadUnpacked",
            false,
            Some("sleeping"),
            true,
            true
        ));
        assert!(bridge_allowed(
            "extensions.loadUnpacked",
            false,
            Some("extensions"),
            true,
            true
        ));
        assert!(!bridge_allowed(
            "agent.toggle",
            false,
            Some("error"),
            true,
            true
        ));
        assert!(bridge_allowed(
            "agent.toggle",
            false,
            Some("agents"),
            true,
            true
        ));
        assert!(bridge_allowed("nav.go", false, Some("newtab"), true, true));
        assert!(!bridge_allowed(
            "nav.go",
            false,
            Some("sleeping"),
            true,
            true
        ));
        assert!(bridge_allowed(
            "agent.toggle",
            true,
            Some("ui"),
            true,
            false
        ));
        assert!(page_request_url_allowed("https://example.com", ""));
        assert!(!page_request_url_allowed("inertial://ui/index.html", ""));
        assert!(!page_request_url_allowed("  INERTIAL://taskmanager", ""));
        assert!(!page_request_url_allowed("javascript:alert(1)", ""));
        assert!(!page_request_url_allowed("", ""));
    }
    #[test]
    fn deferred_agent_command_does_not_survive_reenable() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        core.model.state.agent_enabled = true;
        core.agent_generation = 3;
        let tabs = core.model.state.tabs.len();
        let (tx, rx) = mpsc::channel();
        core.agent_dispatch(
            AgentRequest {
                token: String::new(),
                cmd: "open".into(),
                args: serde_json::from_value(json!({"url":"https://example.com"})).unwrap(),
            },
            AgentReply::new(tx, "open".into(), None, 1000),
            std::time::Instant::now() + Duration::from_secs(1),
            1,
        );
        assert_eq!(
            rx.recv().unwrap().error.as_deref(),
            Some("agent control is off")
        );
        assert_eq!(core.model.state.tabs.len(), tabs);
    }

    #[test]
    fn grid_ratios_resize_without_losing_pixels() {
        let rect = Rect {
            x: 200,
            y: 40,
            width: 1001,
            height: 701,
        };
        let equal = split_rects(&rect, 4, "grid", &[1.0; 4]);
        let parts = split_rects(&rect, 4, "grid", &[0.3, 0.1, 0.3, 0.3]);
        assert!(parts[0].width > equal[0].width);
        assert!(parts[0].height < equal[0].height);
        assert_eq!(parts[0].width + parts[1].width, rect.width);
        assert_eq!(parts[0].height + parts[2].height, rect.height);
        assert_eq!(parts[3].x + parts[3].width, rect.x + rect.width);
        assert_eq!(parts[3].y + parts[3].height, rect.y + rect.height);
        let three = split_rects(&rect, 3, "grid", &[1.0, 2.0, 3.0]);
        assert_eq!(three[2].width, rect.width);
        assert_eq!(
            three.iter().map(|r| r.width * r.height).sum::<i32>(),
            rect.width * rect.height
        );
    }
    #[test]
    fn retries_only_navigation_context_failures() {
        assert!(navigation_context_lost(
            &json!({"code":-32000,"message":"Execution context was destroyed during navigation"})
        ));
        assert!(navigation_context_lost(
            &json!({"code":-32000,"message":"Cannot find context with specified id"})
        ));
        assert!(!navigation_context_lost(
            &json!({"code":-32000,"message":"Permission denied"})
        ));
        assert!(!navigation_context_lost(
            &json!({"exceptionDetails":{"text":"ReferenceError"}})
        ));
        assert!(no_execution_context(
            &json!({"code":-32000,"message":"Cannot find default execution context"})
        ));
        assert!(!no_execution_context(
            &json!({"code":-32000,"message":"Execution context was destroyed during navigation"})
        ));
    }
    #[test]
    fn task_snapshot_groups_tabs_by_renderer_and_counts_each_pid_once() {
        let sample = |pid, private_bytes| ProcSample {
            pid,
            private_bytes,
            cpu_pct: 1.5,
            ..Default::default()
        };
        let metrics = Metrics {
            children: vec![
                (20, "x.exe --type=gpu-process".into()),
                (30, "x.exe --type=renderer".into()),
                (40, "x.exe --type=renderer".into()),
                (50, "x.exe --type=renderer --extension-process".into()),
            ],
            samples: [
                sample(10, 1),
                sample(20, 2),
                sample(30, 4),
                sample(40, 8),
                sample(50, 16),
            ]
            .into_iter()
            .map(|s| (s.pid, s))
            .collect(),
            system: SystemSample::default(),
            net: [("a".to_string(), (100, 1)), ("b".to_string(), (50, 2))].into(),
        };
        let owners = [(
            40,
            vec![
                ("a".to_string(), "A".to_string(), SleepState::Live),
                ("b".to_string(), "B".to_string(), SleepState::Throttled),
            ],
        )]
        .into();
        let snap = task_snapshot(10, &metrics, &owners, Some(30));
        let rows = snap["rows"].as_array().unwrap();
        let kinds: Vec<_> = rows.iter().map(|r| r["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["browser", "gpu", "ui", "tab", "extension"]);
        assert_eq!(rows[3]["tabId"], "a");
        assert_eq!(rows[3]["tabIds"], json!(["a", "b"]));
        assert_eq!(rows[3]["name"], "A, B");
        assert_eq!(rows[3]["sleep"], "live");
        assert_eq!(
            (rows[3]["netRx"].as_u64(), rows[3]["netTx"].as_u64()),
            (Some(150), Some(3))
        );
        assert_eq!(snap["totals"]["privateBytes"].as_f64(), Some(31.0));
        assert_eq!(snap["totals"]["cpu"].as_f64(), Some(7.5));
        assert!(rows[2].get("tabId").is_none());
    }
    #[test]
    fn splits_fill_content() {
        let rect = Rect {
            x: 200,
            y: 40,
            width: 1001,
            height: 700,
        };
        let parts = split_rects(&rect, 3, "row", &[1.0, 2.0, 1.0]);
        assert_eq!(parts.iter().map(|r| r.width).sum::<i32>(), rect.width);
        assert_eq!(parts[2].x + parts[2].width, rect.x + rect.width);
    }

    #[test]
    fn wake_while_closing_waits_for_before_close_and_recreates() {
        let mut lifecycle = Lifecycle::default();
        let EnsureAction::Create(gen1) = lifecycle.begin_ensure("t1", "https://a.example") else {
            panic!("expected create");
        };
        assert_eq!(
            lifecycle.on_after_created("t1", gen1, 10, false, true),
            CreatedAction::Attach { pending_url: None }
        );
        assert_eq!(lifecycle.live_browser_id("t1"), Some(10));
        assert_eq!(lifecycle.begin_close("t1"), Some(10));
        assert_eq!(lifecycle.live_browser_id("t1"), None);
        assert!(!lifecycle.is_current_browser("t1", Some(10)));
        assert_eq!(
            lifecycle.begin_ensure("t1", "https://a.example"),
            EnsureAction::Defer
        );
        let closed = lifecycle.on_before_close("t1", 10, false, false);
        assert_eq!(
            closed,
            ClosedAction {
                removed_active: true,
                requested: true,
                should_recreate: true,
            }
        );
        let EnsureAction::Create(gen2) = lifecycle.begin_ensure("t1", "https://a.example") else {
            panic!("expected recreate");
        };
        assert_ne!(gen1, gen2);
        assert_eq!(
            lifecycle.on_after_created("t1", gen2, 20, false, true),
            CreatedAction::Attach { pending_url: None }
        );
        assert_eq!(lifecycle.live_browser_id("t1"), Some(20));

        assert_eq!(lifecycle.begin_close("t1"), Some(20));
        assert_eq!(
            lifecycle.begin_ensure("t1", "https://a.example"),
            EnsureAction::Defer
        );
        assert_eq!(lifecycle.begin_close("t1"), None);
        let closed = lifecycle.on_before_close("t1", 20, false, false);
        assert_eq!(
            closed,
            ClosedAction {
                removed_active: true,
                requested: true,
                should_recreate: false,
            }
        );
    }

    #[test]
    fn canceled_creation_then_wake_waits_for_close_without_clobbering_new_browser() {
        let mut lifecycle = Lifecycle::default();
        let EnsureAction::Create(gen1) = lifecycle.begin_ensure("t1", "https://a.example") else {
            panic!("expected create");
        };
        assert_eq!(lifecycle.begin_close("t1"), None);
        assert_eq!(
            lifecycle.begin_ensure("t1", "https://b.example"),
            EnsureAction::Defer
        );
        assert_eq!(
            lifecycle.on_after_created("t1", gen1, 10, false, true),
            CreatedAction::CloseChild
        );
        assert_eq!(
            lifecycle.begin_ensure("t1", "https://b.example"),
            EnsureAction::Defer
        );
        let closed = lifecycle.on_before_close("t1", 10, false, true);
        assert_eq!(
            closed,
            ClosedAction {
                removed_active: false,
                requested: true,
                should_recreate: true,
            }
        );
        let EnsureAction::Create(gen2) = lifecycle.begin_ensure("t1", "https://b.example") else {
            panic!("expected recreate");
        };
        assert_eq!(
            lifecycle.on_after_created("t1", gen2, 20, false, true),
            CreatedAction::Attach { pending_url: None }
        );
        let stale = lifecycle.on_before_close("t1", 10, false, true);
        assert!(!stale.removed_active);
        assert_eq!(lifecycle.live_browser_id("t1"), Some(20));
    }

    #[test]
    fn pending_navigation_applies_only_to_matching_creation() {
        let mut lifecycle = Lifecycle::default();
        let EnsureAction::Create(gen1) = lifecycle.begin_ensure("t1", "https://a.example") else {
            panic!("expected create");
        };
        lifecycle.queue_navigation("t1", "https://a.example");
        lifecycle.queue_navigation("t1", "https://b.example");
        lifecycle.queue_navigation("t1", "https://c.example");
        assert_eq!(
            lifecycle.on_after_created("t1", gen1, 10, false, true),
            CreatedAction::Attach {
                pending_url: Some("https://c.example".into()),
            }
        );

        let EnsureAction::Create(gen2) = lifecycle.begin_ensure("t2", "https://a.example") else {
            panic!("expected create");
        };
        lifecycle.queue_navigation("t2", "https://b.example");
        lifecycle.cancel_creation("t2");
        assert_eq!(
            lifecycle.on_after_created("t2", gen2, 11, false, true),
            CreatedAction::CloseChild
        );
        let closed = lifecycle.on_before_close("t2", 11, false, false);
        assert!(!closed.should_recreate);

        let EnsureAction::Create(gen3) = lifecycle.begin_ensure("t2", "https://d.example") else {
            panic!("expected create");
        };
        lifecycle.queue_navigation("t2", "https://e.example");
        assert_eq!(
            lifecycle.on_after_created("t2", gen2, 12, false, true),
            CreatedAction::CloseChild
        );
        assert_eq!(
            lifecycle.on_after_created("t2", gen3, 13, false, true),
            CreatedAction::Attach {
                pending_url: Some("https://e.example".into()),
            }
        );
    }

    #[test]
    fn shutdown_predicate_waits_for_ui_pending_and_browsers() {
        let mut lifecycle = Lifecycle {
            ui_pending: true,
            ..Default::default()
        };
        assert!(!lifecycle.can_quit());
        assert_eq!(
            lifecycle.on_after_created("ui", 0, 1, true, false),
            CreatedAction::CloseHost
        );
        assert!(!lifecycle.ui_pending);
        assert!(!lifecycle.can_quit());
        lifecycle.on_before_close("ui", 1, true, false);
        assert!(lifecycle.can_quit());

        let EnsureAction::Create(gen1) = lifecycle.begin_ensure("t1", "https://a.example") else {
            panic!("expected create");
        };
        assert!(!lifecycle.can_quit());
        assert_eq!(
            lifecycle.on_after_created("t1", gen1, 2, true, true),
            CreatedAction::CloseChild
        );
        assert!(!lifecycle.can_quit());
        lifecycle.on_before_close("t1", 2, true, false);
        assert!(lifecycle.can_quit());
    }

    #[test]
    fn media_access_change_wakes_throttled_and_frozen_tabs_immediately() {
        struct MockHost {
            model: Model,
            calls: Vec<(String, String)>,
        }
        impl SleepHost for MockHost {
            fn model(&self) -> &Model {
                &self.model
            }
            fn model_mut(&mut self) -> &mut Model {
                &mut self.model
            }
            fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<(), String> {
                self.calls.push((id.into(), format!("hidden:{hidden}")));
                Ok(())
            }
            fn lifecycle(&mut self, id: &str, state: &str) -> Result<(), String> {
                self.calls.push((id.into(), format!("lifecycle:{state}")));
                Ok(())
            }
            fn close_browser(&mut self, id: &str) -> Result<(), String> {
                self.calls.push((id.into(), "close".into()));
                Ok(())
            }
            fn create_browser(&mut self, id: &str) -> Result<(), String> {
                self.calls.push((id.into(), "create".into()));
                Ok(())
            }
        }

        for state in [SleepState::Throttled, SleepState::Frozen] {
            let mut model = Model::default();
            let id = model.new_tab("https://meet.example", "home", false);
            model.tab_mut(&id).unwrap().sleep = state;
            let mut host = MockHost {
                model,
                calls: Vec::new(),
            };
            assert!(handle_media_access(&mut host, &id, true));
            assert!(host.model.capturing.contains(&id));
            assert_eq!(host.model.tab(&id).unwrap().sleep, SleepState::Live);
            assert_eq!(
                host.calls,
                vec![
                    (id.clone(), "lifecycle:active".into()),
                    (id.clone(), "hidden:false".into()),
                ]
            );
            host.calls.clear();
            assert!(!handle_media_access(&mut host, &id, true));
            assert!(host.calls.is_empty());
            assert!(!handle_media_access(&mut host, &id, false));
            assert!(!host.model.capturing.contains(&id));
        }
    }

    #[test]
    fn agent_status_reports_windows_and_last_50_commands() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        core.model.state.agent_enabled = true;
        let agent_tab = core
            .model
            .new_tab("https://agent.example", crate::model::AGENTS, true);
        core.model.tab_mut(&agent_tab).unwrap().title = "Agent Page".into();
        for i in 0..55u64 {
            let (tx, rx) = mpsc::channel();
            core.agent_dispatch(
                AgentRequest {
                    token: String::new(),
                    cmd: "tabs".into(),
                    args: Default::default(),
                },
                AgentReply::new(tx, format!("cmd-{i}"), None, 1000 + i),
                std::time::Instant::now() + Duration::from_secs(1),
                0,
            );
            assert!(rx.recv().unwrap().ok);
        }
        let status = core.command(&json!({"cmd":"agent.status"})).unwrap();
        assert_eq!(status["enabled"], true);
        assert_eq!(status["pipe"], "");
        let windows = status["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0]["tabId"], agent_tab);
        assert_eq!(windows[0]["title"], "Agent Page");
        assert_eq!(windows[0]["url"], "https://agent.example");
        let commands = status["commands"].as_array().unwrap();
        assert_eq!(commands.len(), 50);
        assert_eq!(commands[0]["cmd"], "cmd-5");
        assert_eq!(commands[49]["cmd"], "cmd-54");
        assert_eq!(commands[49]["ok"], true);
    }

    #[test]
    fn glance_address_change_updates_expand_url() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        core.model
            .command(&json!({"cmd":"glance.open","url":"https://a.example"}))
            .unwrap();
        assert!(core.update_address("glance", "https://b.example/path".into()));
        assert_eq!(
            core.model.state.glance.as_ref().unwrap().url,
            "https://b.example/path"
        );
        core.model.command(&json!({"cmd":"glance.expand"})).unwrap();
        let active = core.model.state.active_tab.clone().unwrap();
        assert_eq!(
            core.model.tab(&active).unwrap().url,
            "https://b.example/path"
        );
    }

    #[test]
    fn overlay_hides_content_and_uses_reported_split_and_glance_rects() {
        let tuple = |r: Option<Rect>| r.map(|r| (r.x, r.y, r.width, r.height));
        let content = Rect {
            x: 260,
            y: 12,
            width: 1000,
            height: 750,
        };
        let fallback = split_rects(&content, 2, "row", &[0.5, 0.5]);
        let mut reported = HashMap::new();
        let pane_a = Rect {
            x: 260,
            y: 40,
            width: 498,
            height: 722,
        };
        reported.insert("a".to_string(), pane_a.clone());
        assert_eq!(
            tuple(resolve_pane_bounds(
                "a",
                Some(0),
                &fallback,
                &reported,
                false,
                false
            )),
            tuple(Some(pane_a))
        );
        assert_eq!(
            tuple(resolve_pane_bounds(
                "b",
                Some(1),
                &fallback,
                &reported,
                false,
                false
            )),
            tuple(Some(fallback[1].clone()))
        );
        assert_eq!(
            tuple(resolve_pane_bounds(
                "a",
                Some(0),
                &fallback,
                &reported,
                true,
                false
            )),
            None
        );
        assert_eq!(
            tuple(resolve_pane_bounds(
                "a",
                Some(0),
                &fallback,
                &reported,
                false,
                true
            )),
            None
        );
        let glance_body = Rect {
            x: 340,
            y: 110,
            width: 840,
            height: 540,
        };
        assert_eq!(
            tuple(resolve_glance_bounds(
                &content,
                Some(&glance_body),
                false,
                true
            )),
            tuple(Some(glance_body.clone()))
        );
        assert_eq!(
            tuple(resolve_glance_bounds(
                &content,
                Some(&glance_body),
                true,
                true
            )),
            None
        );
        let fallback_glance = resolve_glance_bounds(&content, None, false, true).unwrap();
        assert!(fallback_glance.y >= content.y + 38);
    }

    #[test]
    fn focus_split_tab_updates_active_tab_and_ignores_agent_and_non_split_tabs() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        let a = core.model.state.active_tab.clone().unwrap();
        let b = core.model.new_tab("https://b.example", "home", false);
        let c = core.model.new_tab("https://c.example", "home", false);
        let agent = core
            .model
            .new_tab("https://agent.example", crate::model::AGENTS, true);
        core.model
            .command(&json!({"cmd":"split.open","tabIds":[a,b],"layout":"row"}))
            .unwrap();
        assert_eq!(core.model.state.active_tab.as_deref(), Some(a.as_str()));
        assert!(!core.focus_split_tab(&c));
        assert!(!core.focus_split_tab(&agent));
        assert!(!core.focus_split_tab(&a));
        assert!(core.focus_split_tab(&b));
        assert_eq!(core.model.state.active_tab.as_deref(), Some(b.as_str()));
        assert!(core.model.state.split.is_some());
        assert!(!core.focus_split_tab(&b));
    }

    #[test]
    fn page_signals_retain_dirty_forms_and_hooks_cover_web_audio_and_detached_media() {
        assert!(!PAGE_HOOKS.contains("'submit'"));
        assert!(PAGE_HOOKS.contains("HTMLMediaElement.prototype.play"));
        assert!(PAGE_HOOKS.contains("AudioContext"));
        assert!(PAGE_HOOKS.contains("webkitAudioContext"));
        assert!(PAGE_HOOKS.contains("statechange"));

        let mut core = Core::new(Model::default(), PathBuf::new());
        let tab = core.model.new_tab("https://form.example", "home", false);
        core.set_page_signal(10, "f1".into(), "internal.form", &tab, true)
            .unwrap();
        core.set_page_signal(10, "f2".into(), "internal.form", &tab, true)
            .unwrap();
        assert!(core.model.unsaved.contains(&tab));

        core.set_page_signal(10, "f1".into(), "internal.form", &tab, false)
            .unwrap();
        assert!(core.model.unsaved.contains(&tab));

        core.clear_frame_signals(&tab, 10, None);
        assert!(!core.model.unsaved.contains(&tab));

        core.set_page_signal(10, "f1".into(), "internal.audible", &tab, true)
            .unwrap();
        assert!(core.model.tab(&tab).unwrap().audible);
        core.clear_frame_signals(&tab, 10, Some("f1"));
        assert!(!core.model.tab(&tab).unwrap().audible);
    }

    #[test]
    fn graceful_close_defers_removal_and_orders_window_close_tabs() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        let active = core.model.state.active_tab.clone().unwrap();
        let dirty = core.model.new_tab("https://dirty.example", "home", false);
        let plain = core.model.new_tab("https://plain.example", "home", false);
        let discarded = core.model.new_tab("https://sleep.example", "home", false);
        let placeholder = core.model.new_tab("https://ph.example", "home", false);
        let agent = core
            .model
            .new_tab("https://agent.example", crate::model::AGENTS, true);

        core.model.unsaved.insert(dirty.clone());
        core.sleeping_placeholders.insert(placeholder.clone());
        for (id, browser_id) in [
            (&active, 1),
            (&dirty, 2),
            (&plain, 3),
            (&placeholder, 4),
            (&agent, 5),
        ] {
            let EnsureAction::Create(gen) = core.lifecycle.begin_ensure(id, "https://x.example")
            else {
                panic!("expected create");
            };
            assert_eq!(
                core.lifecycle
                    .on_after_created(id, gen, browser_id, false, true),
                CreatedAction::Attach { pending_url: None }
            );
        }

        assert_eq!(
            core.ordered_window_close_tabs(),
            vec![dirty.clone(), active.clone(), plain.clone()]
        );

        assert_eq!(
            core.command(&json!({"cmd":"tab.close","id":discarded})),
            Err("window not ready".into())
        );
        assert!(core.model.tab(&discarded).is_none());

        core.pending_tab_closes.insert(dirty.clone());
        assert!(core.model.tab(&dirty).is_some());
        core.confirm_browser_close(&dirty, 2);
        assert!(!core.pending_tab_closes.contains(&dirty));
        assert!(core.confirmed_tab_closes.contains(&2));
        assert!(core.lifecycle.is_closing_browser(2));

        core.pending_tab_closes.insert(plain.clone());
        core.close_content(&plain);
        assert!(!core.pending_tab_closes.contains(&plain));
        core.confirm_browser_close(&plain, 3);
        assert!(!core.confirmed_tab_closes.contains(&3));
    }

    #[test]
    fn agent_wake_resumes_frozen_tabs_and_preserves_lifecycle_on_ensure() {
        struct MockHost {
            model: Model,
            calls: Vec<(String, String)>,
        }
        impl SleepHost for MockHost {
            fn model(&self) -> &Model {
                &self.model
            }
            fn model_mut(&mut self) -> &mut Model {
                &mut self.model
            }
            fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<(), String> {
                self.calls.push((id.into(), format!("hidden:{hidden}")));
                Ok(())
            }
            fn lifecycle(&mut self, id: &str, state: &str) -> Result<(), String> {
                self.calls.push((id.into(), format!("lifecycle:{state}")));
                Ok(())
            }
            fn close_browser(&mut self, id: &str) -> Result<(), String> {
                self.calls.push((id.into(), "close".into()));
                Ok(())
            }
            fn create_browser(&mut self, id: &str) -> Result<(), String> {
                self.calls.push((id.into(), "create".into()));
                Ok(())
            }
        }

        let mut model = Model::default();
        let frozen = model.new_tab("https://frozen.example", "home", false);
        model.tab_mut(&frozen).unwrap().sleep = SleepState::Frozen;
        let discarded = model.new_tab("https://discarded.example", "home", false);
        let live = model.state.active_tab.clone().unwrap();
        let mut host = MockHost {
            model,
            calls: Vec::new(),
        };

        wake_for_agent(&mut host, &frozen).unwrap();
        assert_eq!(host.model.tab(&frozen).unwrap().sleep, SleepState::Live);
        assert_eq!(
            host.calls,
            vec![
                (frozen.clone(), "lifecycle:active".into()),
                (frozen.clone(), "hidden:false".into()),
            ]
        );
        host.calls.clear();

        wake_for_agent(&mut host, &discarded).unwrap();
        assert_eq!(host.model.tab(&discarded).unwrap().sleep, SleepState::Live);
        assert_eq!(
            host.calls,
            vec![
                (discarded.clone(), "create".into()),
                (discarded.clone(), "hidden:false".into()),
            ]
        );
        host.calls.clear();

        wake_for_agent(&mut host, &live).unwrap();
        assert_eq!(host.calls, vec![(live, "create".into())]);
    }

    #[test]
    fn taskmgr_subscribers_stop_sampling_when_last_subscriber_leaves() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        assert!(core.taskmgr_subscribers.is_empty());
        assert_eq!(core.taskmgr_generation, 0);

        core.set_taskmgr_subscription((10, "f1".into()), true);
        assert_eq!(core.taskmgr_subscribers.len(), 1);
        assert_eq!(core.taskmgr_generation, 1);

        core.set_taskmgr_subscription((20, "f2".into()), true);
        assert_eq!(core.taskmgr_subscribers.len(), 2);
        assert_eq!(core.taskmgr_generation, 1);

        core.clear_taskmgr_subscribers(10, None);
        assert_eq!(core.taskmgr_subscribers.len(), 1);
        assert_eq!(core.taskmgr_generation, 1);

        core.clear_taskmgr_subscribers(20, Some("other"));
        assert_eq!(core.taskmgr_subscribers.len(), 1);
        assert_eq!(core.taskmgr_generation, 1);

        core.clear_taskmgr_subscribers(20, Some("f2"));
        assert!(core.taskmgr_subscribers.is_empty());
        assert_eq!(core.taskmgr_generation, 2);
    }

    #[test]
    fn view_visibility_cooperates_with_overlays_glance_split_and_window_coverage() {
        let mut core = Core::new(Model::default(), PathBuf::new());
        let a = core.model.state.active_tab.clone().unwrap();
        let b = core.model.new_tab("https://b.example", "home", false);
        let bg = core.model.new_tab("https://bg.example", "home", false);
        let agent = core
            .model
            .new_tab("https://agent.example", crate::model::AGENTS, true);

        assert_eq!(core.view_visibility("ui", false), (false, true));
        assert_eq!(core.view_visibility(&a, false), (false, true));
        assert_eq!(core.view_visibility(&bg, false), (true, false));
        assert_eq!(core.view_visibility(&bg, true), (false, false));
        assert_eq!(core.view_visibility(&agent, false), (false, false));

        core.overlay_open = true;
        assert_eq!(core.view_visibility("ui", false), (false, true));
        assert_eq!(core.view_visibility(&a, false), (false, false));
        assert_eq!(core.view_visibility(&a, true), (false, false));
        core.overlay_open = false;

        core.model
            .command(&json!({"cmd":"glance.open","url":"https://g.example"}))
            .unwrap();
        assert_eq!(core.view_visibility(&a, false), (false, false));
        assert_eq!(core.view_visibility(&a, true), (false, false));
        assert_eq!(core.view_visibility("glance", false), (false, true));

        core.overlay_open = true;
        assert_eq!(core.view_visibility("glance", false), (false, false));
        assert_eq!(core.view_visibility("glance", true), (false, false));
        core.overlay_open = false;

        core.window_covered = true;
        assert_eq!(core.view_visibility("ui", false), (true, false));
        assert_eq!(core.view_visibility("glance", false), (true, false));
        assert_eq!(core.view_visibility("glance", true), (false, true));
        assert_eq!(core.view_visibility(&a, false), (true, false));
        assert_eq!(core.view_visibility(&a, true), (false, false));
        core.window_covered = false;

        core.model.command(&json!({"cmd":"glance.close"})).unwrap();
        core.model
            .command(&json!({"cmd":"split.open","tabIds":[a,b],"layout":"row"}))
            .unwrap();
        assert_eq!(core.view_visibility(&a, false), (false, true));
        assert_eq!(core.view_visibility(&b, false), (false, true));
        assert_eq!(core.view_visibility(&bg, false), (true, false));
    }

    #[test]
    fn window_close_timeout_respects_dialogs_and_skips_frozen_tabs() {
        let dir = std::env::temp_dir().join(format!(
            "inertial-window-close-test-{}",
            crate::model::now_ms()
        ));
        let mut core = Core::new(Model::default(), dir.clone());
        let active = core.model.state.active_tab.clone().unwrap();
        let frozen = core.model.new_tab("https://frozen.example", "home", false);
        core.model.tab_mut(&frozen).unwrap().sleep = SleepState::Frozen;
        for (id, browser_id) in [(&active, 1), (&frozen, 2)] {
            let EnsureAction::Create(gen) = core.lifecycle.begin_ensure(id, "https://x.example")
            else {
                panic!("expected create");
            };
            assert_eq!(
                core.lifecycle
                    .on_after_created(id, gen, browser_id, false, true),
                CreatedAction::Attach { pending_url: None }
            );
        }
        assert_eq!(core.ordered_window_close_tabs(), vec![active.clone()]);

        core.window_close_pending = true;
        core.window_close_current = Some(1);
        core.window_close_generation = 1;
        core.mark_window_close_dialog(1);
        assert!(core.window_close_dialog_open);
        core.timeout_window_close(1);
        assert!(core.window_close_pending);
        assert!(!core.closing);

        assert!(core.on_window_close_confirmed(1));
        assert!(!core.on_window_close_confirmed(1));
        assert!(!core.window_close_dialog_open);
        assert_eq!(core.window_close_generation, 2);

        core.timeout_window_close(1);
        assert!(core.window_close_pending);
        core.timeout_window_close(2);
        assert!(!core.window_close_pending);
        assert!(core.closing);
        let _ = std::fs::remove_dir_all(dir);
    }
}
