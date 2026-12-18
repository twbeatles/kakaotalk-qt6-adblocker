//! 레이아웃 정리 재시도 정책 (순수 상태, 시각 주입으로 테스트한다).
//!
//! SRP: 헬퍼 종료·초기화 실패는 GUI 지연처럼 일시적일 수 있으므로 즉시 영구
//! 중단하지 않고 백오프로 다시 시도한다. 사용자 의도(`apply_mode`)는
//! 여기서 바꾸지 않는다.

use std::time::{Duration, Instant};

/// 레이아웃 정리 재시도 간격. 실패할 때마다 다음 칸으로 넘어가고,
/// 칸을 다 쓰면 사용자의 명시적 재적용(또는 타깃 재시작)까지 멈춘다.
pub const RETRY_DELAYS: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(900),
];

/// 이만큼 적용이 유지되면 실패 횟수를 초기화한다. 짧은 성공·실패 반복이
/// 무한 재시도가 되지 않게 "안정"의 기준을 둔다.
pub const RETRY_STABLE_RESET: Duration = Duration::from_secs(120);

/// 메인 콘텐츠가 없는 화면(카카오톡 잠금·로그인, 절전 복귀 직후 재구성)에서
/// 다시 확인하는 간격. 실패 예산을 쓰지 않는다: 잠금이 길어도 한도에 걸려
/// 멈추지 않고, 사용자가 잠금을 풀면 곧 다시 정리된다.
pub const ABSENT_RECHECK: Duration = Duration::from_secs(30);

/// 메인 콘텐츠 부재가 이 횟수(약 2시간)를 넘게 이어지면 일반 실패로 센다.
/// QML 구조 변경 같은 영구 원인을 대기로 영원히 덮지 않기 위해서다.
pub const ABSENT_LIMIT: u32 = 240;

/// 레이아웃 정리 재시도 정책 (순수 상태, 시각 주입으로 테스트한다).
///
/// 헬퍼 종료·초기화 실패는 GUI 지연처럼 일시적일 수 있으므로 즉시 영구
/// 중단하지 않고 백오프로 다시 시도한다. 사용자 의도(`apply_mode`)는
/// 여기서 바꾸지 않는다.
#[derive(Debug, Default, Clone)]
pub struct ReflowRetry {
    failures: u32,
    next_at: Option<Instant>,
    applied_since: Option<Instant>,
    /// 연속 메인 콘텐츠 부재 확인 수 (실패 횟수와 별개).
    absent: u32,
}

impl ReflowRetry {
    /// 연속 실패가 재시도 칸을 모두 소진했는가.
    pub fn halted(&self) -> bool {
        self.failures as usize > RETRY_DELAYS.len()
    }

    /// 지금 시도해도 되는가 (백오프 대기 중이거나 중단이면 false).
    pub fn due(&self, now: Instant) -> bool {
        !self.halted() && self.next_at.is_none_or(|at| now >= at)
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// 적용 유지 확인. 안정 기준을 넘기면 실패 이력을 지운다.
    pub fn on_success(&mut self, now: Instant) {
        self.next_at = None;
        self.absent = 0;
        let since = *self.applied_since.get_or_insert(now);
        if now.duration_since(since) >= RETRY_STABLE_RESET {
            self.failures = 0;
        }
    }

    /// 실패 기록. 다음 재시도까지의 간격, 한도 도달이면 `None`.
    pub fn on_failure(&mut self, now: Instant) -> Option<Duration> {
        self.applied_since = None;
        self.failures = self.failures.saturating_add(1);
        match RETRY_DELAYS.get(self.failures as usize - 1) {
            Some(delay) => {
                self.next_at = Some(now + *delay);
                Some(*delay)
            }
            None => {
                self.next_at = None;
                None
            }
        }
    }

    /// 메인 콘텐츠 부재 기록. 대기로 흡수했으면 `true`([`ABSENT_RECHECK`] 뒤
    /// 다시 확인), 한도를 넘었으면 부재 횟수를 비우고 `false`를 돌려준다
    /// (호출자가 일반 실패로 기록한다).
    pub fn on_absent(&mut self, now: Instant) -> bool {
        self.applied_since = None;
        self.absent = self.absent.saturating_add(1);
        if self.absent > ABSENT_LIMIT {
            self.absent = 0;
            return false;
        }
        self.next_at = Some(now + ABSENT_RECHECK);
        true
    }

    /// 연속 부재 확인 수 (첫 부재만 로그에 남기는 데 쓴다).
    pub fn absent_streak(&self) -> u32 {
        self.absent
    }

    /// 명시적 재적용·타깃 재시작: 이력 없이 새로 시작한다.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_backs_off_then_halts() {
        let t0 = Instant::now();
        let mut retry = ReflowRetry::default();
        assert!(retry.due(t0));
        for (index, delay) in RETRY_DELAYS.iter().enumerate() {
            assert_eq!(retry.on_failure(t0), Some(*delay), "failure #{}", index + 1);
            assert!(!retry.due(t0), "must wait out the backoff");
            assert!(retry.due(t0 + *delay));
        }
        assert_eq!(retry.on_failure(t0), None);
        assert!(retry.halted());
        assert!(!retry.due(t0 + Duration::from_secs(86_400)));
        retry.reset();
        assert!(retry.due(t0) && retry.failures() == 0);
    }

    #[test]
    fn absent_main_content_waits_without_spending_the_failure_budget() {
        let t0 = Instant::now();
        let mut retry = ReflowRetry::default();
        retry.on_failure(t0);
        for i in 1..=ABSENT_LIMIT {
            assert!(retry.on_absent(t0), "absent #{i}");
            assert!(!retry.due(t0));
            assert!(retry.due(t0 + ABSENT_RECHECK));
        }
        // 오래 잠겨 있어도 실패 횟수는 그대로라 한도에 걸려 멈추지 않는다.
        assert_eq!(retry.failures(), 1);
        assert!(!retry.halted());
        // 한도를 넘으면 일반 실패로 넘기고 부재 횟수를 비운다.
        assert!(!retry.on_absent(t0));
        assert_eq!(retry.absent_streak(), 0);
        // 성공하면 부재 이력도 지운다.
        assert!(retry.on_absent(t0));
        retry.on_success(t0);
        assert_eq!(retry.absent_streak(), 0);
    }

    #[test]
    fn retry_failures_reset_only_after_stable_apply() {
        let t0 = Instant::now();
        let mut retry = ReflowRetry::default();
        retry.on_failure(t0);
        retry.on_failure(t0);
        // 짧게 성공했다 다시 실패하면 이력이 이어진다 (무한 재시도 방지).
        retry.on_success(t0 + Duration::from_secs(20));
        retry.on_success(t0 + Duration::from_secs(30));
        assert_eq!(retry.failures(), 2);
        assert_eq!(
            retry.on_failure(t0 + Duration::from_secs(31)),
            Some(RETRY_DELAYS[2])
        );
        // 안정 기준 이상 유지되면 초기화된다.
        let later = t0 + Duration::from_secs(400);
        retry.on_success(later);
        retry.on_success(later + RETRY_STABLE_RESET);
        assert_eq!(retry.failures(), 0);
    }
}
