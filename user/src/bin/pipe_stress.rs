#![no_std]
#![no_main]

use mini_user::*;

const TOTAL: usize = 96 * 1024;
const HALF: usize = TOTAL / 2;
const COMPETITION_BYTES: usize = 16 * 1024;
const PIPE_CAPACITY: usize = 1024;

fn sample(index: usize) -> u8 {
    match index % 13 {
        0 => 0,
        1 => 0xff,
        2 => b'\n',
        n => ((index * 37 + n * 11) & 0xff) as u8,
    }
}

fn info() -> [TaskInfo; 8] {
    let mut tasks = [TaskInfo::default(); 8];
    let count = syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, 8]);
    assert!(count >= 0 && count <= 8);
    tasks
}

fn resources() -> MemoryInfo {
    let mut info = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut info as *mut _ as usize, 0, 0]), 0);
    info
}

fn reader(fd: usize) -> i32 {
    let mut bytes = [0u8; 512];
    let (mut total, mut sum) = (0usize, 0u64);
    loop {
        let count = read(fd, &mut bytes);
        if count == 0 {
            break;
        }
        if count < 0 {
            return 51;
        }
        for &byte in &bytes[..count as usize] {
            if total >= TOTAL || byte != sample(total) {
                return 52;
            }
            total += 1;
            sum = sum.wrapping_add(byte as u64);
        }
    }
    if total != TOTAL {
        return 53;
    }
    println_to(
        2,
        format_args!("USER pipe reader bytes={} sum={}", total, sum),
    );
    0
}

fn write_range(fd: usize, start: usize, end: usize) -> u64 {
    let mut total = start;
    let mut sum = 0u64;
    let mut bytes = [0u8; 512];
    while total < end {
        let count = core::cmp::min(bytes.len(), end - total);
        for (offset, byte) in bytes[..count].iter_mut().enumerate() {
            *byte = sample(total + offset);
            sum = sum.wrapping_add(*byte as u64);
        }
        assert_eq!(write_all(fd, &bytes[..count]), Ok(()));
        total += count;
    }
    sum
}

fn competition_byte(writer: usize, index: usize) -> u8 {
    (((index % 128) as u8) << 1) | writer as u8
}

fn contest_writer(gate: [usize; 2], data: [usize; 2], writer: usize) -> ! {
    assert_eq!(close(data[0]), 0);
    assert_eq!(close(gate[1]), 0);
    let mut permit = [0u8; 1];
    if read(gate[0], &mut permit) != 1 || permit[0] != 1 {
        exit(70 + writer as i32);
    }
    assert_eq!(close(gate[0]), 0);
    let mut bytes = [0u8; 512];
    let mut offset = 0;
    let mut sum = 0u64;
    while offset < COMPETITION_BYTES {
        let count = core::cmp::min(bytes.len(), COMPETITION_BYTES - offset);
        for (index, byte) in bytes[..count].iter_mut().enumerate() {
            *byte = competition_byte(writer, offset + index);
            sum += *byte as u64;
        }
        assert_eq!(write_all(data[1], &bytes[..count]), Ok(()));
        offset += count;
    }
    assert_eq!(close(data[1]), 0);
    println_to(
        2,
        format_args!(
            "USER pipe competition writer{} pid={} bytes={} sum={}",
            writer,
            getpid(),
            COMPETITION_BYTES,
            sum
        ),
    );
    exit(60 + writer as i32);
}

fn simultaneous_writer_competition() {
    let mut data = [0usize; 2];
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut data), 0);
    assert_eq!(pipe(&mut gate), 0);

    let writer0 = fork();
    assert!(writer0 >= 0);
    if writer0 == 0 {
        contest_writer(gate, data, 0);
    }
    let writer1 = fork();
    assert!(writer1 >= 0);
    if writer1 == 0 {
        contest_writer(gate, data, 1);
    }

    assert_eq!(close(gate[0]), 0);
    assert_eq!(close(data[1]), 0);
    assert_eq!(write_all(gate[1], &[1, 1]), Ok(()));
    assert_eq!(close(gate[1]), 0);
    yield_now();

    let mut waiting = false;
    for _ in 0..128 {
        let tasks = info();
        let state0 = tasks.iter().find(|task| task.pid == writer0 as usize);
        let state1 = tasks.iter().find(|task| task.pid == writer1 as usize);
        if state0.is_some_and(|task| task.state == TASK_WAITING)
            && state1.is_some_and(|task| task.state == TASK_WAITING)
        {
            waiting = true;
            break;
        }
        yield_now();
    }
    assert!(
        waiting,
        "both competition writers did not block on the full pipe"
    );
    println!(
        "USER pipe competition waiting writer0={} writer1={} capacity=full",
        writer0, writer1
    );

    let mut counts = [0usize; 2];
    let mut sums = [0u64; 2];
    let mut bytes = [0u8; 512];
    while counts[0] + counts[1] < COMPETITION_BYTES * 2 {
        let count = read(data[0], &mut bytes);
        assert!(count > 0, "competition pipe reached EOF before all data");
        for &byte in &bytes[..count as usize] {
            let writer = (byte & 1) as usize;
            let sequence = (byte >> 1) as usize;
            assert_eq!(sequence, counts[writer] % 128, "writer byte order changed");
            counts[writer] += 1;
            sums[writer] += byte as u64;
        }
    }
    assert_eq!(counts, [COMPETITION_BYTES; 2]);
    assert_eq!(read(data[0], &mut bytes), 0);
    assert_eq!(close(data[0]), 0);

    let mut status = -1;
    assert_eq!(waitpid(writer0 as usize, &mut status), writer0);
    assert_eq!(status, 60);
    assert_eq!(waitpid(writer1 as usize, &mut status), writer1);
    assert_eq!(status, 61);
    println!(
        "USER pipe competition stream bytes={} writer0={} writer1={} sum0={} sum1={} ordered=ok",
        COMPETITION_BYTES * 2,
        counts[0],
        counts[1],
        sums[0],
        sums[1]
    );
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let baseline = resources();
    println!(
        "USER pipe resource-baseline frames={} heap={}",
        baseline.frames, baseline.used
    );
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    let mut gate = [0usize; 2];
    assert_eq!(pipe(&mut gate), 0);
    let peer = fork();
    assert!(peer >= 0);
    if peer == 0 {
        close(ends[0]);
        close(ends[1]);
        close(gate[0]);
        close(gate[1]);
        yield_now();
        println_to(2, format_args!("USER pipe peer progress=ok"));
        return 42;
    }
    let reader_pid = fork();
    assert!(reader_pid >= 0);
    if reader_pid == 0 {
        close(ends[1]);
        close(gate[0]);
        close(gate[1]);
        return reader(ends[0]);
    }
    let writer2_pid = fork();
    assert!(writer2_pid >= 0);
    if writer2_pid == 0 {
        close(ends[0]);
        close(gate[1]);
        let mut permit = [0u8; 1];
        if read(gate[0], &mut permit) != 1 || permit[0] != 1 {
            exit(61);
        }
        close(gate[0]);
        let sum = write_range(ends[1], HALF, TOTAL);
        assert_eq!(close(ends[1]), 0);
        println_to(
            2,
            format_args!("USER pipe writer2 bytes={} sum={}", HALF, sum),
        );
        exit(44);
    }
    close(ends[0]);
    close(gate[0]);
    yield_now();
    assert!(info()
        .iter()
        .any(|task| task.pid == reader_pid as usize && task.state == TASK_WAITING));
    println!(
        "USER pipe start writer={} writer2={} reader={}",
        getpid(),
        writer2_pid,
        reader_pid
    );

    let sum = write_range(ends[1], 0, HALF);
    let stream_sum = sum.wrapping_add(write_range_checksum(HALF, TOTAL));
    assert_eq!(write_all(gate[1], &[1]), Ok(()));
    assert_eq!(close(gate[1]), 0);
    assert_eq!(close(ends[1]), 0);
    let mut status = -1;
    assert_eq!(waitpid(writer2_pid as usize, &mut status), writer2_pid);
    assert_eq!(status, 44);
    assert_eq!(waitpid(reader_pid as usize, &mut status), reader_pid);
    assert_eq!(status, 0);
    assert_eq!(waitpid(peer as usize, &mut status), peer);
    assert_eq!(status, 42);
    simultaneous_writer_competition();
    let final_state = resources();
    assert_eq!(final_state.frames, baseline.frames);
    assert_eq!(final_state.used, baseline.used);
    println!(
        "USER pipe resources frames={} heap={} restored=ok",
        final_state.frames, final_state.used
    );
    println!(
        "USER pipe stream bytes={} sum={} verified=binary-fifo",
        TOTAL, stream_sum
    );
    0
}

fn write_range_checksum(start: usize, end: usize) -> u64 {
    (start..end).map(|index| sample(index) as u64).sum()
}
