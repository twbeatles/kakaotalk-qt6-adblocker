//! 프로세스 내 업데이트 단일 비행.

use std::sync::atomic::Ordering;

use super::super::model::UPDATE_IN_PROGRESS;

pub fn try_begin_update() -> bool {
    UPDATE_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub fn end_update() {
    UPDATE_IN_PROGRESS.store(false, Ordering::SeqCst);
}

pub fn update_in_progress() -> bool {
    UPDATE_IN_PROGRESS.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_begin_update_is_single_flight() {
        end_update();
        assert!(try_begin_update());
        assert!(!try_begin_update());
        assert!(update_in_progress());
        end_update();
        assert!(!update_in_progress());
    }
}
