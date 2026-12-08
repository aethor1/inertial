use std::fs;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "macos")]
use self::macos as host;
#[cfg(target_os = "macos")]
pub use self::macos::{start, AgentServer};
#[cfg(windows)]
use self::windows as host;
#[cfg(windows)]
pub use self::windows::{read_guard, start, AgentServer};

pub struct Credentials {
    config: inertial_cli::Config,
    token: String,
}

impl Credentials {
    pub fn new() -> Result<Self, String> {
        Self::with_config(inertial_cli::Config::from_env()?)
    }

    pub fn remove(self) {
        if fs::read_to_string(&self.config.token_file).is_ok_and(|t| t.trim() == self.token) {
            let _ = fs::remove_file(&self.config.token_file);
        }
    }

    pub fn pipe_name(&self) -> &str {
        &self.config.pipe
    }

    fn with_config(config: inertial_cli::Config) -> Result<Self, String> {
        let mut bytes = [0u8; 32];
        if !host::fill_random(&mut bytes) {
            return Err("Could not generate agent token".into());
        }
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        if let Some(parent) = config.token_file.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&config.token_file, &token).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&config.token_file, fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
        Ok(Self { config, token })
    }
}

fn authorized(received: &str, expected: &str) -> bool {
    let mut difference = received.len() ^ expected.len();
    for (index, byte) in expected.bytes().enumerate() {
        difference |= (received.as_bytes().get(index).copied().unwrap_or(0) ^ byte) as usize;
    }
    difference == 0
}
