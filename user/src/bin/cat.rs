#![no_std]
#![no_main]

use mini_user::*;

fn copy_stream(input: usize) -> i32 {
    let mut buffer = [0u8; 512];
    loop {
        let count = read(input, &mut buffer);
        if count == 0 {
            return 0;
        }
        if count < 0 {
            println_to(2, format_args!("cat: read failed={}", count));
            return 1;
        }
        if let Err(error) = write_all(1, &buffer[..count as usize]) {
            println_to(2, format_args!("cat: write failed={}", error.errno));
            return 1;
        }
    }
}

// Bound resident file data to four pages, including when stdout is a slow pipe.
fn mapped_output(input: usize) -> Result<(), isize> {
    let length = fstat(input)?.size_bytes as usize;
    let mut offset = 0;
    while offset < length {
        let size = (length - offset).min(4 * 4096);
        let base = mmap(size, PROT_READ, MAP_PRIVATE, input, offset);
        if base < 0 {
            return Err(base);
        }
        // Use the syscall's checked copy-in path, including short pipe writes.
        // The file can be truncated between fstat and the first page fault.
        let mut done = 0;
        let mut error = None;
        while done < size {
            let n = syscall(WRITE, [1, base as usize + done, size - done]);
            if n <= 0 {
                error = Some(if n == 0 { EIO } else { n });
                break;
            }
            done += n as usize;
        }
        // The synchronous write no longer holds a pointer into this window.
        let released = unsafe { munmap(base as usize, size) };
        if let Some(errno) = error {
            return Err(errno);
        }
        if released < 0 {
            return Err(released);
        }
        offset += size;
    }
    Ok(())
}

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc == 1 {
        return copy_stream(0);
    }
    let mapped = argc == 3 && unsafe { arg(1, argc, argv) } == Some("--map");
    if argc != 2 && !mapped {
        println_to(2, format_args!("usage: cat [--map] [file]"));
        return 2;
    }
    let Some(name) = (unsafe { arg(argc - 1, argc, argv) }) else {
        return 2;
    };
    let fd = open(name, OPEN_READ_ONLY);
    if fd < 0 {
        println_to(2, format_args!("cat: open failed={}", fd));
        return 1;
    }
    let result = if mapped {
        match mapped_output(fd as usize) {
            Ok(()) => 0,
            Err(error) => {
                println_to(
                    2,
                    format_args!("cat: mapped copy failed={} ({})", error, errno_name(error)),
                );
                1
            }
        }
    } else {
        copy_stream(fd as usize)
    };
    let closed = close(fd as usize);
    if closed < 0 && result == 0 {
        println_to(2, format_args!("cat: close failed={}", closed));
        return 1;
    }
    result
}
