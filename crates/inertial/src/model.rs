use crate::sleep_types::SleepState;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs, io,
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
    pub closed: Vec<Tab>,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn id(prefix: &str) -> String {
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

fn boolean(value: &Value, key: &str) -> Result<bool, String> {
    value
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("missing or invalid {key}"))
}

fn atomic_json(path: &Path, value: &Value) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(value)?)?;
    fs::rename(tmp, path)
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
            closed: vec![],
        };
        model.ensure_agents();
        let id = model.new_tab("https://www.google.com", "home", false);
        model.activate(&id).unwrap();
        model
    }
}

impl Model {
    pub fn load(dir: &Path) -> Self {
        let mut model = fs::read(dir.join("session.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<State>(&bytes).ok())
            .map(|state| Self {
                state,
                agent_owned: HashSet::new(),
                devtools: HashSet::new(),
                closed: vec![],
            })
            .unwrap_or_default();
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
        if let Some(settings) = fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .filter(Value::is_object)
        {
            model.state.settings = settings;
        }
        if !model.state.settings.is_object() {
            model.state.settings = json!({});
        }
        model.state.agent_enabled = model
            .state
            .settings
            .get("agentEnabled")
            .and_then(Value::as_bool)
            .unwrap_or(model.state.agent_enabled);
        model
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
        fs::create_dir_all(dir)?;
        let mut value = serde_json::to_value(&self.state)?;
        if let Some(tabs) = value.get_mut("tabs").and_then(Value::as_array_mut) {
            tabs.retain(|tab| tab["workspace"] != AGENTS);
            for tab in tabs {
                let active =
                    tab.get("id").and_then(Value::as_str) == self.state.active_tab.as_deref();
                let object = tab.as_object_mut().unwrap();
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
        let mut settings = self.state.settings.clone();
        settings["agentEnabled"] = json!(self.state.agent_enabled);
        atomic_json(&dir.join("settings.json"), &settings)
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
        });
        if agent {
            self.agent_owned.insert(tab_id.clone());
        }
        tab_id
    }

    pub fn activate(&mut self, tab_id: &str) -> Result<(), String> {
        let tab = self.tab_mut(tab_id).ok_or("unknown tab")?;
        if tab.workspace == AGENTS {
            return Err("agent tabs cannot take focus".into());
        }
        tab.last_active = now_ms();
        tab.sleep = SleepState::Live;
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
        tab.sleep = SleepState::Discarded;
        tab.loading = false;
        tab.audible = false;
        let id = tab.id.clone();
        self.state.tabs.push(tab);
        self.activate(&id)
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
                let id = self.new_tab(
                    request
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or("https://www.google.com"),
                    &workspace,
                    false,
                );
                self.activate(&id)?;
            }
            "tab.activate" => self.activate(string(request, "id")?)?,
            "tab.close" => self.close_tab(string(request, "id")?)?,
            "tab.pin" => {
                let pinned = boolean(request, "pinned")?;
                self.tab_mut(string(request, "id")?)
                    .ok_or("unknown tab")?
                    .pinned = pinned;
            }
            "tab.move" => {
                let id = string(request, "id")?;
                let current = self.tab(id).ok_or("unknown tab")?;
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
                if self.state.active_tab.as_deref() == Some(id) {
                    self.activate(id)?;
                }
            }
            "nav.go" => {
                let url = string(request, "url")?.to_string();
                let tab = self.tab_mut(string(request, "id")?).ok_or("unknown tab")?;
                tab.url = url;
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
                let folder = self
                    .state
                    .folders
                    .iter_mut()
                    .find(|f| request.get("id").and_then(Value::as_str) == Some(&f.id))
                    .ok_or("unknown folder")?;
                if let Some(name) = request.get("name").and_then(Value::as_str) {
                    folder.name = name.into();
                }
                if let Some(collapsed) = request.get("collapsed").and_then(Value::as_bool) {
                    folder.collapsed = collapsed;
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
                    self.tab_mut(id).unwrap().sleep = SleepState::Live;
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
                split.ratios = ratios.into_iter().map(|r| r / sum).collect();
            }
            "glance.open" => {
                self.state.glance = Some(Glance {
                    url: string(request, "url")?.into(),
                    title: String::new(),
                })
            }
            "glance.close" => self.state.glance = None,
            "glance.expand" => {
                let glance = self.state.glance.take().ok_or("no glance open")?;
                let workspace = self.state.active_workspace.clone();
                let id = self.new_tab(&glance.url, &workspace, false);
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
            "mods.list" | "taskmgr.subscribe" | "taskmgr.kill" => {}
            cmd => return Err(format!("unknown command: {cmd}")),
        }
        Ok(())
    }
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
}
