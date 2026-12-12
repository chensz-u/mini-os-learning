#![no_std]
#![no_main]

// Two independent processes compare actual heap bytes with a small model kept on their stacks.
use core::panic::PanicInfo;
use minios_user_probe::{
    TASK_WAITING, TaskInfo, brk, exit, fork, getpid, taskinfo, waitpid, yield_now,
};

const PAGES: usize = 64;
const SAMPLES: usize = PAGES * 2;
const STEPS: usize = 512;

fn page(index: usize) -> usize {
    [0x1f8000, 0x3f8000, 0x5f8000, 0x7eb000][index / 16] + (index % 16) * 4096
}

fn sample(index: usize) -> *mut u8 {
    (page(index / 2) + (index % 2) * 4095) as *mut u8
}

fn resize(base: usize, count: usize) {
    let end = if count == 0 {
        base
    } else {
        page(count - 1) + 4096
    };
    assert_eq!(brk(end), end as isize);
    assert_eq!(brk(0), end as isize);
}

fn trace(seed: u32, base: usize, model: &mut [u8; SAMPLES]) -> u16 {
    let mut random = seed;
    let mut pages = PAGES;
    let mut digest = 0u16;
    for _ in 0..STEPS {
        random = random.wrapping_mul(1664525).wrapping_add(1013904223);
        if random >> 29 == 0 || pages == 0 {
            pages = (random as usize >> 8) % (PAGES + 1);
            resize(base, pages);
            model[2 * pages..].fill(0);
        } else {
            let index = (random as usize >> 8) % (pages * 2);
            let actual = unsafe { sample(index).read_volatile() };
            assert_eq!(actual, model[index]);
            digest = digest.rotate_left(3) ^ (actual as u16 + index as u16);
            if random & 0x80000000 != 0 {
                let value = random as u8;
                unsafe { sample(index).write_volatile(value) };
                model[index] = value;
            }
        }
    }
    resize(base, PAGES);
    for (index, &value) in model.iter().enumerate() {
        let actual = unsafe { sample(index).read_volatile() };
        assert_eq!(actual, value);
        digest = digest.rotate_left(3) ^ u16::from(actual);
    }
    digest
}

#[unsafe(no_mangle)]
extern "C" fn _start(seed: usize) -> ! {
    let parent = getpid() as usize;
    if taskinfo(&mut []) != 0 {
        exit(187);
    }
    let base = brk(0);
    assert!(base > 0 && (base as usize) < page(0));
    let base = base as usize;
    resize(base, PAGES);
    let mut expected = [0; SAMPLES];
    for i in (0..SAMPLES).step_by(5) {
        let value = (i + 1) as u8;
        unsafe { sample(i).write_volatile(value) };
        expected[i] = value;
    }
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        let mut tasks = [TaskInfo::default(); 8];
        for _ in 0..10000 {
            let count = taskinfo(&mut tasks);
            assert!((0..=8).contains(&count));
            if tasks[..count as usize]
                .iter()
                .any(|t| t.pid == parent && t.state == TASK_WAITING)
            {
                let digest = trace(seed as u32, base, &mut expected);
                exit(65536 + i32::from(digest));
            }
            yield_now();
        }
        exit(184);
    }
    trace(!(seed as u32), base, &mut expected);
    let mut status = 0;
    assert_eq!(waitpid(child, &mut status), child);
    assert!((65536..=131071).contains(&status));
    for (index, &value) in expected.iter().enumerate() {
        assert_eq!(unsafe { sample(index).read_volatile() }, value);
    }
    resize(base, 0);
    exit(23)
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    exit(185)
}
