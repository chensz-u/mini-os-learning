#![no_std]
#![no_main]

use core::{hint::black_box, panic::PanicInfo, ptr};
use minios_user_probe::{
    ECHILD, TASK_WAITING, TaskInfo, exit, fork, getpid, taskinfo, waitpid, yield_now,
};

static mut DATA: usize = 73;

#[unsafe(no_mangle)]
extern "C" fn _start(initial_pid: usize) -> ! {
    assert_eq!(getpid(), initial_pid as isize);
    let base = minios_user_probe::brk(0);
    if base <= 0 {
        exit(182);
    }
    let base = base as usize;
    assert_eq!(minios_user_probe::sbrk(-(base as isize)), -22);
    assert_eq!(minios_user_probe::brk(0), base as isize);
    let Ok(initial) = minios_user_probe::vmstat() else {
        exit(188)
    };
    assert_eq!(
        (
            initial.version,
            initial.heap_base,
            initial.brk,
            initial.heap_limit
        ),
        (1, base, base, 0x7fb000)
    );
    assert_eq!(
        (
            initial.heap_reserved_pages,
            initial.heap_resident_pages,
            initial.process_lazy
        ),
        (0, 0, 0)
    );
    assert_eq!(
        initial.global_frames,
        initial.global_data_frames + initial.global_table_frames
    );
    assert!(initial.peak_frames >= initial.global_frames);
    let size = core::mem::size_of::<minios_user_probe::VmInfo>();
    unsafe {
        assert_eq!(minios_user_probe::vmstat_raw(ptr::null_mut(), size, 2), -22);
        assert_eq!(
            minios_user_probe::vmstat_raw(ptr::null_mut(), size - 1, 1),
            -22
        );
        assert_eq!(minios_user_probe::vmstat_raw(ptr::null_mut(), size, 1), -14);
    }
    assert_eq!(minios_user_probe::brk(base - 1), -22);
    assert_eq!(minios_user_probe::brk(usize::MAX), -22);
    let end = 0x401001;
    assert!(base < 0x3ff000);
    assert_eq!(minios_user_probe::brk(end), end as isize);
    assert_eq!(minios_user_probe::sbrk(0), end as isize);
    for increment in [-(end as isize), isize::MIN, isize::MAX] {
        assert_eq!(minios_user_probe::sbrk(increment), -22);
        assert_eq!(minios_user_probe::brk(0), end as isize);
    }
    let reserved = minios_user_probe::vmstat().unwrap();
    assert_eq!(reserved.heap_reserved_pages, (end - base).div_ceil(4096));
    assert_eq!(reserved.global_frames, initial.global_frames);
    assert_eq!(reserved.resident_pages, initial.resident_pages);
    let payload = 0x200000 as *mut u8;
    unsafe {
        assert_eq!(payload.read_volatile(), 0);
        payload.write_volatile(71);
    }
    let tail = (end - 1) as *mut u8;
    unsafe {
        tail.write_volatile(0x5a);
    }
    let resident = minios_user_probe::vmstat().unwrap();
    assert_eq!(
        (resident.process_lazy, resident.heap_resident_pages),
        (2, 2)
    );
    assert_eq!(resident.global_data_frames, initial.global_data_frames + 2);
    for round in 1..=64usize {
        let canary = [round, 0x55aa, initial_pid, 0x11223344];
        unsafe {
            ptr::addr_of_mut!(DATA).write_volatile(round);
        }
        let child = fork();
        if child < 0 {
            exit(186);
        }
        if child == 0 {
            assert_ne!(getpid(), initial_pid as isize);
            let mut observed = false;
            let mut tasks = [TaskInfo::default(); 8];
            for _ in 0..10000 {
                let count = taskinfo(&mut tasks);
                assert!((0..=8).contains(&count));
                if tasks[..count as usize]
                    .iter()
                    .any(|task| task.pid == initial_pid && task.state == TASK_WAITING)
                {
                    observed = true;
                    break;
                }
                yield_now();
            }
            assert!(observed);
            let before = minios_user_probe::vmstat().unwrap();
            assert_eq!(before.process_lazy, 0);
            assert!(before.fork_mode <= 1 && before.last_fork_tables >= 3);
            if before.fork_mode == 0 {
                assert!(before.shared_pages >= 2 && before.cow_pages >= 2);
                assert_eq!((before.last_fork_data, before.last_fork_bytes), (0, 0));
            } else {
                assert_eq!((before.shared_pages, before.cow_pages), (0, 0));
                assert_eq!(before.last_fork_data, before.resident_pages);
                assert_eq!(before.last_fork_bytes, before.resident_pages * 4096);
            }
            assert_eq!(minios_user_probe::brk(0), end as isize);
            unsafe {
                assert_eq!(tail.read_volatile(), 0x5a);
                tail.write_volatile(0xa5);
            }
            unsafe {
                assert_eq!(payload.read_volatile(), 71);
                payload.write_volatile(99);
            }
            let after = minios_user_probe::vmstat().unwrap();
            assert_eq!(
                after.process_cow_copies - before.process_cow_copies,
                if before.fork_mode == 0 { 2 } else { 0 }
            );
            assert_eq!(minios_user_probe::brk(base), base as isize);
            assert_eq!(minios_user_probe::vmstat().unwrap().heap_resident_pages, 0);
            unsafe {
                assert_eq!(ptr::addr_of!(DATA).read_volatile(), round);
                ptr::addr_of_mut!(DATA).write_volatile(round + 1000);
            }
            assert_eq!(black_box(canary), [round, 0x55aa, initial_pid, 0x11223344]);
            exit(37);
        }
        unsafe {
            ptr::addr_of_mut!(DATA).write_volatile(round + 2000);
        }
        let mut status = 0;
        if round == 1 {
            let address = 0x3ffffe as *mut u8;
            unsafe {
                assert_eq!(minios_user_probe::waitpid_unaligned(child, address), child);
                status = address.cast::<i32>().read_unaligned();
            }
        } else {
            assert_eq!(waitpid(child, &mut status), child);
        }
        assert_eq!(status, 37);
        unsafe {
            assert_eq!(tail.read_volatile(), 0x5a);
        }
        assert_eq!(waitpid(-1, &mut status), ECHILD);
        unsafe {
            assert_eq!(ptr::addr_of!(DATA).read_volatile(), round + 2000);
        }
        assert_eq!(black_box(canary), [round, 0x55aa, initial_pid, 0x11223344]);
        assert_eq!(getpid(), initial_pid as isize);
    }
    unsafe {
        assert_eq!(payload.read_volatile(), 71);
    }
    assert_eq!(minios_user_probe::brk(base), base as isize);
    assert_eq!(minios_user_probe::brk(end), end as isize);
    unsafe {
        assert_eq!(payload.read_volatile(), 0);
    }
    assert_eq!(
        minios_user_probe::sbrk(-((end - base) as isize)),
        end as isize
    );
    assert_eq!(minios_user_probe::brk(0), base as isize);
    exit(23)
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    exit(181)
}
