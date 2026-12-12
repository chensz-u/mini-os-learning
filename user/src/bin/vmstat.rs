#![no_std]
#![no_main]
use mini_user::*;

const PAGE: usize = 4096;

fn report_map(path: Option<&str>) -> Result<i32, isize> {
    let before = vmstat();
    let (source, first, raw) = if let Some(name) = path {
        let fd = open(name, OPEN_READ_ONLY);
        if fd < 0 {
            return Err(fd);
        }
        let mut byte = [0];
        let n = read(fd as usize, &mut byte);
        if n != 1 {
            let closed = close(fd as usize);
            if n < 0 {
                return Err(n);
            }
            if closed < 0 {
                return Err(closed);
            }
            println_to(2, format_args!("vmstat map: empty file"));
            return Ok(1);
        }
        let mapping = mmap(PAGE, PROT_READ, MAP_PRIVATE, fd as usize, 0);
        let closed = close(fd as usize);
        if closed < 0 {
            return Err(closed);
        }
        ("file", byte[0], mapping)
    } else {
        (
            "anon",
            0,
            mmap(PAGE, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, usize::MAX, 0),
        )
    };
    if raw < 0 {
        return Err(raw);
    }
    let start = raw as usize;
    let sample = || -> Result<u8, isize> {
        let mut resident = [0];
        check(mincore(start, PAGE, &mut resident))?;
        Ok(resident[0])
    };
    let cold = sample()?;
    // The process owns this page. End each access before changing permissions,
    // discarding the private copy, or releasing the address.
    let (observed, private, reloaded, hot, dropped, again) = unsafe {
        let ptr = start as *mut u8;
        let observed = ptr.read_volatile();
        let hot = sample()?;
        check(mprotect(start, PAGE, PROT_READ | PROT_WRITE))?;
        ptr.write_volatile(!observed);
        let private = ptr.read_volatile();
        check(madvise(start, PAGE, MADV_DONTNEED))?;
        let dropped = sample()?;
        let reloaded = ptr.read_volatile();
        let again = sample()?;
        check(munmap(start, PAGE))?;
        (observed, private, reloaded, hot, dropped, again)
    };
    let after = vmstat();
    if observed != first
        || private != !first
        || reloaded != first
        || (cold, hot, dropped, again) != (0, 1, 0, 1)
        || after.resident_pages != before.resident_pages
        || after.heap_limit != before.heap_limit
    {
        return Err(EIO);
    }
    println!(
        "vmstat map source={} first={} private={} reload={} resident={}/{}/{}/{} released=1",
        source, observed, private, reloaded, cold, hot, dropped, again
    );
    Ok(0)
}

fn check(result: isize) -> Result<(), isize> {
    if result < 0 {
        Err(result)
    } else {
        Ok(())
    }
}

#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc > 1 {
        let op = unsafe { arg(1, argc, argv) };
        let name = unsafe { arg(2, argc, argv) };
        if op != Some("map") || argc > 3 || (argc == 3 && name.is_none()) {
            println_to(2, format_args!("usage: vmstat [map [FILE]]"));
            return 2;
        }
        return match report_map(name) {
            Ok(code) => code,
            Err(err) => {
                println_to(2, format_args!("vmstat map: {} ({})", err, errno_name(err)));
                1
            }
        };
    }
    let m = vmstat();
    println!(
        "vmstat v{}: physical={} data={} tables={} peak={}",
        m.version, m.global_frames, m.global_data_frames, m.global_table_frames, m.peak_frames
    );
    println!(
        "process: resident={} shared={} cow={} heap_virtual={} heap_resident={}",
        m.resident_pages, m.shared_pages, m.cow_pages, m.heap_reserved_pages, m.heap_resident_pages
    );
    println!("events: global_copies={} unique_reuses={} lazy={} process_copies={} process_lazy={} mode={}", m.cow_copies, m.cow_reuses, m.lazy_allocations, m.process_cow_copies, m.process_lazy, m.fork_mode);
    println!(
        "heap: base={:#x} break={:#x} limit={:#x}",
        m.heap_base, m.brk, m.heap_limit
    );
    0
}
