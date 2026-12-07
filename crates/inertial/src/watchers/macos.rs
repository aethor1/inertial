use std::path::Path;

pub struct ModsWatcher;

impl ModsWatcher {
    // shortcut: mods load at startup but do not hot-reload on macOS, watch the folder with kqueue in M3
    pub fn start(
        _path: &Path,
        _callback: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Ok(Self)
    }
}
