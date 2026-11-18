//! Authenticode 서명 유효성·서명자 확인 (Windows 전용).
//!
//! 실행 파일에 첨부된 서명이 OS 신뢰 체인으로 검증되는지 확인하고, 검증된
//! 체인의 리프 인증서에서 서명자 표시 이름을 읽는다. 카카오톡은 자체
//! 업데이트가 잦아 바이너리 해시 핀만으로는 업데이트마다 차단이 멈춘다:
//! 신뢰 판단은 "유효 체인 + 서명자(Kakao Corp)"로 내린다.

#![cfg(windows)]

/// 파일의 내장 서명이 신뢰 체인으로 유효한지.
///
/// 네트워크 회수 검사는 수행하지 않는다 (`WTD_REVOKE_NONE`): 오프라인
/// 환경에서도 동작해야 하며, 해지 상태 검사는 OS·백신에 위임한다.
/// 서명 없음·변조·신뢰 불가 체인은 모두 `false`다.
pub fn embedded_signature_is_valid(exe_path: &str) -> bool {
    embedded_signature_signer(exe_path).is_some()
}

/// 내장 서명이 유효할 때만 리프(서명자) 인증서의 표시 이름을 돌려준다.
/// 서명 없음·변조·신뢰 불가 체인은 `None`이다. 이름은 검증을 통과한 같은
/// 상태 핸들에서 읽으므로, 검증과 이름 읽기 사이에 파일이 바뀌어도 다른
/// 서명자의 이름을 돌려주지 않는다.
pub fn embedded_signature_signer(exe_path: &str) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Security::Cryptography::{
        CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    };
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
    let signer = if verified {
        unsafe {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            let sgnr = if provider.is_null() {
                std::ptr::null_mut()
            } else {
                WTHelperGetProvSignerFromChain(provider, 0, false, 0)
            };
            let cert = if sgnr.is_null() {
                std::ptr::null_mut()
            } else {
                WTHelperGetProvCertFromChain(sgnr, 0)
            };
            if cert.is_null() || (*cert).pCert.is_null() {
                None
            } else {
                let mut buf = [0u16; 512];
                let n = CertGetNameStringW(
                    (*cert).pCert,
                    CERT_NAME_SIMPLE_DISPLAY_TYPE,
                    0,
                    None,
                    Some(&mut buf),
                ) as usize;
                // n은 종단 NUL 포함 길이. 1이면 빈 이름.
                (n > 1).then(|| String::from_utf16_lossy(&buf[..n - 1]))
            }
        }
    } else {
        None
    };
    // 상태 핸들 정리 (캐시 없음, 무조건 CLOSE).
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
        );
    }
    signer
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
    fn system_binary_signer_is_microsoft() {
        // kernel32.dll은 카탈로그 서명이라 내장 서명이 없을 수 있다:
        // 내장 서명이 확실한 explorer.exe 대신, 유효하면 이름이 Microsoft여야 한다.
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        for name in [
            "explorer.exe",
            "System32\\notepad.exe",
            "System32\\kernel32.dll",
        ] {
            let path = format!("{windir}\\{name}");
            if let Some(signer) = embedded_signature_signer(&path) {
                assert!(signer.contains("Microsoft"), "{path}: {signer}");
                return;
            }
        }
        panic!("no embedded-signed system binary found");
    }

    #[test]
    fn unsigned_or_missing_file_is_rejected() {
        let dir = std::env::temp_dir().join(format!("qt6adb-sig-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("unsigned.exe");
        std::fs::write(&path, b"MZ-not-signed").unwrap();
        assert!(!embedded_signature_is_valid(path.to_str().unwrap()));
        assert_eq!(embedded_signature_signer(path.to_str().unwrap()), None);
        assert!(!embedded_signature_is_valid(
            dir.join("no-such-file.exe").to_str().unwrap()
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
