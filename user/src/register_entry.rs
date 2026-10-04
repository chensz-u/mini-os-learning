//! Private T29 startup snapshot: not part of normal Shell programs.
use crate::*;
#[no_mangle]
pub unsafe extern "C" fn register_start(argc: usize, argv: usize, snapshot: *const usize) -> ! {
    let words = core::slice::from_raw_parts(snapshot, 32);
    for (i, &v) in words.iter().enumerate() {
        if !matches!(i, 2 | 10 | 11) {
            assert_eq!(v, 0, "fresh register x{}", i);
        }
    }
    assert_eq!(words[10], argc);
    assert_eq!(words[11], argv);
    assert_eq!(words[2] % 16, 0);
    let name = arg(0, argc, argv).unwrap();
    println!(
        "USER regs entry name={} fresh=29 argc={} sp=aligned",
        name, argc
    );
    extern "C" {
        fn main(argc: usize, argv: usize) -> i32;
    }
    exit(main(argc, argv));
}
