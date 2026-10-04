//! T29 assembly oracle: ra/gp/tp, all saved/temporary and argument registers.
use core::arch::global_asm;
global_asm!(include_str!("register_probe.S"));
pub fn check(id: usize, args: [usize; 3]) -> isize {
    extern "C" {
        fn register_probe(out: *mut usize, id: usize, a0: usize, a1: usize, a2: usize);
    }
    let mut out = [0usize; 33];
    unsafe {
        register_probe(out.as_mut_ptr(), id, args[0], args[1], args[2]);
    }
    for i in 0..32 {
        if i == 10 {
            continue;
        }
        let expected = match i {
            0 => 0,
            2 => out[32],
            11 => args[1],
            12 => args[2],
            17 => id,
            _ => i * 17 + 5,
        };
        assert_eq!(out[i], expected, "register x{} op{}", i, id);
    }
    out[10] as isize
}
