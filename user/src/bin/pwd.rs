#![no_std]
#![no_main]
use mini_user::*;
#[path = "../file_output.rs"]
mod file_output;
#[no_mangle]
pub extern "C" fn main(argc: usize, _: usize) -> i32 {
    if argc != 1 {
        let _ = file_output::output(2, format_args!("usage: pwd\n"));
        return 1;
    }
    let mut path = [0u8; PATH_MAX];
    let result = getcwd(&mut path);
    if result < 0 {
        let _ = file_output::output(
            2,
            format_args!("pwd: {} ({})\n", result, errno_name(result)),
        );
        return 1;
    }
    if result as usize > path.len() {
        return 1;
    }
    let Ok(text) = core::str::from_utf8(&path[..result as usize]) else {
        return 1;
    };
    i32::from(file_output::output(1, format_args!("{}\n", text)).is_err())
}
