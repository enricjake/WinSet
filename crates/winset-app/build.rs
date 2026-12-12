//! Embed the Windows icon + version info into WinSet.exe.
//! No-op on non-Windows builds (resource compilation is Windows-only).

#[cfg(windows)]
fn main() {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.1".into());
    let mut nums = version.split(['.', '-']);
    let major: u16 = nums.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor: u16 = nums.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch: u16 = nums.next().and_then(|s| s.parse().ok()).unwrap_or(0);

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("../../docs/icon.ico");
    resource.set("FileDescription", "WinSet — Windows Configuration Toolkit");
    resource.set("ProductName", "WinSet");
    resource.set("FileVersion", &version);
    resource.set("ProductVersion", &version);
    resource.set_version_info(
        winresource::VersionInfo::VIFileVersion(major, minor, patch, 0),
        winresource::VersionInfo::VIProductVersion(major, minor, patch, 0),
    );
    if let Err(e) = resource.compile() {
        println!("cargo:warning=winresource failed: {e}");
    }
    println!("cargo:rerun-if-changed=../../docs/icon.ico");
}

#[cfg(not(windows))]
fn main() {}
