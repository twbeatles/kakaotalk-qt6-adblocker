//! Windows 리소스: asInvoker 매니페스트 + 버전 정보 (참조 저장소 이식).
//!
//! 원본: `kakaotalk-pc-adblock-py`
//! (`rust/crates/kakao-app/build.rs`, 커밋 `87e697f`, MIT)
//! 변경점: 제품명·파일명 독립명. 아이콘이 없어도 빌드되도록 관대하게 처리
//! (원본은 아이콘 누락 시 panic).

fn main() {
    embed_reflow_helper();
    embed_updater();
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

fn embed_reflow_helper() {
    println!("cargo:rerun-if-env-changed=QT6_REFLOW_HELPER_PATH");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let helper = std::env::var_os("QT6_REFLOW_HELPER_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target/reflow-helper/qt6-reflow.exe"));
    println!("cargo:rerun-if-changed={}", helper.display());
    let destination =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("reflow_payload.rs");
    let source = if helper.is_file() {
        let helper = helper.canonicalize().expect("reflow helper path");
        format!(
            "pub const HELPER_BYTES: &[u8] = include_bytes!({:?});\n",
            helper.to_str().expect("helper path UTF-8")
        )
    } else {
        if std::env::var("PROFILE").unwrap_or_default() == "release"
            && std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows"
        {
            panic!("build the bundled runtime first: scripts/build_native_reflow.ps1");
        }
        "pub const HELPER_BYTES: &[u8] = &[];\n".to_string()
    };
    std::fs::write(destination, source).expect("write reflow payload include");
}

/// 업데이트 헬퍼(`qt6-updater.exe`) 내장: 옆 폴더 사본이 지워졌을 때의
/// 폴백 사본이다. 서명된 설치본의 일부이므로 매니페스트 해시로 무결성이
/// 보장된다 (별도 서명 불필요).
///
/// 빌드 순서 의존성: `qt6-updater`를 먼저 빌드해야 내장된다
/// (릴리스 절차·CI는 updater-first 순서로 고정). 아직 없으면 빈 바이트를
/// 넣고 폴백을 비활성화한다 — 다음 빌드 때 파일이 생기면
/// `rerun-if-changed`로 다시 임베드된다.
fn embed_updater() {
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".into());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let helper = root.join("target").join(profile).join("qt6-updater.exe");
    println!("cargo:rerun-if-changed={}", helper.display());
    let destination =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("updater_payload.rs");
    // 병렬 빌드 중 덮어쓰기이면 해시가 깨질 수 있으므로 최소 크기만 확인한다.
    // 실제 호환성은 실행 전 프로토콜 프로브가 보증한다.
    let source = match helper.metadata() {
        Ok(meta) if meta.is_file() && meta.len() >= 1024 => {
            let helper = helper.canonicalize().expect("updater path");
            format!(
                "pub const UPDATER_BYTES: &[u8] = include_bytes!({:?});\n",
                helper.to_str().expect("updater path must be valid UTF-8")
            )
        }
        _ => {
            if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
                println!(
                    "cargo:warning=qt6-updater.exe not staged yet; embedded updater fallback disabled"
                );
            }
            "pub const UPDATER_BYTES: &[u8] = &[];\n".to_string()
        }
    };
    std::fs::write(destination, source).expect("write updater payload include");
}
