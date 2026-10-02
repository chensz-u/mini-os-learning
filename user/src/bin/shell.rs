#![no_std]
#![no_main]
use mini_user::*;
fn execute(line: &str) {
    if line.is_empty() {
        return;
    }
    if line == "help" {
        println!(
            "help hello sum <a> <b> cat <file> writefile <file> <text> fault fscheck shutdown"
        );
        return;
    }
    if line == "shutdown" {
        syscall(SHUTDOWN, [0; 3]);
        return;
    }
    let child = fork();
    if child < 0 {
        println!("[shell] fork failed={}", child);
        return;
    }
    if child == 0 {
        let error = exec(line);
        println!("[shell] exec failed={}", error);
        exit(127);
    }
    let mut status = 0;
    let result = waitpid(child as usize, &mut status);
    if result < 0 {
        println!("[shell] wait failed={}", result);
    } else {
        println!("[shell] child exit={}", status);
    }
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    println!("[shell] user mode ready; type help");
    print!("mini-os> ");
    let mut line = [0u8; 256];
    let mut len = 0;
    let mut overflow = false;
    loop {
        let mut byte = [0u8; 1];
        let count = read(0, &mut byte);
        if count == 0 {
            yield_now();
            continue;
        }
        if count < 0 {
            return 1;
        }
        match byte[0] {
            b'\r' | b'\n' => {
                println!();
                if overflow {
                    println!("[shell] line too long");
                } else {
                    match core::str::from_utf8(&line[..len]) {
                        Ok(text) => execute(text.trim()),
                        Err(_) => println!("[shell] invalid UTF-8"),
                    }
                }
                len = 0;
                overflow = false;
                print!("mini-os> ");
            }
            8 | 127 => {
                if len > 0 && !overflow {
                    len -= 1;
                    print!("\x08 \x08");
                }
            }
            b if b >= 32 => {
                if len == 255 {
                    overflow = true;
                } else if !overflow {
                    line[len] = b;
                    len += 1;
                    let _ = write(1, &[b]);
                }
            }
            _ => {}
        }
    }
}
