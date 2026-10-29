//! Authenticode 서명 유효성 확인 (Windows 전용).
//!
//! 실행 파일에 첨부된 서명이 OS 신뢰 체인으로 검증되는지만 확인한다.
//! 서명자 지문 대조는 수행하지 않는다 — 신뢰 판단은 해시 핀(`SHA-256`)과
//! 이 유효성 검사의 조합으로 내린다. 지문 추출은 별도 PKCS#7 파싱이
//! 필요하므로, 프로파일의 `signer_thumbprint`는 예약·문서용으로 유지한다.

#![cfg(windows)]

/// 파일의 내장 서명이 신뢰 체인으로 유효한지.
///
/// 네트워크 회수 검사는 수행하지 않는다 (`WTD_REVOKE_NONE`): 오프라인
/// 환경에서도 동작해야 하며, 해지 상태 검사는 OS·백신에 위임한다.
/// 서명 없음·변조·신뢰 불가 체인은 모두 `false`다.
pub fn embedded_signature_is_valid(exe_path: &str) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Security::WinTrust::*;
    use windows::core::PCWSTR;

    let wide: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let verified = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
        )
    } == 0;
    // 상태 핸들 정리 (캐시 없음, 무조건 CLOSE).
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
        );
    }
    verified
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_binary_signature_is_valid() {
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let path = format!("{windir}\\System32\\kernel32.dll");
        assert!(embedded_signature_is_valid(&path), "{path}");
    }

    #[test]
    fn unsigned_or_missing_file_is_rejected() {
        let dir = std::env::temp_dir().join(format!("qt6adb-sig-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("unsigned.exe");
        std::fs::write(&path, b"MZ-not-signed").unwrap();
        assert!(!embedded_signature_is_valid(path.to_str().unwrap()));
        assert!(!embedded_signature_is_valid(
            dir.join("no-such-file.exe").to_str().unwrap()
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
