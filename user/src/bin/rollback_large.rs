#![no_std]
#![no_main]
const CONFIG: &str = "large";
// Three physically separate user data pages, retained by volatile accesses.
static mut MARKS: [usize; 1536] = [0; 1536];
fn markers() -> [*mut usize; 3] {
    let base = core::ptr::addr_of_mut!(MARKS) as *mut usize;
    [base, unsafe { base.add(512) }, unsafe { base.add(1024) }]
}
include!("../rollback_probe.rs");
