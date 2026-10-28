//! Windows 리소스: asInvoker 매니페스트 + 버전 정보 (참조 저장소 이식).
//!
//! 원본: `D:\twbeatles-repos\kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-app/build.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 제품명·파일명 독립명. 아이콘이 없어도 빌드되도록 관대하게 처리
//! (원본은 아이콘 누락 시 panic).

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let version = env!("CARGO_PKG_VERSION");
    let mut parts = version.split('.');
    let major: u64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let minor: u64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch: u64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let packed = (major << 48) | (minor << 32) | (patch << 16);
    let version_quad = format!("{version}.0");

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
    res.set("ProductName", "KakaoTalk Qt6 AdBlocker");
    res.set("FileDescription", "KakaoTalk Qt6 AdBlocker");
    res.set("CompanyName", "twbeatles");
    res.set("InternalName", "kakaotalk-qt6-adblocker");
    res.set("OriginalFilename", "kakaotalk-qt6-adblocker.exe");
    res.set("LegalCopyright", "Copyright (c) 2026 twbeatles");
    res.set("FileVersion", &version_quad);
    res.set("ProductVersion", &version_quad);
    res.set_version_info(winresource::VersionInfo::FILEVERSION, packed);
    res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
    res.compile()
        .unwrap_or_else(|err| panic!("failed to embed Windows resources: {err}"));
}
