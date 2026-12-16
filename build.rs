fn main() {
    #[cfg(any(feature = "desktop", feature = "mcp"))]
    {
        for board in ["frontend/dist/board.html", "frontend/dist/mermaid.min.js"] {
            println!("cargo:rerun-if-changed={board}");
            assert!(
                std::path::Path::new(board).is_file(),
                "Build the board UI with npm --prefix frontend ci and npm --prefix frontend run build."
            );
        }
    }
    #[cfg(feature = "desktop")]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            println!("cargo:rerun-if-changed=src/mac_notifications.m");
            cc::Build::new()
                .file("src/mac_notifications.m")
                .flag("-fobjc-arc")
                .flag("-fblocks")
                .compile("signoff_notifications");
            println!("cargo:rustc-link-lib=framework=UserNotifications");
            println!("cargo:rustc-link-lib=framework=Foundation");
        }
        tauri_build::build();
    }
}
