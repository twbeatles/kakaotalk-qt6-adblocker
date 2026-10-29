//! 오프라인 릴리스 서명 헬퍼 (예제).
//!
//! 비밀키는 리포지토리에 절대 커밋하지 않는다.
//! 기본 위치: `%USERPROFILE%\.qt6adb\update_signing.key`
//! (base64 32바이트 시드 1줄, 또는 raw 32바이트).
//!
//! ```powershell
//! # 새 키페어 발급 (공개키는 config.rs UPDATE_PUBLIC_KEY_B64에 반영)
//! cargo run -p qt6-app --example sign_update -- --generate-key
//!
//! # 페이로드 JSON으로 update.json 서명
//! cargo run -p qt6-app --example sign_update -- --key-file $env:USERPROFILE\.qt6adb\update_signing.key --payload payload.json --out update.json
//!
//! # EXE에서 직접 update.json 생성 (sha256/size 자동 계산)
//! cargo run -p qt6-app --example sign_update -- --key-file $env:USERPROFILE\.qt6adb\update_signing.key --exe target/release/kakaotalk-qt6-adblocker.exe --version 0.1.4 --tag v0.1.4 --expires-at 2027-10-28T00:00:00Z --out update.json
//! ```

use std::path::PathBuf;

use base64::Engine as _;
use ed25519_dalek::{Signer as _, SigningKey};

fn read_seed(key_file: &str) -> Result<[u8; 32], String> {
    let raw = std::fs::read(key_file).map_err(|e| format!("키 파일 읽기 실패: {e}"))?;
    let trimmed = String::from_utf8_lossy(&raw).trim().to_string();
    // 1) base64 32바이트.
    if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(trimmed.as_bytes())
        && decoded.len() == 32
    {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&decoded);
        return Ok(seed);
    }
    // 2) hex 64자.
    if trimmed.len() == 64
        && let Ok(decoded) = hex_to_bytes(&trimmed)
        && decoded.len() == 32
    {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&decoded);
        return Ok(seed);
    }
    // 3) raw 32바이트 파일.
    if raw.len() == 32 {
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&raw);
        return Ok(seed);
    }
    Err("키 형식 오류: base64 32바이트(또는 hex 64자, raw 32바이트) 1줄이어야 합니다.".into())
}

fn hex_to_bytes(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err("hex 길이 오류".into());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        let b = u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string())?;
        out.push(b);
    }
    Ok(out)
}

fn print_usage() {
    eprintln!(
        "usage:\n  sign_update --generate-key\n  sign_update --key-file <key> --public-key\n  sign_update --key-file <key> --payload <payload.json> --out <update.json>\n  sign_update --key-file <key> --exe <exe> --version <x.y.z> --tag <vX.Y.Z> [--expires-at <RFC3339-UTC>] --out <update.json>"
    );
}

/// `new_release.ps1` §2 파싱(`Substring(11)`)과 묶인 출력 계약.
/// 접두 길이를 바꾸면 스크립트의 파싱도 함께 고쳐야 한다.
fn public_key_line(seed: &[u8; 32]) -> String {
    let signing = SigningKey::from_bytes(seed);
    format!(
        "PUBLIC_B64={}",
        base64::engine::general_purpose::STANDARD.encode(signing.verifying_key().to_bytes())
    )
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--generate-key") {
        let mut seed = [0u8; 32];
        // OS 난수(getrandom 0.2). 실패 시 종료.
        if let Err(e) = getrandom::getrandom(&mut seed) {
            eprintln!("키 생성 실패: {e}");
            std::process::exit(1);
        }
        println!(
            "SECRET_B64={}",
            base64::engine::general_purpose::STANDARD.encode(seed)
        );
        println!("{}", public_key_line(&seed));
        println!("공개키를 crates/qt6-app/src/config.rs UPDATE_PUBLIC_KEY_B64에 반영하세요.");
        return;
    }
    if args.iter().any(|a| a == "--public-key") {
        let key_file = arg_value(&args, "--key-file").unwrap_or_else(|| {
            print_usage();
            std::process::exit(2);
        });
        let seed = read_seed(&key_file).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(1);
        });
        println!("{}", public_key_line(&seed));
        return;
    }

    let key_file = arg_value(&args, "--key-file");
    let out = arg_value(&args, "--out");
    let payload_path = arg_value(&args, "--payload");
    let exe = arg_value(&args, "--exe");

    let Some(key_file) = key_file else {
        print_usage();
        std::process::exit(2);
    };
    let Some(out) = out else {
        print_usage();
        std::process::exit(2);
    };

    let payload: serde_json::Value = if let Some(payload_path) = payload_path {
        let text = std::fs::read_to_string(&payload_path).unwrap_or_else(|e| {
            eprintln!("payload 읽기 실패: {e}");
            std::process::exit(1);
        });
        serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("payload JSON 오류: {e}");
            std::process::exit(1);
        })
    } else if let Some(exe) = exe {
        let version = arg_value(&args, "--version").unwrap_or_else(|| {
            print_usage();
            std::process::exit(2);
        });
        let tag = arg_value(&args, "--tag").unwrap_or_else(|| format!("v{version}"));
        let expires_at = arg_value(&args, "--expires-at");
        let bytes = std::fs::read(&exe).unwrap_or_else(|e| {
            eprintln!("exe 읽기 실패: {e}");
            std::process::exit(1);
        });
        use sha2::Digest as _;
        let digest = sha2::Sha256::digest(&bytes);
        let mut payload = serde_json::json!({
            "artifact_url": qt6_app::update::expected_artifact_url(&tag),
            "sha256": hex::encode(digest),
            "size": bytes.len() as u64,
            "tag": tag,
            "version": version,
        });
        if let Some(exp) = expires_at
            && !exp.is_empty()
        {
            payload["expires_at"] = serde_json::Value::String(exp);
        }
        payload
    } else {
        print_usage();
        std::process::exit(2);
    };

    let seed = read_seed(&key_file).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let signing = SigningKey::from_bytes(&seed);
    let canonical = qt6_app::update::canonical_payload_python(&payload).unwrap_or_else(|e| {
        eprintln!("canonical 인코딩 실패: {e}");
        std::process::exit(1);
    });
    let sig = signing.sign(&canonical);
    let doc = serde_json::json!({
        "payload": payload,
        "signature": base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
    });
    let out_path = PathBuf::from(&out);
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&out_path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap_or_else(|e| {
        eprintln!("출력 쓰기 실패: {e}");
        std::process::exit(1);
    });
    println!("wrote {}", out_path.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_key_file(dir: &std::path::Path, name: &str, bytes: &[u8]) -> String {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("qt6adb-signtest-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn read_seed_accepts_base64_hex_and_raw() {
        let dir = temp_dir("formats");
        let seed = [7u8; 32];
        let b64 = base64::engine::general_purpose::STANDARD.encode(seed);
        let p1 = write_key_file(&dir, "a.key", b64.as_bytes());
        assert_eq!(read_seed(&p1).unwrap(), seed);
        let hexs: String = seed.iter().map(|b| format!("{b:02x}")).collect();
        let p2 = write_key_file(&dir, "b.key", hexs.as_bytes());
        assert_eq!(read_seed(&p2).unwrap(), seed);
        let p3 = write_key_file(&dir, "c.key", &seed);
        assert_eq!(read_seed(&p3).unwrap(), seed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_seed_rejects_broken_keys() {
        let dir = temp_dir("broken");
        let p1 = write_key_file(&dir, "empty.key", b"");
        assert!(read_seed(&p1).is_err());
        let p2 = write_key_file(&dir, "short.key", b"too-short");
        assert!(read_seed(&p2).is_err());
        let p3 = write_key_file(&dir, "badb64.key", b"!!!not-base64-and-not-32-bytes!!!");
        assert!(read_seed(&p3).is_err());
        assert!(read_seed("nonexistent-key-file-xyz").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hex_decoder_rejects_odd_and_nonhex() {
        assert!(hex_to_bytes("abc").is_err());
        assert!(hex_to_bytes("zz").is_err());
        assert_eq!(hex_to_bytes("00ff").unwrap(), vec![0u8, 255u8]);
    }

    #[test]
    fn public_key_line_keeps_script_parsing_contract() {
        // new_release.ps1 §2는 `Substring(11)`로 값을 자른다.
        assert_eq!("PUBLIC_B64=".len(), 11);
        let line = public_key_line(&[7u8; 32]);
        assert!(line.starts_with("PUBLIC_B64="));
        let encoded = &line[11..];
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded.as_bytes())
            .unwrap();
        assert_eq!(decoded.len(), 32);
        // 같은 시드는 항상 같은 줄을 만든다.
        assert_eq!(line, public_key_line(&[7u8; 32]));
    }
}
