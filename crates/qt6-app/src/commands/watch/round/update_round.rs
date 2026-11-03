//! 백그라운드 업데이트 확인·설치 메뉴 (SRP).
//!
//! 확인은 별도 스레드에서 수행하고 결과만 채널로 받는다. 설치는 새 프로세스를
//! 띄우는 일이 전부이며, 실제 교체·복원은 `update_cmd`가 담당한다.

use super::super::session::WatchSession;

/// 백그라운드 업데이트 확인 결과: 풍선 문구 + 설치 가능한 새 버전.
#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub message: String,
    pub available: Option<String>,
    /// 최신 확인 (이전에 찾은 새 버전 표시를 지운다).
    pub up_to_date: bool,
}

/// 트레이 메뉴: 백그라운드 업데이트 확인. 결과는 다음 틱에 풍선으로 알린다.
#[cfg(windows)]
pub fn handle_menu_check_update(session: &mut WatchSession) {
    use crossbeam_channel::bounded;
    if session.update_check.is_some() {
        if let Some((t, _)) = &session.tray {
            t.notify(
                "업데이트 확인",
                "이미 확인 중입니다. 결과는 잠시 후 알려드립니다.",
            );
        }
        return;
    }
    if !qt6_app::update::try_begin_update() {
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 확인", "업데이트 작업이 이미 진행 중입니다.");
        }
        return;
    }
    let (tx, rx) = bounded::<UpdateCheckResult>(1);
    session.update_check = Some(rx);
    std::thread::spawn(move || {
        let result = match qt6_app::update::check_for_update() {
            Ok(manifest) => UpdateCheckResult {
                message: format!(
                    "새 버전 v{}가 출시되었습니다. 트레이 [업데이트 설치]로 복원·종료 후 업데이트합니다.",
                    manifest.version
                ),
                available: Some(manifest.version),
                up_to_date: false,
            },
            Err(qt6_app::update::UpdateError::NoUpdate) => UpdateCheckResult {
                message: format!("이미 최신 버전입니다 ({}).", qt6_app::config::VERSION),
                available: None,
                up_to_date: true,
            },
            Err(error) => UpdateCheckResult {
                message: format!("업데이트 확인 실패: {error}"),
                available: None,
                up_to_date: false,
            },
        };
        qt6_app::update::end_update();
        let _ = tx.send(result);
    });
}

/// 백그라운드 업데이트 확인 결과를 풍선으로 전달한다.
#[cfg(windows)]
pub fn poll_update_result(session: &mut WatchSession) {
    let result = session
        .update_check
        .as_ref()
        .and_then(|rx| rx.try_recv().ok());
    if let Some(UpdateCheckResult {
        message,
        available,
        up_to_date,
    }) = result
    {
        session.update_check = None;
        // 확인 실패는 이전에 찾은 새 버전을 지우지 않는다 (일시 네트워크 오류).
        if available.is_some() || up_to_date {
            session.update_available = available;
        }
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 확인", &message);
        }
        println!("watch: {message}");
    }
}

/// 업데이트 설치 프로세스(`--update`)를 띄운다. 그 프로세스가 이 상주
/// 감시기에 복원·종료를 요청하고(`watch-stop.request`), 교체 뒤 새 버전을
/// 다시 실행한다. 실패하면 이전 버전 상주를 다시 띄운다 (`update_cmd`).
#[cfg(windows)]
pub(crate) fn spawn_update_process() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .arg("--update")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

/// 트레이 메뉴: 확인된 새 버전 설치. `spawn` 주입으로 프로세스 없이 테스트한다.
#[cfg(windows)]
pub(crate) fn handle_menu_install_update_with(
    session: &mut WatchSession,
    spawn: fn() -> std::io::Result<()>,
) {
    let Some(version) = session.update_available.clone() else {
        session.last_status = "먼저 [업데이트 확인]으로 새 버전을 확인하세요".to_string();
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 설치", &session.last_status);
        }
        return;
    };
    session.last_status = match spawn() {
        Ok(()) => {
            qt6_app::log::log_event(
                &session.paths.log_file,
                &format!("update install requested from tray: v{version}"),
            );
            format!("v{version} 설치를 시작합니다: 복원 후 종료하고 새 버전으로 다시 시작합니다")
        }
        Err(error) => format!("업데이트 설치 시작 실패: {error}"),
    };
    if let Some((t, _)) = &session.tray {
        t.notify("업데이트 설치", &session.last_status);
    }
}
