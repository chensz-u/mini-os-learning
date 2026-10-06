//! T19/T21 only. Single-core operation boundary owns the window; never a normal ABI.
static mut OWNER: usize = 0;
static mut OP: usize = 0;
static mut POINT: usize = usize::MAX;
static mut ARMED: bool = false;
static mut ACTIVE: bool = false;
static mut ATTEMPTS: usize = 0;
static mut FIRED: bool = false;
static mut META: bool = false;
static mut META_ATTEMPTS: usize = 0;
static mut INSTALLED: usize = 0;
static mut UNDONE: usize = 0;

pub unsafe fn control(kind: usize, value: usize) -> isize {
    match kind {
        10 | 11 | 18 | 19 | 20 => {
            if ARMED || ACTIVE {
                return mini_abi::EINVAL;
            }
            OWNER = crate::task::TASKS[crate::task::CURRENT].pid;
            OP = match kind {
                10 => 1,
                11 => 2,
                18 => 3,
                19 => 4,
                _ => 3,
            };
            POINT = value;
            ATTEMPTS = 0;
            FIRED = false;
            META = kind == 20;
            META_ATTEMPTS = 0;
            INSTALLED = 0;
            UNDONE = 0;
            ARMED = true;
            0
        }
        12 => ATTEMPTS as isize,
        13 => FIRED as isize,
        14 => (ARMED || ACTIVE) as isize,
        15 => OWNER as isize,
        16 => OP as isize,
        21 => META_ATTEMPTS as isize,
        23 => INSTALLED as isize,
        24 => UNDONE as isize,
        30 => crate::task::TASKS[crate::task::CURRENT]
            .memory
            .as_ref()
            .map_or(mini_abi::ENOSYS, |m| m.missing_tables(value)),
        _ => mini_abi::EINVAL,
    }
}
pub unsafe fn begin(id: usize) -> bool {
    let op = match id {
        mini_abi::FORK => 1,
        mini_abi::EXEC => 2,
        mini_abi::READ
        | mini_abi::WRITE
        | mini_abi::MEMINFO
        | mini_abi::VMSTAT
        | mini_abi::STATFS
        | mini_abi::TASKINFO
        | mini_abi::READDIR
        | mini_abi::WAITPID
        | mini_abi::WAITPID_BLOCK
        | mini_abi::PIPE => 3,
        usize::MAX => 4, // A user load/store page fault, not a syscall number.
        _ => return false,
    };
    if ARMED && OP == op && OWNER == crate::task::TASKS[crate::task::CURRENT].pid {
        ARMED = false;
        ACTIVE = true;
        true
    } else {
        false
    }
}
pub unsafe fn finish() {
    ACTIVE = false;
    POINT = usize::MAX; // Even a successful boundary cannot poison a later call.
    META = false;
}
pub unsafe fn exiting(pid: usize) {
    if OWNER == pid {
        ARMED = false;
        finish();
    }
}
pub fn installed() {
    unsafe {
        if ACTIVE {
            INSTALLED += 1;
        }
    }
}
pub fn undone() {
    unsafe {
        if ACTIVE {
            UNDONE += 1;
        }
    }
}
pub fn metadata() -> bool {
    unsafe {
        if !ACTIVE {
            return false;
        }
        let index = META_ATTEMPTS;
        META_ATTEMPTS += 1;
        if META && !FIRED && index == POINT {
            FIRED = true;
            true
        } else {
            false
        }
    }
}
pub fn frame() -> bool {
    unsafe {
        if !ACTIVE {
            return false;
        }
        let index = ATTEMPTS;
        ATTEMPTS += 1;
        if !META && !FIRED && index == POINT {
            FIRED = true;
            true
        } else {
            false
        }
    }
}
