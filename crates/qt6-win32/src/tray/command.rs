//! 트레이 메뉴 ID·명령 (SRP: 메뉴 식별만 담당).

pub const MENU_STATUS: usize = 1001;
pub const MENU_APPLY_ONCE: usize = 1002;
pub const MENU_RESTORE: usize = 1003;
pub const MENU_STARTUP: usize = 1004;
pub const MENU_QUIT: usize = 1005;
pub const MENU_TOGGLE_ENABLED: usize = 1006;
pub const MENU_RESET_FAILURES: usize = 1007;
pub const MENU_OPEN_LOGS: usize = 1008;
pub const MENU_OPEN_RELEASES: usize = 1009;
pub const MENU_CHECK_UPDATE: usize = 1010;
pub const MENU_INSTALL_UPDATE: usize = 1011;
/// 확인 후 복원·종료하고 설정·로그·복원 기록과 자동 실행 등록을 지운다.
/// 확인 대화상자는 창 프로시저가 띄우고, 승인 시 `Quit`으로 이어진다
/// (`TrayCommand`로 매핑하지 않는다).
pub const MENU_PURGE: usize = 1012;

/// 트레이 메뉴 명령. 수신 측은 watch 루프이며, 적용·복원은 기존 게이트를
/// 그대로 거쳐 실행된다 (메뉴 클릭 = 명시적 사용자 승인).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// 지금 한 번 적용 (검증·게이트 통과 시에만 은닉).
    ApplyOnce,
    /// 저널 소유분 복원.
    RestoreNow,
    /// 상태 풍선 표시.
    ShowStatus,
    /// 로그인 자동 시작 등록 토글.
    ToggleStartup,
    /// 차단 모드 켜기/끄기 (지속 상태 뒤집기).
    ToggleEnabled,
    /// 복원 실패 카운터 초기화.
    ResetRestoreFailures,
    /// 로그·설정 폴더 열기.
    OpenLogs,
    /// GitHub 릴리스 페이지 열기.
    OpenReleases,
    /// 백그라운드 업데이트 확인.
    CheckUpdate,
    /// 확인된 새 버전 설치 (상주 감시기 복원·종료 후 교체).
    InstallUpdate,
    /// 복원 후 종료.
    Quit,
    /// 두 번째 실행이 감지됨: "이미 실행 중" 풍선 (메뉴 항목 아님).
    AnnounceRunning,
}

impl TrayCommand {
    pub(super) fn from_id(id: usize) -> Option<Self> {
        match id {
            MENU_STATUS => Some(Self::ShowStatus),
            MENU_APPLY_ONCE => Some(Self::ApplyOnce),
            MENU_RESTORE => Some(Self::RestoreNow),
            MENU_STARTUP => Some(Self::ToggleStartup),
            MENU_QUIT => Some(Self::Quit),
            MENU_TOGGLE_ENABLED => Some(Self::ToggleEnabled),
            MENU_RESET_FAILURES => Some(Self::ResetRestoreFailures),
            MENU_OPEN_LOGS => Some(Self::OpenLogs),
            MENU_OPEN_RELEASES => Some(Self::OpenReleases),
            MENU_CHECK_UPDATE => Some(Self::CheckUpdate),
            MENU_INSTALL_UPDATE => Some(Self::InstallUpdate),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_map_to_commands() {
        assert_eq!(
            TrayCommand::from_id(MENU_TOGGLE_ENABLED),
            Some(TrayCommand::ToggleEnabled)
        );
        assert_eq!(
            TrayCommand::from_id(MENU_STARTUP),
            Some(TrayCommand::ToggleStartup)
        );
        assert_eq!(
            TrayCommand::from_id(MENU_CHECK_UPDATE),
            Some(TrayCommand::CheckUpdate)
        );
        assert_eq!(TrayCommand::from_id(MENU_QUIT), Some(TrayCommand::Quit));
        assert_eq!(TrayCommand::from_id(0), None);
    }

    #[test]
    fn every_menu_id_maps_to_exactly_one_command() {
        // 메뉴에 새 항목을 추가하면 이 표도 함께 갱신한다.
        let table = [
            (MENU_STATUS, TrayCommand::ShowStatus),
            (MENU_APPLY_ONCE, TrayCommand::ApplyOnce),
            (MENU_RESTORE, TrayCommand::RestoreNow),
            (MENU_STARTUP, TrayCommand::ToggleStartup),
            (MENU_QUIT, TrayCommand::Quit),
            (MENU_TOGGLE_ENABLED, TrayCommand::ToggleEnabled),
            (MENU_RESET_FAILURES, TrayCommand::ResetRestoreFailures),
            (MENU_OPEN_LOGS, TrayCommand::OpenLogs),
            (MENU_OPEN_RELEASES, TrayCommand::OpenReleases),
            (MENU_CHECK_UPDATE, TrayCommand::CheckUpdate),
            (MENU_INSTALL_UPDATE, TrayCommand::InstallUpdate),
        ];
        let mut ids: Vec<usize> = table.iter().map(|(id, _)| *id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), table.len(), "menu ids must be unique");
        for (id, expected) in table {
            assert_eq!(TrayCommand::from_id(id), Some(expected), "id={id}");
        }
        assert_eq!(TrayCommand::from_id(9999), None);
    }
}
