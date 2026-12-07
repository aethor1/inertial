#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::ModsWatcher;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::ModsWatcher;
