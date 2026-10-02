use core::arch::asm;
pub fn call(id: usize, a0: usize, a1: usize, a2: usize) -> usize {
    let out: usize;
    unsafe {
        asm!("ecall", inlateout("a0") a0 => out, in("a1") a1,
        in("a2") a2, in("a6") 0usize, in("a7") id, options(nostack));
    }
    out
}
pub fn putchar(c: u8) {
    call(1, c as usize, 0, 0);
}
pub fn shutdown() -> ! {
    call(8, 0, 0, 0);
    loop {
        unsafe {
            asm!("wfi");
        }
    }
}
