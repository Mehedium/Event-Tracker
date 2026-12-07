use std::env;

fn main() {
    println!("cargo:rerun-if-env-changed=PMCET_REPO");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");

    let repo = env::var("PMCET_REPO").unwrap_or_else(|_| "Mehedium/Event-Tracker".into());
    println!("cargo:rustc-env=PMCET_REPO_SLUG={repo}");

    // Exe icon, version info and manifest (per-monitor DPI, common controls v6, segment heap).
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "PMCET")
            .set("FileDescription", "Event Tracker")
            .set("LegalCopyright", "MIT License")
            .set("OriginalFilename", "EventTracker.exe")
            .set_manifest_file("assets/app.manifest");
        if let Err(e) = res.compile() {
            println!("cargo:warning=couldn't embed the Windows resources: {e}");
        }
    }
}
