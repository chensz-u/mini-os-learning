#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let m = vmstat();
    assert_eq!(m.brk, m.heap_base);
    assert_eq!(m.heap_reserved_pages, 0);
    assert_eq!(m.heap_resident_pages, 0);
    assert_eq!(m.process_lazy, 0);
    assert_eq!(m.process_cow_copies, 0);
    println!("USER vm exec heap=reset counters=reset exit=73");
    73
}
