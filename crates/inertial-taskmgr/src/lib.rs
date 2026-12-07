#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProcSample {
    pub pid: u32,
    pub cpu_pct: f32,
    pub working_set: u64,
    pub private_bytes: u64,
    pub gpu_dedicated: u64,
    pub gpu_shared: u64,
    pub gpu_engine_pct: f32,
    pub io_read_bps: u64,
    pub io_write_bps: u64,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemSample {
    pub on_battery: bool,
    pub battery_saver: bool,
    pub battery_pct: Option<u8>,
    pub mem_load_pct: u8,
    pub avail_phys_bytes: u64,
    pub total_phys_bytes: u64,
}

pub fn kind_of(cmdline: &str) -> &'static str {
    let ty = cmdline
        .split_whitespace()
        .find_map(|a| a.trim_matches('"').strip_prefix("--type="));
    match ty {
        None => "browser",
        Some("gpu-process") => "gpu",
        Some("renderer") if cmdline.contains("--extension-process") => "extension",
        Some("renderer") => "tab",
        Some("utility") if cmdline.contains("network.mojom.NetworkService") => "network",
        Some(_) => "utility",
    }
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::Sampler;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::Sampler;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_from_type_flag() {
        assert_eq!(kind_of(r#""C:\Inertial\inertial.exe" --flag"#), "browser");
        assert_eq!(kind_of("inertial.exe --type=gpu-process --foo"), "gpu");
        assert_eq!(
            kind_of("inertial.exe --type=renderer --renderer-client-id=4"),
            "tab"
        );
        assert_eq!(
            kind_of("inertial.exe --type=renderer --extension-process"),
            "extension"
        );
        assert_eq!(
            kind_of("inertial.exe --type=utility --utility-sub-type=network.mojom.NetworkService"),
            "network"
        );
        assert_eq!(
            kind_of("inertial.exe --type=utility --utility-sub-type=storage.mojom.StorageService"),
            "utility"
        );
        assert_eq!(kind_of("inertial.exe --type=crashpad-handler"), "utility");
    }
}
