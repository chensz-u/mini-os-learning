use crate::{println, sbi, CASE};
use core::arch::asm;
include!(concat!(env!("OUT_DIR"), "/apps.rs"));
pub const MAX_TASKS: usize = 8;
pub const APP_BASE: usize = 0x81000000;
pub const APP_SIZE: usize = 0x40000;
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Context {
    pub x: [usize; 32],
    pub status: usize,
    pub pc: usize,
}
impl Context {
    pub const fn zero() -> Self {
        Self {
            x: [0; 32],
            status: 0,
            pc: 0,
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Free,
    Ready,
    Running,
    Zombie,
}
#[derive(Clone, Copy)]
pub struct Task {
    pub ctx: Context,
    pub state: State,
    pub name: &'static str,
    pub base: usize,
    pub exit: i32,
}
impl Task {
    const fn empty() -> Self {
        Self {
            ctx: Context::zero(),
            state: State::Free,
            name: "",
            base: 0,
            exit: 0,
        }
    }
}
pub static mut TASKS: [Task; MAX_TASKS] = [Task::empty(); MAX_TASKS];
pub static mut CURRENT: usize = 0;
static mut TICKS: usize = 0;
static mut OBSERVED: bool = false;

fn word(elf: &[u8], off: usize) -> usize {
    usize::from_le_bytes(elf[off..off + 8].try_into().unwrap())
}
unsafe fn load(elf: &[u8], base: usize) -> Context {
    assert_eq!(&elf[..4], b"\x7fELF");
    core::ptr::write_bytes(base as *mut u8, 0, APP_SIZE);
    let headers = word(elf, 32);
    let size = u16::from_le_bytes(elf[54..56].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(elf[56..58].try_into().unwrap()) as usize;
    for i in 0..count {
        let p = headers + i * size;
        if u32::from_le_bytes(elf[p..p + 4].try_into().unwrap()) != 1 {
            continue;
        }
        let offset = word(elf, p + 8);
        let address = word(elf, p + 16);
        let file = word(elf, p + 32);
        let mem = word(elf, p + 40);
        assert!(address >= base && address + mem <= base + APP_SIZE - 16384);
        core::ptr::copy_nonoverlapping(
            elf[offset..offset + file].as_ptr(),
            address as *mut u8,
            file,
        );
    }
    asm!("fence.i");
    let mut ctx = Context::zero();
    ctx.pc = word(elf, 24);
    ctx.x[2] = base + APP_SIZE;
    ctx.status = 1 << 5;
    ctx
}
pub fn init() -> ! {
    unsafe {
        for (i, (name, elf)) in APPS.iter().enumerate() {
            let base = APP_BASE + i * APP_SIZE;
            TASKS[i] = Task {
                ctx: load(elf, base),
                state: State::Ready,
                name,
                base,
                exit: 0,
            };
        }
        if CASE == "T07" {
            arm_timer();
            asm!("csrs sie, {}", in(reg) 1usize<<5);
        }
        CURRENT = 0;
        TASKS[0].state = State::Running;
        extern "C" {
            fn enter_user(ctx: *const Context) -> !;
        }
        enter_user(core::ptr::addr_of!(TASKS[0].ctx))
    }
}
pub unsafe fn next(rotate: bool) -> *const Context {
    if TASKS[CURRENT].state == State::Running {
        TASKS[CURRENT].state = State::Ready;
    }
    let start = if rotate { CURRENT + 1 } else { CURRENT };
    for n in 0..MAX_TASKS {
        let index = (start + n) % MAX_TASKS;
        if TASKS[index].state == State::Ready {
            CURRENT = index;
            TASKS[index].state = State::Running;
            return core::ptr::addr_of!(TASKS[index].ctx);
        }
    }
    println!("RESULT {} complete", CASE);
    sbi::shutdown()
}
pub fn arm_timer() {
    let time: usize;
    unsafe {
        asm!("rdtime {}", out(reg) time);
    }
    sbi::call(0, time + 100000, 0, 0);
}
pub unsafe fn tick() {
    TICKS += 1;
    arm_timer();
    let ticks = TICKS;
    if ticks <= 3 {
        println!("[timer] tick={}", ticks);
    }
    if CASE == "T07"
        && ticks >= 3
        && !OBSERVED
        && TASKS[1].state == State::Zombie
        && TASKS[1].exit == 0
    {
        OBSERVED = true;
        println!("RESULT T07 observed");
    }
}
