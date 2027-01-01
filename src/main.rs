#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod config;
pub mod core;
pub mod everything;
pub mod indexer;
pub mod platform;
pub mod plugins;
pub mod ui;

fn main() {
    let paths = config::AppPaths::resolve();
    let cfg = config::AppConfig::load_or_create(&paths);
    let _ = (paths, cfg);
}
