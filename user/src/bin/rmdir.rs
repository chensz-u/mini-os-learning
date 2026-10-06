#![no_std]
#![no_main]
use mini_user::*;
#[path = "../file_output.rs"]
mod file_output;
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc < 2 {
        let _ = file_output::output(2, format_args!("usage: rmdir PATH...\n"));
        return 1;
    }
    let mut failed = false;
    for i in 1..argc {
        let Some(path) = (unsafe { arg(i, argc, argv) }) else {
            failed = true;
            continue;
        };
        let result = rmdir(path);
        if result < 0 {
            failed = true;
            let _ = file_output::output(
                2,
                format_args!("rmdir: {}: {} ({})\n", path, result, errno_name(result)),
            );
        } else if file_output::output(1, format_args!("rmdir: removed {}\n", path)).is_err() {
            failed = true;
        }
    }
    i32::from(failed)
}
