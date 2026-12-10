use crate::model::{now_ms, Model};
use inertial_sleep::{Action, SleepState, Snapshot, System, TabSignals};

pub fn host_of(url: &str) -> String {
    url.split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or("").to_string())
        .unwrap_or_default()
}

pub fn gather_signals(host: &mut impl SleepHost, system: System) -> Snapshot {
    host.refresh_signals();
    let model = host.model();
    let now = now_ms();
    Snapshot {
        now_secs: now / 1000,
        system,
        tabs: model
            .state
            .tabs
            .iter()
            .map(|tab| TabSignals {
                id: tab.id.clone(),
                state: tab.sleep,
                is_active: model.state.active_tab.as_deref() == Some(&tab.id),
                visible_in_split: model
                    .state
                    .split
                    .as_ref()
                    .is_some_and(|split| split.tab_ids.contains(&tab.id)),
                pinned: tab.pinned,
                essential: model.state.essentials.iter().any(|e| e.url == tab.url),
                workspace_active: model.state.active_workspace == tab.workspace,
                audible: tab.audible,
                capturing_media: model.capturing.contains(&tab.id),
                has_unsaved_form: model.unsaved.contains(&tab.id),
                downloading: model.downloading.contains(&tab.id),
                has_devtools: model.devtools.contains(&tab.id),
                agent_owned: model.agent_owned.contains(&tab.id),
                idle_secs: now.saturating_sub(tab.last_active) / 1000,
                visits_7d: 0,
                avg_return_gap_secs: None,
                cpu_pct: 0.0,
                private_bytes: 0,
                gpu_bytes: 0,
                net_bytes_per_sec: 0,
                host: host_of(&tab.url),
                renderer: None,
            })
            .collect(),
    }
}

pub trait SleepHost {
    fn refresh_signals(&mut self) {}
    fn model(&self) -> &Model;
    fn model_mut(&mut self) -> &mut Model;
    fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<(), String>;
    fn lifecycle(&mut self, id: &str, state: &str) -> Result<(), String>;
    fn purge_memory(&mut self, _id: &str) -> Result<(), String> {
        Ok(())
    }
    fn close_browser(&mut self, id: &str) -> Result<(), String>;
    fn create_browser(&mut self, id: &str) -> Result<(), String>;
}

pub fn apply(host: &mut impl SleepHost, action: Action) -> Result<(), String> {
    host.refresh_signals();
    let (id, next) = match action {
        Action::Throttle(id) => (id, SleepState::Throttled),
        Action::Freeze(id) => (id, SleepState::Frozen),
        Action::Discard(id) => (id, SleepState::Discarded),
        Action::Wake(id) => (id, SleepState::Live),
    };
    let model = host.model();
    let tab = model.tab(&id).ok_or("unknown tab")?;
    let previous = tab.sleep;
    if next != SleepState::Live
        && (model.state.active_tab.as_deref() == Some(&id)
            || model
                .state
                .split
                .as_ref()
                .is_some_and(|split| split.tab_ids.contains(&id))
            || tab.audible
            || model.capturing.contains(&id)
            || model.unsaved.contains(&id)
            || model.downloading.contains(&id)
            || model.agent_owned.contains(&id)
            || model.devtools.contains(&id))
    {
        return Err("tab is exempt from sleep".into());
    }
    if previous == next {
        return Ok(());
    }
    match next {
        SleepState::Throttled => {
            if previous == SleepState::Discarded {
                return Ok(());
            }
            if previous == SleepState::Frozen {
                host.lifecycle(&id, "active")?;
            }
            host.set_hidden(&id, true)?;
        }
        SleepState::Frozen => {
            if previous == SleepState::Discarded {
                return Ok(());
            }
            host.set_hidden(&id, true)?;
            let _ = host.purge_memory(&id);
            host.lifecycle(&id, "frozen")?;
        }
        SleepState::Discarded => host.close_browser(&id)?,
        SleepState::Live => {
            if previous == SleepState::Discarded {
                host.create_browser(&id)?;
            } else {
                host.lifecycle(&id, "active")?;
            }
            host.set_hidden(&id, false)?;
        }
    }
    let tab = host.model_mut().tab_mut(&id).ok_or("unknown tab")?;
    tab.sleep = next;
    if next == SleepState::Discarded {
        tab.loading = false;
        tab.audible = false;
    }
    if next == SleepState::Live {
        tab.last_active = now_ms();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Essential, Split};

    #[derive(Debug, PartialEq)]
    enum Call {
        Hidden(String, bool),
        Lifecycle(String, String),
        Purge(String),
        Close(String),
        Create(String),
    }

    struct Host {
        model: Model,
        calls: Vec<Call>,
        fresh_devtools: Option<String>,
    }

    impl Host {
        fn background_tab() -> (Self, String) {
            let mut model = Model::default();
            let id = model.new_tab("https://example.com/path", "home", false);
            model.tab_mut(&id).unwrap().sleep = SleepState::Live;
            (
                Self {
                    model,
                    calls: vec![],
                    fresh_devtools: None,
                },
                id,
            )
        }
    }

    impl SleepHost for Host {
        fn refresh_signals(&mut self) {
            if let Some(id) = &self.fresh_devtools {
                self.model.devtools.insert(id.clone());
            }
        }
        fn model(&self) -> &Model {
            &self.model
        }
        fn model_mut(&mut self) -> &mut Model {
            &mut self.model
        }
        fn set_hidden(&mut self, id: &str, hidden: bool) -> Result<(), String> {
            self.calls.push(Call::Hidden(id.into(), hidden));
            Ok(())
        }
        fn lifecycle(&mut self, id: &str, state: &str) -> Result<(), String> {
            self.calls.push(Call::Lifecycle(id.into(), state.into()));
            Ok(())
        }
        fn purge_memory(&mut self, id: &str) -> Result<(), String> {
            self.calls.push(Call::Purge(id.into()));
            Ok(())
        }
        fn close_browser(&mut self, id: &str) -> Result<(), String> {
            self.calls.push(Call::Close(id.into()));
            Ok(())
        }
        fn create_browser(&mut self, id: &str) -> Result<(), String> {
            self.calls.push(Call::Create(id.into()));
            Ok(())
        }
    }

    #[test]
    fn discarded_tab_keeps_snapshot_and_recreates_on_wake() {
        let (mut host, id) = Host::background_tab();
        let tab = host.model.tab_mut(&id).unwrap();
        tab.title = "Saved title".into();
        tab.favicon = "https://example.com/favicon.ico".into();
        tab.loading = true;
        apply(&mut host, Action::Discard(id.clone())).unwrap();
        let tab = host.model.tab(&id).unwrap();
        assert_eq!(tab.sleep, SleepState::Discarded);
        assert!(!tab.loading);
        assert_eq!(tab.url, "https://example.com/path");
        assert_eq!(tab.title, "Saved title");
        assert_eq!(tab.favicon, "https://example.com/favicon.ico");
        apply(&mut host, Action::Wake(id.clone())).unwrap();
        assert_eq!(host.model.tab(&id).unwrap().sleep, SleepState::Live);
        assert_eq!(
            host.calls,
            vec![
                Call::Close(id.clone()),
                Call::Create(id.clone()),
                Call::Hidden(id, false)
            ]
        );
    }

    #[test]
    fn frozen_tab_resumes_existing_browser_on_wake() {
        let (mut host, id) = Host::background_tab();
        apply(&mut host, Action::Freeze(id.clone())).unwrap();
        assert_eq!(host.model.tab(&id).unwrap().sleep, SleepState::Frozen);
        apply(&mut host, Action::Wake(id.clone())).unwrap();
        assert_eq!(host.model.tab(&id).unwrap().sleep, SleepState::Live);
        assert_eq!(
            host.calls,
            vec![
                Call::Hidden(id.clone(), true),
                Call::Purge(id.clone()),
                Call::Lifecycle(id.clone(), "frozen".into()),
                Call::Lifecycle(id.clone(), "active".into()),
                Call::Hidden(id, false),
            ]
        );
    }

    #[test]
    fn protected_tabs_do_not_receive_sleep_actions() {
        for protection in [
            "active",
            "split",
            "agent",
            "audible",
            "devtools",
            "capturing",
            "unsaved",
            "downloading",
        ] {
            for tier in 0..3 {
                let (mut host, background) = Host::background_tab();
                let id = if protection == "active" {
                    host.model.state.active_tab.clone().unwrap()
                } else {
                    background
                };
                match protection {
                    "split" => {
                        host.model.state.split = Some(Split {
                            tab_ids: vec![host.model.state.active_tab.clone().unwrap(), id.clone()],
                            layout: "row".into(),
                            ratios: vec![0.5, 0.5],
                        })
                    }
                    "agent" => {
                        host.model.agent_owned.insert(id.clone());
                    }
                    "audible" => host.model.tab_mut(&id).unwrap().audible = true,
                    "devtools" => {
                        host.model.devtools.insert(id.clone());
                    }
                    "capturing" => {
                        host.model.capturing.insert(id.clone());
                    }
                    "unsaved" => {
                        host.model.unsaved.insert(id.clone());
                    }
                    "downloading" => {
                        host.model.downloading.insert(id.clone());
                    }
                    _ => {}
                }
                let action = match tier {
                    0 => Action::Throttle(id.clone()),
                    1 => Action::Freeze(id.clone()),
                    _ => Action::Discard(id.clone()),
                };
                assert_eq!(
                    apply(&mut host, action),
                    Err("tab is exempt from sleep".into()),
                    "{protection}"
                );
                assert!(host.calls.is_empty(), "{protection}");
                assert_eq!(host.model.tab(&id).unwrap().sleep, SleepState::Live);
            }
        }
    }

    #[test]
    fn fresh_host_state_is_read_before_gathering_and_sleeping() {
        let (mut host, id) = Host::background_tab();
        host.fresh_devtools = Some(id.clone());
        assert!(apply(&mut host, Action::Discard(id.clone())).is_err());
        assert!(host.calls.is_empty());
        host.model.devtools.clear();
        let snapshot = gather_signals(
            &mut host,
            System {
                on_battery: false,
                battery_saver: false,
                battery_pct: None,
                mem_load_pct: 0,
                avail_phys_bytes: 0,
                total_phys_bytes: 0,
            },
        );
        assert!(
            snapshot
                .tabs
                .iter()
                .find(|tab| tab.id == id)
                .unwrap()
                .has_devtools
        );
    }

    #[test]
    fn ui_view_is_never_a_sleep_target() {
        let (mut host, _) = Host::background_tab();
        assert_eq!(
            apply(&mut host, Action::Discard("ui".into())),
            Err("unknown tab".into())
        );
        assert!(host.calls.is_empty());
    }

    #[test]
    fn snapshot_includes_transient_protections() {
        let (mut host, id) = Host::background_tab();
        host.model.capturing.insert(id.clone());
        host.model.unsaved.insert(id.clone());
        host.model.downloading.insert(id.clone());
        let snapshot = gather_signals(
            &mut host,
            System {
                on_battery: false,
                battery_saver: false,
                battery_pct: None,
                mem_load_pct: 0,
                avail_phys_bytes: 0,
                total_phys_bytes: 0,
            },
        );
        let signal = snapshot.tabs.iter().find(|tab| tab.id == id).unwrap();
        assert!(signal.capturing_media && signal.has_unsaved_form && signal.downloading);
    }

    #[test]
    fn snapshot_maps_model_flags_and_unknown_metrics() {
        let (mut host, id) = Host::background_tab();
        let active = host.model.state.active_tab.clone().unwrap();
        host.model.state.split = Some(Split {
            tab_ids: vec![active.clone(), id.clone()],
            layout: "row".into(),
            ratios: vec![0.5, 0.5],
        });
        host.model.state.essentials.push(Essential {
            id: "essential".into(),
            url: "https://example.com/path".into(),
            title: String::new(),
            favicon: String::new(),
        });
        host.model.agent_owned.insert(id.clone());
        host.model.devtools.insert(id.clone());
        let tab = host.model.tab_mut(&id).unwrap();
        tab.pinned = true;
        tab.audible = true;
        tab.sleep = SleepState::Frozen;
        tab.last_active = now_ms().saturating_sub(25_000);
        let snapshot = gather_signals(
            &mut host,
            System {
                on_battery: true,
                battery_saver: true,
                battery_pct: Some(30),
                mem_load_pct: 40,
                avail_phys_bytes: 60,
                total_phys_bytes: 100,
            },
        );
        assert!(snapshot.now_secs > 0);
        assert!(snapshot.system.on_battery && snapshot.system.battery_saver);
        assert_eq!(snapshot.system.battery_pct, Some(30));
        let signal = snapshot.tabs.iter().find(|tab| tab.id == id).unwrap();
        assert_eq!(signal.state, SleepState::Frozen);
        assert!(!signal.is_active);
        assert!(
            signal.visible_in_split && signal.pinned && signal.essential && signal.workspace_active
        );
        assert!(signal.audible && signal.has_devtools && signal.agent_owned);
        assert!(signal.idle_secs >= 25);
        assert_eq!(signal.host, "example.com");
        assert_eq!(
            (
                signal.cpu_pct,
                signal.private_bytes,
                signal.gpu_bytes,
                signal.net_bytes_per_sec
            ),
            (0.0, 0, 0, 0)
        );
        assert!(!signal.capturing_media && !signal.has_unsaved_form && !signal.downloading);
        assert!(
            snapshot
                .tabs
                .iter()
                .find(|tab| tab.id == active)
                .unwrap()
                .is_active
        );
    }
}
