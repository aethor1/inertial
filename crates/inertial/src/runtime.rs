use crate::{
    agent, agent_scripts,
    model::Model,
    platform, scheme,
    sleep_hooks::{self, SleepHost},
    sleep_types::{Action, SleepState},
};
use cef::{wrapper::message_router::*, *};
use inertial_cli::protocol::{Request as AgentRequest, Response as AgentResponse};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    time::Duration,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, ShowWindow, HWND_TOP, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    WS_EX_NOACTIVATE, WS_VISIBLE,
};

thread_local! { static CORE: RefCell<Option<Core>> = const { RefCell::new(None) }; }
static ROUTER: OnceLock<Arc<BrowserSideRouter>> = OnceLock::new();

type Job = Box<dyn FnOnce(&mut Core) + Send>;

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
    let mut task = UiTask::new(Arc::new(Mutex::new(Some(Box::new(job)))));
    if delay == 0 {
        post_task(ThreadId::UI, Some(&mut task));
    } else {
        post_delayed_task(ThreadId::UI, Some(&mut task), delay);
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
        _browser: Option<Browser>,
        frame: Option<Frame>,
        _query: i64,
        request: &str,
        _persistent: bool,
        callback: Arc<Mutex<dyn BrowserSideCallback>>,
    ) -> bool {
        let value = match serde_json::from_str::<Value>(request) {
            Ok(value) => value,
            Err(error) => {
                callback.lock().unwrap().failure(400, &error.to_string());
                return true;
            }
        };
        let url = frame
            .map(|f| CefString::from(&f.url()).to_string())
            .unwrap_or_default();
        let trusted = url.starts_with("inertial://ui/")
            || url == "inertial://taskmanager/"
            || url == "inertial://taskmanager";
        let alt = value["cmd"] == "internal.altclick";
        if !trusted && !alt {
            callback.lock().unwrap().failure(403, "untrusted origin");
            return true;
        }
        later(0, move |core| {
            let result = if alt {
                core.command(&json!({"cmd":"glance.open","url":value["url"]}))
            } else {
                core.command(&value)
            };
            match result {
                Ok(()) => callback.lock().unwrap().success_str("{}"),
                Err(error) => callback.lock().unwrap().failure(400, &error),
            }
        });
        true
    }
}

struct Content {
    browser: Browser,
    registration: Option<Registration>,
}
struct Pending {
    reply: mpsc::Sender<AgentResponse>,
    kind: String,
    tab: String,
    timeout_ms: u64,
    retry: Option<(AgentRequest, std::time::Instant)>,
}

struct Core {
    model: Model,
    data: PathBuf,
    window: Option<Window>,
    ui: Option<BrowserView>,
    content: HashMap<String, Content>,
    creating: HashSet<String>,
    canceled: HashSet<String>,
    rect: Rect,
    state_pending: bool,
    save_generation: u64,
    ready: bool,
    closing: bool,
    enabled: Arc<AtomicBool>,
    pipe: Option<agent::AgentServer>,
    pending: HashMap<i32, Pending>,
    next_cdp: i32,
    taskmgr: bool,
    power: Value,
    mods: Value,
    tick: u64,
    live_browsers: usize,
}

impl Core {
    fn new(model: Model, data: PathBuf) -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(model.state.agent_enabled)),
            model,
            data,
            window: None,
            ui: None,
            content: HashMap::new(),
            creating: HashSet::new(),
            canceled: HashSet::new(),
            rect: Rect {
                x: 260,
                y: 50,
                width: 1000,
                height: 750,
            },
            state_pending: false,
            save_generation: 0,
            ready: false,
            closing: false,
            pipe: None,
            pending: HashMap::new(),
            next_cdp: 1,
            taskmgr: false,
            power: Value::Null,
            mods: Value::Null,
            tick: 0,
            live_browsers: 0,
        }
    }
    fn emit(&self, event: &str, data: &Value) {
        let mut frames: Vec<_> = self
            .ui
            .as_ref()
            .and_then(|v| v.browser())
            .and_then(|b| b.main_frame())
            .into_iter()
            .collect();
        for entry in self.content.values() {
            if let Some(frame) = entry.browser.main_frame() {
                let url = CefString::from(&frame.url()).to_string();
                if url == "inertial://taskmanager" || url == "inertial://taskmanager/" {
                    frames.push(frame);
                }
            }
        }
        for frame in frames {
            let js = format!(
                "window.__inertialEmit && window.__inertialEmit({}, {})",
                json!(event),
                data
            );
            frame.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
        }
    }
    fn changed(&mut self) {
        if !self.state_pending {
            self.state_pending = true;
            later(16, |core| {
                core.state_pending = false;
                core.emit("state", &serde_json::to_value(&core.model.state).unwrap());
            });
        }
        self.save_generation += 1;
        let generation = self.save_generation;
        later(1000, move |core| {
            if generation == core.save_generation {
                if let Err(error) = core.model.save(&core.data) {
                    eprintln!("save session: {error}");
                }
            }
        });
    }
    fn browser(&self, id: &str) -> Option<Browser> {
        self.content.get(id).map(|entry| entry.browser.clone())
    }
    fn ensure(&mut self, id: &str) -> Result<(), String> {
        if self.content.contains_key(id) {
            return Ok(());
        }
        if self.creating.contains(id) {
            self.canceled.remove(id);
            return Ok(());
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
        let window = self.window.as_ref().ok_or("window not ready")?;
        let mut client = BrowserClient::new(id.to_owned());
        let mut info = WindowInfo {
            runtime_style: RuntimeStyle::CHROME,
            ..Default::default()
        }
        .set_as_child(window.window_handle(), &self.rect);
        info.style &= !WS_VISIBLE;
        info.ex_style |= WS_EX_NOACTIVATE;
        self.creating.insert(id.to_owned());
        if browser_host_create_browser(
            Some(&info),
            Some(&mut client),
            Some(&CefString::from(url.as_str())),
            Some(&BrowserSettings::default()),
            None,
            None,
        ) == 0
        {
            self.creating.remove(id);
            return Err("create Chrome browser failed".into());
        }
        if let Some(tab) = self.model.tab_mut(id) {
            tab.sleep = SleepState::Live;
        }
        Ok(())
    }
    fn close_content(&mut self, id: &str) {
        if self.creating.contains(id) {
            self.canceled.insert(id.to_owned());
        }
        if let Some(entry) = self.content.remove(id) {
            if let Some(host) = entry.browser.host() {
                host.close_browser(1);
            }
        }
    }
    fn sync(&mut self) -> Result<(), String> {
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
        for id in &visible {
            self.ensure(id)?;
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
        for (id, entry) in &self.content {
            if id == "glance" {
                continue;
            }
            let index = visible.iter().position(|v| v == id);
            position(
                entry,
                index.and_then(|i| boxes.get(i)),
                self.window
                    .as_ref()
                    .and_then(|w| w.display())
                    .map(|d| d.device_scale_factor())
                    .unwrap_or(1.0),
            );
            if let Some(host) = entry.browser.host() {
                host.was_hidden((index.is_none() && !self.model.agent_owned.contains(id)) as i32);
            }
        }
        if self.model.state.glance.is_some() {
            self.ensure("glance")?;
            if let Some(entry) = self.content.get("glance") {
                let inset = 36.min(self.rect.width / 8).min(self.rect.height / 8);
                position(
                    entry,
                    Some(&Rect {
                        x: self.rect.x + inset,
                        y: self.rect.y + inset,
                        width: self.rect.width - inset * 2,
                        height: self.rect.height - inset * 2,
                    }),
                    self.window
                        .as_ref()
                        .and_then(|w| w.display())
                        .map(|d| d.device_scale_factor())
                        .unwrap_or(1.0),
                );
            }
        } else {
            self.close_content("glance");
        }
        Ok(())
    }
    fn command(&mut self, value: &Value) -> Result<(), String> {
        let cmd = value["cmd"].as_str().ok_or("missing cmd")?;
        let id = value["id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| self.model.state.active_tab.clone())
            .unwrap_or_default();
        match cmd {
            "internal.ready" => {
                self.start_services();
                self.changed();
                self.emit("mods", &self.mods);
                self.emit("power", &self.power);
                return Ok(());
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
            }
            "tab.sleep" => {
                sleep_hooks::apply(self, Action::Discard(id.clone()))?;
            }
            "tab.wake" => {
                sleep_hooks::apply(self, Action::Wake(id.clone()))?;
            }
            "nav.back" | "nav.forward" | "nav.reload" => {
                let browser = self.browser(&id).ok_or("tab has no browser")?;
                match cmd {
                    "nav.back" => browser.go_back(),
                    "nav.forward" => browser.go_forward(),
                    _ => browser.reload(),
                }
            }
            "nav.go" => {
                self.model.command(value)?;
                self.ensure(&id)?;
                if let Some(frame) = self.browser(&id).and_then(|b| b.main_frame()) {
                    frame.load_url(Some(&CefString::from(
                        self.model.tab(&id).unwrap().url.as_str(),
                    )));
                }
            }
            "glance.open" => {
                self.close_content("glance");
                self.model.command(value)?;
            }
            "mods.list" => {
                self.update_mods();
                self.emit("mods", &self.mods);
                return Ok(());
            }
            "mods.toggle" => {
                self.model.command(value)?;
                self.update_mods();
                self.emit("mods", &self.mods);
            }
            "taskmgr.subscribe" => {
                self.taskmgr = value["on"].as_bool().unwrap_or(false);
                if self.taskmgr {
                    self.emit_taskmgr();
                }
                return Ok(());
            }
            "taskmgr.kill" => {
                return Err("process sampler is not integrated; end a tab with tab.close".into());
            }
            _ => {
                self.model.command(value)?;
            }
        }
        self.enabled
            .store(self.model.state.agent_enabled, Ordering::Release);
        self.sync()?;
        if matches!(
            cmd,
            "tab.activate"
                | "workspace.switch"
                | "workspace.next"
                | "workspace.prev"
                | "split.open"
        ) {
            let visible: Vec<_> = self
                .model
                .state
                .split
                .as_ref()
                .map(|s| s.tab_ids.clone())
                .unwrap_or_else(|| self.model.state.active_tab.iter().cloned().collect());
            for id in visible {
                let _ = self.cdp(
                    &id,
                    "Page.setWebLifecycleState",
                    json!({"state":"active"}),
                    None,
                );
            }
        }
        if cmd == "tab.activate" || cmd == "tab.wake" {
            if let Some(host) = self.browser(&id).and_then(|b| b.host()) {
                host.set_focus(1);
            }
        }
        self.changed();
        Ok(())
    }
    fn start_services(&mut self) {
        if self.ready {
            return;
        }
        self.ready = true;
        if let Err(error) = platform::register_gpu_preference() {
            eprintln!("GPU preference: {error}");
        }
        self.power = platform::power();
        self.update_mods();
        let enabled = self.enabled.clone();
        self.pipe = match agent::start(self.enabled.clone(), move |request, stop| {
            let timeout = if request.cmd == "waitFor" {
                request
                    .args
                    .get("timeoutMs")
                    .and_then(Value::as_u64)
                    .unwrap_or(10000)
                    .saturating_add(5000)
            } else {
                15000
            };
            let (tx, rx) = mpsc::channel();
            later(0, move |core| core.agent_command(request, tx));
            let deadline =
                std::time::Instant::now() + Duration::from_millis(timeout.min(3_600_000));
            while !stop.load(Ordering::Acquire) && enabled.load(Ordering::Acquire) {
                match rx.recv_timeout(Duration::from_millis(20)) {
                    Ok(response) => return response,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) if std::time::Instant::now() >= deadline => break,
                    Err(_) => {}
                }
            }
            AgentResponse::failure("browser request stopped or timed out")
        }) {
            Ok(pipe) => Some(pipe),
            Err(error) => {
                eprintln!("agent pipe: {error}");
                None
            }
        };
        later(200, |core| core.service_tick());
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
    fn service_tick(&mut self) {
        if self.closing {
            return;
        }
        self.tick += 1;
        self.update_mods();
        if self.tick % 150 == 0 {
            let power = platform::power();
            if power != self.power {
                self.power = power;
                self.emit("power", &self.power);
            }
        }
        if self.taskmgr && self.tick % 5 == 0 {
            self.emit_taskmgr();
        }
        if self.tick % 5 == 0 {
            for (id, entry) in &self.content {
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
        later(200, |core| core.service_tick());
    }
    fn emit_taskmgr(&self) {
        self.emit("taskmgr", &json!({"rows":[],"totals":{"cpu":0,"workingSet":0,"privateBytes":0,"gpuDedicated":0,"gpuShared":0,"gpuEngine":0,"ioRead":0,"ioWrite":0,"netRx":0,"netTx":0,"uptimeSec":0},"unavailable":"process sampler not integrated"}));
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
        let host = self
            .browser(id)
            .and_then(|browser| browser.host())
            .ok_or("browser is not ready")?;
        let entry = self.content.get_mut(id).ok_or("unknown tab")?;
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
                let _ = pending
                    .reply
                    .send(AgentResponse::failure("DevTools rejected request"));
            }
            return Err("DevTools rejected request".into());
        }
        if let Some(timeout) = timeout {
            later(timeout.min(i64::MAX as u64) as i64, move |core| {
                if let Some(pending) = core.pending.remove(&message_id) {
                    let _ = pending
                        .reply
                        .send(AgentResponse::failure("DevTools request timed out"));
                }
            });
        }
        Ok(())
    }
    fn agent_command(&mut self, request: AgentRequest, reply: mpsc::Sender<AgentResponse>) {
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
            let _ = reply.send(AgentResponse::failure("timeoutMs is out of range"));
            return;
        };
        self.agent_dispatch(request, reply, deadline);
    }
    fn agent_dispatch(
        &mut self,
        request: AgentRequest,
        reply: mpsc::Sender<AgentResponse>,
        deadline: std::time::Instant,
    ) {
        let retry = request.clone();
        let args = Value::Object(request.args);
        let result = (|| -> Result<Option<Value>, String> {
            if !self.enabled.load(Ordering::Acquire) {
                return Err("agent control is off".into());
            }
            match request.cmd.as_str() {
                "tabs" => return Ok(Some(serde_json::to_value(&self.model.state.tabs).unwrap())),
                "open" => {
                    let url = args["url"].as_str().ok_or("missing url")?;
                    let id = self.model.new_tab(url, crate::model::AGENTS, true);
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
            self.ensure(&id)?;
            if self.browser(&id).is_none() {
                if std::time::Instant::now() >= deadline {
                    return Err("browser creation timed out".into());
                }
                let tx = reply.clone();
                later(30, move |core| core.agent_dispatch(retry, tx, deadline));
                return Ok(None);
            }
            if request.cmd == "goto" {
                self.command(&json!({"cmd":"nav.go","id":id,"url":args["url"]}))?;
                return Ok(Some(json!({"tab":id})));
            }
            let pending = Pending {
                reply: reply.clone(),
                kind: request.cmd.clone(),
                tab: id.clone(),
                timeout_ms: if request.cmd == "waitFor" {
                    deadline
                        .saturating_duration_since(std::time::Instant::now())
                        .as_millis()
                        .min(u64::MAX as u128) as u64
                        + 1000
                } else {
                    14000
                },
                retry: if request.cmd == "waitFor" {
                    Some((retry, deadline))
                } else {
                    None
                },
            };
            if request.cmd == "shot" {
                self.cdp(
                    &id,
                    "Page.captureScreenshot",
                    json!({"format":"png","captureBeyondViewport":false}),
                    Some(pending),
                )?;
                return Ok(None);
            }
            if request.cmd == "cdp" {
                self.cdp(
                    &id,
                    args["method"].as_str().ok_or("missing method")?,
                    args.get("params").cloned().unwrap_or(json!({})),
                    Some(pending),
                )?;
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
                    deadline
                        .saturating_duration_since(std::time::Instant::now())
                        .as_millis()
                        .min(u64::MAX as u128) as u64,
                ),
                _ => return Err("unknown agent command".into()),
            };
            self.cdp(&id, "Runtime.evaluate", json!({"expression":js,"returnByValue":true,"awaitPromise":true,"userGesture":true}), Some(pending))?;
            Ok(None)
        })();
        match result {
            Ok(Some(value)) => {
                let _ = reply.send(AgentResponse::success(value));
            }
            Err(error) => {
                let _ = reply.send(AgentResponse::failure(error));
            }
            Ok(None) => {}
        }
    }
    fn shortcut(&mut self, key: i32, modifiers: u32) {
        let ctrl = modifiers & 4 != 0;
        let shift = modifiers & 2 != 0;
        let alt = modifiers & 8 != 0;
        let active = self.model.state.active_tab.clone().unwrap_or_default();
        let command = match key {
            27 if shift => json!({"cmd":"tab.new","url":"inertial://taskmanager"}),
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
            76 if ctrl => {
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
            9 if ctrl => {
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
    fn model(&self) -> &Model {
        &self.model
    }
    fn model_mut(&mut self) -> &mut Model {
        &mut self.model
    }
    fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<(), String> {
        if let Some(host) = self.browser(id).and_then(|b| b.host()) {
            host.was_hidden(hidden as i32);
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
    fn close_browser(&mut self, id: &str) -> Result<(), String> {
        self.close_content(id);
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
                if let Some(pending) = core.pending.remove(&id) {
                    if success == 0 && navigation_context_lost(&result) {
                        if let Some((request, deadline)) = pending.retry.as_ref() {
                            if std::time::Instant::now() < *deadline {
                                let request = request.clone(); let deadline = *deadline; let reply = pending.reply.clone();
                                later(50, move |core| core.agent_dispatch(request, reply, deadline));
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
                    let _ = pending.reply.send(response);
                }
            });
        }
    }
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

fn number(value: &Value, key: &str, default: i32) -> i32 {
    value[key]
        .as_f64()
        .filter(|n| n.is_finite())
        .map(|n| n.clamp(-32000.0, 32000.0) as i32)
        .unwrap_or(default)
}

fn position(entry: &Content, bounds: Option<&Rect>, scale: f32) {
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
                ShowWindow(window, SW_SHOWNOACTIVATE);
            } else {
                ShowWindow(window, SW_HIDE);
            }
        }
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
    let mut offset = 0;
    for (i, weight) in weights.iter().enumerate() {
        if layout == "grid" {
            let columns = if count > 1 { 2 } else { 1 };
            let rows = count.div_ceil(columns);
            let x = (i % columns) as i32 * rect.width / columns as i32;
            let y = (i / columns) as i32 * rect.height / rows as i32;
            result.push(Rect {
                x: rect.x + x,
                y: rect.y + y,
                width: rect.width / columns as i32,
                height: rect.height / rows as i32,
            });
        } else {
            let extent = if layout == "column" {
                rect.height
            } else {
                rect.width
            };
            let size = if i == count - 1 {
                extent - offset
            } else {
                (extent as f64 * weight / total).round() as i32
            };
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
            offset += size;
        }
    }
    result
}

wrap_app! {
    struct InertialApp { renderer: RenderProcessHandler, extensions: Arc<Mutex<Vec<String>>> }
    impl App {
        fn on_before_command_line_processing(&self, _process: Option<&CefString>, command: Option<&mut CommandLine>) {
            if let Some(command) = command {
                // shortcut: CEF 158 actor UI dereferences missing tab metadata, remove GlicActorUi after the upstream child-browser fix
                command.append_switch_with_value(Some(&CefString::from("disable-features")), Some(&CefString::from("Translate,MediaRouter,OptimizationHints,InterestFeedContentSuggestions,CalculateNativeWinOcclusion,GlicActorUi")));
                command.append_switch(Some(&CefString::from("disable-background-networking")));
                command.append_switch_with_value(Some(&CefString::from("enable-features")), Some(&CefString::from("IntensiveWakeUpThrottling,BackForwardCache")));
                command.append_switch(Some(&CefString::from("process-per-site")));
                let extensions = self.extensions.lock().unwrap();
                if !extensions.is_empty() { command.append_switch_with_value(Some(&CefString::from("load-extension")), Some(&CefString::from(extensions.join(",").as_str()))); }
            }
        }
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(registrar) = registrar { registrar.add_custom_scheme(Some(&CefString::from("inertial")), SchemeOptions::STANDARD.get_raw() | SchemeOptions::SECURE.get_raw() | SchemeOptions::CORS_ENABLED.get_raw() | SchemeOptions::FETCH_ENABLED.get_raw()); }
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
                let url = CefString::from(&frame.url()).to_string();
                if !url.starts_with("inertial://") {
                    frame.execute_java_script(Some(&CefString::from("document.addEventListener('click',e=>{const a=e.target.closest&&e.target.closest('a[href]');if(e.altKey&&a){e.preventDefault();e.stopImmediatePropagation();window.cefQuery({request:JSON.stringify({cmd:'internal.altclick',url:a.href}),onSuccess:()=>{},onFailure:()=>{}})}},true)")), None, 0);
                }
            }
        }
        fn on_context_released(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, context: Option<&mut V8Context>) { self.router.on_context_released(browser.cloned(), frame.cloned(), context.cloned()); }
        fn on_process_message_received(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, process: ProcessId, message: Option<&mut ProcessMessage>) -> i32 { self.router.on_process_message_received(browser.cloned(), frame.cloned(), Some(process), message.cloned()) as i32 }
    }
}

wrap_browser_process_handler! {
    struct BrowserProcess;
    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            scheme::register();
            router().add_handler(Arc::new(Bridge), false);
            let mut client = BrowserClient::new("ui".into());
            let mut delegate = ContentDelegate::new();
            let Some(view) = browser_view_create(Some(&mut client), Some(&CefString::from("inertial://ui/index.html")), Some(&BrowserSettings::default()), None, None, Some(&mut delegate)) else { quit_message_loop(); return; };
            CORE.with(|cell| { if let Some(core) = cell.borrow_mut().as_mut() { core.ui = Some(view.clone()); } });
            let mut delegate = MainWindow::new(view);
            window_create_top_level(Some(&mut delegate));
        }
    }
}

wrap_browser_view_delegate! {
    struct ContentDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_window_delegate! {
    struct MainWindow { ui: BrowserView }
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size { Size { width: 1280, height: 820 } }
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
                later(0, move |core| { core.window = Some(window); let _ = core.sync(); core.changed(); });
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
            later(0, |core| {
                core.closing = true;
                let _ = core.model.save(&core.data);
                let ids: Vec<_> = core.content.keys().cloned().collect();
                for id in ids { core.close_content(&id); }
            });
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            later(0, |core| { core.closing = true; core.window = None; if core.live_browsers == 0 && core.creating.is_empty() { quit_message_loop(); } });
        }
        fn can_close(&self, _window: Option<&mut Window>) -> i32 { self.ui.browser().and_then(|b| b.host()).map(|h| h.try_close_browser()).unwrap_or(1) }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

wrap_client! {
    struct BrowserClient { id: String }
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(LifeSpan::new(self.id.clone())) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Loading::new(self.id.clone())) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Display::new(self.id.clone())) }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> { Some(Keyboard::new()) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Navigation::new(self.id.clone())) }
        fn on_process_message_received(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, process: ProcessId, message: Option<&mut ProcessMessage>) -> i32 { router().on_process_message_received(browser.cloned(), frame.cloned(), process, message.cloned()) as i32 }
    }
}

wrap_life_span_handler! {
    struct LifeSpan { id: String }
    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let browser = browser.cloned(); let id = self.id.clone();
            later(0, move |core| {
                core.live_browsers += 1;
                if let Some(browser) = browser { if core.creating.remove(&id) {
                    if core.closing || core.canceled.remove(&id) || (id != "glance" && core.model.tab(&id).is_none()) {
                        if let Some(host) = browser.host() { host.close_browser(1); }
                    } else {
                        core.content.insert(id, Content { browser, registration: None });
                        let _ = core.sync(); core.changed();
                    }
                } }
            });
        }
        fn on_before_close(&self, browser: Option<&mut Browser>) {
            router().on_before_close(browser.as_deref().cloned());
            let id = self.id.clone();
            later(0, move |core| {
                core.live_browsers = core.live_browsers.saturating_sub(1);
                if id == "ui" { core.closing = true; }
                if core.closing && core.live_browsers == 0 && core.creating.is_empty() { quit_message_loop(); }
            });
        }
        fn on_before_popup(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _popup_id: i32, url: Option<&CefString>, _name: Option<&CefString>, _disposition: WindowOpenDisposition, _gesture: i32, _features: Option<&PopupFeatures>, _window: Option<&mut WindowInfo>, _client: Option<&mut Option<Client>>, _settings: Option<&mut BrowserSettings>, _extra: Option<&mut Option<DictionaryValue>>, _no_js: Option<&mut i32>) -> i32 {
            let url = url.map(CefString::to_string).unwrap_or_default();
            later(0, move |core| { let _ = core.command(&json!({"cmd":"tab.new","url":url})); }); 1
        }
    }
}

wrap_load_handler! {
    struct Loading { id: String }
    impl LoadHandler {
        fn on_loading_state_change(&self, _browser: Option<&mut Browser>, loading: i32, _back: i32, _forward: i32) {
            let id = self.id.clone();
            later(0, move |core| { if let Some(tab) = core.model.tab_mut(&id) { tab.loading = loading != 0; core.changed(); } });
        }
        fn on_load_end(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _status: i32) {
            if self.id == "ui" && frame.as_ref().is_some_and(|f| f.is_main() != 0) {
                if let Some(frame) = frame { frame.execute_java_script(Some(&CefString::from("requestAnimationFrame(()=>requestAnimationFrame(()=>window.cefQuery({request:JSON.stringify({cmd:'internal.ready'}),onSuccess:()=>{},onFailure:()=>{}})))")), None, 0); }
            }
        }
    }
}

wrap_display_handler! {
    struct Display { id: String }
    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(CefString::to_string).unwrap_or_default(); let id = self.id.clone();
            later(0, move |core| {
                if id == "glance" { if let Some(glance) = &mut core.model.state.glance { glance.title = title; } }
                else if let Some(tab) = core.model.tab_mut(&id) { tab.title = title; }
                core.changed();
            });
        }
        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if !frame.is_some_and(|f| f.is_main() != 0) { return; }
            let url = url.map(CefString::to_string).unwrap_or_default(); let id = self.id.clone();
            later(0, move |core| { if let Some(tab) = core.model.tab_mut(&id) { tab.url = url; core.changed(); } });
        }
        fn on_favicon_urlchange(&self, _browser: Option<&mut Browser>, urls: Option<&mut CefStringList>) {
            let icon = urls.and_then(|urls| urls.clone().into_iter().next()).map(|s| s.to_string()).unwrap_or_default(); let id = self.id.clone();
            later(0, move |core| { if let Some(tab) = core.model.tab_mut(&id) { tab.favicon = icon; core.changed(); } });
        }
    }
}

wrap_keyboard_handler! {
    struct Keyboard;
    impl KeyboardHandler {
        fn on_pre_key_event(&self, _browser: Option<&mut Browser>, event: Option<&KeyEvent>, _os: Option<&mut cef::sys::MSG>, shortcut: Option<&mut i32>) -> i32 {
            let Some(event) = event else { return 0; };
            if event.type_ != KeyEventType::RAWKEYDOWN && event.type_ != KeyEventType::KEYDOWN { return 0; }
            let key = event.windows_key_code; let modifiers = event.modifiers;
            let handled = (modifiers & 4 != 0 && matches!(key, 9 | 49..=57 | 76 | 84 | 87 | 219 | 221)) || (modifiers & 12 == 12 && matches!(key, 67 | 83)) || (key == 27 && (modifiers & 2 != 0 || CORE.with(|cell| cell.try_borrow().ok().is_some_and(|core| core.as_ref().is_some_and(|core| core.model.state.glance.is_some())))));
            if !handled { return 0; }
            if let Some(shortcut) = shortcut { *shortcut = 1; }
            later(0, move |core| core.shortcut(key, modifiers)); 1
        }
    }
}

wrap_request_handler! {
    struct Navigation { id: String }
    impl RequestHandler {
        fn on_before_browse(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, request: Option<&mut Request>, _gesture: i32, _redirect: i32) -> i32 {
            if self.id == "ui" {
                let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
                if !url.starts_with("inertial://ui/") { return 1; }
            }
            router().on_before_browse(browser.cloned(), frame.cloned()); 0
        }
        fn on_render_process_terminated(&self, browser: Option<&mut Browser>, _status: TerminationStatus, _code: i32, _error: Option<&CefString>) { router().on_render_process_terminated(browser.cloned()); }
        fn on_open_urlfrom_tab(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, url: Option<&CefString>, _disposition: WindowOpenDisposition, _gesture: i32) -> i32 {
            let url = url.map(CefString::to_string).unwrap_or_default();
            later(0, move |core| { let _ = core.command(&json!({"cmd":"tab.new","url":url})); }); 1
        }
    }
}

pub fn run() -> Result<(), String> {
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
    let Some(_instance) = platform::SingleInstance::acquire()? else {
        return Ok(());
    };
    let data = platform::data_dir();
    std::fs::create_dir_all(data.join("profile")).map_err(|e| e.to_string())?;
    let model = Model::load(&data);
    if let Some(paths) = model.state.settings["unpackedExtensions"].as_array() {
        *extensions.lock().unwrap() = paths
            .iter()
            .filter_map(Value::as_str)
            .filter(|path| {
                std::path::Path::new(path).join("manifest.json").is_file() && !path.contains(',')
            })
            .map(str::to_owned)
            .collect();
    }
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
    run_message_loop();
    CORE.with(|cell| {
        if let Some(core) = cell.borrow_mut().as_mut() {
            core.enabled.store(false, Ordering::Release);
            core.pipe.take();
            let _ = core.model.save(&core.data);
        }
        *cell.borrow_mut() = None;
    });
    shutdown();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_only_navigation_context_failures() {
        assert!(navigation_context_lost(&json!({"code":-32000,"message":"Execution context was destroyed during navigation"})));
        assert!(navigation_context_lost(&json!({"code":-32000,"message":"Cannot find context with specified id"})));
        assert!(!navigation_context_lost(&json!({"code":-32000,"message":"Permission denied"})));
        assert!(!navigation_context_lost(&json!({"exceptionDetails":{"text":"ReferenceError"}})));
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
}
