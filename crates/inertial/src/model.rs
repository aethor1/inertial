use inertial_sleep::SleepState;
use serde::{de::DeserializeOwned, Deserialize, Serialize, Serializer};
use serde_json::{json, Value};
use std::{
    cell::Cell,
    collections::HashSet,
    fs,
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub const AGENTS: &str = "agents";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Theme {
    pub accent: String,
    pub gradient: Vec<String>,
    pub grain: f64,
    pub mode: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            accent: "#8ca7ff".into(),
            gradient: vec!["#20263b".into(), "#161b2c".into()],
            grain: 0.04,
            mode: "dark".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub theme: Theme,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Essential {
    pub id: String,
    pub url: String,
    pub title: String,
    pub favicon: String,
}

pub type Bookmark = Essential;

const HISTORY_LIMIT: usize = 5000;
const DOWNLOAD_LIMIT: usize = 200;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub time: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Download {
    pub id: String,
    pub url: String,
    pub path: String,
    pub name: String,
    pub received: i64,
    pub total: i64,
    pub state: String,
    pub time: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Folder {
    pub id: String,
    pub workspace: String,
    pub name: String,
    pub collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: String,
    pub workspace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub pinned: bool,
    pub url: String,
    pub title: String,
    pub favicon: String,
    #[serde(default)]
    pub loading: bool,
    #[serde(default)]
    pub audible: bool,
    #[serde(default)]
    pub muted: bool,
    pub sleep: SleepState,
    pub last_active: u64,
    #[serde(default)]
    pub scroll: [f64; 2],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Split {
    pub tab_ids: Vec<String>,
    pub layout: String,
    pub ratios: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Glance {
    pub url: String,
    pub title: String,
}

fn visible_workspaces<S: Serializer>(
    workspaces: &[Workspace],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    workspaces
        .iter()
        .filter(|w| w.id != AGENTS)
        .collect::<Vec<_>>()
        .serialize(serializer)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub active_workspace: String,
    #[serde(serialize_with = "visible_workspaces")]
    pub workspaces: Vec<Workspace>,
    pub essentials: Vec<Essential>,
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    pub folders: Vec<Folder>,
    pub tabs: Vec<Tab>,
    pub active_tab: Option<String>,
    pub split: Option<Split>,
    pub glance: Option<Glance>,
    pub compact: bool,
    pub agent_enabled: bool,
    pub settings: Value,
}

pub struct Model {
    pub state: State,
    pub agent_owned: HashSet<String>,
    pub devtools: HashSet<String>,
    pub capturing: HashSet<String>,
    pub unsaved: HashSet<String>,
    pub downloading: HashSet<String>,
    pub history: Vec<Visit>,
    pub downloads: Vec<Download>,
    history_dirty: Cell<bool>,
    downloads_dirty: Cell<bool>,
    history_writable: bool,
    downloads_writable: bool,
    pub closed: Vec<Tab>,
    session_writable: bool,
    settings_writable: bool,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn load_list<T: DeserializeOwned>(path: &Path) -> (Vec<T>, bool) {
    match load_json::<Vec<T>>(path) {
        Ok(list) => (list.unwrap_or_default(), true),
        Err(error) => {
            eprintln!("load {}: {error}", path.display());
            (vec![], false)
        }
    }
}

pub(crate) fn id(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{prefix}-{:x}-{:x}",
        now_ms(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing or invalid {key}"))
}

fn is_javascript_url(url: &str) -> bool {
    let cleaned: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    cleaned
        .get(..11)
        .is_some_and(|head| head.eq_ignore_ascii_case("javascript:"))
}

fn nav_url<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    let url = string(value, key)?;
    if is_javascript_url(url) {
        return Err("javascript: urls are not allowed".into());
    }
    Ok(url)
}

fn boolean(value: &Value, key: &str) -> Result<bool, String> {
    value
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("missing or invalid {key}"))
}

pub(crate) fn atomic_json(path: &Path, value: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}", id("tmp")));
    let tmp = std::path::PathBuf::from(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(&bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::{
                MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            };
            let source: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
            let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            if unsafe {
                MoveFileExW(
                    source.as_ptr(),
                    target.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
        #[cfg(not(windows))]
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn quarantine(path: &Path) -> io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".corrupt-{}", id("recovery")));
    fs::rename(path, std::path::PathBuf::from(name))
}

pub(crate) fn load_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(Some(value)),
        Err(_) => {
            quarantine(path)?;
            Ok(None)
        }
    }
}

impl Default for Model {
    fn default() -> Self {
        let mut model = Self {
            state: State {
                active_workspace: "home".into(),
                workspaces: vec![Workspace {
                    id: "home".into(),
                    name: "Home".into(),
                    icon: "H".into(),
                    theme: Theme::default(),
                }],
                essentials: vec![],
                bookmarks: vec![],
                folders: vec![],
                tabs: vec![],
                active_tab: None,
                split: None,
                glance: None,
                compact: false,
                agent_enabled: false,
                settings: json!({}),
            },
            agent_owned: HashSet::new(),
            devtools: HashSet::new(),
            capturing: HashSet::new(),
            unsaved: HashSet::new(),
            downloading: HashSet::new(),
            history: vec![],
            downloads: vec![],
            history_dirty: Cell::new(false),
            downloads_dirty: Cell::new(false),
            history_writable: true,
            downloads_writable: true,
            closed: vec![],
            session_writable: true,
            settings_writable: true,
        };
        model.ensure_agents();
        let id = model.new_tab(crate::pages::NEWTAB_URL, "home", false);
        model.tab_mut(&id).unwrap().sleep = SleepState::Live;
        model.activate(&id).unwrap();
        model
    }
}

impl Model {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("session.json");
        let loaded = load_json::<State>(&path).and_then(|state| {
            if state.as_ref().is_some_and(|state| !valid_state(state)) {
                quarantine(&path)?;
                Ok(None)
            } else {
                Ok(state)
            }
        });
        let session_writable = loaded.is_ok();
        if let Err(error) = &loaded {
            eprintln!("load session: {error}");
        }
        let mut model = loaded
            .ok()
            .flatten()
            .map(|state| Self {
                state,
                agent_owned: HashSet::new(),
                devtools: HashSet::new(),
                capturing: HashSet::new(),
                unsaved: HashSet::new(),
                downloading: HashSet::new(),
                history: vec![],
                downloads: vec![],
                history_dirty: Cell::new(false),
                downloads_dirty: Cell::new(false),
                history_writable: true,
                downloads_writable: true,
                closed: vec![],
                session_writable: true,
                settings_writable: false,
            })
            .unwrap_or_default();
        model.session_writable = session_writable;
        model.settings_writable = false;
        (model.history, model.history_writable) = load_list(&dir.join("history.json"));
        (model.downloads, model.downloads_writable) = load_list(&dir.join("downloads.json"));
        for download in &mut model.downloads {
            if download.state == "progress" {
                download.state = "interrupted".into();
            }
        }
        model.ensure_agents();
        if !model
            .state
            .workspaces
            .iter()
            .any(|w| w.id == model.state.active_workspace && w.id != AGENTS)
        {
            model.state.active_workspace = model
                .state
                .workspaces
                .iter()
                .find(|w| w.id != AGENTS)
                .map(|w| w.id.clone())
                .unwrap_or_else(|| {
                    model.state.workspaces.push(Workspace {
                        id: "home".into(),
                        name: "Home".into(),
                        icon: "H".into(),
                        theme: Theme::default(),
                    });
                    "home".into()
                });
        }
        model.state.tabs.retain(|tab| {
            tab.workspace != AGENTS && model.state.workspaces.iter().any(|w| w.id == tab.workspace)
        });
        if !model.state.tabs.iter().any(|tab| {
            Some(&tab.id) == model.state.active_tab.as_ref()
                && tab.workspace == model.state.active_workspace
        }) {
            model.state.active_tab = model
                .state
                .tabs
                .iter()
                .filter(|tab| tab.workspace == model.state.active_workspace)
                .max_by_key(|tab| tab.last_active)
                .map(|tab| tab.id.clone());
        }
        for tab in &mut model.state.tabs {
            tab.loading = false;
            tab.audible = false;
            tab.muted = false;
            tab.sleep = if Some(&tab.id) == model.state.active_tab.as_ref() {
                SleepState::Live
            } else {
                SleepState::Discarded
            };
        }
        model.state.split = None;
        model.state.glance = None;
        if !model.state.settings.is_object() {
            model.state.settings = json!({});
        }
        model
    }

    pub fn load_settings(&mut self, dir: &Path) -> io::Result<()> {
        self.settings_writable = false;
        self.state.settings =
            load_json::<serde_json::Map<String, Value>>(&dir.join("settings.json"))?
                .map(Value::Object)
                .unwrap_or_else(|| json!({}));
        self.settings_writable = true;
        self.state.agent_enabled = self
            .state
            .settings
            .get("agentEnabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(())
    }

    fn ensure_agents(&mut self) {
        if !self.state.workspaces.iter().any(|w| w.id == AGENTS) {
            self.state.workspaces.push(Workspace {
                id: AGENTS.into(),
                name: "Agents".into(),
                icon: String::new(),
                theme: Theme::default(),
            });
        }
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        if !self.session_writable {
            return Err(io::Error::other(
                "session recovery failed; original file preserved",
            ));
        }
        fs::create_dir_all(dir)?;
        let mut value = serde_json::to_value(&self.state)?;
        if let Some(tabs) = value.get_mut("tabs").and_then(Value::as_array_mut) {
            tabs.retain(|tab| tab["workspace"] != AGENTS);
            for tab in tabs {
                let active =
                    tab.get("id").and_then(Value::as_str) == self.state.active_tab.as_deref();
                let object = tab.as_object_mut().unwrap();
                if let Some(url) = object.get("url").and_then(Value::as_str).map(str::to_owned) {
                    object.insert("url".into(), json!(crate::pages::sanitize_saved_url(&url)));
                }
                for field in ["loading", "audible", "muted"] {
                    object.remove(field);
                }
                object.insert(
                    "sleep".into(),
                    json!(if active { "live" } else { "discarded" }),
                );
            }
        }
        value["split"] = Value::Null;
        value["glance"] = Value::Null;
        atomic_json(&dir.join("session.json"), &value)?;
        if self.history_writable && self.history_dirty.replace(false) {
            atomic_json(&dir.join("history.json"), &json!(self.history))?;
        }
        if self.downloads_writable && self.downloads_dirty.replace(false) {
            atomic_json(&dir.join("downloads.json"), &json!(self.downloads))?;
        }
        if self.settings_writable {
            let mut settings = self.state.settings.clone();
            settings["agentEnabled"] = json!(self.state.agent_enabled);
            atomic_json(&dir.join("settings.json"), &settings)?;
        }
        Ok(())
    }

    pub fn record_visit(&mut self, url: &str, title: &str) {
        if !["http://", "https://", "file://"]
            .iter()
            .any(|scheme| url.starts_with(scheme))
        {
            return;
        }
        self.history.retain(|visit| visit.url != url);
        self.history.insert(
            0,
            Visit {
                url: url.into(),
                title: title.into(),
                time: now_ms(),
            },
        );
        self.history.truncate(HISTORY_LIMIT);
        self.history_dirty.set(true);
    }

    pub fn update_visit_title(&mut self, url: &str, title: &str) {
        if let Some(visit) = self
            .history
            .first_mut()
            .filter(|visit| visit.url == url && visit.title != title)
        {
            visit.title = title.into();
            self.history_dirty.set(true);
        }
    }

    pub fn query_history(&self, text: &str, limit: usize) -> Vec<&Visit> {
        let text = text.to_lowercase();
        self.history
            .iter()
            .filter(|visit| {
                text.is_empty()
                    || visit.url.to_lowercase().contains(&text)
                    || visit.title.to_lowercase().contains(&text)
            })
            .take(limit)
            .collect()
    }

    pub fn upsert_download(&mut self, download: Download) -> bool {
        let changed = match self.downloads.iter_mut().find(|d| d.id == download.id) {
            Some(existing) => {
                let changed = existing.state != download.state;
                *existing = download;
                changed
            }
            None => {
                self.downloads.insert(0, download);
                self.downloads.truncate(DOWNLOAD_LIMIT);
                true
            }
        };
        if changed {
            self.downloads_dirty.set(true);
        }
        changed
    }

    pub fn tab(&self, id: &str) -> Option<&Tab> {
        self.state.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_mut(&mut self, id: &str) -> Option<&mut Tab> {
        self.state.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub fn new_tab(&mut self, url: &str, workspace: &str, agent: bool) -> String {
        let tab_id = id("tab");
        self.state.tabs.push(Tab {
            id: tab_id.clone(),
            workspace: if agent { AGENTS } else { workspace }.into(),
            folder: None,
            pinned: false,
            url: url.into(),
            title: "New tab".into(),
            favicon: String::new(),
            loading: false,
            audible: false,
            muted: false,
            sleep: SleepState::Discarded,
            last_active: now_ms(),
            scroll: [0.0; 2],
        });
        if agent {
            self.agent_owned.insert(tab_id.clone());
        }
        tab_id
    }

    pub fn new_child_tab(
        &mut self,
        opener: &str,
        url: &str,
        foreground: bool,
    ) -> Result<String, String> {
        if is_javascript_url(url) {
            return Err("javascript: urls are not allowed".into());
        }
        let parent = self.tab(opener).ok_or("unknown opener")?;
        let workspace = parent.workspace.clone();
        let agent = workspace == AGENTS || self.agent_owned.contains(opener);
        let id = self.new_tab(url, &workspace, agent);
        self.tab_mut(&id).unwrap().sleep = SleepState::Live;
        if foreground && !agent {
            self.activate(&id)?;
        }
        Ok(id)
    }

    pub fn open_launch_urls(&mut self, urls: &[String]) {
        let workspace = self.state.active_workspace.clone();
        let mut opened = false;
        for url in urls {
            if url.trim().is_empty() || is_javascript_url(url) {
                continue;
            }
            let id = self.new_tab(url, &workspace, false);
            let _ = self.activate(&id);
            opened = true;
        }
        if opened {
            for tab in &mut self.state.tabs {
                tab.sleep = if Some(&tab.id) == self.state.active_tab.as_ref() {
                    SleepState::Live
                } else {
                    SleepState::Discarded
                };
            }
        }
    }

    pub fn activate(&mut self, tab_id: &str) -> Result<(), String> {
        let tab = self.tab_mut(tab_id).ok_or("unknown tab")?;
        if tab.workspace == AGENTS {
            return Err("agent tabs cannot take focus".into());
        }
        tab.last_active = now_ms();
        if tab.sleep != SleepState::Discarded {
            tab.sleep = SleepState::Live;
        }
        let workspace = tab.workspace.clone();
        self.state.active_workspace = workspace;
        self.state.active_tab = Some(tab_id.into());
        if self
            .state
            .split
            .as_ref()
            .is_some_and(|split| !split.tab_ids.contains(&tab_id.to_string()))
        {
            self.state.split = None;
        }
        Ok(())
    }

    pub fn close_tab(&mut self, tab_id: &str) -> Result<(), String> {
        let index = self
            .state
            .tabs
            .iter()
            .position(|tab| tab.id == tab_id)
            .ok_or("unknown tab")?;
        let tab = self.state.tabs.remove(index);
        let agent = self.agent_owned.remove(tab_id);
        self.devtools.remove(tab_id);
        self.capturing.remove(tab_id);
        self.unsaved.remove(tab_id);
        self.downloading.remove(tab_id);
        if !agent {
            self.closed.push(tab);
            if self.closed.len() > 30 {
                self.closed.remove(0);
            }
        }
        if let Some(split) = &mut self.state.split {
            split.tab_ids.retain(|id| id != tab_id);
            if split.tab_ids.len() < 2 {
                self.state.split = None;
            } else {
                split.ratios = vec![1.0 / split.tab_ids.len() as f64; split.tab_ids.len()];
            }
        }
        if self.state.active_tab.as_deref() == Some(tab_id) {
            self.state.active_tab = self
                .state
                .tabs
                .iter()
                .filter(|tab| tab.workspace == self.state.active_workspace)
                .max_by_key(|tab| tab.last_active)
                .map(|tab| tab.id.clone());
            if let Some(id) = self.state.active_tab.clone() {
                self.activate(&id)?;
            }
        }
        Ok(())
    }

    pub fn switch_workspace(&mut self, workspace: &str) -> Result<(), String> {
        if workspace == AGENTS || !self.state.workspaces.iter().any(|w| w.id == workspace) {
            return Err("unknown workspace".into());
        }
        self.state.active_workspace = workspace.into();
        self.state.split = None;
        self.state.glance = None;
        self.state.active_tab = self
            .state
            .tabs
            .iter()
            .filter(|tab| tab.workspace == workspace)
            .max_by_key(|tab| tab.last_active)
            .map(|tab| tab.id.clone());
        if let Some(tab) = self.state.active_tab.clone() {
            self.activate(&tab)?;
        }
        Ok(())
    }

    pub fn cycle_workspace(&mut self, delta: isize) -> Result<(), String> {
        let ids: Vec<_> = self
            .state
            .workspaces
            .iter()
            .filter(|w| w.id != AGENTS)
            .map(|w| w.id.clone())
            .collect();
        if ids.is_empty() {
            return Err("no workspace".into());
        }
        let current = ids
            .iter()
            .position(|id| id == &self.state.active_workspace)
            .unwrap_or(0) as isize;
        self.switch_workspace(&ids[(current + delta).rem_euclid(ids.len() as isize) as usize])
    }

    pub fn reopen(&mut self) -> Result<(), String> {
        let mut tab = self.closed.pop().ok_or("no closed tabs")?;
        if !self.state.workspaces.iter().any(|w| w.id == tab.workspace) {
            tab.workspace = self.state.active_workspace.clone();
        }
        if tab.folder.as_ref().is_some_and(|folder| {
            !self
                .state
                .folders
                .iter()
                .any(|f| &f.id == folder && f.workspace == tab.workspace)
        }) {
            tab.folder = None;
        }
        tab.sleep = SleepState::Live;
        tab.loading = false;
        tab.audible = false;
        let id = tab.id.clone();
        self.state.tabs.push(tab);
        self.activate(&id)
    }

    fn open_url(&mut self, url: String) -> Result<(), String> {
        let existing = self
            .state
            .tabs
            .iter()
            .filter(|tab| {
                tab.url == url
                    && !self.agent_owned.contains(&tab.id)
                    && tab.workspace != AGENTS
                    && self.state.workspaces.iter().any(|w| w.id == tab.workspace)
            })
            .max_by_key(|tab| tab.workspace == self.state.active_workspace)
            .map(|tab| tab.id.clone());
        let id = existing.unwrap_or_else(|| {
            let workspace = self.state.active_workspace.clone();
            let id = self.new_tab(&url, &workspace, false);
            self.tab_mut(&id).unwrap().sleep = SleepState::Live;
            id
        });
        self.activate(&id)?;
        Ok(())
    }

    pub fn command(&mut self, request: &Value) -> Result<(), String> {
        match string(request, "cmd")? {
            "tab.new" => {
                let workspace = request
                    .get("workspace")
                    .and_then(Value::as_str)
                    .unwrap_or(&self.state.active_workspace)
                    .to_string();
                if workspace == AGENTS || !self.state.workspaces.iter().any(|w| w.id == workspace) {
                    return Err("unknown workspace".into());
                }
                if request
                    .get("url")
                    .and_then(Value::as_str)
                    .is_some_and(|u| !u.trim().is_empty())
                {
                    nav_url(request, "url")?;
                }
                let id = self.new_tab(
                    request
                        .get("url")
                        .and_then(Value::as_str)
                        .filter(|url| !url.trim().is_empty())
                        .unwrap_or(crate::pages::NEWTAB_URL),
                    &workspace,
                    false,
                );
                self.tab_mut(&id).unwrap().sleep = SleepState::Live;
                self.activate(&id)?;
            }
            "tab.activate" => self.activate(string(request, "id")?)?,
            "essential.open" => {
                let url = self
                    .state
                    .essentials
                    .iter()
                    .find(|essential| Some(essential.id.as_str()) == request["id"].as_str())
                    .ok_or("unknown essential")?
                    .url
                    .clone();
                self.open_url(url)?;
            }
            "bookmark.open" => {
                let url = self
                    .state
                    .bookmarks
                    .iter()
                    .find(|bookmark| Some(bookmark.id.as_str()) == request["id"].as_str())
                    .ok_or("unknown bookmark")?
                    .url
                    .clone();
                self.open_url(url)?;
            }
            "bookmark.toggle" => {
                let tab = self.tab(string(request, "tabId")?).ok_or("unknown tab")?;
                if self.state.bookmarks.iter().any(|b| b.url == tab.url) {
                    let url = tab.url.clone();
                    self.state.bookmarks.retain(|b| b.url != url);
                } else {
                    self.state.bookmarks.push(Bookmark {
                        id: id("bookmark"),
                        url: tab.url.clone(),
                        title: tab.title.clone(),
                        favicon: tab.favicon.clone(),
                    });
                }
            }
            "bookmark.remove" => {
                let id = string(request, "id")?;
                self.state.bookmarks.retain(|b| b.id != id);
            }
            "tab.close" => self.close_tab(string(request, "id")?)?,
            "tab.reopen" => self.reopen()?,
            "tab.pin" => {
                let pinned = boolean(request, "pinned")?;
                self.tab_mut(string(request, "id")?)
                    .ok_or("unknown tab")?
                    .pinned = pinned;
            }
            "tab.move" => {
                let id = string(request, "id")?;
                let current = self.tab(id).ok_or("unknown tab")?;
                if current.workspace == AGENTS {
                    return Err("hidden workspace".into());
                }
                let previous_workspace = current.workspace.clone();
                let workspace = request
                    .get("workspace")
                    .and_then(Value::as_str)
                    .unwrap_or(&current.workspace)
                    .to_string();
                if workspace == AGENTS || !self.state.workspaces.iter().any(|w| w.id == workspace) {
                    return Err("unknown workspace".into());
                }
                let folder = request
                    .get("folder")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if folder.as_ref().is_some_and(|id| {
                    !self
                        .state
                        .folders
                        .iter()
                        .any(|f| &f.id == id && f.workspace == workspace)
                }) {
                    return Err("unknown folder".into());
                }
                let index = request
                    .get("index")
                    .and_then(Value::as_u64)
                    .ok_or("missing or invalid index")? as usize;
                let position = self.state.tabs.iter().position(|t| t.id == id).unwrap();
                let mut tab = self.state.tabs.remove(position);
                tab.workspace = workspace.clone();
                tab.folder = folder;
                let dest = self
                    .state
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.workspace == workspace)
                    .nth(index)
                    .map(|(n, _)| n)
                    .unwrap_or(self.state.tabs.len());
                self.state.tabs.insert(dest, tab);
                if previous_workspace != workspace
                    && self
                        .state
                        .split
                        .as_ref()
                        .is_some_and(|split| split.tab_ids.iter().any(|tab| tab == id))
                {
                    self.state.split = None;
                }
                if self.state.active_tab.as_deref() == Some(id) {
                    self.activate(id)?;
                }
            }
            "nav.go" => {
                let url = nav_url(request, "url")?.to_string();
                let tab = self.tab_mut(string(request, "id")?).ok_or("unknown tab")?;
                tab.url = url;
                tab.scroll = [0.0; 2];
                tab.loading = true;
            }
            "tab.sleep" | "tab.wake" | "nav.back" | "nav.forward" | "nav.reload" => {
                self.tab(string(request, "id")?).ok_or("unknown tab")?;
            }
            "workspace.switch" => self.switch_workspace(string(request, "id")?)?,
            "workspace.next" => self.cycle_workspace(1)?,
            "workspace.prev" => self.cycle_workspace(-1)?,
            "workspace.create" => {
                let theme = request
                    .get("theme")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|_| "invalid theme")?
                    .unwrap_or_default();
                validate_theme(&theme)?;
                let workspace = Workspace {
                    id: id("workspace"),
                    name: string(request, "name")?.into(),
                    icon: request
                        .get("icon")
                        .and_then(Value::as_str)
                        .unwrap_or("W")
                        .into(),
                    theme,
                };
                let id = workspace.id.clone();
                self.state.workspaces.push(workspace);
                self.switch_workspace(&id)?;
            }
            "workspace.update" => {
                let id = string(request, "id")?;
                if id == AGENTS {
                    return Err("hidden workspace".into());
                }
                let theme = request
                    .get("theme")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|_| "invalid theme")?;
                if let Some(theme) = &theme {
                    validate_theme(theme)?;
                }
                let workspace = self
                    .state
                    .workspaces
                    .iter_mut()
                    .find(|w| w.id == id)
                    .ok_or("unknown workspace")?;
                if let Some(name) = request.get("name").and_then(Value::as_str) {
                    workspace.name = name.into();
                }
                if let Some(icon) = request.get("icon").and_then(Value::as_str) {
                    workspace.icon = icon.into();
                }
                if let Some(theme) = theme {
                    workspace.theme = theme;
                }
            }
            "workspace.delete" => {
                let id = string(request, "id")?;
                let target = self
                    .state
                    .workspaces
                    .iter()
                    .find(|w| w.id != id && w.id != AGENTS)
                    .map(|w| w.id.clone())
                    .ok_or("cannot delete last workspace")?;
                if id == AGENTS || !self.state.workspaces.iter().any(|w| w.id == id) {
                    return Err("unknown workspace".into());
                }
                self.state.workspaces.retain(|w| w.id != id);
                self.state.folders.retain(|f| f.workspace != id);
                for tab in &mut self.state.tabs {
                    if tab.workspace == id {
                        tab.workspace = target.clone();
                        tab.folder = None;
                    }
                }
                if self.state.active_workspace == id {
                    self.switch_workspace(&target)?;
                }
            }
            "history.remove" => {
                let url = string(request, "url")?;
                self.history.retain(|visit| visit.url != url);
                self.history_dirty.set(true);
            }
            "history.clear" => {
                self.history.clear();
                self.history_dirty.set(true);
            }
            "downloads.clear" => {
                self.downloads.retain(|d| d.state == "progress");
                self.downloads_dirty.set(true);
            }
            "essential.add" => {
                let tab = self.tab(string(request, "tabId")?).ok_or("unknown tab")?;
                if !self.state.essentials.iter().any(|e| e.url == tab.url) {
                    self.state.essentials.push(Essential {
                        id: id("essential"),
                        url: tab.url.clone(),
                        title: tab.title.clone(),
                        favicon: tab.favicon.clone(),
                    });
                }
            }
            "essential.remove" => {
                let id = string(request, "id")?;
                self.state.essentials.retain(|e| e.id != id);
            }
            "folder.create" => {
                let workspace = string(request, "workspace")?;
                if workspace == AGENTS || !self.state.workspaces.iter().any(|w| w.id == workspace) {
                    return Err("unknown workspace".into());
                }
                let parent = request
                    .get("parent")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if parent.as_ref().is_some_and(|id| {
                    !self
                        .state
                        .folders
                        .iter()
                        .any(|f| &f.id == id && f.workspace == workspace && f.parent.is_none())
                }) {
                    return Err("folders support one nesting level".into());
                }
                self.state.folders.push(Folder {
                    id: id("folder"),
                    workspace: workspace.into(),
                    name: string(request, "name")?.into(),
                    collapsed: false,
                    parent,
                });
            }
            "folder.update" => {
                let id = string(request, "id")?;
                let index = self
                    .state
                    .folders
                    .iter()
                    .position(|f| f.id == id)
                    .ok_or("unknown folder")?;
                let workspace = self.state.folders[index].workspace.clone();
                let next_parent = match request.get("parent") {
                    None => None,
                    Some(Value::Null) => Some(None),
                    Some(Value::String(parent_id)) => {
                        let has_children = self
                            .state
                            .folders
                            .iter()
                            .any(|f| f.parent.as_deref() == Some(id));
                        let valid_parent = parent_id != id
                            && !has_children
                            && self.state.folders.iter().any(|f| {
                                &f.id == parent_id && f.workspace == workspace && f.parent.is_none()
                            });
                        if !valid_parent {
                            return Err("folders support one nesting level".into());
                        }
                        Some(Some(parent_id.clone()))
                    }
                    Some(_) => return Err("invalid parent".into()),
                };
                let folder = &mut self.state.folders[index];
                if let Some(name) = request.get("name").and_then(Value::as_str) {
                    folder.name = name.into();
                }
                if let Some(collapsed) = request.get("collapsed").and_then(Value::as_bool) {
                    folder.collapsed = collapsed;
                }
                if let Some(parent) = next_parent {
                    folder.parent = parent;
                }
            }
            "folder.delete" => {
                let id = string(request, "id")?;
                let ids: HashSet<_> = self
                    .state
                    .folders
                    .iter()
                    .filter(|f| f.id == id || f.parent.as_deref() == Some(id))
                    .map(|f| f.id.clone())
                    .collect();
                self.state.folders.retain(|f| !ids.contains(&f.id));
                for tab in &mut self.state.tabs {
                    if tab.folder.as_ref().is_some_and(|f| ids.contains(f)) {
                        tab.folder = None;
                    }
                }
            }
            "split.open" => {
                let ids: Vec<String> =
                    serde_json::from_value(request.get("tabIds").cloned().ok_or("missing tabIds")?)
                        .map_err(|_| "invalid tabIds")?;
                if !(2..=4).contains(&ids.len())
                    || ids.iter().collect::<HashSet<_>>().len() != ids.len()
                    || ids.iter().any(|id| {
                        !self
                            .tab(id)
                            .is_some_and(|tab| tab.workspace == self.state.active_workspace)
                    })
                {
                    return Err("split requires 2-4 distinct tabs in the active workspace".into());
                }
                let layout = request
                    .get("layout")
                    .and_then(Value::as_str)
                    .unwrap_or("row");
                if !["row", "column", "grid"].contains(&layout) {
                    return Err("invalid split layout".into());
                }
                let ratios = vec![1.0 / ids.len() as f64; ids.len()];
                for id in &ids {
                    let tab = self.tab_mut(id).unwrap();
                    if tab.sleep != SleepState::Discarded {
                        tab.sleep = SleepState::Live;
                    }
                }
                self.state.active_tab = Some(ids[0].clone());
                self.state.split = Some(Split {
                    tab_ids: ids,
                    layout: layout.into(),
                    ratios,
                });
            }
            "split.close" => self.state.split = None,
            "split.resize" => {
                let ratios: Vec<f64> =
                    serde_json::from_value(request.get("ratios").cloned().ok_or("missing ratios")?)
                        .map_err(|_| "invalid ratios")?;
                let split = self.state.split.as_mut().ok_or("no split open")?;
                if ratios.len() != split.tab_ids.len()
                    || ratios.iter().any(|r| !r.is_finite() || *r <= 0.0)
                {
                    return Err("invalid ratios".into());
                }
                let sum: f64 = ratios.iter().sum();
                if !sum.is_finite() {
                    return Err("invalid ratios".into());
                }
                let ratios: Vec<_> = ratios.into_iter().map(|r| r / sum).collect();
                if ratios.iter().any(|r| *r <= 0.0) {
                    return Err("invalid ratios".into());
                }
                split.ratios = ratios;
            }
            "glance.open" => {
                self.state.glance = Some(Glance {
                    url: nav_url(request, "url")?.into(),
                    title: String::new(),
                })
            }
            "glance.close" => self.state.glance = None,
            "glance.expand" => {
                let glance = self.state.glance.take().ok_or("no glance open")?;
                let workspace = self.state.active_workspace.clone();
                let id = self.new_tab(&glance.url, &workspace, false);
                self.tab_mut(&id).unwrap().sleep = SleepState::Live;
                self.activate(&id)?;
            }
            "compact.toggle" => self.state.compact = !self.state.compact,
            "settings.set" => {
                let key = string(request, "key")?;
                let value = request.get("value").ok_or("missing value")?.clone();
                if key == "agentEnabled" {
                    self.state.agent_enabled = value.as_bool().ok_or("invalid agentEnabled")?;
                }
                self.state.settings[key] = value;
            }
            "agent.toggle" => {
                self.state.agent_enabled = boolean(request, "enabled")?;
                self.state.settings["agentEnabled"] = json!(self.state.agent_enabled);
            }
            "ui.layout" => {
                if let Some(compact) = request.get("compact").and_then(Value::as_bool) {
                    self.state.compact = compact;
                }
            }
            "mods.toggle" => {
                let file = string(request, "file")?;
                if Path::new(file).file_name().and_then(|name| name.to_str()) != Some(file)
                    || Path::new(file)
                        .extension()
                        .and_then(|extension| extension.to_str())
                        != Some("css")
                {
                    return Err("invalid mod filename".into());
                }
                let enabled = boolean(request, "enabled")?;
                if !self
                    .state
                    .settings
                    .get("mods")
                    .is_some_and(Value::is_object)
                {
                    self.state.settings["mods"] = json!({});
                }
                self.state.settings["mods"][file] = json!(enabled);
            }
            "mods.list"
            | "taskmgr.subscribe"
            | "taskmgr.kill"
            | "extensions.list"
            | "extensions.toggle"
            | "extensions.remove"
            | "extensions.loadUnpacked"
            | "extensions.import"
            | "agent.status" => {}
            cmd => return Err(format!("unknown command: {cmd}")),
        }
        Ok(())
    }
}

fn valid_state(state: &State) -> bool {
    let workspaces: HashSet<_> = state.workspaces.iter().map(|w| w.id.as_str()).collect();
    let tabs: HashSet<_> = state.tabs.iter().map(|t| t.id.as_str()).collect();
    let folders: HashSet<_> = state.folders.iter().map(|f| f.id.as_str()).collect();
    workspaces.len() == state.workspaces.len()
        && state.settings.is_object()
        && !workspaces.contains("")
        && state
            .workspaces
            .iter()
            .all(|w| validate_theme(&w.theme).is_ok())
        && tabs.len() == state.tabs.len()
        && !tabs
            .iter()
            .any(|id| ["", "ui", "glance", "external"].contains(id))
        && folders.len() == state.folders.len()
        && !folders.contains("")
        && state.tabs.iter().all(|tab| {
            workspaces.contains(tab.workspace.as_str())
                && tab.folder.as_ref().is_none_or(|id| {
                    state
                        .folders
                        .iter()
                        .any(|f| &f.id == id && f.workspace == tab.workspace)
                })
        })
        && state.folders.iter().all(|folder| {
            workspaces.contains(folder.workspace.as_str())
                && folder.parent.as_ref().is_none_or(|id| {
                    id != &folder.id
                        && state.folders.iter().any(|f| {
                            &f.id == id && f.workspace == folder.workspace && f.parent.is_none()
                        })
                })
        })
}

fn validate_theme(theme: &Theme) -> Result<(), String> {
    if !(2..=3).contains(&theme.gradient.len())
        || !theme.grain.is_finite()
        || !(0.0..=1.0).contains(&theme.grain)
        || !["light", "dark", "auto"].contains(&theme.mode.as_str())
    {
        return Err("invalid theme".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_tabs_inherit_ownership_and_workspace() {
        let mut model = Model::default();
        let active = model.state.active_tab.clone().unwrap();
        let agent = model.new_tab("https://example.com", "home", true);
        let child = model.new_child_tab(&agent, "about:blank", true).unwrap();
        let grandchild = model.new_child_tab(&child, "about:blank", true).unwrap();
        for id in [&child, &grandchild] {
            assert!(model.agent_owned.contains(id));
            assert_eq!(model.tab(id).unwrap().workspace, AGENTS);
            assert_eq!(model.tab(id).unwrap().sleep, SleepState::Live);
        }
        assert_eq!(model.state.active_tab.as_ref(), Some(&active));
        assert_eq!(model.state.active_workspace, "home");
        let background = model.new_child_tab(&active, "about:blank", false).unwrap();
        assert_eq!(model.state.active_tab.as_ref(), Some(&active));
        assert!(!model.agent_owned.contains(&background));
        let foreground = model.new_child_tab(&active, "about:blank", true).unwrap();
        assert_eq!(model.state.active_tab.as_ref(), Some(&foreground));
        assert_eq!(model.tab(&foreground).unwrap().workspace, "home");
        assert!(model.new_child_tab("missing", "about:blank", true).is_err());
        assert!(model
            .new_child_tab(&active, "javascript:alert(1)", true)
            .is_err());
    }

    #[test]
    fn child_tabs_keep_agent_ownership_even_outside_agents_workspace() {
        let mut model = Model::default();
        let active = model.state.active_tab.clone();
        let parent = model.new_tab("about:blank", "home", false);
        model.agent_owned.insert(parent.clone());
        let child = model.new_child_tab(&parent, "about:blank", true).unwrap();
        assert!(model.agent_owned.contains(&child));
        assert_eq!(model.tab(&child).unwrap().workspace, AGENTS);
        assert_eq!(model.state.active_tab, active);
    }

    #[test]
    fn history_keeps_one_recent_entry_per_url() {
        let mut model = Model::default();
        model.record_visit("https://a.example/", "");
        model.record_visit("inertial://newtab", "New Tab");
        model.record_visit("https://b.example/", "B");
        model.update_visit_title("https://b.example/", "Bee");
        model.record_visit("https://a.example/", "");
        model.update_visit_title("https://b.example/", "ignored, not latest");
        let urls: Vec<_> = model.history.iter().map(|v| v.url.as_str()).collect();
        assert_eq!(urls, ["https://a.example/", "https://b.example/"]);
        assert_eq!(model.history[1].title, "Bee");
        assert_eq!(model.query_history("BEE", 10).len(), 1);
        assert_eq!(model.query_history("", 1).len(), 1);
        model
            .command(&json!({"cmd":"history.remove","url":"https://a.example/"}))
            .unwrap();
        assert_eq!(model.history.len(), 1);
        model.command(&json!({"cmd":"history.clear"})).unwrap();
        assert!(model.history.is_empty());
    }

    #[test]
    fn downloads_report_state_changes_and_resume_as_interrupted() {
        let mut model = Model::default();
        let download = |state: &str, received| Download {
            id: "download-1".into(),
            url: "https://example.com/a.zip".into(),
            path: "/tmp/a.zip".into(),
            name: "a.zip".into(),
            received,
            total: 10,
            state: state.into(),
            time: 1,
        };
        assert!(model.upsert_download(download("progress", 1)));
        assert!(!model.upsert_download(download("progress", 5)));
        assert_eq!(model.downloads[0].received, 5);
        let dir =
            std::env::temp_dir().join(format!("inertial-model-downloads-{}", std::process::id()));
        model.save(&dir).unwrap();
        let loaded = Model::load(&dir);
        assert_eq!(loaded.downloads[0].state, "interrupted");
        assert!(model.upsert_download(download("complete", 10)));
        model.command(&json!({"cmd":"downloads.clear"})).unwrap();
        assert!(model.downloads.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bookmarks_toggle_open_remove_and_old_sessions_load() {
        let mut model = Model::default();
        let tab = model.new_tab("https://example.com/a", "home", false);
        model
            .command(&json!({"cmd":"bookmark.toggle","tabId":tab}))
            .unwrap();
        model
            .command(&json!({"cmd":"bookmark.toggle","tabId":tab}))
            .unwrap();
        assert!(model.state.bookmarks.is_empty());
        model
            .command(&json!({"cmd":"bookmark.toggle","tabId":tab}))
            .unwrap();
        assert_eq!(model.state.bookmarks.len(), 1);
        let bookmark = model.state.bookmarks[0].id.clone();
        model.command(&json!({"cmd":"tab.close","id":tab})).unwrap();
        model
            .command(&json!({"cmd":"bookmark.open","id":bookmark}))
            .unwrap();
        let opened = model.state.active_tab.clone().unwrap();
        assert_eq!(model.tab(&opened).unwrap().url, "https://example.com/a");
        let count = model.state.tabs.len();
        model
            .command(&json!({"cmd":"bookmark.open","id":bookmark}))
            .unwrap();
        assert_eq!(model.state.tabs.len(), count);
        assert!(model
            .command(&json!({"cmd":"bookmark.open","id":"missing"}))
            .is_err());
        model
            .command(&json!({"cmd":"bookmark.remove","id":bookmark}))
            .unwrap();
        assert!(model.state.bookmarks.is_empty());
        let mut saved = serde_json::to_value(&model.state).unwrap();
        saved.as_object_mut().unwrap().remove("bookmarks");
        let loaded: State = serde_json::from_value(saved).unwrap();
        assert!(loaded.bookmarks.is_empty());
    }

    #[test]
    fn essential_lookup_skips_agent_and_missing_workspaces() {
        let mut model = Model::default();
        let url = "https://example.com";
        model.state.essentials.push(Essential {
            id: "essential".into(),
            url: url.into(),
            title: "Example".into(),
            favicon: String::new(),
        });
        let agent = model.new_tab(url, "home", true);
        let hidden = model.new_tab(url, "missing", false);
        let owned = model.new_tab(url, "home", false);
        model.agent_owned.insert(owned);
        model
            .command(&json!({"cmd":"essential.open","id":"essential"}))
            .unwrap();
        let opened = model.state.active_tab.clone().unwrap();
        assert_ne!(opened, agent);
        assert_ne!(opened, hidden);
        assert!(!model.agent_owned.contains(&opened));
        assert_eq!(model.tab(&opened).unwrap().workspace, "home");
        let count = model.state.tabs.len();
        model
            .command(&json!({"cmd":"essential.open","id":"essential"}))
            .unwrap();
        assert_eq!(model.state.active_tab.as_ref(), Some(&opened));
        assert_eq!(model.state.tabs.len(), count);
    }

    #[test]
    fn essential_lookup_prefers_active_workspace_and_reuses_other_visible_tabs() {
        let mut model = Model::default();
        let home = model.state.active_tab.clone().unwrap();
        let url = model.tab(&home).unwrap().url.clone();
        model.state.essentials.push(Essential {
            id: "essential".into(),
            url: url.clone(),
            title: String::new(),
            favicon: String::new(),
        });
        model
            .command(&json!({"cmd":"workspace.create","name":"Other"}))
            .unwrap();
        let other_workspace = model.state.active_workspace.clone();
        let other = model.new_tab(&url, &other_workspace, false);
        model
            .command(&json!({"cmd":"essential.open","id":"essential"}))
            .unwrap();
        assert_eq!(model.state.active_tab.as_ref(), Some(&other));
        model.close_tab(&other).unwrap();
        model
            .command(&json!({"cmd":"essential.open","id":"essential"}))
            .unwrap();
        assert_eq!(model.state.active_tab.as_ref(), Some(&home));
        assert_eq!(model.state.active_workspace, "home");
    }

    #[test]
    fn scroll_position_survives_session_restore_and_defaults_for_old_sessions() {
        let dir = std::env::temp_dir().join(id("inertial-scroll-test"));
        let mut model = Model::default();
        let tab = model.state.active_tab.clone().unwrap();
        model.tab_mut(&tab).unwrap().scroll = [12.5, 2468.0];
        model.save(&dir).unwrap();
        let restored = Model::load(&dir);
        assert_eq!(restored.tab(&tab).unwrap().scroll, [12.5, 2468.0]);
        let mut value = serde_json::to_value(model.tab(&tab).unwrap()).unwrap();
        value.as_object_mut().unwrap().remove("scroll");
        assert_eq!(
            serde_json::from_value::<Tab>(value).unwrap().scroll,
            [0.0; 2]
        );
        model
            .command(&json!({"cmd":"nav.go","id":tab,"url":"https://example.com"}))
            .unwrap();
        assert_eq!(model.tab(&tab).unwrap().scroll, [0.0; 2]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn javascript_urls_are_rejected() {
        let mut model = Model::default();
        let tab = model.state.active_tab.clone().unwrap();
        for url in ["javascript:alert(1)", "  JavaScript:alert(1)"] {
            assert!(model
                .command(&json!({"cmd":"nav.go","id":tab,"url":url}))
                .is_err());
            assert!(model.command(&json!({"cmd":"tab.new","url":url})).is_err());
            assert!(model
                .command(&json!({"cmd":"glance.open","url":url}))
                .is_err());
        }
        assert_ne!(model.tab(&tab).unwrap().url, "javascript:alert(1)");
        model
            .command(&json!({"cmd":"nav.go","id":tab,"url":"https://example.com"}))
            .unwrap();
        model.command(&json!({"cmd":"tab.new"})).unwrap();
    }

    #[test]
    fn lazy_restore_and_persistence() {
        let dir = std::env::temp_dir().join(id("inertial-model-test"));
        let mut model = Model::default();
        let first = model.state.active_tab.clone().unwrap();
        let second = model.new_tab("https://example.com", "home", false);
        model.activate(&second).unwrap();
        model.tab_mut(&first).unwrap().loading = true;
        model.new_tab("https://agent.example", AGENTS, true);
        model.save(&dir).unwrap();
        model.save(&dir).unwrap();
        let value: Value =
            serde_json::from_slice(&fs::read(dir.join("session.json")).unwrap()).unwrap();
        assert!(value["tabs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|tab| tab.get("loading").is_none() && tab["workspace"] != AGENTS));
        let restored = Model::load(&dir);
        assert_eq!(restored.state.active_tab.as_deref(), Some(second.as_str()));
        assert_eq!(restored.tab(&first).unwrap().sleep, SleepState::Discarded);
        assert_eq!(restored.tab(&second).unwrap().sleep, SleepState::Live);
        assert!(restored.agent_owned.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hidden_workspace_and_folder_invariants() {
        let mut model = Model::default();
        assert!(model.switch_workspace(AGENTS).is_err());
        model.cycle_workspace(1).unwrap();
        assert_eq!(model.state.active_workspace, "home");
        model
            .command(&json!({"cmd":"folder.create","workspace":"home","name":"Parent"}))
            .unwrap();
        let parent = model.state.folders[0].id.clone();
        model
            .command(
                &json!({"cmd":"folder.create","workspace":"home","name":"Child","parent":parent}),
            )
            .unwrap();
        let child = model.state.folders[1].id.clone();
        assert!(model
            .command(
                &json!({"cmd":"folder.create","workspace":"home","name":"Too deep","parent":child})
            )
            .is_err());
        let value = serde_json::to_value(&model.state).unwrap();
        assert_eq!(value["workspaces"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn atomic_store_replaces_and_cleans_failed_writes() {
        let dir = std::env::temp_dir().join(id("inertial-atomic-test"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");
        atomic_json(&path, &json!({"revision": 1})).unwrap();
        atomic_json(&path, &json!({"revision": 2})).unwrap();
        assert_eq!(
            load_json::<Value>(&path).unwrap(),
            Some(json!({"revision": 2}))
        );
        let blocked = dir.join("blocked.json");
        fs::create_dir(&blocked).unwrap();
        assert!(atomic_json(&blocked, &json!({})).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recovery_preserves_corrupt_files_and_defaults_missing_or_empty() {
        let dir = std::env::temp_dir().join(id("inertial-recovery-test"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");
        assert!(load_json::<State>(&path).unwrap().is_none());
        fs::write(&path, b" \n\t").unwrap();
        assert!(load_json::<State>(&path).unwrap().is_none());
        fs::write(&path, b"{broken").unwrap();
        let mut model = Model::load(&dir);
        assert!(model.state.active_tab.is_some());
        let backup = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        assert!(backup
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("session.json.corrupt-"));
        assert_eq!(fs::read(backup).unwrap(), b"{broken");
        fs::write(dir.join("settings.json"), b"null").unwrap();
        model.save(&dir).unwrap();
        assert_eq!(fs::read(dir.join("settings.json")).unwrap(), b"null");
        model.load_settings(&dir).unwrap();
        assert!(model.state.settings.is_object());
        model.save(&dir).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recovery_failure_does_not_overwrite_session() {
        let dir = std::env::temp_dir().join(id("inertial-unreadable-test"));
        fs::create_dir_all(dir.join("session.json")).unwrap();
        let model = Model::load(&dir);
        assert!(model.save(&dir).is_err());
        assert!(dir.join("session.json").is_dir());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn loaded_browser_ids_cannot_collide_with_shell_views() {
        let dir = std::env::temp_dir().join(id("inertial-id-test"));
        fs::create_dir_all(&dir).unwrap();
        let mut model = Model::default();
        model.state.tabs[0].id = "ui".into();
        atomic_json(
            &dir.join("session.json"),
            &serde_json::to_value(&model.state).unwrap(),
        )
        .unwrap();
        assert!(Model::load(&dir).tab("ui").is_none());
        assert!(fs::read_dir(&dir).unwrap().any(|entry| entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("session.json.corrupt-")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn split_rejects_overflow_and_clears_when_a_member_moves_workspace() {
        let mut model = Model::default();
        let first = model.state.active_tab.clone().unwrap();
        let second = model.new_tab("https://example.com", "home", false);
        model
            .command(&json!({"cmd":"split.open","tabIds":[first,second]}))
            .unwrap();
        assert!(model
            .command(&json!({"cmd":"split.resize","ratios":[1e308,1e308]}))
            .is_err());
        assert!(model
            .command(&json!({"cmd":"split.resize","ratios":[1e-300,1e300]}))
            .is_err());
        assert_eq!(model.state.split.as_ref().unwrap().ratios, [0.5, 0.5]);
        model
            .command(&json!({"cmd":"workspace.create","name":"Other"}))
            .unwrap();
        let other = model.state.active_workspace.clone();
        model.switch_workspace("home").unwrap();
        model
            .command(&json!({"cmd":"split.open","tabIds":[first,second]}))
            .unwrap();
        model
            .command(&json!({"cmd":"tab.move","id":second,"workspace":other,"index":0}))
            .unwrap();
        assert!(model.state.split.is_none());
    }

    #[test]
    fn newtab_default_and_transient_urls_are_never_saved() {
        let dir = std::env::temp_dir().join(id("inertial-pages-test"));
        let mut model = Model::default();
        assert_eq!(model.state.tabs[0].url, crate::pages::NEWTAB_URL);
        model.command(&json!({"cmd":"tab.new"})).unwrap();
        let active = model.state.active_tab.clone().unwrap();
        assert_eq!(model.tab(&active).unwrap().url, crate::pages::NEWTAB_URL);
        assert_eq!(model.tab(&active).unwrap().sleep, SleepState::Live);

        let discarded = model.new_tab("https://example.org/docs", "home", false);
        assert_eq!(model.tab(&discarded).unwrap().sleep, SleepState::Discarded);
        model.activate(&discarded).unwrap();
        assert_eq!(model.tab(&discarded).unwrap().sleep, SleepState::Discarded);

        model.tab_mut(&discarded).unwrap().url =
            crate::pages::sleeping_url("https://example.org/docs", "Docs", "", &discarded);
        let err_tab = model.new_tab(
            &crate::pages::error_url("-106", "https://offline.example/", "t-err"),
            "home",
            false,
        );
        model.save(&dir).unwrap();
        let restored = Model::load(&dir);
        assert_eq!(
            restored.tab(&discarded).unwrap().url,
            "https://example.org/docs"
        );
        assert_eq!(
            restored.tab(&err_tab).unwrap().url,
            "https://offline.example/"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn open_launch_urls_activates_last_and_keeps_only_active_tab_live() {
        let mut model = Model::default();
        let initial = model.state.active_tab.clone().unwrap();
        model.open_launch_urls(&[]);
        assert_eq!(model.state.active_tab.as_deref(), Some(initial.as_str()));
        assert_eq!(model.tab(&initial).unwrap().sleep, SleepState::Live);

        model.open_launch_urls(&[
            "https://one.example".into(),
            "javascript:alert(1)".into(),
            "https://two.example".into(),
        ]);
        assert_eq!(model.state.tabs.len(), 3);
        let active = model.state.active_tab.clone().unwrap();
        assert_eq!(model.tab(&active).unwrap().url, "https://two.example");
        assert_eq!(
            model.tab(&active).unwrap().workspace,
            model.state.active_workspace
        );
        let live: Vec<_> = model
            .state
            .tabs
            .iter()
            .filter(|tab| tab.sleep == SleepState::Live)
            .map(|tab| tab.id.as_str())
            .collect();
        assert_eq!(live, vec![active.as_str()]);
        assert_eq!(model.tab(&initial).unwrap().sleep, SleepState::Discarded);
    }

    #[test]
    fn reopen_clears_deleted_or_foreign_folder_and_saves_valid_session() {
        let dir = std::env::temp_dir().join(id("inertial-reopen-folder-test"));
        let mut model = Model::default();
        model
            .command(&json!({"cmd":"folder.create","name":"Work","workspace":"home"}))
            .unwrap();
        let folder_id = model.state.folders[0].id.clone();
        let tab_id = model.new_tab("https://example.com", "home", false);
        model
            .command(&json!({"cmd":"tab.move","id":tab_id,"index":1,"folder":folder_id}))
            .unwrap();
        assert_eq!(
            model.tab(&tab_id).unwrap().folder.as_deref(),
            Some(folder_id.as_str())
        );
        model.close_tab(&tab_id).unwrap();
        model
            .command(&json!({"cmd":"folder.delete","id":folder_id}))
            .unwrap();
        model.reopen().unwrap();
        assert_eq!(model.tab(&tab_id).unwrap().folder, None);
        assert!(valid_state(&model.state));
        model.save(&dir).unwrap();
        let loaded = Model::load(&dir);
        assert!(loaded.tab(&tab_id).is_some());
        assert_eq!(loaded.tab(&tab_id).unwrap().folder, None);
        assert!(!fs::read_dir(&dir).unwrap().any(|entry| entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("session.json.corrupt-")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tab_move_indexes_after_removing_dragged_tab() {
        let mut model = Model::default();
        let a = model.state.active_tab.clone().unwrap();
        let b = model.new_tab("https://b.example", "home", false);
        let c = model.new_tab("https://c.example", "home", false);
        let order = |m: &Model| {
            m.state
                .tabs
                .iter()
                .filter(|t| t.workspace == "home")
                .map(|t| t.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&model), vec![a.clone(), b.clone(), c.clone()]);
        model
            .command(&json!({"cmd":"tab.move","id":a,"index":0}))
            .unwrap();
        assert_eq!(order(&model), vec![a.clone(), b.clone(), c.clone()]);
        model
            .command(&json!({"cmd":"tab.move","id":a,"index":1}))
            .unwrap();
        assert_eq!(order(&model), vec![b.clone(), a.clone(), c.clone()]);
        model
            .command(&json!({"cmd":"tab.move","id":c,"index":1}))
            .unwrap();
        assert_eq!(order(&model), vec![b, c, a]);
    }

    #[test]
    fn folder_update_nesting_and_tab_reopen_command() {
        let mut model = Model::default();
        model
            .command(&json!({"cmd":"folder.create","workspace":"home","name":"A"}))
            .unwrap();
        model
            .command(&json!({"cmd":"folder.create","workspace":"home","name":"B"}))
            .unwrap();
        model
            .command(&json!({"cmd":"folder.create","workspace":"home","name":"C"}))
            .unwrap();
        let a = model.state.folders[0].id.clone();
        let b = model.state.folders[1].id.clone();
        let c = model.state.folders[2].id.clone();

        model
            .command(&json!({"cmd":"folder.update","id":b,"parent":a}))
            .unwrap();
        assert_eq!(model.state.folders[1].parent.as_deref(), Some(a.as_str()));
        assert!(model
            .command(&json!({"cmd":"folder.update","id":a,"parent":c}))
            .is_err());
        assert!(model
            .command(&json!({"cmd":"folder.update","id":c,"parent":b}))
            .is_err());
        assert!(model
            .command(&json!({"cmd":"folder.update","id":a,"parent":a}))
            .is_err());
        model
            .command(&json!({"cmd":"folder.update","id":b,"parent":null}))
            .unwrap();
        assert!(model.state.folders[1].parent.is_none());

        let second = model.new_tab("https://reopen.example", "home", false);
        model.activate(&second).unwrap();
        model
            .command(&json!({"cmd":"tab.close","id":second}))
            .unwrap();
        assert!(model.tab(&second).is_none());
        model.command(&json!({"cmd":"tab.reopen"})).unwrap();
        assert_eq!(model.state.active_tab.as_deref(), Some(second.as_str()));
        assert_eq!(model.tab(&second).unwrap().url, "https://reopen.example");
    }
}
