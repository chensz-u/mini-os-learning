#![no_std]
#![no_main]

use core::{arch::asm, panic::PanicInfo, ptr};

static mut ZEROED: [usize; 2] = [0; 2];
static mut INITIALIZED: usize = 73;

fn syscall(number: usize, argument: usize) -> isize {
    let result: isize;
    unsafe {
        asm!("ecall", in("a7") number, inlateout("a0") argument => result, options(nostack));
    }
    result
}

fn exit(status: i32) -> ! {
    syscall(mini_abi::EXIT, status as usize);
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
extern "C" fn _start(initial_pid: usize) -> ! {
    assert!(initial_pid > 0);
    let canary = [initial_pid, 0x55aa, 0x22bb];
    unsafe {
        let zero = ptr::addr_of_mut!(ZEROED).cast::<usize>();
        assert_eq!(zero.read_volatile(), 0);
        assert_eq!(zero.add(1).read_volatile(), 0);
        assert_eq!(ptr::addr_of!(INITIALIZED).read_volatile(), 73);
        zero.write_volatile(55);
    }
    assert_eq!(syscall(mini_abi::GETPID, 0), initial_pid as isize);
    assert_eq!(syscall(mini_abi::GETPID, 0), initial_pid as isize);
    assert_eq!(syscall(9999, 0), mini_abi::ENOSYS);
    assert_eq!(core::hint::black_box(canary), [initial_pid, 0x55aa, 0x22bb]);
    unsafe {
        assert_eq!(ptr::addr_of!(ZEROED).cast::<usize>().read_volatile(), 55);
    }
    exit(23)
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    exit(120)
}
