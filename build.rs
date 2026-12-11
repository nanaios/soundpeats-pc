//! Embeds the icon and the version information (shown in the file's properties and in Task
//! Manager) into soundpeats-pc.exe.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let var = |k: &str| env::var(k).unwrap();
    let icon = PathBuf::from(var("CARGO_MANIFEST_DIR")).join("assets").join("app.ico");
    // Missing only while it is being created for the first time (see src/gui/app_icon.rs).
    let icon = if icon.exists() {
        format!("1 ICON \"{}\"", icon.to_string_lossy().replace('\\', "/"))
    } else {
        println!("cargo:warning=assets/app.ico is missing; the exe gets no icon");
        String::new()
    };
    let version = var("CARGO_PKG_VERSION");
    let numbers = format!("{},{},{},0", var("CARGO_PKG_VERSION_MAJOR"), var("CARGO_PKG_VERSION_MINOR"), var("CARGO_PKG_VERSION_PATCH"));
    let rc = format!(
        r#"{icon}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "nanaios"
      VALUE "FileDescription", "soundpeats-pc"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "soundpeats-pc"
      VALUE "LegalCopyright", "Copyright (c) 2026 nanaios. MIT License. Not affiliated with SOUNDPEATS."
      VALUE "OriginalFilename", "soundpeats-pc.exe"
      VALUE "ProductName", "soundpeats-pc"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    let path = PathBuf::from(var("OUT_DIR")).join("app.rc");
    std::fs::write(&path, rc).unwrap();
    embed_resource::compile_for(&path, ["soundpeats-pc"], embed_resource::NONE).manifest_optional().unwrap();
}
