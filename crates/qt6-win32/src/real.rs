//! 실제 Win32 후면 (Windows 전용).
//!
//! 읽기 전용 열거 + `SW_HIDE`/`SW_SHOWNA` 최소 액션만 제공한다.
//! `hosts`/DNS·주입·원격 메모리 쓰기는 일체 수행하지 않는다.
//!
//! SOLID 배치 (SRP · DIP):
//! - [`handles`]: HWND 값 변환·최상위 열거 콜백.
//! - [`text`]: 제목·클래스 읽기 (실패/빈값 구분).
//! - [`tree`]: 트리 스냅샷·토큰 탐색 (방문 상한 포함).
//! - [`backend`]: `Win32Backend` 최소 액션 구현.
//!
//! 기존 경로(`real::RealWin32`, `real::find_pids_by_name`,
//! `qt6_win32::RealWin32`)는 그대로 둔다: 아래 `pub use`가 공개 API를
//! 보존하므로 호출부 수정이 필요 없다.

pub mod backend;
pub(crate) mod handles;
pub(crate) mod text;
pub mod tree;

pub use backend::{RealWin32, find_pids_by_name};
pub use tree::MAX_SUBTREE_VISITS;
