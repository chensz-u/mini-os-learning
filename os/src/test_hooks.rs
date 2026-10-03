//! Compiled only for T16/T17. Never available in shell/normal kernels.
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
static FRAME: AtomicUsize = AtomicUsize::new(usize::MAX);
static BUFFER: AtomicUsize = AtomicUsize::new(usize::MAX);
static WRITEBACK: AtomicBool = AtomicBool::new(false);
pub fn fail(counter: &AtomicUsize) -> bool {
    let value = counter.load(Ordering::Relaxed);
    if value == usize::MAX {
        return false;
    }
    counter.store(
        if value == 0 { usize::MAX } else { value - 1 },
        Ordering::Relaxed,
    );
    value == 0
}
pub fn frame() -> bool {
    fail(&FRAME)
}
pub fn buffer() -> bool {
    fail(&BUFFER)
}
pub fn writeback() -> bool {
    WRITEBACK.swap(false, Ordering::Relaxed)
}
pub unsafe fn control(kind: usize, after: usize) -> isize {
    match kind {
        1 => FRAME.store(after, Ordering::Relaxed),
        2 => BUFFER.store(after, Ordering::Relaxed),
        3 => WRITEBACK.store(true, Ordering::Relaxed),
        4 => crate::task::wait_test_timer(),
        _ => return mini_abi::EINVAL,
    }
    0
}
