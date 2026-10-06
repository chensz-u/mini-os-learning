//! Scoped test-only disk allocation control. Absent from normal Shell builds.
use crate::task::{CURRENT, TASKS};
use mini_abi::*;
static mut OWNER: usize = 0;
#[cfg(feature = "directory-test")]
static mut AFTER: usize = 0;
static mut ATTEMPTS: usize = 0;
static mut FIRED: bool = false;
static mut ACTIVE: bool = false;

pub unsafe fn control(args: [usize; 3]) -> isize {
    match args[0] {
        0 if args[1] == 0 && args[2] == 0 => TASKS[CURRENT]
            .cwd
            .as_ref()
            .map_or(ENOENT, |cwd| cwd.inode_id() as isize),
        1 => {
            let mut bytes = [0u8; 255];
            let path = match crate::syscall::copy_path(args[1], args[2], &mut bytes) {
                Ok(path) => path,
                Err(error) => return error,
            };
            let Some(cwd) = TASKS[CURRENT].cwd.clone() else {
                return ENOENT;
            };
            crate::fs::resolve(&cwd, path).map_or_else(|e| e, |inode| inode.inode_id() as isize)
        }
        2 if args[2] == 0 => crate::task::cwd_users(args[1] as u32) as isize,
        #[cfg(feature = "directory-test")]
        3 if args[2] == 0 && args[1] <= 16 => {
            if OWNER != 0 {
                return EBUSY;
            }
            OWNER = TASKS[CURRENT].pid;
            AFTER = args[1];
            ATTEMPTS = 0;
            FIRED = false;
            ACTIVE = false;
            0
        }
        4 if args[1] == 0 && args[2] == 0 => ATTEMPTS as isize,
        5 if args[1] == 0 && args[2] == 0 => FIRED as isize,
        6 if args[1] == 0 && args[2] == 0 => (ACTIVE || OWNER != 0) as isize,
        _ => EINVAL,
    }
}
pub unsafe fn begin() -> bool {
    #[cfg(feature = "directory-test")]
    if OWNER == TASKS[CURRENT].pid {
        easy_fs::allocation_failure::arm(AFTER);
        ACTIVE = true;
        return true;
    }
    false
}
pub unsafe fn finish() {
    #[cfg(feature = "directory-test")]
    if ACTIVE {
        let (attempts, fired) = easy_fs::allocation_failure::finish();
        ATTEMPTS = attempts;
        FIRED = fired;
    }
    OWNER = 0;
    ACTIVE = false;
}
pub unsafe fn clear_task(pid: usize) {
    if OWNER == pid {
        finish();
    }
}
