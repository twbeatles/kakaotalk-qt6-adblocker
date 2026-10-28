//! 프로세스 종료 코드 (SRP: 종료 의미만 담당).

pub fn exit_code_for(code: i32) -> ! {
    std::process::exit(code);
}
