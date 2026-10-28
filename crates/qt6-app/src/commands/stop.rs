//! 중지 요청 명령 (SRP: 상주 인스턴스에 복원 요청만 담당).
//!
//! 기존 `main()` 선두의 `--stop` 분기를 그대로 옮겼다.

use crate::runtime::exit_code_for;

pub fn run_stop() {
    let paths = qt6_app::config::runtime_paths();
    if let Err(error) = std::fs::create_dir_all(&paths.appdata_dir).and_then(|_| {
        std::fs::write(
            paths.appdata_dir.join("watch-stop.request"),
            b"stop-and-restore",
        )
    }) {
        eprintln!("stop request failed: {error}");
        exit_code_for(5);
    }
    println!("stop requested: 상주 감시기가 복원 후 종료합니다");
}
