#![no_std]
#![no_main]
use mini_user::*;
#[path = "../file_output.rs"]
mod file_output;
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc < 2 {
        let _ = file_output::output(2, format_args!("usage: rm NAME...\n"));
        return 1;
    }
    let mut failed = false;
    for i in 1..argc {
        let Some(name) = (unsafe { arg(i, argc, argv) }) else {
            failed = true;
            continue;
        };
        let result = unlink(name);
        if result < 0 {
            failed = true;
            if file_output::output(
                2,
                format_args!("rm: {}: {} ({})\n", name, result, errno_name(result)),
            )
            .is_err()
            {
                failed = true;
            }
        } else if file_output::output(1, format_args!("rm: removed {}\n", name)).is_err() {
            failed = true;
        }
    }
    i32::from(failed)
}
