#![no_std]
#![no_main]
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    for _ in 0..6 {
        unsafe {
            (0x7fc000 as *mut usize).write_volatile(55);
        }
        let child = mini_user::fork();
        assert!(child >= 0);
        if child == 0 {
            assert_eq!(unsafe { (0x7fc000 as *const usize).read_volatile() }, 55);
            unsafe {
                (0x7fc000 as *mut usize).write_volatile(99);
            }
            mini_user::println!("USER child fork=0");
            mini_user::exec("exec_child");
            return 99;
        }
        let mut status = 0;
        assert_eq!(mini_user::waitpid(child as usize, &mut status), child);
        assert_eq!(status, 23);
        assert_eq!(unsafe { (0x7fc000 as *const usize).read_volatile() }, 55);
    }
    mini_user::println!("USER parent status=23 rounds=6");
    0
}
