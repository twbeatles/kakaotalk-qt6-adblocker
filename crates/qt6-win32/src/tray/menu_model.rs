//! 트레이 메뉴 구성 (SRP: 어떤 항목을 어떤 문구로 보일지만 결정, Win32 없음).
//!
//! 렌더링(`show_menu`)과 분리해 항목 노출 조건과 키보드 단축키(`&X`) 중복을
//! 단위 테스트한다. 메뉴 ID·명령 의미는 [`super::command`]가 소유한다.

use super::command::{
    MENU_APPLY_ONCE, MENU_CHECK_UPDATE, MENU_INSTALL_UPDATE, MENU_OPEN_LOGS, MENU_OPEN_RELEASES,
    MENU_PURGE, MENU_QUIT, MENU_RESET_FAILURES, MENU_RESTORE, MENU_STARTUP, MENU_STATUS,
    MENU_TOGGLE_ENABLED,
};
use super::status::{TraySnapshot, tray_menu_lines};

/// 메뉴 한 줄.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// 회색(비활성) 정보 줄. 문구의 `&`는 이미 이스케이프되어 있다.
    Header(String),
    /// 명령 항목. `label`의 `&X`가 키보드 단축키다.
    Item {
        id: usize,
        label: String,
        checked: bool,
        default: bool,
    },
    Separator,
}

/// 메뉴 문자열의 `&`를 글자로 보이게 한다 (단축키로 해석되지 않게).
pub fn escape_menu_text(text: &str) -> String {
    text.replace('&', "&&")
}

fn item(id: usize, label: impl Into<String>) -> MenuEntry {
    MenuEntry::Item {
        id,
        label: label.into(),
        checked: false,
        default: false,
    }
}

/// 스냅샷으로 메뉴 전체를 구성한다.
pub fn menu_entries(snapshot: &TraySnapshot) -> Vec<MenuEntry> {
    let mut entries: Vec<MenuEntry> = tray_menu_lines(snapshot)
        .iter()
        .map(|line| MenuEntry::Header(escape_menu_text(line)))
        .collect();
    entries.push(MenuEntry::Separator);
    // 왼쪽 클릭 동작(상태 풍선)을 기본 항목(굵게)으로 표시한다.
    entries.push(MenuEntry::Item {
        id: MENU_STATUS,
        label: "상태 보기(&S)".into(),
        checked: false,
        default: true,
    });
    entries.push(item(MENU_APPLY_ONCE, "지금 광고 정리(&A)"));
    entries.push(item(
        MENU_TOGGLE_ENABLED,
        if snapshot.enabled {
            "차단 끄기 - 원래 화면으로(&B)"
        } else {
            "차단 켜기(&B)"
        },
    ));
    // 레이아웃 정리 경로는 창을 숨기지 않는다: 이 항목은 [차단 끄기]와 같은
    // 동작이라 중복·혼동만 낳으므로 레거시 숨김 경로에서만 보인다.
    if !snapshot.layout_mode {
        entries.push(item(MENU_RESTORE, "숨긴 창 복원(&R)"));
    }
    entries.push(MenuEntry::Item {
        id: MENU_STARTUP,
        label: "Windows 시작 시 자동 실행(&W)".into(),
        checked: snapshot.startup,
        default: false,
    });
    if snapshot.restore_failures > 0 {
        entries.push(item(MENU_RESET_FAILURES, "복원 실패 기록 지우기(&C)"));
    }
    entries.push(MenuEntry::Separator);
    // 확인으로 새 버전을 찾았을 때만 설치 항목을 보인다.
    if let Some(version) = &snapshot.update_available {
        entries.push(item(
            MENU_INSTALL_UPDATE,
            format!("업데이트 설치 - v{}(&I)", escape_menu_text(version)),
        ));
    }
    entries.push(item(MENU_CHECK_UPDATE, "업데이트 확인(&U)"));
    entries.push(item(MENU_OPEN_RELEASES, "도움말·릴리스 페이지(&H)"));
    entries.push(item(MENU_OPEN_LOGS, "로그 폴더 열기(&L)"));
    entries.push(MenuEntry::Separator);
    entries.push(item(MENU_PURGE, "기록 지우고 종료...(&D)"));
    entries.push(item(MENU_QUIT, "복원 후 종료(&X)"));
    entries
}

/// 단축키 글자 (`&X` → `x`). 없으면 `None`.
pub fn mnemonic(label: &str) -> Option<char> {
    let mut chars = label.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            match chars.next() {
                Some('&') => continue,
                Some(key) => return Some(key.to_ascii_lowercase()),
                None => return None,
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(entries: &[MenuEntry]) -> Vec<(usize, String)> {
        entries
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item { id, label, .. } => Some((*id, label.clone())),
                _ => None,
            })
            .collect()
    }

    fn rich() -> TraySnapshot {
        TraySnapshot {
            enabled: true,
            restore_failures: 1,
            update_available: Some("9.9.9".into()),
            layout_mode: false,
            ..TraySnapshot::default()
        }
    }

    #[test]
    fn every_item_has_a_unique_mnemonic() {
        for snapshot in [rich(), TraySnapshot::default()] {
            let mut keys: Vec<char> = items(&menu_entries(&snapshot))
                .iter()
                .map(|(_, label)| mnemonic(label).unwrap_or_else(|| panic!("{label}")))
                .collect();
            let total = keys.len();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), total, "단축키 중복");
        }
    }

    #[test]
    fn conditional_items_follow_the_snapshot() {
        let ids = |s: &TraySnapshot| -> Vec<usize> {
            items(&menu_entries(s)).iter().map(|(id, _)| *id).collect()
        };
        let full = ids(&rich());
        assert!(full.contains(&MENU_RESTORE));
        assert!(full.contains(&MENU_RESET_FAILURES));
        assert!(full.contains(&MENU_INSTALL_UPDATE));
        let layout = TraySnapshot {
            layout_mode: true,
            ..TraySnapshot::default()
        };
        let plain = ids(&layout);
        assert!(!plain.contains(&MENU_RESTORE));
        assert!(!plain.contains(&MENU_RESET_FAILURES));
        assert!(!plain.contains(&MENU_INSTALL_UPDATE));
        // 종료가 마지막, 기록 지우기는 그 바로 앞이다.
        assert_eq!(plain.last(), Some(&MENU_QUIT));
        assert_eq!(plain[plain.len() - 2], MENU_PURGE);
    }

    #[test]
    fn status_is_the_default_item_and_startup_reflects_check() {
        let snapshot = TraySnapshot {
            startup: true,
            ..TraySnapshot::default()
        };
        let entries = menu_entries(&snapshot);
        assert!(entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item { id, default: true, .. } if *id == MENU_STATUS
        )));
        assert!(entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item { id, checked: true, .. } if *id == MENU_STARTUP
        )));
    }

    #[test]
    fn header_ampersands_are_escaped() {
        let snapshot = TraySnapshot {
            notice: Some("A&B".into()),
            ..TraySnapshot::default()
        };
        let headers: Vec<String> = menu_entries(&snapshot)
            .into_iter()
            .filter_map(|e| match e {
                MenuEntry::Header(text) => Some(text),
                _ => None,
            })
            .collect();
        assert!(headers.iter().any(|h| h.contains("A&&B")), "{headers:?}");
        assert!(headers.iter().all(|h| mnemonic(h).is_none()));
    }

    #[test]
    fn mnemonic_parsing() {
        assert_eq!(mnemonic("열기(&L)"), Some('l'));
        assert_eq!(mnemonic("A&&B"), None);
        assert_eq!(mnemonic("끝&"), None);
    }
}
