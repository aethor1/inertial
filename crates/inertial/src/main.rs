#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod agent_scripts;
mod model;
mod platform;
mod runtime;
mod scheme;
mod sleep_hooks;
mod sleep_types;

fn main() {
    if let Err(error) = runtime::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
