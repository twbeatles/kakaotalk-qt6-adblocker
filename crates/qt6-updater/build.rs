//! Windows 리소스: asInvoker 매니페스트 + 버전 정보 (참조 저장소 이식).
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-updater/build.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 제품명·파일명 독립명. 아이콘은 있을 때만 포함(없어도 빌드).

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>"#;

    println!("cargo:rerun-if-changed=../../packaging/app_icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_manifest(manifest);
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("packaging")
        .join("app_icon.ico");
    if icon.is_file() {
        res.set_icon(icon.to_str().expect("icon path must be valid UTF-8"));
    }
    res.set("ProductName", "KakaoTalk Qt6 AdBlocker Updater");
    res.set(
        "ProductVersion",
        &format!("{}.0", env!("CARGO_PKG_VERSION")),
    );
    res.set(
        "FileDescription",
        "Self-update helper for kakaotalk-qt6-adblocker",
    );
    res.set("CompanyName", "twbeatles");
    res.set("InternalName", "qt6-updater");
    res.set("OriginalFilename", "qt6-updater.exe");
    res.set("LegalCopyright", "Copyright (c) 2026 twbeatles");
    res.compile()
        .unwrap_or_else(|err| panic!("failed to compile updater resources: {err}"));
}
