#![no_std]
#![no_main]
use mini_user::*;

static mut HISTORY: [[u8; 255]; 8] = [[0; 255]; 8];
static mut HISTORY_LENGTHS: [usize; 8] = [0; 8];
static mut HISTORY_COUNT: usize = 0;

fn sync_file(path: &str) {
    let fd = open(path, OPEN_READ_ONLY);
    let result = if fd < 0 {
        fd
    } else {
        let synced = fsync(fd as usize);
        let closed = close(fd as usize);
        if synced < 0 {
            synced
        } else {
            closed
        }
    };
    if result < 0 {
        println_to(
            2,
            format_args!(
                "[shell] sync: {}: {} ({})",
                path,
                result,
                errno_name(result)
            ),
        );
    } else {
        println!("[shell] synced {}", path);
    }
}

#[inline(never)]
fn execute(line: &str) {
    if line.is_empty() {
        return;
    }
    let pipeline = match learning_core::pipeline::Pipeline::parse(line) {
        Ok(pipeline) => pipeline,
        Err(error) => {
            println_to(2, format_args!("[shell] syntax error: {:?}", error));
            return;
        }
    };
    let builtin = |name: &str| matches!(name, "help" | "history" | "shutdown" | "cd" | "sync");
    let first = pipeline.stage(0).unwrap();
    let args = first.command.args();
    if pipeline.len() == 1
        && first.input().is_none()
        && first.output().is_none()
        && builtin(args[0])
    {
        if args[0] == "cd" {
            if first.command.len() > 2 {
                println_to(2, format_args!("[shell] usage: cd [PATH]"));
            } else {
                let path = if first.command.len() == 1 {
                    "/"
                } else {
                    args[1]
                };
                let result = chdir(path);
                if result < 0 {
                    println_to(
                        2,
                        format_args!("[shell] cd: {}: {} ({})", path, result, errno_name(result)),
                    );
                }
            }
        } else if args[0] == "sync" {
            if first.command.len() != 2 {
                println_to(2, format_args!("[shell] usage: sync FILE"));
            } else {
                sync_file(args[1]);
            }
        } else if first.command.len() != 1 {
            println_to(2, format_args!("[shell] built-ins take no arguments"));
        } else if args[0] == "help" {
            println!("help history shutdown; cd [PATH]; sync FILE; pwd; ls [PATH] ps free df; mkdir PATH...; rmdir PATH...; rm NAME...; cat [file] | upper | wc; < input, > truncate, >> append");
        } else if args[0] == "shutdown" {
            syscall(SHUTDOWN, [0; 3]);
        }
        return;
    }
    for index in 0..pipeline.len() {
        let stage = pipeline.stage(index).unwrap();
        if builtin(stage.command.args()[0]) {
            println_to(
                2,
                format_args!("[shell] built-ins cannot run in pipelines or redirections"),
            );
            return;
        }
    }
    let _ = launch_pipeline(&pipeline);
}
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    println!("[shell] user mode ready; type help");
    print!("mini-os> ");
    let mut line = [0u8; 256];
    let mut len = 0;
    let mut overflow = false;
    let mut escape = 0u8;
    let mut can_block = true;
    loop {
        let mut byte = [0u8; 1];
        let count = if can_block {
            let result = read_wait(0, &mut byte);
            if result == ENOSYS {
                can_block = false;
                read(0, &mut byte)
            } else {
                result
            }
        } else {
            read(0, &mut byte)
        };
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
                                let count = unsafe { core::ptr::addr_of!(HISTORY_COUNT).read() };
                                for index in count.saturating_sub(8)..count {
                                    let slot = index % 8;
                                    let length = unsafe {
                                        *core::ptr::addr_of!(HISTORY_LENGTHS)
                                            .read()
                                            .get_unchecked(slot)
                                    };
                                    let entry =
                                        unsafe { &(*core::ptr::addr_of!(HISTORY))[slot][..length] };
                                    println!(
                                        "{} {}",
                                        index + 1,
                                        core::str::from_utf8(entry).unwrap()
                                    );
                                }
                            } else if !text.is_empty() {
                                unsafe {
                                    let count = core::ptr::addr_of_mut!(HISTORY_COUNT);
                                    let slot = *count % 8;
                                    (*core::ptr::addr_of_mut!(HISTORY))[slot][..text.len()]
                                        .copy_from_slice(text.as_bytes());
                                    (*core::ptr::addr_of_mut!(HISTORY_LENGTHS))[slot] = text.len();
                                    *count += 1;
                                }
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
