#![no_std]
#![no_main]
use mini_user::{vm_support::*, *};
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let base = brk(0) as usize;
    let parent = getpid() as usize;
    let pages: usize = option_env!("MINI_OS_BENCH_PAGES")
        .unwrap_or("4")
        .parse()
        .unwrap();
    let written: usize = option_env!("MINI_OS_BENCH_WRITTEN")
        .unwrap_or("0")
        .parse()
        .unwrap();
    assert!([4, 16].contains(&pages) && [0, pages / 2, pages].contains(&written));
    {
        assert_eq!(brk(base + pages * PAGE), (base + pages * PAGE) as isize);
        for i in 0..pages {
            unsafe {
                put(base + i * PAGE, (i + 1) as u8);
            }
        }
        {
            let _ = vmstat();
            let baseline = memory();
            println!(
                "USER vmbench baseline pages={} written={} frames={} heap={}",
                pages, written, baseline.frames, baseline.used
            );
            let child = fork();
            assert!(child >= 0);
            if child == 0 {
                waiting(parent);
                // Observation stack is warmed separately from selected heap pages.
                let warm = vmstat();
                for i in 0..written {
                    unsafe {
                        put(base + i * PAGE, 99);
                    }
                }
                let after = vmstat();
                let copies = after.process_cow_copies - warm.process_cow_copies;
                assert_eq!(copies, if after.fork_mode == 0 { written } else { 0 });
                for i in 0..pages {
                    assert_eq!(
                        unsafe { byte(base + i * PAGE) },
                        if i < written { 99 } else { (i + 1) as u8 }
                    );
                }
                println!("USER vmbench writes pages={} written={} copies={} data={} tables={} peak={} mode={}", pages, written, copies, after.global_data_frames, after.global_table_frames, after.peak_frames, after.fork_mode);
                return 46;
            }
            // Child is still Ready: no explicit yield, only a short syscall sequence.
            let forked = vmstat();
            println!("USER vmbench fork pages={} written={} bytes={} data_delta={} table_delta={} mode={}", pages, written, forked.last_fork_bytes, forked.last_fork_data, forked.last_fork_tables, forked.fork_mode);
            reap(child, 46);
            let restored = memory();
            assert_eq!(restored.frames, baseline.frames);
            assert_eq!(restored.used, baseline.used);
            for i in 0..pages {
                assert_eq!(unsafe { byte(base + i * PAGE) }, (i + 1) as u8);
            }
            println!("USER vmbench recovered pages={} written={} frames={} heap={} data={} tables={} mode={}", pages, written, restored.frames, restored.used, vmstat().global_data_frames, vmstat().global_table_frames, vmstat().fork_mode);
        }
        assert_eq!(brk(base), base as isize);
    }
    println!("USER vmbench complete");
    0
}
