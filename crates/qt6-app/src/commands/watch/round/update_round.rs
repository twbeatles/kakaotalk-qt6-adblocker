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

impl UpdateCheckResult {
    /// 확인 자체가 실패했는가 (새 버전도, 최신 확인도 아님).
    pub fn failed(&self) -> bool {
        self.available.is_none() && !self.up_to_date
    }
}

/// 트레이 메뉴: 백그라운드 업데이트 확인. 결과는 다음 틱에 풍선으로 알린다.
#[cfg(windows)]
pub fn handle_menu_check_update(session: &mut WatchSession) {
    start_update_check(session, false);
}

/// 카카오톡이 지원 확인되지 않은 빌드로 바뀌었을 때 새 차단기가 있는지
/// 세션당 1회 자동으로 확인한다 (UX-013).
///
/// 카카오톡 업데이트 뒤에는 차단기도 새 버전이 필요한 경우가 많지만, 사용자는
/// 관찰 모드로 멈춘 이유를 모른다. 확인만 하고 설치는 사용자가 메뉴에서
/// 누를 때만 한다. 새 버전이 없거나 확인에 실패하면 풍선 없이 로그만 남긴다.
/// 트레이 상주에서만 동작한다 (콘솔 실행은 사용자 요청 없는 네트워크 접속 없음).
#[cfg(windows)]
pub fn auto_check_update_for_unverified(session: &mut WatchSession) {
    auto_check_update_with(session, |session| start_update_check(session, true));
}

#[cfg(windows)]
pub(crate) fn auto_check_update_with(
    session: &mut WatchSession,
    start: impl FnOnce(&mut WatchSession),
) -> bool {
    if !session.tray_mode
        || session.auto_update_checked
        || session.update_available.is_some()
        || session.update_check.is_some()
    {
        return false;
    }
    session.auto_update_checked = true;
    qt6_app::log::log_event(
        &session.paths.log_file,
        "update: unverified KakaoTalk build — checking for a newer blocker once",
    );
    start(session);
    true
}

#[cfg(windows)]
fn start_update_check(session: &mut WatchSession, auto: bool) {
    use crossbeam_channel::bounded;
    if session.update_check.is_some() {
        if auto {
            return;
        }
        if let Some((t, _)) = &session.tray {
            t.notify(
                "업데이트 확인",
                "이미 확인 중입니다. 결과는 잠시 후 알려드립니다.",
            );
        }
        return;
    }
    if !qt6_app::update::try_begin_update() {
        if !auto && let Some((t, _)) = &session.tray {
            t.notify("업데이트 확인", "업데이트 작업이 이미 진행 중입니다.");
        }
        return;
    }
    /// 스레드가 패닉해도 다음 확인을 막지 않게 진행 표식을 반드시 푼다.
    struct UpdateSlot;
    impl Drop for UpdateSlot {
        fn drop(&mut self) {
            qt6_app::update::end_update();
        }
    }
    let slot = UpdateSlot;
    let (tx, rx) = bounded::<UpdateCheckResult>(1);
    session.update_check = Some(rx);
    session.update_check_auto = auto;
    std::thread::spawn(move || {
        let slot = slot;
        let result = match qt6_app::update::check_for_update() {
            Ok(manifest) => UpdateCheckResult {
                message: format!(
                    "새 버전 v{}가 출시되었습니다. 메뉴 [업데이트 설치]를 누르면 잠시 원래 화면으로 복원한 뒤 새 버전으로 다시 시작합니다.",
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
        drop(slot);
        let _ = tx.send(result);
    });
}

/// 백그라운드 업데이트 확인 결과를 풍선으로 전달한다.
#[cfg(windows)]
pub fn poll_update_result(session: &mut WatchSession) {
    use crossbeam_channel::TryRecvError;
    let result = match session.update_check.as_ref().map(|rx| rx.try_recv()) {
        None | Some(Err(TryRecvError::Empty)) => None,
        Some(Ok(result)) => Some(result),
        // 결과 없이 끝난 확인: "확인 중"에 머물지 않고 실패로 알린다.
        Some(Err(TryRecvError::Disconnected)) => Some(UpdateCheckResult {
            message: "업데이트 확인 실패: 확인 작업이 중단되었습니다. 다시 시도하세요".into(),
            available: None,
            up_to_date: false,
        }),
    };
    if let Some(result) = result {
        session.update_check = None;
        let auto = std::mem::take(&mut session.update_check_auto);
        let level = if result.failed() {
            qt6_win32::NotifyLevel::Warning
        } else {
            qt6_win32::NotifyLevel::Info
        };
        // 확인 실패는 이전에 찾은 새 버전을 지우지 않는다 (일시 네트워크 오류).
        if !result.failed() {
            session.update_available = result.available.clone();
        }
        if auto && result.available.is_none() {
            // 자동 확인은 새 버전을 찾았을 때만 알린다 (최신·실패는 조용히 기록).
            qt6_app::log::log_event(
                &session.paths.log_file,
                &format!("update: automatic check: {}", result.message),
            );
            return;
        }
        let message = if auto {
            format!(
                "카카오톡 업데이트에 맞춘 새 차단기일 수 있습니다. {}",
                result.message
            )
        } else {
            result.message
        };
        if let Some((t, _)) = &session.tray {
            t.notify_with(level, "업데이트 확인", &message);
        }
        println!("watch: {message}");
    }
}

/// 설치 프로세스가 아직 실행 중인지 묻는 함수 (테스트에서 주입한다).
pub type UpdateInstaller = Box<dyn FnMut() -> bool>;

/// 업데이트 설치 프로세스(`--update`)를 띄운다. 그 프로세스가 이 상주
/// 감시기에 복원·종료를 요청하고(`watch-stop.request`), 교체 뒤 새 버전을
/// 다시 실행한다. 실패하면 이전 버전 상주를 다시 띄운다 (`update_cmd`).
#[cfg(windows)]
pub(crate) fn spawn_update_process() -> std::io::Result<UpdateInstaller> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe()?;
    let mut child = std::process::Command::new(exe)
        .arg("--update")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(Box::new(move || matches!(child.try_wait(), Ok(None))))
}

/// 트레이 메뉴: 확인된 새 버전 설치. `spawn` 주입으로 프로세스 없이 테스트한다.
#[cfg(windows)]
pub(crate) fn handle_menu_install_update_with(
    session: &mut WatchSession,
    spawn: impl FnOnce() -> std::io::Result<UpdateInstaller>,
) {
    let Some(version) = session.update_available.clone() else {
        session.last_status = "먼저 메뉴 [업데이트 확인]으로 새 버전을 확인하세요".to_string();
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 설치", &session.last_status);
        }
        return;
    };
    // 내려받는 동안에는 메뉴가 살아 있다. 두 번째 설치를 띄우면 설치 락에
    // 걸려 거짓 "업데이트 실패" 창이 뜬다 (ISSUE-040). 끝난 뒤에는 다시 허용한다.
    if session
        .update_installer
        .as_mut()
        .is_some_and(|running| running())
    {
        session.last_status =
            "이미 업데이트를 설치하고 있습니다. 안내 창이 떠 있으면 확인 후 다시 시도하세요"
                .to_string();
        if let Some((t, _)) = &session.tray {
            t.notify("업데이트 설치", &session.last_status);
        }
        return;
    }
    session.update_installer = None;
    session.last_status = match spawn() {
        Ok(installer) => {
            session.update_installer = Some(installer);
            qt6_app::log::log_event(
                &session.paths.log_file,
                &format!("update install requested from tray: v{version}"),
            );
            format!(
                "v{version} 설치를 시작합니다: 원래 화면으로 복원하고 새 버전으로 다시 시작합니다"
            )
        }
        Err(error) => format!("업데이트 설치 시작 실패: {error}"),
    };
    if let Some((t, _)) = &session.tray {
        let level = if session.last_status.contains("실패") {
            qt6_win32::NotifyLevel::Warning
        } else {
            qt6_win32::NotifyLevel::Info
        };
        t.notify_with(level, "업데이트 설치", &session.last_status);
    }
}
