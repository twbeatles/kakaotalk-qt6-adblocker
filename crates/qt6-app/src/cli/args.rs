//! CLI 인수 정의 (SRP: 입력 파싱 전담).

use std::path::PathBuf;

use clap::Parser;

#[derive(Debug, Parser)]
#[command(
    name = "kakaotalk-qt6-adblocker",
    version,
    about = "KakaoTalk Qt6 하단 광고 영역 정리 (기본: 레이아웃 확장 + 상주)"
)]
pub struct Cli {
    /// 환경·프로세스·프로파일 준비 상태 보고.
    #[arg(long)]
    pub self_check: bool,

    /// JSON 출력 (self-check/dump-tree/shadow와 조합).
    #[arg(long)]
    pub json: bool,

    /// 타깃 버전·PID·서명 요약 출력 (민감정보 무기록).
    #[arg(long)]
    pub inspect: bool,

    /// 창 트리를 JSON으로 덤프.
    #[arg(long)]
    pub dump_tree: bool,

    /// 덤프 시 제목 마스킹 (기본 켜짐).
    #[arg(long, default_value_t = true)]
    pub redact: bool,

    /// 관찰만 수행하고 변경 0건. 내부 Qt 실행기를 시작하지 않는다.
    #[arg(long, conflicts_with = "apply")]
    pub shadow: bool,

    /// 검증된 독립 광고 HWND만 SW_HIDE로 은닉.
    #[arg(long)]
    pub apply: bool,

    /// 서명된 업데이트가 있는지 확인만 한다 (다운로드 없음).
    #[arg(long)]
    pub check_update: bool,

    /// 서명된 업데이트를 다운로드·스테이징 후 헬퍼에 인계하고 종료한다.
    #[arg(long)]
    pub update: bool,

    /// 상주 모드: 이벤트 기반 관찰/적용 루프 (Ctrl+C로 종료 시 복원).
    /// 기본은 차단 의도 ON이며 `--shadow`와 함께 주면 관찰만 한다.
    #[arg(long)]
    pub watch: bool,

    /// 트레이 상주 감시. 콘솔에서 줘도 콘솔을 떼고 상주한다.
    /// 메뉴: 상태 보기 / 지금 광고 정리 / 차단 켜기·끄기 / 복원 후 종료.
    /// 콘솔 없이 실행(더블클릭·시작프로그램)하면 모드 미지정 시 자동 상주한다.
    #[arg(long)]
    pub tray: bool,

    /// 내부 Qt 레이아웃 정리를 끄고 기존 외부 광고 창 숨김만 사용.
    #[arg(long)]
    pub no_reflow: bool,

    /// 실행 중인 상주 차단기를 중지하고 레이아웃·광고 창을 복원한다.
    #[arg(long)]
    pub stop: bool,

    /// 로그인 시 트레이 자동 시작 등록. 차단 여부는 저장된 설정을 따른다.
    #[arg(long)]
    pub register_startup: bool,

    /// 시작프로그램 등록 해제.
    #[arg(long)]
    pub unregister_startup: bool,

    /// 시작프로그램 등록 상태 확인.
    #[arg(long)]
    pub startup_status: bool,

    /// 덤프에서 제목 마스킹 비활성화 (로컬 진단용).
    #[arg(long)]
    pub no_redact: bool,

    /// 레거시 숨김(`--no-reflow`·`--apply`) 저널을 SW_SHOWNA로 복원하고 종료한다.
    /// `--restore-and-exit`와 같은 동작이다. 상주 감시기는 `--stop`을 쓴다.
    #[arg(long)]
    pub off: bool,

    /// 저널 복원 후 종료.
    #[arg(long)]
    pub restore_and_exit: bool,

    /// 사용자 지정 프로파일 경로 (생략하면 EXE에 포함된 검증 프로파일 사용).
    #[arg(long)]
    pub profile: Option<PathBuf>,

    /// 관찰 반복 횟수 (`--shadow` 전용).
    #[arg(long, default_value_t = 1)]
    pub rounds: u32,

    /// 라운드 간 대기 ms (`--shadow` 전용) / `--watch` 주기 재평가 간격 하한.
    #[arg(long, default_value_t = 500)]
    pub interval_ms: u64,
}
