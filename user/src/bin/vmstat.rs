#![no_std]
#![no_main]
use mini_user::*;

#[path = "vmstat/deadline.rs"]
mod deadline;
#[path = "vmstat/relay.rs"]
mod relay;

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

// Each invocation owns its range until the callback has stopped using it.
// The writer exits directly. Its inherited mappings are released by exit.
fn anonymous<T>(
    mode: usize,
    size: usize,
    use_pages: impl FnOnce(usize) -> Result<T, isize>,
) -> Result<T, isize> {
    let raw = mmap(
        size,
        PROT_READ | PROT_WRITE,
        mode | MAP_ANONYMOUS,
        usize::MAX,
        0,
    );
    check(raw)?;
    let result = use_pages(raw as usize);
    let released = unsafe { munmap(raw as usize, size) };
    let value = result?;
    check(released)?;
    Ok(value)
}

fn report_share() -> Result<i32, isize> {
    let before = vmstat();
    let initial = 41u8;
    let (shared, private, second, cold, hot) = anonymous(MAP_SHARED, 2 * PAGE, |base| {
        anonymous(MAP_PRIVATE, PAGE, |private| {
            let first = base as *mut u8;
            let next = (base + PAGE) as *mut u8;
            let own = private as *mut u8;
            // The parent and child take turns. The child alone touches the
            // second page before waitpid. No Rust reference crosses fork.
            unsafe {
                first.write_volatile(initial);
                own.write_volatile(initial);
            }
            let pid = fork();
            check(pid)?;
            if pid == 0 {
                unsafe {
                    if first.read_volatile() != initial
                        || own.read_volatile() != initial
                        || next.read_volatile() != 0
                    {
                        exit(1);
                    }
                    first.write_volatile(initial + 1);
                    own.write_volatile(initial + 1);
                    next.write_volatile(7);
                    exit(own.read_volatile() as i32);
                }
            }
            let mut status = 0;
            let collected = waitpid(pid as usize, &mut status);
            check(collected)?;
            if collected != pid || status != 42 {
                return Err(EIO);
            }
            let mut cold = [0; 2];
            let mut hot = [0; 2];
            check(mincore(base, 2 * PAGE, &mut cold))?;
            let values = unsafe {
                (
                    first.read_volatile(),
                    own.read_volatile(),
                    next.read_volatile(),
                )
            };
            check(mincore(base, 2 * PAGE, &mut hot))?;
            Ok((values.0, values.1, values.2, cold, hot))
        })
    })?;
    let after = vmstat();
    if (shared, private, second) != (42, 41, 7)
        || (cold, hot) != ([1, 0], [1, 1])
        || after.resident_pages != before.resident_pages
        || after.heap_limit != before.heap_limit
    {
        return Err(EIO);
    }
    println!(
        "vmstat share initial={} shared={} private={} second={} resident={}{}/{}{} released=3",
        initial, shared, private, second, cold[0], cold[1], hot[0], hot[1]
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
        let op = unsafe { arg(1, argc, argv) }.unwrap_or("");
        let name = unsafe { arg(2, argc, argv) };
        let result = match (op, argc) {
            ("map", 2) => report_map(None),
            ("map", 3) if name.is_some() => report_map(name),
            ("share", 2) => report_share(),
            ("relay", 2) => relay::run(),
            ("wait", 3) => deadline::run(name.unwrap_or("")),
            _ => {
                println_to(
                    2,
                    format_args!("usage: vmstat [map [FILE] | share | relay | wait MS]"),
                );
                return 2;
            }
        };
        return match result {
            Ok(code) => code,
            Err(err) => {
                println_to(
                    2,
                    format_args!("vmstat {}: {} ({})", op, err, errno_name(err)),
                );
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
