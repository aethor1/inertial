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
    pub aggressiveness: f32,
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
            aggressiveness: 0.5,
            throttle_after_secs: 300.0,
            freeze_after_secs: 1800.0,
            discard_after_secs: 7200.0,
            revisit_horizon_secs: 1800.0,
            default_return_gap_secs: 3600.0,
            pressure_start_pct: 60,
            pressure_aggressive_pct: 80,
            heavy_pressure_pct: 90,
            unlimited_discard_pct: 92,
            prewarm_max_mem_pct: 75,
            battery_factor: 1.5,
            battery_saver_factor: 4.0,
            inactive_workspace_factor: 2.0,
            pinned_bonus: 8.0,
            min_state_secs: 60,
            prewarm_hold_secs: 2700,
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
const ACTIVE_CLOCK_IDLE_LIMIT: u64 = 900;
const DORMANT_MEAN_SECS: f32 = 57600.0;
const RAYLEIGH_SCALE_INV: f32 = 0.8862269;
const GITTINS_OFFSETS: [f32; 9] = [
    150.0, 300.0, 600.0, 1200.0, 2400.0, 4800.0, 9600.0, 19200.0, 38400.0,
];

#[derive(Debug, Clone, Copy, PartialEq)]
struct GapSummary {
    w_short: f32,
    mean_short: f32,
    exp_blend: f32,
    w_long: f32,
    mean_long: f32,
    p_dormant: f32,
    p_never: f32,
}

impl GapSummary {
    fn from_gaps(gaps: &[u64], p_dormant: f32) -> Self {
        let m = gaps.len();
        if m == 0 {
            return Self {
                w_short: 0.25,
                mean_short: 10800.0,
                exp_blend: 1.0,
                w_long: 0.0,
                mean_long: DORMANT_MEAN_SECS,
                p_dormant: 0.0,
                p_never: 0.75,
            };
        }
        if m == 1 {
            let g0 = (gaps[0] as f32).max(60.0);
            let mean = 0.75 * g0 + 0.25 * 3600.0;
            let pd = p_dormant.max(0.12);
            return Self {
                w_short: 1.0 - pd,
                mean_short: mean,
                exp_blend: 0.7,
                w_long: 0.0,
                mean_long: DORMANT_MEAN_SECS,
                p_dormant: pd,
                p_never: 0.0,
            };
        }
        let mut buf = [0.0f32; MAX_GAPS];
        let n = m.min(MAX_GAPS);
        for (i, &g) in gaps.iter().rev().take(n).enumerate() {
            buf[i] = (g as f32).max(30.0);
        }
        buf[..n].sort_unstable_by(f32::total_cmp);
        let ref_gap = buf[(n - 1) / 2];
        let split = (4.0 * ref_gap).max(14400.0);
        let mut short_end = 0;
        while short_end < n && buf[short_end] <= split {
            short_end += 1;
        }
        if short_end == 0 {
            short_end = n;
        }
        let short_slice = &buf[..short_end];
        let long_slice = &buf[short_end..n];
        let mean_short = (short_slice.iter().sum::<f32>() / short_slice.len() as f32).max(30.0);
        let exp_blend = if short_slice.len() >= 6 {
            let var = short_slice
                .iter()
                .map(|&x| (x - mean_short) * (x - mean_short))
                .sum::<f32>()
                / short_slice.len() as f32;
            let cv = var.sqrt() / mean_short;
            ((cv - 0.58) / 0.16).clamp(0.10, 1.0)
        } else if short_slice.len() >= 3 {
            let var = short_slice
                .iter()
                .map(|&x| (x - mean_short) * (x - mean_short))
                .sum::<f32>()
                / short_slice.len() as f32;
            let cv = var.sqrt() / mean_short;
            if cv < 0.25 {
                (cv / 0.35).clamp(0.10, 0.85)
            } else {
                0.85
            }
        } else {
            0.85
        };
        let eff_pd = if long_slice.is_empty() && exp_blend >= 0.85 {
            p_dormant.min(0.002)
        } else {
            p_dormant
        };
        let active_mass = 1.0 - eff_pd;
        let w_short = active_mass * (short_slice.len() as f32 / n as f32);
        let (w_long, mean_long) = if long_slice.is_empty() {
            (0.0, DORMANT_MEAN_SECS)
        } else {
            let ml = (long_slice.iter().sum::<f32>() / long_slice.len() as f32).max(14400.0);
            (active_mass * (long_slice.len() as f32 / n as f32), ml)
        };
        Self {
            w_short,
            mean_short,
            exp_blend,
            w_long,
            mean_long,
            p_dormant: eff_pd,
            p_never: 0.0,
        }
    }

    fn survival(&self, x: f32) -> f32 {
        let x = x.max(0.0);
        let s_short = if self.w_short > 0.0 {
            if self.exp_blend >= 0.999 {
                (-x / self.mean_short).exp()
            } else if self.exp_blend <= 0.001 {
                let u = x * RAYLEIGH_SCALE_INV / self.mean_short;
                (-(u * u)).exp()
            } else {
                let u = x * RAYLEIGH_SCALE_INV / self.mean_short;
                self.exp_blend * (-x / self.mean_short).exp()
                    + (1.0 - self.exp_blend) * (-(u * u)).exp()
            }
        } else {
            0.0
        };
        let s_long = if self.w_long > 0.0 {
            (-x / self.mean_long).exp()
        } else {
            0.0
        };
        let s_dorm = if self.p_dormant > 0.0 {
            (-x / DORMANT_MEAN_SECS).exp()
        } else {
            0.0
        };
        self.w_short * s_short + self.w_long * s_long + self.p_dormant * s_dorm + self.p_never
    }

    fn gittins_per_hr(&self, idle: f32) -> f32 {
        let s0 = self.survival(idle);
        if s0 <= 1e-12 {
            return 0.0;
        }
        let mut prev_t = idle;
        let mut prev_s = s0;
        let mut integral = 0.0f32;
        let mut best = 0.0f32;
        for &off in &GITTINS_OFFSETS {
            let cur_t = idle + off;
            let cur_s = self.survival(cur_t);
            integral += 0.5 * (prev_s + cur_s) * (cur_t - prev_t);
            if integral > 1e-9 {
                let rate = (s0 - cur_s).max(0.0) / integral;
                if rate > best {
                    best = rate;
                }
            }
            prev_t = cur_t;
            prev_s = cur_s;
        }
        best * 3600.0
    }

    fn prob_within(&self, idle: f32, horizon: f32) -> f32 {
        let s0 = self.survival(idle);
        if s0 <= 1e-12 {
            return 0.0;
        }
        let s1 = self.survival(idle + horizon.max(0.0));
        (1.0 - s1 / s0).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct HostStats {
    last_seen: u64,
    gaps: Vec<u64>,
    hours: [u32; 24],
    next: HashMap<String, u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct TabStats {
    host: String,
    first_seen: u64,
    last_active: u64,
    last_active_clock: u64,
    last_visits_7d: u32,
    activations: u32,
    gaps: Vec<u64>,
    hours: [u32; 24],
    #[serde(skip)]
    cached_summary: Option<GapSummary>,
}

impl TabStats {
    fn summary(&self) -> GapSummary {
        if let Some(s) = self.cached_summary {
            return s;
        }
        let m = self.gaps.len();
        let pd = if m == 0 {
            0.0
        } else {
            (0.04 / (m as f32).sqrt()).clamp(0.01, 0.04)
        };
        GapSummary::from_gaps(&self.gaps, pd)
    }

    fn refresh_summary(&mut self) {
        let m = self.gaps.len();
        let pd = if m == 0 {
            0.0
        } else {
            (0.04 / (m as f32).sqrt()).clamp(0.01, 0.04)
        };
        self.cached_summary = Some(GapSummary::from_gaps(&self.gaps, pd));
    }

    fn push_gap(&mut self, gap: u64) {
        self.gaps.push(gap);
        if self.gaps.len() > MAX_GAPS {
            self.gaps.remove(0);
        }
        self.refresh_summary();
    }
}

#[derive(Debug, Clone, PartialEq)]
struct TabMemo {
    state: SleepState,
    since: u64,
    protect_until: u64,
    was_active: bool,
    last_prewarm_hour: Option<u64>,
    last_seen_tick: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    hosts: HashMap<String, HostStats>,
    last_host: Option<String>,
    tab_stats: HashMap<String, TabStats>,
    global_hours: [u32; 24],
    global_first_seen: u64,
    global_last_seen: u64,
    active_clock_secs: u64,
    last_tick_secs: u64,
    #[serde(skip)]
    tabs: HashMap<String, TabMemo>,
}

fn hour_of(now: u64) -> usize {
    ((now / 3600) % 24) as usize
}

impl History {
    pub fn record_activation(&mut self, host: &str, now: u64) {
        if self.global_first_seen == 0 || now < self.global_first_seen {
            self.global_first_seen = now;
        }
        if now >= self.global_last_seen {
            self.global_hours[hour_of(now)] += 1;
            self.global_last_seen = now;
        }
        if let Some(prev) = self
            .last_host
            .replace(host.to_string())
            .filter(|p| p != host)
        {
            *self
                .hosts
                .entry(prev)
                .or_default()
                .next
                .entry(host.to_string())
                .or_default() += 1;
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
        self.hosts
            .retain(|_, h| h.last_seen.saturating_add(HOST_TTL_SECS) > now);
        self.tab_stats.retain(|_, ts| {
            ts.last_active.saturating_add(HOST_TTL_SECS) > now
                || ts.first_seen.saturating_add(HOST_TTL_SECS) > now
        });
    }

    pub fn record_tab_activation(&mut self, tab_id: &str, host: &str, now: u64) {
        self.record_activation(host, now);
        let active_clk = self.active_clock_secs;
        let ts = self.tab_stats.entry(tab_id.to_string()).or_default();
        if ts.host.is_empty() {
            ts.host = host.to_string();
        }
        if ts.first_seen == 0 {
            ts.first_seen = now;
        }
        if ts.activations == 0 {
            ts.activations = 1;
            ts.last_active = now;
            ts.last_active_clock = active_clk;
            ts.hours[hour_of(now)] += 1;
        } else if now >= ts.last_active.saturating_add(MIN_GAP_SECS) {
            let gap = if active_clk > ts.last_active_clock {
                (active_clk - ts.last_active_clock)
                    .min(now - ts.last_active)
                    .max(MIN_GAP_SECS)
            } else {
                now - ts.last_active
            };
            ts.push_gap(gap);
            ts.activations += 1;
            ts.last_active = now;
            ts.last_active_clock = active_clk;
            ts.hours[hour_of(now)] += 1;
        } else if now > ts.last_active {
            ts.last_active = now;
            ts.last_active_clock = active_clk;
        }
    }

    pub fn return_gap(&self, host: &str) -> Option<u64> {
        let mut g = self.hosts.get(host)?.gaps.clone();
        if g.is_empty() {
            return None;
        }
        g.sort_unstable();
        Some(g[g.len() / 2])
    }

    pub fn tab_return_gap(&self, tab_id: &str) -> Option<u64> {
        let mut g = self.tab_stats.get(tab_id)?.gaps.clone();
        if g.is_empty() {
            return None;
        }
        g.sort_unstable();
        Some(g[g.len() / 2])
    }

    fn gaps(&self, host: &str) -> &[u64] {
        self.hosts
            .get(host)
            .map(|h| h.gaps.as_slice())
            .unwrap_or(&[])
    }

    fn prewarm_share(&self, host: &str, after: Option<&str>, now: u64, min_hits: u32) -> f32 {
        let Some(h) = self.hosts.get(host) else {
            return 0.0;
        };
        let share = |n: u32, total: u32| {
            if n >= min_hits && total > 0 {
                n as f32 / total as f32
            } else {
                0.0
            }
        };
        let by_hour = share(h.hours[hour_of(now)], h.hours.iter().sum());
        let by_prev = after
            .filter(|a| *a != host)
            .and_then(|a| self.hosts.get(a))
            .map(|p| {
                share(
                    p.next.get(host).copied().unwrap_or(0),
                    p.next.values().sum(),
                )
            })
            .unwrap_or(0.0);
        by_hour.max(by_prev)
    }

    fn global_tod_factor(&self, now: u64, min_inactive_idle: Option<u64>) -> f32 {
        let total: u32 = self.global_hours.iter().sum();
        let raw_away = if self.global_last_seen > 0 {
            now.saturating_sub(self.global_last_seen)
        } else {
            0
        };
        let away_secs = min_inactive_idle
            .map(|m| raw_away.min(m))
            .unwrap_or(raw_away);
        let away_factor = if away_secs > 1800 {
            let away = away_secs as f32;
            (1800.0 / away).powi(3).clamp(0.004, 1.0)
        } else {
            1.0
        };
        let hour_factor =
            if self.global_first_seen > 0 && now >= self.global_first_seen + 86400 && total >= 50 {
                let mut sorted = self.global_hours;
                sorted.sort_unstable();
                let top_sum: u32 = sorted[12..].iter().sum();
                let avg_active = (top_sum as f32 / 12.0).max(1.0);
                let h0 = hour_of(now);
                let h1 = (h0 + 1) % 24;
                let frac = (now % 3600) as f32 / 3600.0;
                let weighted = (1.0 - frac) * self.global_hours[h0] as f32
                    + frac * self.global_hours[h1] as f32;
                let ratio = weighted / avg_active;
                if ratio < 0.05 {
                    0.004
                } else {
                    (0.20 + 0.80 * ratio).clamp(0.20, 1.15)
                }
            } else {
                1.0
            };
        away_factor.min(hour_factor)
    }

    fn days_observed(&self, now: u64) -> f32 {
        if self.global_first_seen == 0 || now <= self.global_first_seen {
            0.0
        } else {
            (now - self.global_first_seen) as f32 / 86400.0
        }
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
    fn aggr(&self) -> f32 {
        self.aggressiveness.clamp(0.0, 1.0)
    }

    fn gap_summary_for(
        &self,
        t: &TabSignals,
        history: &History,
        host_tab_count: usize,
    ) -> (GapSummary, f32) {
        if let Some(ts) = history.tab_stats.get(&t.id) {
            if !ts.gaps.is_empty() {
                let active_idle = if history.active_clock_secs >= ts.last_active_clock
                    && history.active_clock_secs > 0
                {
                    (history.active_clock_secs - ts.last_active_clock).min(t.idle_secs) as f32
                } else {
                    t.idle_secs as f32
                };
                return (ts.summary(), active_idle);
            }
        }
        if let Some(g) = t.avg_return_gap_secs {
            let s = GapSummary {
                w_short: 0.9,
                mean_short: (g as f32).max(30.0),
                exp_blend: 1.0,
                w_long: 0.0,
                mean_long: DORMANT_MEAN_SECS,
                p_dormant: 0.1,
                p_never: 0.0,
            };
            return (s, t.idle_secs as f32);
        }
        let host_gaps = history.gaps(&t.host);
        if t.visits_7d == 0 && host_gaps.len() >= 2 && host_tab_count <= 1 {
            let s = GapSummary::from_gaps(host_gaps, 0.03);
            return (s, t.idle_secs as f32);
        }
        if t.visits_7d >= 1 {
            let p_ret = if t.visits_7d == 1 {
                0.22
            } else {
                (0.22 + 0.04 * (t.visits_7d - 1) as f32).min(0.6)
            };
            let mean = if t.visits_7d == 1 {
                14400.0
            } else {
                self.default_return_gap_secs.max(60.0)
            };
            let s = GapSummary {
                w_short: p_ret,
                mean_short: mean,
                exp_blend: 1.0,
                w_long: 0.0,
                mean_long: DORMANT_MEAN_SECS,
                p_dormant: 0.0,
                p_never: 1.0 - p_ret,
            };
            return (s, t.idle_secs as f32);
        }
        let s = GapSummary {
            w_short: 0.25,
            mean_short: self.default_return_gap_secs.max(60.0),
            exp_blend: 1.0,
            w_long: 0.0,
            mean_long: DORMANT_MEAN_SECS,
            p_dormant: 0.0,
            p_never: 0.75,
        };
        (s, t.idle_secs as f32)
    }

    pub fn revisit_probability(&self, t: &TabSignals, history: &History) -> f32 {
        let (summary, idle) = self.gap_summary_for(t, history, 1);
        let p = summary.prob_within(idle, self.revisit_horizon_secs);
        let boost = 0.15 * (t.visits_7d.min(50) as f32 / 50.0);
        (p + boost * (1.0 - p)).clamp(0.0, 1.0)
    }

    pub fn resource_cost(&self, t: &TabSignals) -> f32 {
        (t.cpu_pct / self.cpu_cost_pct
            + t.private_bytes as f32 / self.mem_cost_bytes
            + t.gpu_bytes as f32 / self.gpu_cost_bytes
            + t.net_bytes_per_sec as f32 / self.net_cost_bps)
            .min(4.0)
    }

    fn mem_discard_mult(&self, sys: &System) -> f32 {
        let a = self.aggr();
        let m = sys.mem_load_pct as f32;
        let start = self.pressure_start_pct as f32;
        let aggr = self.pressure_aggressive_pct as f32;
        let heavy = self.heavy_pressure_pct as f32;
        let sens = 0.25 + 0.75 * a;
        if m <= start {
            1.0
        } else if m <= aggr {
            1.0 + 0.015 * sens * (m - start)
        } else if m < heavy {
            let base = 1.0 + 0.015 * sens * (aggr - start).max(0.0);
            base * (1.0 + 0.045 * sens * (m - aggr))
        } else {
            let base = (1.0 + 0.015 * sens * (aggr - start).max(0.0))
                * (1.0 + 0.045 * sens * (heavy - aggr).max(0.0));
            let emergency = 1.0 + (0.20 + 0.50 * a) * (m - heavy + 1.0);
            base * emergency
        }
    }

    fn discard_shadow_price(&self, sys: &System) -> f32 {
        let a = self.aggr();
        let base_c = 0.055 * 265.0f32.powf(a);
        let power_mult = if sys.battery_saver {
            1.6
        } else if sys.on_battery {
            1.05
        } else {
            1.0
        };
        let scale_override = (7200.0 / self.discard_after_secs.max(60.0)).clamp(0.25, 4.0);
        base_c * self.mem_discard_mult(sys) * power_mult * scale_override
    }

    fn ram_cost_gb(&self, t: &TabSignals) -> f32 {
        let raw = t.private_bytes as f32 + 0.2 * t.gpu_bytes as f32;
        let bytes = if raw > 1.0 { raw.max(50e6) } else { 150e6 };
        bytes / (1u64 << 30) as f32
    }

    fn keep_value_per_gb_hr(
        &self,
        t: &TabSignals,
        history: &History,
        host_tab_count: usize,
        tod: f32,
    ) -> f32 {
        let (summary, idle) = self.gap_summary_for(t, history, host_tab_count);
        let rate_hr = summary.gittins_per_hr(idle);
        let ws = if t.workspace_active { 1.0 } else { 0.95 };
        let visits_floor = if t.visits_7d > 0
            && history
                .tab_stats
                .get(&t.id)
                .is_none_or(|ts| ts.gaps.is_empty())
        {
            1.0 + (t.visits_7d.min(50) as f32 / 50.0)
        } else {
            1.0
        };
        let pin_mult = if t.pinned || t.essential {
            self.pinned_bonus.max(1.0)
        } else {
            1.0
        };
        rate_hr * tod * ws * visits_floor * pin_mult / self.ram_cost_gb(t)
    }

    fn cpu_tier(&self, t: &TabSignals, sys: &System) -> SleepState {
        let a = self.aggr();
        let bg = (t.cpu_pct + t.net_bytes_per_sec as f32 / 10_000.0).clamp(0.0, 8.0);
        let power_mult = if sys.battery_saver {
            self.battery_saver_factor
        } else if sys.on_battery {
            self.battery_factor
        } else {
            1.0
        };
        let ws_mult = if t.workspace_active {
            1.0
        } else {
            self.inactive_workspace_factor
        };
        let mem_mult =
            1.0 + (sys.mem_load_pct as f32 - self.pressure_start_pct as f32).max(0.0) / 25.0;
        let aggr_mult = 0.5 + 1.5 * a;
        let pin_div = if t.pinned || t.essential { 2.0 } else { 1.0 };
        let speed = (1.0 + 1.5 * bg) * power_mult * ws_mult * mem_mult * aggr_mult / pin_div;
        let eff = t.idle_secs as f32 * speed;
        let throttle_t = self.throttle_after_secs * 0.4;
        let freeze_t = self.freeze_after_secs * 0.2;
        if eff >= freeze_t {
            SleepState::Frozen
        } else if eff >= throttle_t {
            SleepState::Throttled
        } else {
            SleepState::Live
        }
    }

    fn update_observations(&self, snap: &Snapshot, history: &mut History) {
        let now = snap.now_secs;
        if history.last_tick_secs > 0 && now > history.last_tick_secs {
            let dt = (now - history.last_tick_secs).min(3600);
            if history.global_last_seen > 0
                && now.saturating_sub(history.global_last_seen) <= ACTIVE_CLOCK_IDLE_LIMIT
            {
                history.active_clock_secs += dt;
            }
        }
        history.last_tick_secs = now;

        let active_clk = history.active_clock_secs;
        for t in &snap.tabs {
            let last_act = now.saturating_sub(t.idle_secs);
            let was_active = history.tabs.get(&t.id).is_some_and(|m| m.was_active);
            let ts = if let Some(ts) = history.tab_stats.get_mut(&t.id) {
                ts
            } else {
                history.tab_stats.entry(t.id.clone()).or_default()
            };
            if ts.host.is_empty() {
                ts.host = t.host.clone();
            }
            if ts.first_seen == 0 {
                ts.first_seen = if t.visits_7d > 0 || t.is_active {
                    last_act
                } else {
                    now
                };
            }
            let new_visit = if ts.activations == 0 {
                t.visits_7d > 0 || t.is_active
            } else {
                t.visits_7d > ts.last_visits_7d
                    || (t.is_active
                        && !was_active
                        && last_act >= ts.last_active.saturating_add(MIN_GAP_SECS))
            };
            if new_visit {
                if ts.activations == 0 {
                    ts.activations = t.visits_7d.max(1);
                    ts.last_active = last_act;
                    ts.last_active_clock = active_clk;
                    ts.hours[hour_of(last_act)] += 1;
                } else if last_act >= ts.last_active.saturating_add(MIN_GAP_SECS) {
                    let wall_gap = last_act - ts.last_active;
                    let gap = if active_clk > ts.last_active_clock {
                        (active_clk - ts.last_active_clock)
                            .min(wall_gap)
                            .max(MIN_GAP_SECS)
                    } else {
                        wall_gap
                    };
                    ts.push_gap(gap);
                    let inc = t.visits_7d.saturating_sub(ts.last_visits_7d).max(1);
                    ts.activations += inc;
                    ts.last_active = last_act;
                    ts.last_active_clock = active_clk;
                    ts.hours[hour_of(last_act)] += 1;
                } else {
                    let inc = t.visits_7d.saturating_sub(ts.last_visits_7d);
                    ts.activations += inc;
                    if last_act > ts.last_active {
                        ts.last_active = last_act;
                        ts.last_active_clock = active_clk;
                    }
                }
                ts.last_visits_7d = t.visits_7d;
                if history.global_first_seen == 0 || last_act < history.global_first_seen {
                    history.global_first_seen = last_act;
                }
                if last_act > history.global_last_seen {
                    history.global_hours[hour_of(last_act)] += 1;
                    history.global_last_seen = last_act;
                }
            }
        }
    }

    pub fn decide(&self, snap: &Snapshot, history: &mut History) -> Vec<Action> {
        let now = snap.now_secs;
        let sys = &snap.system;
        let heavy = sys.mem_load_pct >= self.heavy_pressure_pct;
        let a = self.aggr();

        self.update_observations(snap, history);

        let min_inactive_idle = snap
            .tabs
            .iter()
            .filter(|t| !t.is_active)
            .map(|t| t.idle_secs)
            .min();
        let tod = history.global_tod_factor(now, min_inactive_idle);

        let shadow_c = self.discard_shadow_price(sys);
        let mem_mult = self.mem_discard_mult(sys);
        let min_discard_idle = if heavy {
            15
        } else {
            (240.0 * (1.0 - a) / mem_mult).clamp(15.0, 240.0) as u64
        };
        let max_protect_secs =
            (2400.0 * (1.0 - a) * (1.0 - a)).max(self.min_state_secs as f32) as u64;

        let mut actions = Vec::new();
        let mut candidates: Vec<(f32, &TabSignals, SleepState)> = Vec::new();

        for t in &snap.tabs {
            let (since, protect_until) = {
                let is_live_wake = history.tabs.get(&t.id).is_some_and(|m| {
                    m.state == SleepState::Discarded
                        && t.state == SleepState::Live
                        && now >= m.since.saturating_add(self.min_state_secs)
                });
                let tab_gap = if is_live_wake {
                    history
                        .tab_return_gap(&t.id)
                        .or_else(|| history.return_gap(&t.host))
                        .or(t.avg_return_gap_secs)
                        .unwrap_or(0)
                } else {
                    0
                };
                let memo = if let Some(m) = history.tabs.get_mut(&t.id) {
                    m
                } else {
                    history.tabs.entry(t.id.clone()).or_insert(TabMemo {
                        state: t.state,
                        since: 0,
                        protect_until: 0,
                        was_active: t.is_active,
                        last_prewarm_hour: None,
                        last_seen_tick: now,
                    })
                };
                memo.last_seen_tick = now;
                memo.was_active = t.is_active;
                if memo.state != t.state && now >= memo.since.saturating_add(self.min_state_secs) {
                    if t.state == SleepState::Live && memo.state == SleepState::Discarded {
                        let dur = tab_gap.min(max_protect_secs);
                        memo.protect_until = now.saturating_add(dur);
                    }
                    memo.state = t.state;
                    memo.since = now;
                }
                if exempt(t) {
                    if t.state != SleepState::Live {
                        actions.push(Action::Wake(t.id.clone()));
                        memo.state = SleepState::Live;
                        memo.since = now;
                    }
                    continue;
                }
                (memo.since, memo.protect_until)
            };
            if t.state == SleepState::Discarded || now < since.saturating_add(self.min_state_secs) {
                continue;
            }

            let protected = now < protect_until && !heavy;
            let pin_protected = (t.pinned || t.essential) && !heavy;
            let wants_discard = if !protected && !pin_protected && t.idle_secs >= min_discard_idle {
                let need_hcount = t.visits_7d == 0
                    && t.avg_return_gap_secs.is_none()
                    && history
                        .tab_stats
                        .get(&t.id)
                        .is_none_or(|ts| ts.gaps.is_empty());
                let hcount = if need_hcount {
                    snap.tabs.iter().filter(|o| o.host == t.host).count()
                } else {
                    1
                };
                let keep_val = self.keep_value_per_gb_hr(t, history, hcount, tod);
                if keep_val < shadow_c {
                    Some(keep_val)
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(keep_val) = wants_discard {
                let priority = shadow_c / keep_val.max(1e-5);
                candidates.push((priority, t, SleepState::Discarded));
            } else {
                let target = self.cpu_tier(t, sys);
                if target > t.state {
                    candidates.push((1.0 + t.cpu_pct, t, target));
                }
            }
        }
        history.tabs.retain(|_, m| m.last_seen_tick == now);

        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut budget = if sys.mem_load_pct >= self.unlimited_discard_pct {
            usize::MAX
        } else {
            snap.tabs.len() / 3
        };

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

        let prewarm_cap = self.prewarm_max_mem_pct.min(75);
        if !sys.battery_saver && sys.mem_load_pct <= prewarm_cap {
            let active_host = snap
                .tabs
                .iter()
                .find(|t| t.is_active)
                .map(|t| t.host.as_str());
            let cur_abs_hour = now / 3600;
            let cur_hour = hour_of(now);
            let next_hour = (cur_hour + 1) % 24;
            let min_in_hour = (now % 3600) / 60;
            let days = history.days_observed(now);
            let user_present =
                history.global_last_seen > 0 && now.saturating_sub(history.global_last_seen) <= 300;
            let prewarm_margin = if sys.on_battery { 2.2 } else { 1.6 };

            let mut prewarm_cands: Vec<(f32, &TabSignals)> = Vec::new();
            for t in &snap.tabs {
                if t.state != SleepState::Discarded {
                    continue;
                }
                let Some(m) = history.tabs.get(&t.id) else {
                    continue;
                };
                if m.state != SleepState::Discarded
                    || now < m.since.saturating_add(self.min_state_secs)
                {
                    continue;
                }
                if m.last_prewarm_hour == Some(cur_abs_hour) {
                    continue;
                }
                let mut score = 0.0f32;

                if user_present && tod >= 0.5 && t.idle_secs >= 3600 && a <= 0.85 {
                    if let Some(ts) = history.tab_stats.get(&t.id) {
                        if ts.gaps.len() >= 2 {
                            let s = ts.summary();
                            let p_soon = s.prob_within(0.0, 2400.0);
                            let fresh_val =
                                s.gittins_per_hr(0.0) * tod * 0.85 / self.ram_cost_gb(t);
                            let p_req = if sys.on_battery { 0.78 } else { 0.65 };
                            if s.w_long < 0.08
                                && p_soon >= p_req
                                && fresh_val >= shadow_c * prewarm_margin
                            {
                                score = score.max(fresh_val / shadow_c.max(1e-3));
                            }
                        }
                    }
                }

                if a <= 0.65 && days >= 2.0 && t.idle_secs >= 7200 {
                    if let Some(ts) = history.tab_stats.get(&t.id) {
                        let total_h: u32 = ts.hours.iter().sum();
                        if total_h >= 4 {
                            let hits_cur = ts.hours[cur_hour];
                            let hits_next = if min_in_hour >= 45 {
                                ts.hours[next_hour]
                            } else {
                                0
                            };
                            let hits = hits_cur.max(hits_next);
                            let share = hits as f32 / total_h as f32;
                            let prob = hits as f32 / days;
                            let req_prob = if sys.on_battery { 0.65 } else { 0.45 };
                            if hits >= 2 && share >= self.prewarm_min_share && prob >= req_prob {
                                score = score.max(prob * 2.0);
                            }
                        }
                    }
                }

                if a <= 0.70 && !sys.on_battery {
                    let share =
                        history.prewarm_share(&t.host, active_host, now, self.prewarm_min_hits);
                    if share >= self.prewarm_min_share
                        && snap.tabs.iter().filter(|o| o.host == t.host).count() <= 1
                    {
                        score = score.max(share);
                    }
                }

                if score > 0.0 {
                    prewarm_cands.push((score, t));
                }
            }

            prewarm_cands.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, t) in prewarm_cands.into_iter().take(2) {
                actions.push(Action::Wake(t.id.clone()));
                if let Some(m) = history.tabs.get_mut(&t.id) {
                    m.state = SleepState::Live;
                    m.since = now;
                    m.protect_until = now.saturating_add(self.prewarm_hold_secs);
                    m.last_prewarm_hour = Some(cur_abs_hour);
                }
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
        System {
            on_battery: false,
            battery_saver: false,
            battery_pct: None,
            mem_load_pct: mem,
            avail_phys_bytes: 4 << 30,
            total_phys_bytes: 16 << 30,
        }
    }

    fn snap(now: u64, system: System, mut tabs: Vec<TabSignals>) -> Snapshot {
        tabs.push(tab("filler1", 0));
        tabs.push(tab("filler2", 0));
        Snapshot {
            now_secs: now,
            system,
            tabs,
        }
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
        let mut t = tab("x", 30);
        t.avg_return_gap_secs = Some(300);
        assert!(one(t.clone(), sys(40)).is_empty());
        t.idle_secs = 150;
        assert_eq!(one(t.clone(), sys(40)), vec![Action::Throttle("x".into())]);
        t.idle_secs = 400;
        assert_eq!(one(t.clone(), sys(40)), vec![Action::Freeze("x".into())]);
        let mut cold = tab("y", 10_000);
        cold.private_bytes = 300_000_000;
        assert_eq!(one(cold, sys(40)), vec![Action::Discard("y".into())]);
    }

    #[test]
    fn never_moves_to_a_shallower_state() {
        let mut t = tab("x", 150);
        t.avg_return_gap_secs = Some(300);
        t.state = SleepState::Frozen;
        assert!(one(t, sys(40)).is_empty());
    }

    #[test]
    fn high_cost_low_probability_tabs_go_first() {
        let mut costly = tab("costly", 10_000);
        costly.private_bytes = 900_000_000;
        let mut loved = tab("loved", 10_000);
        loved.visits_7d = 50;
        loved.avg_return_gap_secs = Some(600);
        let s = snap(100_000, sys(40), vec![loved, costly]);
        assert_eq!(
            run(&s),
            vec![
                Action::Discard("costly".into()),
                Action::Freeze("loved".into())
            ]
        );
        let p = Policy::default();
        let h = History::default();
        assert!(p.revisit_probability(&s.tabs[0], &h) > p.revisit_probability(&s.tabs[1], &h));
    }

    #[test]
    fn memory_pressure_tightens_thresholds() {
        let mut t = tab("x", 80);
        t.avg_return_gap_secs = Some(300);
        assert!(one(t.clone(), sys(40)).is_empty());
        assert_eq!(one(t.clone(), sys(75)), vec![Action::Throttle("x".into())]);
        t.idle_secs = 150;
        assert_eq!(one(t, sys(88)), vec![Action::Freeze("x".into())]);
    }

    #[test]
    fn battery_and_saver_tighten_thresholds() {
        let mut bat = sys(40);
        bat.on_battery = true;
        let mut saver = bat.clone();
        saver.battery_saver = true;
        let mut t = tab("x", 80);
        t.avg_return_gap_secs = Some(300);
        assert!(one(t.clone(), sys(40)).is_empty());
        assert_eq!(one(t.clone(), bat), vec![Action::Throttle("x".into())]);
        t.idle_secs = 100;
        assert_eq!(one(t.clone(), sys(40)), vec![Action::Throttle("x".into())]);
        assert_eq!(one(t, saver), vec![Action::Freeze("x".into())]);
    }

    #[test]
    fn inactive_workspace_sleeps_sooner() {
        let mut t = tab("x", 80);
        t.avg_return_gap_secs = Some(300);
        assert!(one(t.clone(), sys(40)).is_empty());
        t.workspace_active = false;
        assert_eq!(one(t, sys(40)), vec![Action::Throttle("x".into())]);
    }

    #[test]
    fn pinned_and_essential_get_bonus_but_discard_under_heavy_pressure() {
        for pin in [
            |t: &mut TabSignals| t.pinned = true,
            |t: &mut TabSignals| t.essential = true,
        ] {
            let mut t = tab("x", 100);
            t.avg_return_gap_secs = Some(300);
            pin(&mut t);
            assert!(one(t.clone(), sys(40)).is_empty());
            t.idle_secs = 1_000_000;
            t.avg_return_gap_secs = None;
            assert_eq!(one(t.clone(), sys(50)), vec![Action::Freeze("x".into())]);
            assert_eq!(one(t, sys(95)), vec![Action::Discard("x".into())]);
        }
    }

    #[test]
    fn user_woken_tab_forbids_discard_but_allows_freeze() {
        let p = Policy::default();
        let mut h = History::default();
        for i in 1..=4 {
            h.record_activation("x.com", i * 7200);
        }
        let mut t = tab("x", 50_000);
        t.private_bytes = 400_000_000;
        t.state = SleepState::Discarded;
        assert!(p
            .decide(&snap(100_000, sys(40), vec![t.clone()]), &mut h)
            .is_empty());
        t.state = SleepState::Live;
        assert!(p
            .decide(&snap(100_100, sys(40), vec![t.clone()]), &mut h)
            .is_empty());
        assert_eq!(
            p.decide(&snap(100_200, sys(40), vec![t.clone()]), &mut h),
            vec![Action::Freeze("x".into())]
        );
        t.state = SleepState::Frozen;
        assert!(p
            .decide(&snap(100_500, sys(40), vec![t.clone()]), &mut h)
            .is_empty());
        assert_eq!(
            p.decide(&snap(102_000, sys(40), vec![t]), &mut h),
            vec![Action::Discard("x".into())]
        );
    }

    #[test]
    fn pending_sleep_is_not_mistaken_for_user_wake() {
        let p = Policy::default();
        let mut h = History::default();
        for i in 1..=4 {
            h.record_activation("x.com", i * 7200);
        }
        let mut t = tab("x", 150);
        t.avg_return_gap_secs = Some(300);
        assert_eq!(
            p.decide(&snap(100_000, sys(40), vec![t.clone()]), &mut h),
            vec![Action::Throttle("x".into())]
        );
        assert!(p
            .decide(&snap(100_015, sys(40), vec![t.clone()]), &mut h)
            .is_empty());
        t.state = SleepState::Throttled;
        assert!(p
            .decide(&snap(100_030, sys(40), vec![t.clone()]), &mut h)
            .is_empty());
        t.idle_secs = 50_000;
        t.avg_return_gap_secs = None;
        assert_eq!(
            p.decide(&snap(100_100, sys(40), vec![t]), &mut h),
            vec![Action::Discard("x".into())]
        );
    }

    #[test]
    fn heavy_pressure_overrides_wake_protection() {
        let p = Policy::default();
        let mut h = History::default();
        let mut t = tab("x", 50_000);
        t.private_bytes = 500_000_000;
        t.avg_return_gap_secs = Some(86_400);
        t.state = SleepState::Discarded;
        p.decide(&snap(100_000, sys(40), vec![t.clone()]), &mut h);
        t.state = SleepState::Live;
        assert!(p
            .decide(&snap(100_100, sys(40), vec![t.clone()]), &mut h)
            .is_empty());
        assert_eq!(
            p.decide(&snap(100_200, sys(40), vec![t.clone()]), &mut h),
            vec![Action::Freeze("x".into())]
        );
        t.state = SleepState::Frozen;
        assert_eq!(
            p.decide(&snap(100_300, sys(95), vec![t]), &mut h),
            vec![Action::Discard("x".into())]
        );
    }

    #[test]
    fn no_flapping_within_sixty_seconds() {
        let p = Policy::default();
        let mut h = History::default();
        let mut t = tab("x", 150);
        t.avg_return_gap_secs = Some(300);
        assert_eq!(
            p.decide(&snap(1000, sys(40), vec![t.clone()]), &mut h),
            vec![Action::Throttle("x".into())]
        );
        t.state = SleepState::Throttled;
        t.idle_secs = 10_000;
        t.avg_return_gap_secs = None;
        assert!(p
            .decide(&snap(1059, sys(40), vec![t.clone()]), &mut h)
            .is_empty());
        assert_eq!(
            p.decide(&snap(1060, sys(40), vec![t]), &mut h),
            vec![Action::Discard("x".into())]
        );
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
    fn prewarm_respects_battery_saver_and_mem_cap() {
        let p = Policy::default();
        assert_eq!(
            p.decide(&prewarm_snap(sys(70)), &mut prewarm_history()),
            vec![Action::Wake("news".into())]
        );
        let mut saver = sys(50);
        saver.on_battery = true;
        saver.battery_saver = true;
        assert!(p
            .decide(&prewarm_snap(saver), &mut prewarm_history())
            .is_empty());
        assert!(p
            .decide(&prewarm_snap(sys(76)), &mut prewarm_history())
            .is_empty());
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
        let s = |mem| Snapshot {
            now_secs: 200_000,
            system: sys(mem),
            tabs: tabs.clone(),
        };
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
        let past = p.revisit_probability(&tab("x", 10_000), &h);
        assert!(near > 0.6 && past < 0.1, "near={near} past={past}");
    }

    #[test]
    fn corrupt_history_values_do_not_overflow() {
        let max = u64::MAX;
        let mut h: History = serde_json::from_str(&format!(
            r#"{{"hosts":{{"x.com":{{"last_seen":{max},"gaps":[{max},{max},{max}]}}}}}}"#
        ))
        .unwrap();
        h.record_activation("x.com", 1000);
        h.record_tab_activation("x", "x.com", 1000);
        let mut t = tab("x", 50_000);
        t.state = SleepState::Frozen;
        t.avg_return_gap_secs = Some(max);
        let p = Policy::default();
        p.decide(&snap(200_000, sys(40), vec![t.clone()]), &mut h);
        t.state = SleepState::Live;
        p.decide(&snap(200_100, sys(40), vec![t.clone()]), &mut h);
        p.decide(&snap(300_000, sys(40), vec![t]), &mut h);
    }

    #[test]
    fn serde_round_trip_and_partial_policy() {
        let mut h = prewarm_history();
        h.tabs.insert(
            "t".into(),
            TabMemo {
                state: SleepState::Frozen,
                since: 1,
                protect_until: 2,
                was_active: false,
                last_prewarm_hour: None,
                last_seen_tick: 0,
            },
        );
        let back: History = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(back.hosts, h.hosts);
        assert!(back.tabs.is_empty());
        let p: Policy = serde_json::from_str(r#"{"pinned_bonus": 3.0}"#).unwrap();
        assert_eq!(p.pinned_bonus, 3.0);
        assert_eq!(p.aggressiveness, 0.5);
        assert_eq!(p.discard_after_secs, Policy::default().discard_after_secs);
        assert_eq!(
            serde_json::to_string(&SleepState::Throttled).unwrap(),
            "\"throttled\""
        );
    }

    #[test]
    fn per_tab_learning_isolates_shared_hosts() {
        let p = Policy::default();
        let mut h = History::default();
        for i in 1..=6u64 {
            h.record_tab_activation("hot", "docs.google.com", i * 600);
        }
        h.record_tab_activation("cold", "docs.google.com", 600);
        let mut hot = tab("hot", 500);
        hot.host = "docs.google.com".into();
        hot.visits_7d = 6;
        let mut cold = tab("cold", 500);
        cold.host = "docs.google.com".into();
        cold.visits_7d = 1;
        assert!(p.revisit_probability(&hot, &h) > p.revisit_probability(&cold, &h) * 2.0);
    }

    #[test]
    fn aggressiveness_monotonically_raises_shadow_price() {
        let s = sys(50);
        let mut prev = 0.0;
        for step in 1..=9 {
            let p = Policy {
                aggressiveness: step as f32 / 10.0,
                ..Policy::default()
            };
            let c = p.discard_shadow_price(&s);
            assert!(c > prev);
            prev = c;
        }
    }

    #[test]
    fn learned_sleep_hours_lower_keep_value() {
        let mut h = History::default();
        for day in 0..3u64 {
            for hour in 8..24u64 {
                for slot in 0..3u64 {
                    h.record_activation("chat.com", day * 86_400 + hour * 3600 + slot * 600);
                }
            }
        }
        let day_t = 3 * 86_400 + 14 * 3600;
        let night_t = 3 * 86_400 + 3 * 3600;
        let awake_tod = h.global_tod_factor(day_t, Some(60));
        let sleep_tod = h.global_tod_factor(night_t, Some(60));
        assert!(
            awake_tod > 0.5 && sleep_tod < 0.05,
            "awake={awake_tod} sleep={sleep_tod}"
        );
    }

    #[test]
    fn per_tab_gap_prewarms_fast_tab_when_user_returns() {
        let p = Policy::default();
        let mut h = History::default();
        let base = 10 * 86_400 + 9 * 3600;
        for i in 0..6u64 {
            h.record_tab_activation("chat", "chat.com", base + i * 400);
        }
        let wake_t = base + 86_400;
        h.record_activation("other.com", wake_t);
        let mut chat = tab("chat", 28_800);
        chat.state = SleepState::Discarded;
        chat.private_bytes = 250_000_000;
        chat.visits_7d = 6;
        let mut active = tab("other", 0);
        active.is_active = true;
        let s = snap(wake_t + 120, sys(60), vec![chat, active]);
        assert_eq!(p.decide(&s, &mut h), vec![Action::Wake("chat".into())]);
    }
}
