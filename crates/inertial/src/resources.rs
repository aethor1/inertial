use crate::model::Model;
use inertial_sleep::SleepState;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::{
    set_process_sleeping, window_covered, IdleSystem, Sampler, VisibilityWatcher,
};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::{
    set_process_sleeping, window_covered, IdleSystem, Sampler, VisibilityWatcher,
};

pub fn sleeping_pids(model: &Model, pids: &HashMap<String, u32>) -> HashSet<u32> {
    let mut asleep = HashMap::new();
    for (id, &pid) in pids {
        let sleeping = model.tab(id).is_some_and(|tab| {
            tab.sleep != SleepState::Live
                && model.state.active_tab.as_deref() != Some(id)
                && !model
                    .state
                    .split
                    .as_ref()
                    .is_some_and(|split| split.tab_ids.contains(id))
                && !tab.audible
                && !model.capturing.contains(id)
                && !model.agent_owned.contains(id)
        });
        *asleep.entry(pid).or_insert(true) &= sleeping;
    }
    asleep
        .into_iter()
        .filter_map(|(pid, sleeping)| (sleeping && pid != 0).then_some(pid))
        .collect()
}

pub fn hidden(visible: bool, covered: bool, media: bool, agent: bool) -> bool {
    !media && !agent && (!visible || covered)
}

pub struct SleepTick {
    changed_at: Instant,
    tick: u8,
}

impl SleepTick {
    pub fn new(now: Instant) -> Self {
        Self {
            changed_at: now,
            tick: 0,
        }
    }

    pub fn changed(&mut self, now: Instant) {
        self.changed_at = now;
    }

    pub fn sample_gpu(&mut self) -> bool {
        self.tick = (self.tick + 1) % 4;
        self.tick == 0
    }

    pub fn delay_ms(&self, now: Instant, idle: bool) -> i64 {
        if idle && now.saturating_duration_since(self.changed_at) >= Duration::from_secs(60) {
            60_000
        } else {
            15_000
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Split;

    #[test]
    fn every_owner_must_be_asleep_and_unprotected() {
        let mut model = Model::default();
        let a = model.new_tab("https://example.com/a", "home", false);
        let b = model.new_tab("https://example.com/b", "home", false);
        let mut pids = HashMap::from([(a.clone(), 10), (b.clone(), 10)]);
        for state in [
            SleepState::Throttled,
            SleepState::Frozen,
            SleepState::Discarded,
        ] {
            model.tab_mut(&a).unwrap().sleep = state;
            model.tab_mut(&b).unwrap().sleep = state;
            assert_eq!(sleeping_pids(&model, &pids), HashSet::from([10]));
            model.tab_mut(&b).unwrap().sleep = SleepState::Live;
            assert!(sleeping_pids(&model, &pids).is_empty());
        }
        model.tab_mut(&b).unwrap().sleep = SleepState::Frozen;
        model.tab_mut(&b).unwrap().audible = true;
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.tab_mut(&b).unwrap().audible = false;
        model.capturing.insert(b.clone());
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.capturing.clear();
        model.state.split = Some(Split {
            tab_ids: vec![b.clone()],
            layout: "row".into(),
            ratios: vec![1.0],
        });
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.state.split = None;
        model.state.active_tab = Some(b);
        assert!(sleeping_pids(&model, &pids).is_empty());
        model.state.active_tab = None;
        pids.insert("ui".into(), 10);
        assert!(sleeping_pids(&model, &pids).is_empty());
        pids.remove("ui");
        pids.insert("glance".into(), 10);
        assert!(sleeping_pids(&model, &pids).is_empty());
    }

    #[test]
    fn unrelated_live_pid_does_not_block_sleeping_pid() {
        let mut model = Model::default();
        let a = model.new_tab("https://example.com/a", "home", false);
        model.tab_mut(&a).unwrap().sleep = SleepState::Frozen;
        let active = model.state.active_tab.clone().unwrap();
        let pids = HashMap::from([(a, 10), (active, 20)]);
        assert_eq!(sleeping_pids(&model, &pids), HashSet::from([10]));
        assert!(sleeping_pids(&model, &HashMap::new()).is_empty());
    }

    #[test]
    fn adaptive_tick_requires_a_quiet_minute_and_idle_system() {
        let start = Instant::now();
        let mut tick = SleepTick::new(start);
        assert_eq!(tick.delay_ms(start + Duration::from_secs(59), true), 15_000);
        assert_eq!(
            tick.delay_ms(start + Duration::from_secs(60), false),
            15_000
        );
        assert_eq!(tick.delay_ms(start + Duration::from_secs(60), true), 60_000);
        tick.changed(start + Duration::from_secs(61));
        assert_eq!(
            tick.delay_ms(start + Duration::from_secs(120), true),
            15_000
        );
        assert_eq!(
            tick.delay_ms(start + Duration::from_secs(121), true),
            60_000
        );
    }

    #[test]
    fn gpu_is_sampled_every_fourth_sleep_tick() {
        let mut tick = SleepTick::new(Instant::now());
        for _ in 0..100 {
            assert!(!tick.sample_gpu());
            assert!(!tick.sample_gpu());
            assert!(!tick.sample_gpu());
            assert!(tick.sample_gpu());
        }
    }

    #[test]
    fn covered_views_hide_but_media_and_agents_stay_running() {
        for visible in [false, true] {
            for covered in [false, true] {
                assert_eq!(hidden(visible, covered, false, false), !visible || covered);
                assert!(!hidden(visible, covered, true, false));
                assert!(!hidden(visible, covered, false, true));
            }
        }
    }
}
