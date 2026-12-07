pub use inertial_cli::data_dir;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
