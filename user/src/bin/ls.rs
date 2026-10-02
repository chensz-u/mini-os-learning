#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut entries = [FileInfo::default(); 64];
    let count = syscall(READDIR, [0, entries.as_mut_ptr() as usize, entries.len()]);
    if count < 0 {
        println!("ls: {} ({})", count, errno_name(count));
        return 1;
    }
    for entry in &entries[..count as usize] {
        let len = entry.name.iter().position(|&b| b == 0).unwrap_or(32);
        println!(
            "{} {}",
            core::str::from_utf8(&entry.name[..len]).unwrap_or("?"),
            entry.size
        );
    }
    0
}
