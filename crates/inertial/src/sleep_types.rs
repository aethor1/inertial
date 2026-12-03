use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SleepState {
    #[default]
    Live,
    Throttled,
    Frozen,
    Discarded,
}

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

pub struct System {
    pub on_battery: bool,
    pub battery_saver: bool,
    pub battery_pct: Option<u8>,
    pub mem_load_pct: u8,
    pub avail_phys_bytes: u64,
    pub total_phys_bytes: u64,
}

pub struct Snapshot {
    pub now_secs: u64,
    pub system: System,
    pub tabs: Vec<TabSignals>,
}

pub enum Action {
    Throttle(String),
    Freeze(String),
    Discard(String),
    Wake(String),
}
