#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

#[path = "../desktop.rs"]
mod desktop;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    desktop::run()
}
