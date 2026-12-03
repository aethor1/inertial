use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SleepState {
    Live,
    Throttled,
    Frozen,
    Discarded,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabSignals {
    pub id: String,
    pub state: SleepState,
    pub is_active: bool,
    pub visible_in_split: bool,
    pub pinned: bool,
    pub essential: bool,
    pub workspace_active: bool,
    pub audible: bool,
    pub capturing_media: bool,
    pub has_unsaved_form: bool,
    pub downloading: bool,
    pub has_devtools: bool,
    pub agent_owned: bool,
    pub idle_secs: u64,
    pub visits_7d: u32,
    pub avg_return_gap_secs: Option<u64>,
    pub cpu_pct: f32,
    pub private_bytes: u64,
    pub gpu_bytes: u64,
    pub net_bytes_per_sec: u64,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct System {
    pub on_battery: bool,
    pub battery_saver: bool,
    pub battery_pct: Option<u8>,
    pub mem_load_pct: u8,
    pub avail_phys_bytes: u64,
    pub total_phys_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub now_secs: u64,
    pub system: System,
    pub tabs: Vec<TabSignals>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Throttle(String),
    Freeze(String),
    Discard(String),
    Wake(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub throttle_after_secs: f32,
    pub freeze_after_secs: f32,
    pub discard_after_secs: f32,
    pub revisit_horizon_secs: f32,
    pub default_return_gap_secs: f32,
    pub pressure_start_pct: u8,
    pub pressure_aggressive_pct: u8,
    pub heavy_pressure_pct: u8,
    pub unlimited_discard_pct: u8,
    pub prewarm_max_mem_pct: u8,
    pub battery_factor: f32,
    pub battery_saver_factor: f32,
    pub inactive_workspace_factor: f32,
    pub pinned_bonus: f32,
    pub min_state_secs: u64,
    pub prewarm_hold_secs: u64,
    pub prewarm_min_hits: u32,
    pub prewarm_min_share: f32,
    pub cpu_cost_pct: f32,
    pub mem_cost_bytes: f32,
    pub gpu_cost_bytes: f32,
    pub net_cost_bps: f32,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            throttle_after_secs: 300.0,
            freeze_after_secs: 1800.0,
            discard_after_secs: 7200.0,
            revisit_horizon_secs: 1800.0,
            default_return_gap_secs: 3600.0,
            pressure_start_pct: 60,
            pressure_aggressive_pct: 80,
            heavy_pressure_pct: 90,
            unlimited_discard_pct: 92,
            prewarm_max_mem_pct: 60,
            battery_factor: 1.5,
            battery_saver_factor: 4.0,
            inactive_workspace_factor: 2.0,
            pinned_bonus: 8.0,
            min_state_secs: 60,
            prewarm_hold_secs: 3600,
            prewarm_min_hits: 3,
            prewarm_min_share: 0.15,
            cpu_cost_pct: 10.0,
            mem_cost_bytes: 300e6,
            gpu_cost_bytes: 200e6,
            net_cost_bps: 50e3,
        }
    }
}

const MAX_GAPS: usize = 32;
const MIN_GAP_SECS: u64 = 30;
const HOST_TTL_SECS: u64 = 30 * 86400;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct HostStats {
    last_seen: u64,
    gaps: Vec<u64>,
    hours: [u32; 24],
    next: HashMap<String, u32>,
}

#[derive(Debug, Clone, PartialEq)]
struct TabMemo {
    state: SleepState,
    since: u64,
    protect_until: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    hosts: HashMap<String, HostStats>,
    last_host: Option<String>,
    #[serde(skip)]
    tabs: HashMap<String, TabMemo>,
}

fn hour_of(now: u64) -> usize {
    ((now / 3600) % 24) as usize
}

impl History {
    pub fn record_activation(&mut self, host: &str, now: u64) {
        if let Some(prev) = self.last_host.replace(host.to_string()).filter(|p| p != host) {
            *self.hosts.entry(prev).or_default().next.entry(host.to_string()).or_default() += 1;
        }
        let h = self.hosts.entry(host.to_string()).or_default();
        let first = h.last_seen == 0;
        if first || now >= h.last_seen.saturating_add(MIN_GAP_SECS) {
            if !first {
                h.gaps.push(now - h.last_seen);
                if h.gaps.len() > MAX_GAPS {
                    h.gaps.remove(0);
                }
            }
            h.hours[hour_of(now)] += 1;
        }
        h.last_seen = now;
        // shortcut: `next` maps keep counts for pruned hosts, prune them too if sleep-history.json grows noticeably
        self.hosts.retain(|_, h| h.last_seen.saturating_add(HOST_TTL_SECS) > now);
    }

    pub fn return_gap(&self, host: &str) -> Option<u64> {
        let mut g = self.hosts.get(host)?.gaps.clone();
        if g.is_empty() {
            return None;
        }
        g.sort_unstable();
        Some(g[g.len() / 2])
    }

    fn gaps(&self, host: &str) -> &[u64] {
        self.hosts.get(host).map(|h| h.gaps.as_slice()).unwrap_or(&[])
    }

    fn prewarm_share(&self, host: &str, after: Option<&str>, now: u64, min_hits: u32) -> f32 {
        let Some(h) = self.hosts.get(host) else { return 0.0 };
        let share = |n: u32, total: u32| if n >= min_hits { n as f32 / total as f32 } else { 0.0 };
        let by_hour = share(h.hours[hour_of(now)], h.hours.iter().sum());
        let by_prev = after
            .filter(|a| *a != host)
            .and_then(|a| self.hosts.get(a))
            .map(|p| share(p.next.get(host).copied().unwrap_or(0), p.next.values().sum()))
            .unwrap_or(0.0);
        by_hour.max(by_prev)
    }
}

fn exempt(t: &TabSignals) -> bool {
    t.is_active
        || t.visible_in_split
        || t.audible
        || t.capturing_media
        || t.has_unsaved_form
        || t.downloading
        || t.has_devtools
        || t.agent_owned
}

impl Policy {
    pub fn revisit_probability(&self, t: &TabSignals, history: &History) -> f32 {
        let idle = t.idle_secs as f32;
        let gaps = history.gaps(&t.host);
        let p = if gaps.len() >= 3 {
            let alive: Vec<f32> = gaps.iter().map(|&g| g as f32).filter(|&g| g > idle).collect();
            if alive.is_empty() {
                0.0
            } else {
                alive.iter().filter(|&&g| g <= idle + self.revisit_horizon_secs).count() as f32 / alive.len() as f32
            }
        } else {
            let g = t.avg_return_gap_secs.map(|g| g as f32).unwrap_or(self.default_return_gap_secs).max(1.0);
            g / (g + idle)
        };
        0.7 * p + 0.3 * t.visits_7d.min(50) as f32 / 50.0
    }

    pub fn resource_cost(&self, t: &TabSignals) -> f32 {
        (t.cpu_pct / self.cpu_cost_pct
            + t.private_bytes as f32 / self.mem_cost_bytes
            + t.gpu_bytes as f32 / self.gpu_cost_bytes
            + t.net_bytes_per_sec as f32 / self.net_cost_bps)
            .min(4.0)
    }

    fn pressure(&self, s: &System) -> f32 {
        let m = s.mem_load_pct as f32;
        let mut f = 1.0 + (m - self.pressure_start_pct as f32).max(0.0) / 10.0;
        if s.mem_load_pct > self.pressure_aggressive_pct {
            f *= 2.0;
        }
        if s.battery_saver {
            f *= self.battery_saver_factor;
        } else if s.on_battery {
            f *= self.battery_factor;
        }
        f
    }

    fn sleepiness(&self, t: &TabSignals, s: &System, history: &History) -> f32 {
        let keep = self.revisit_probability(t, history);
        let mut f = self.pressure(s) * (1.0 + self.resource_cost(t)) * (2.0 - 1.5 * keep);
        if !t.workspace_active {
            f *= self.inactive_workspace_factor;
        }
        if t.pinned || t.essential {
            f /= self.pinned_bonus;
        }
        t.idle_secs as f32 * f
    }

    fn tier(&self, score: f32, t: &TabSignals, heavy: bool) -> SleepState {
        if score >= self.discard_after_secs && (heavy || !(t.pinned || t.essential)) {
            SleepState::Discarded
        } else if score >= self.freeze_after_secs {
            SleepState::Frozen
        } else if score >= self.throttle_after_secs {
            SleepState::Throttled
        } else {
            SleepState::Live
        }
    }

    pub fn decide(&self, snap: &Snapshot, history: &mut History) -> Vec<Action> {
        let now = snap.now_secs;
        let sys = &snap.system;
        let heavy = sys.mem_load_pct >= self.heavy_pressure_pct;
        history.tabs.retain(|id, _| snap.tabs.iter().any(|t| &t.id == id));

        let mut actions = Vec::new();
        let mut candidates = Vec::new();
        for t in &snap.tabs {
            let gap = history.return_gap(&t.host).or(t.avg_return_gap_secs).unwrap_or(0);
            let memo = history.tabs.entry(t.id.clone()).or_insert(TabMemo { state: t.state, since: 0, protect_until: 0 });
            if memo.state != t.state && now >= memo.since.saturating_add(self.min_state_secs) {
                if t.state == SleepState::Live {
                    memo.protect_until = now.saturating_add(gap);
                }
                memo.state = t.state;
                memo.since = now;
            }
            if exempt(t) {
                if t.state != SleepState::Live {
                    actions.push(Action::Wake(t.id.clone()));
                    *memo = TabMemo { state: SleepState::Live, since: now, protect_until: memo.protect_until };
                }
                continue;
            }
            if now < memo.since.saturating_add(self.min_state_secs) || (now < memo.protect_until && !heavy) {
                continue;
            }
            let score = self.sleepiness(t, sys, history);
            let target = self.tier(score, t, heavy);
            if target > t.state {
                candidates.push((score, t, target));
            }
        }

        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut budget = if sys.mem_load_pct >= self.unlimited_discard_pct { usize::MAX } else { snap.tabs.len() / 3 };
        for (_, t, mut target) in candidates {
            if target == SleepState::Discarded {
                if budget == 0 {
                    target = SleepState::Frozen;
                    if target <= t.state {
                        continue;
                    }
                } else {
                    budget -= 1;
                }
            }
            let id = t.id.clone();
            actions.push(match target {
                SleepState::Throttled => Action::Throttle(id),
                SleepState::Frozen => Action::Freeze(id),
                _ => Action::Discard(id),
            });
            if let Some(m) = history.tabs.get_mut(&t.id) {
                m.state = target;
                m.since = now;
            }
        }

        if !sys.on_battery && !sys.battery_saver && sys.mem_load_pct < self.prewarm_max_mem_pct {
            let active_host = snap.tabs.iter().find(|t| t.is_active).map(|t| t.host.as_str());
            let best = snap
                .tabs
                .iter()
                .filter(|t| t.state == SleepState::Discarded)
                .filter(|t| history.tabs.get(&t.id).is_some_and(|m| m.state == SleepState::Discarded && now >= m.since.saturating_add(self.min_state_secs)))
                .map(|t| (history.prewarm_share(&t.host, active_host, now, self.prewarm_min_hits), t))
                .filter(|(s, _)| *s >= self.prewarm_min_share)
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, t)) = best {
                actions.push(Action::Wake(t.id.clone()));
                history.tabs.insert(t.id.clone(), TabMemo { state: SleepState::Live, since: now, protect_until: now.saturating_add(self.prewarm_hold_secs) });
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: &str, idle: u64) -> TabSignals {
        TabSignals {
            id: id.into(),
            state: SleepState::Live,
            is_active: false,
            visible_in_split: false,
            pinned: false,
            essential: false,
            workspace_active: true,
            audible: false,
            capturing_media: false,
            has_unsaved_form: false,
            downloading: false,
            has_devtools: false,
            agent_owned: false,
            idle_secs: idle,
            visits_7d: 0,
            avg_return_gap_secs: None,
            cpu_pct: 0.0,
            private_bytes: 0,
            gpu_bytes: 0,
            net_bytes_per_sec: 0,
            host: format!("{id}.com"),
        }
    }

    fn sys(mem: u8) -> System {
        System { on_battery: false, battery_saver: false, battery_pct: None, mem_load_pct: mem, avail_phys_bytes: 4 << 30, total_phys_bytes: 16 << 30 }
    }

    fn snap(now: u64, system: System, mut tabs: Vec<TabSignals>) -> Snapshot {
        tabs.push(tab("filler1", 0));
        tabs.push(tab("filler2", 0));
        Snapshot { now_secs: now, system, tabs }
    }

    fn run(s: &Snapshot) -> Vec<Action> {
        Policy::default().decide(s, &mut History::default())
    }

    fn one(t: TabSignals, system: System) -> Vec<Action> {
        run(&snap(100_000, system, vec![t]))
    }

    #[test]
    fn hard_exemptions_never_sleep_and_get_woken() {
        let flags: [fn(&mut TabSignals); 8] = [
            |t| t.is_active = true,
            |t| t.visible_in_split = true,
            |t| t.audible = true,
            |t| t.capturing_media = true,
            |t| t.has_unsaved_form = true,
            |t| t.downloading = true,
            |t| t.has_devtools = true,
            |t| t.agent_owned = true,
        ];
        let mut saver = sys(99);
        saver.battery_saver = true;
        for set in flags {
            let mut t = tab("x", 1_000_000);
            t.cpu_pct = 100.0;
            set(&mut t);
            assert!(one(t.clone(), saver.clone()).is_empty());
            t.state = SleepState::Discarded;
            assert_eq!(one(t, saver.clone()), vec![Action::Wake("x".into())]);
        }
    }

    #[test]
    fn tiers_follow_idle_time() {
        assert!(one(tab("x", 60), sys(40)).is_empty());
        assert_eq!(one(tab("x", 600), sys(40)), vec![Action::Throttle("x".into())]);
        assert_eq!(one(tab("x", 2000), sys(40)), vec![Action::Freeze("x".into())]);
        assert_eq!(one(tab("x", 10_000), sys(40)), vec![Action::Discard("x".into())]);
    }

    #[test]
    fn never_moves_to_a_shallower_state() {
        let mut t = tab("x", 600);
        t.state = SleepState::Frozen;
        assert!(one(t, sys(40)).is_empty());
    }

    #[test]
    fn high_cost_low_probability_tabs_go_first() {
        let mut costly = tab("costly", 10_000);
        costly.private_bytes = 900_000_000;
        let mut loved = tab("loved", 10_000);
        loved.visits_7d = 50;
        let s = snap(100_000, sys(40), vec![loved, costly]);
        assert_eq!(run(&s), vec![Action::Discard("costly".into()), Action::Freeze("loved".into())]);
        let p = Policy::default();
        let h = History::default();
        assert!(p.revisit_probability(&s.tabs[0], &h) > p.revisit_probability(&s.tabs[1], &h));
    }

    #[test]
    fn memory_pressure_tightens_thresholds() {
        assert!(one(tab("x", 200), sys(40)).is_empty());
        assert_eq!(one(tab("x", 200), sys(75)), vec![Action::Throttle("x".into())]);
        assert_eq!(one(tab("x", 300), sys(85)), vec![Action::Freeze("x".into())]);
    }

    #[test]
    fn battery_and_saver_tighten_thresholds() {
        let mut bat = sys(40);
        bat.on_battery = true;
        let mut saver = bat.clone();
        saver.battery_saver = true;
        assert!(one(tab("x", 250), sys(40)).is_empty());
        assert_eq!(one(tab("x", 250), bat), vec![Action::Throttle("x".into())]);
        assert_eq!(one(tab("x", 1200), sys(40)), vec![Action::Throttle("x".into())]);
        assert_eq!(one(tab("x", 1200), saver), vec![Action::Freeze("x".into())]);
    }

    #[test]
    fn inactive_workspace_sleeps_sooner() {
        let mut t = tab("x", 250);
        assert!(one(t.clone(), sys(40)).is_empty());
        t.workspace_active = false;
        assert_eq!(one(t, sys(40)), vec![Action::Throttle("x".into())]);
    }

    #[test]
    fn pinned_and_essential_get_bonus_but_discard_under_heavy_pressure() {
        for pin in [|t: &mut TabSignals| t.pinned = true, |t: &mut TabSignals| t.essential = true] {
            let mut t = tab("x", 600);
            pin(&mut t);
            assert!(one(t.clone(), sys(40)).is_empty());
            t.idle_secs = 1_000_000;
            assert_eq!(one(t.clone(), sys(50)), vec![Action::Freeze("x".into())]);
            assert_eq!(one(t, sys(95)), vec![Action::Discard("x".into())]);
        }
    }

    #[test]
    fn user_woken_tab_is_protected_for_its_return_gap() {
        let p = Policy::default();
        let mut h = History::default();
        for i in 1..=4 {
            h.record_activation("x.com", i * 7200);
        }
        let mut t = tab("x", 50_000);
        t.state = SleepState::Discarded;
        assert!(p.decide(&snap(100_000, sys(40), vec![t.clone()]), &mut h).is_empty());
        t.state = SleepState::Live;
        assert!(p.decide(&snap(100_100, sys(40), vec![t.clone()]), &mut h).is_empty());
        assert!(p.decide(&snap(107_000, sys(40), vec![t.clone()]), &mut h).is_empty());
        assert!(!p.decide(&snap(107_400, sys(40), vec![t.clone()]), &mut h).is_empty());
    }

    #[test]
    fn pending_sleep_is_not_mistaken_for_user_wake() {
        let p = Policy::default();
        let mut h = History::default();
        for i in 1..=4 {
            h.record_activation("x.com", i * 7200);
        }
        let mut t = tab("x", 600);
        assert_eq!(p.decide(&snap(100_000, sys(40), vec![t.clone()]), &mut h), vec![Action::Throttle("x".into())]);
        assert!(p.decide(&snap(100_015, sys(40), vec![t.clone()]), &mut h).is_empty());
        t.state = SleepState::Throttled;
        assert!(p.decide(&snap(100_030, sys(40), vec![t.clone()]), &mut h).is_empty());
        t.idle_secs = 50_000;
        assert!(!p.decide(&snap(100_100, sys(40), vec![t]), &mut h).is_empty());
    }

    #[test]
    fn heavy_pressure_overrides_wake_protection() {
        let p = Policy::default();
        let mut h = History::default();
        let mut t = tab("x", 50_000);
        t.avg_return_gap_secs = Some(86_400);
        t.state = SleepState::Frozen;
        p.decide(&snap(100_000, sys(40), vec![t.clone()]), &mut h);
        t.state = SleepState::Live;
        assert!(p.decide(&snap(100_100, sys(40), vec![t.clone()]), &mut h).is_empty());
        assert!(!p.decide(&snap(100_200, sys(95), vec![t]), &mut h).is_empty());
    }

    #[test]
    fn no_flapping_within_sixty_seconds() {
        let p = Policy::default();
        let mut h = History::default();
        let mut t = tab("x", 600);
        assert_eq!(p.decide(&snap(1000, sys(40), vec![t.clone()]), &mut h), vec![Action::Throttle("x".into())]);
        t.state = SleepState::Throttled;
        t.idle_secs = 10_000;
        assert!(p.decide(&snap(1059, sys(40), vec![t.clone()]), &mut h).is_empty());
        assert_eq!(p.decide(&snap(1060, sys(40), vec![t]), &mut h), vec![Action::Discard("x".into())]);
    }

    fn prewarm_history() -> History {
        let mut h = History::default();
        for day in 0..5 {
            h.record_activation("news.com", day * 86_400 + 9 * 3600);
            h.record_activation("mail.com", day * 86_400 + 14 * 3600);
        }
        h
    }

    fn prewarm_snap(system: System) -> Snapshot {
        let mut news = tab("news", 80_000);
        news.state = SleepState::Discarded;
        let mut active = tab("mail", 0);
        active.is_active = true;
        snap(10 * 86_400 + 9 * 3600 + 120, system, vec![news, active])
    }

    #[test]
    fn prewarm_only_on_ac_and_low_memory() {
        let p = Policy::default();
        assert_eq!(p.decide(&prewarm_snap(sys(50)), &mut prewarm_history()), vec![Action::Wake("news".into())]);
        let mut bat = sys(50);
        bat.on_battery = true;
        assert!(p.decide(&prewarm_snap(bat), &mut prewarm_history()).is_empty());
        assert!(p.decide(&prewarm_snap(sys(70)), &mut prewarm_history()).is_empty());
    }

    #[test]
    fn prewarm_follows_host_sequence() {
        let p = Policy::default();
        let mut h = History::default();
        for i in 0..4u64 {
            let base = 1000 + i * 37_000 + i * 977;
            h.record_activation("mail.com", base);
            h.record_activation("news.com", base + 60);
            h.record_activation(&format!("other{i}.com"), base + 120);
        }
        let mut s = prewarm_snap(sys(50));
        s.now_secs = 500_000 + 5 * 3600;
        assert_eq!(p.decide(&s, &mut h), vec![Action::Wake("news".into())]);
    }

    #[test]
    fn discard_budget_is_a_third_unless_critical() {
        let tabs: Vec<_> = (0..9).map(|i| tab(&format!("t{i}"), 100_000)).collect();
        let s = |mem| Snapshot { now_secs: 200_000, system: sys(mem), tabs: tabs.clone() };
        let count = |a: &[Action]| a.iter().filter(|a| matches!(a, Action::Discard(_))).count();
        let normal = run(&s(50));
        assert_eq!(count(&normal), 3);
        assert_eq!(normal.len(), 9);
        assert_eq!(count(&run(&s(92))), 9);
    }

    #[test]
    fn record_activation_learns_gaps() {
        let mut h = History::default();
        h.record_activation("a.com", 1000);
        h.record_activation("a.com", 1010);
        h.record_activation("a.com", 4610);
        h.record_activation("a.com", 6410);
        h.record_activation("a.com", 13_610);
        assert_eq!(h.gaps("a.com"), &[3600, 1800, 7200]);
        assert_eq!(h.return_gap("a.com"), Some(3600));
        assert_eq!(h.return_gap("b.com"), None);
        h.record_activation("b.com", 100 * 86_400);
        assert_eq!(h.return_gap("a.com"), None);
    }

    #[test]
    fn learned_gaps_drive_revisit_probability() {
        let p = Policy::default();
        let mut h = History::default();
        for i in 1..=5 {
            h.record_activation("x.com", i * 600);
        }
        let near = p.revisit_probability(&tab("x", 100), &h);
        let past = p.revisit_probability(&tab("x", 5000), &h);
        assert!(near > 0.6 && past == 0.0);
    }

    #[test]
    fn corrupt_history_values_do_not_overflow() {
        let max = u64::MAX;
        let mut h: History =
            serde_json::from_str(&format!(r#"{{"hosts":{{"x.com":{{"last_seen":{max},"gaps":[{max},{max},{max}]}}}}}}"#)).unwrap();
        h.record_activation("x.com", 1000);
        let mut t = tab("x", 50_000);
        t.state = SleepState::Frozen;
        t.avg_return_gap_secs = Some(max);
        let p = Policy::default();
        p.decide(&snap(200_000, sys(40), vec![t.clone()]), &mut h);
        t.state = SleepState::Live;
        assert!(p.decide(&snap(200_100, sys(40), vec![t.clone()]), &mut h).is_empty());
        assert!(p.decide(&snap(300_000, sys(40), vec![t]), &mut h).is_empty());
    }

    #[test]
    fn serde_round_trip_and_partial_policy() {
        let mut h = prewarm_history();
        h.tabs.insert("t".into(), TabMemo { state: SleepState::Frozen, since: 1, protect_until: 2 });
        let back: History = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(back.hosts, h.hosts);
        assert!(back.tabs.is_empty());
        let p: Policy = serde_json::from_str(r#"{"pinned_bonus": 3.0}"#).unwrap();
        assert_eq!(p.pinned_bonus, 3.0);
        assert_eq!(p.discard_after_secs, Policy::default().discard_after_secs);
        assert_eq!(serde_json::to_string(&SleepState::Throttled).unwrap(), "\"throttled\"");
    }
}
