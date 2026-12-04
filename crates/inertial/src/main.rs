#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod agent_scripts;
mod extensions;
mod launch;
mod model;
mod native_chrome;
mod pages;
mod platform;
mod resources;
mod runtime;
mod scheme;
mod sleep_hooks;
mod watchers;

fn main() {
    if let Err(error) = runtime::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
