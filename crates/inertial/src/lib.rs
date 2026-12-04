mod agent;
mod agent_scripts;
mod extensions;
mod launch;
mod model;
mod pages;
mod platform;
mod resources;
mod runtime;
mod scheme;
mod sleep_hooks;
mod watchers;

use std::ffi::c_void;

pub fn run() -> Result<(), String> {
    runtime::run(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn RunWinMain(
    _instance: *mut c_void,
    _command_line: *mut u16,
    _show: i32,
    sandbox_info: *mut c_void,
    _version_info: *mut c_void,
) -> i32 {
    match runtime::run(sandbox_info) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}
