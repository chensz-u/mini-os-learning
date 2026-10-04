#![no_std]
#![no_main]
const CONFIG: &str = "small";
static mut MARKS: [usize; 3] = [0; 3];
fn markers() -> [*mut usize; 3] {
    let base = core::ptr::addr_of_mut!(MARKS) as *mut usize;
    [base, unsafe { base.add(1) }, unsafe { base.add(2) }]
}
include!("../rollback_probe.rs");
