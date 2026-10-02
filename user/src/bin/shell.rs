#![no_std]
#![no_main]
use mini_user::*;
fn execute(line: &str) {
    if line.is_empty() {
        return;
    }
    if line == "help" {
        println!(
            "help hello sum <a> <b> cat <file> writefile <file> <text> fault fscheck shutdown; ls ps free history"
        );
        return;
    }
    if line == "shutdown" {
        syscall(SHUTDOWN, [0; 3]);
        return;
    }
    let child = fork();
    if child < 0 {
        println!("[shell] fork failed={} ({})", child, errno_name(child));
        return;
    }
    if child == 0 {
        let error = exec(line);
        println!("[shell] exec failed={} ({})", error, errno_name(error));
        exit(127);
    }
    let mut status = 0;
    let result = waitpid(child as usize, &mut status);
    if result < 0 {
        println!("[shell] wait failed={} ({})", result, errno_name(result));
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
    let mut history = [[0u8; 255]; 8];
    let mut lengths = [0usize; 8];
    let mut history_count = 0usize;
    let mut escape = 0u8;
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
        // Consume terminal CSI sequences (including arrows) without inserting bytes.
        if escape != 0 {
            if escape == 1 {
                escape = if byte[0] == b'[' { 2 } else { 0 };
            } else if (b'@'..=b'~').contains(&byte[0]) {
                escape = 0;
            }
            continue;
        }
        match byte[0] {
            27 => {
                escape = 1;
            }
            b'\r' | b'\n' => {
                println!();
                if overflow {
                    println!("[shell] line too long");
                } else {
                    match core::str::from_utf8(&line[..len]) {
                        Ok(text) => {
                            let text = text.trim();
                            if text == "history" {
                                for index in history_count.saturating_sub(8)..history_count {
                                    let slot = index % 8;
                                    println!(
                                        "{} {}",
                                        index + 1,
                                        core::str::from_utf8(&history[slot][..lengths[slot]])
                                            .unwrap()
                                    );
                                }
                            } else if !text.is_empty() {
                                let slot = history_count % 8;
                                history[slot][..text.len()].copy_from_slice(text.as_bytes());
                                lengths[slot] = text.len();
                                history_count += 1;
                                execute(text);
                            }
                        }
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
                    while len > 0 && line[len] & 0xc0 == 0x80 {
                        len -= 1;
                    }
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
