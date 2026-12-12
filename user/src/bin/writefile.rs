#![no_std]
#![no_main]
use mini_user::*;

fn patch(fd: usize, offset: usize, text: &[u8]) -> Result<(), isize> {
    const PAGE: usize = 4096;
    let end = offset.checked_add(text.len()).ok_or(EINVAL)?;
    if text.is_empty() || end as u64 > fstat(fd)?.size_bytes {
        return Err(EINVAL);
    }
    let base = offset & !(PAGE - 1);
    let len = end - base;
    let address = mmap(len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, base);
    if address < 0 {
        return Err(address);
    }
    let start = address as usize;
    // The input lives on the user stack, outside this new mapping.
    unsafe {
        core::ptr::copy_nonoverlapping(
            text.as_ptr(),
            (start + (offset - base)) as *mut u8,
            text.len(),
        );
    }
    let sync = msync(start, len);
    let release = unsafe { munmap(start, len) };
    if sync < 0 {
        Err(sync)
    } else if release < 0 {
        Err(release)
    } else {
        Ok(())
    }
}

fn mapped(name: &str, offset: usize, text: &str) -> i32 {
    let fd = open(name, OPEN_READ_WRITE);
    let result = if fd < 0 {
        Err(fd)
    } else {
        let result = patch(fd as usize, offset, text.as_bytes());
        let closed = close(fd as usize);
        result.and(if closed < 0 { Err(closed) } else { Ok(()) })
    };
    if let Err(error) = result {
        println_to(
            2,
            format_args!(
                "writefile: mapped update failed={} ({})",
                error,
                errno_name(error)
            ),
        );
        return 1;
    }
    mini_user::println!(
        "[writefile] mapped {} offset={} bytes={}",
        name,
        offset,
        text.len()
    );
    0
}

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc == 5 && unsafe { arg(1, argc, argv) } == Some("--map") {
        let (Some(name), Some(offset), Some(text)) = (unsafe {
            (
                arg(2, argc, argv),
                arg(3, argc, argv).and_then(|s| s.parse::<usize>().ok()),
                arg(4, argc, argv),
            )
        }) else {
            return 2;
        };
        return mapped(name, offset, text);
    }
    if argc != 3 {
        mini_user::println!(
            "usage: writefile <file> <text> | writefile --map <file> <offset> <text>"
        );
        return 2;
    }
    let Some(name) = (unsafe { mini_user::arg(1, argc, argv) }) else {
        return 2;
    };
    let Some(text) = (unsafe { mini_user::arg(2, argc, argv) }) else {
        return 2;
    };
    let fd = mini_user::open(name, 1 | 512 | 1024);
    if fd < 0 {
        mini_user::println!("writefile: open failed={}", fd);
        return 1;
    }
    let result = mini_user::write(fd as usize, text.as_bytes());
    mini_user::close(fd as usize);
    if result != text.len() as isize {
        mini_user::println!("writefile: write failed={}", result);
        return 1;
    }
    mini_user::println!("[writefile] {} bytes={}", name, result);
    0
}
