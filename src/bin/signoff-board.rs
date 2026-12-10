#[cfg(target_os = "macos")]
#[path = "../desktop/mod.rs"]
mod desktop;

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    desktop::run()
}

#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    eprintln!("The Signoff Board desktop application requires macOS.");
    std::process::ExitCode::FAILURE
}
