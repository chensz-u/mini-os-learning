#![no_std]
#![no_main]
extern crate alloc;
use core::arch::global_asm;
mod console;
#[cfg(directory_probe)]
mod directory_probe;
mod fd;
#[cfg(frame_audit)]
mod frame_audit;
mod fs;
mod fs_device;
mod mm;
mod pipe;
#[cfg(protection_probe)]
mod protection_probe;
mod sbi;
mod syscall;
mod task;
#[cfg(test_hooks)]
mod test_hooks;
mod trap;
include!(concat!(env!("OUT_DIR"), "/config.rs"));
global_asm!(include_str!("entry.S"));
global_asm!(include_str!("trap.S"));
global_asm!(include_str!("legacy_trap.S"));

static mut ZERO_PROBE: usize = 0;
static mut DATA_PROBE: usize = 0x1234;

#[no_mangle]
pub extern "C" fn rust_main() -> ! {
    extern "C" {
        static mut sbss: u8;
        static mut ebss: u8;
        static boot_stack_top: u8;
        static boot_stack_bottom: u8;
    }
    unsafe {
        let start = core::ptr::addr_of_mut!(sbss);
        let end = core::ptr::addr_of_mut!(ebss);
        core::ptr::write_bytes(start, 0, end as usize - start as usize);
    }
    println!("[boot] mini-os-learning case={}", CASE);
    let sp: usize;
    unsafe {
        core::arch::asm!("mv {}, sp", out(reg) sp);
    }
    assert!((core::ptr::addr_of!(boot_stack_bottom) as usize
        ..core::ptr::addr_of!(boot_stack_top) as usize)
        .contains(&sp));
    println!(
        "[boot] stack ready sp={:#x} top={:#x}",
        sp,
        core::ptr::addr_of!(boot_stack_top) as usize
    );
    unsafe {
        assert_eq!(core::ptr::addr_of!(ZERO_PROBE).read_volatile(), 0);
        assert_eq!(core::ptr::addr_of!(DATA_PROBE).read_volatile(), 0x1234);
    }
    println!("[boot] static init ok");
    if CASE == "T02" {
        panic!("intentional T02");
    }
    if CASE != "T01" {
        mm::init();
        if task::paged() || cfg!(protection_probe) {
            mm::kernel::init();
        }
        #[cfg(protection_probe)]
        protection_probe::run();
        if matches!(
            CASE,
            "T11"
                | "T12"
                | "T13"
                | "T15"
                | "T16"
                | "T18"
                | "T19"
                | "T20"
                | "T21"
                | "T22"
                | "T29"
                | "T30"
                | "T31"
                | "T32"
                | "T33"
                | "T34"
                | "T35"
                | "T36"
                | "T37"
                | "T38"
                | "T39"
                | "T40"
                | "T41"
                | "shell"
        ) {
            assert!(fs_device::init(), "missing or incompatible teaching disk");
            println!("[fs] mounted image files={}", fs::root().ls().len());
        }
        if CASE == "T08" {
            mm::self_test();
        }
        task::init();
    }
    println!("RESULT T01 boot-ok");
    sbi::shutdown()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("KERNEL PANIC: {}", info);
    sbi::shutdown()
}
