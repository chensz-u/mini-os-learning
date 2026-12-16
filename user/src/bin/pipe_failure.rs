#![no_std]
#![no_main]

use mini_user::*;

fn snapshot() -> MemoryInfo {
    let mut info = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut info as *mut _ as usize, 0, 0]), 0);
    info
}

fn vm_snapshot() -> VmInfo {
    let mut info = VmInfo::default();
    assert_eq!(
        syscall(
            VMSTAT,
            [
                &mut info as *mut _ as usize,
                core::mem::size_of::<VmInfo>(),
                1
            ]
        ),
        0
    );
    info
}

fn active_pipes() -> usize {
    let value = syscall(1101, [2, 0, 0]);
    assert!(value >= 0);
    value as usize
}

fn fd_capacity() {
    let fd = open("pipe-fd-space.txt", OPEN_READ_ONLY);
    assert_eq!(fd, 3);
    assert_eq!(close(fd as usize), 0);
    let mut all = [0usize; 13];
    for slot in &mut all {
        let opened = open("pipe-fd-space.txt", OPEN_READ_ONLY);
        assert!(opened >= 3);
        *slot = opened as usize;
    }
    assert_eq!(all[12], 15);
    assert_eq!(close(all[4]), 0);
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), EMFILE);
    let reused = open("pipe-fd-space.txt", OPEN_READ_ONLY);
    assert_eq!(reused, all[4] as isize);
    assert_eq!(close(reused as usize), 0);
    for (index, fd) in all.iter().enumerate() {
        if index != 4 {
            assert_eq!(close(*fd), 0);
        }
    }
}

fn pool_exhaustion() {
    let mut ends = [[0usize; 2]; 6];
    for pair in &mut ends {
        assert_eq!(pipe(pair), 0);
    }
    assert_eq!(active_pipes(), 6);
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        for _ in 0..32 {
            yield_now();
        }
        exit(0);
    }
    for pair in ends {
        close(pair[0]);
        close(pair[1]);
    }
    let mut extra = [0usize; 2];
    assert_eq!(pipe(&mut extra), ENFILE);
    let mut status = -1;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, 0);
    assert_eq!(active_pipes(), 0);
    assert_eq!(pipe(&mut extra), 0);
    assert_eq!(close(extra[0]), 0);
    assert_eq!(close(extra[1]), 0);
}

fn pipe_array_failures() {
    assert_eq!(syscall(PIPE, [0, 0, 0]), EFAULT);
    let old = brk(0);
    assert!(old > 0);
    let mut boundary = (old as usize + 0x3fffff) & !0x3fffff;
    if boundary <= old as usize {
        boundary += 0x400000;
    }
    let end = boundary + 8;
    assert!(brk(end) as usize == end);
    let address = boundary - 8;
    assert!(syscall(1100, [30, address, 0]) > 0);
    assert!(syscall(1100, [30, boundary, 0]) > 0);
    let baseline = snapshot();
    let vm_baseline = vm_snapshot();
    println!(
        "USER pipe cross-page baseline frames={} heap={} data={} tables={} leaves={}",
        baseline.frames,
        baseline.used,
        vm_baseline.global_data_frames,
        vm_baseline.global_table_frames,
        vm_baseline.resident_pages
    );
    assert_eq!(syscall(1100, [18, 3, 0]), 0);
    assert_eq!(syscall(PIPE, [address, 0, 0]), ENOMEM);
    let attempts = syscall(1100, [12, 0, 0]);
    let fired = syscall(1100, [13, 0, 0]);
    let installed = syscall(1100, [23, 0, 0]);
    let undone = syscall(1100, [24, 0, 0]);
    let active = syscall(1100, [14, 0, 0]);
    assert_eq!(
        (attempts, fired, installed, undone, active),
        (4, 1, 1, 1, 0)
    );
    let rolled_back = snapshot();
    let rollback_vm = vm_snapshot();
    assert_eq!(rolled_back.frames, baseline.frames);
    assert_eq!(rolled_back.used, baseline.used);
    assert_eq!(
        rollback_vm.global_data_frames,
        vm_baseline.global_data_frames
    );
    assert_eq!(
        rollback_vm.global_table_frames,
        vm_baseline.global_table_frames
    );
    assert_eq!(rollback_vm.resident_pages, vm_baseline.resident_pages);
    assert_eq!(active_pipes(), 0);
    println!(
        "USER pipe cross-page rollback frames={} heap={} data={} tables={} leaves={} attempts={} fired={} install={} undo={} active={}",
        rolled_back.frames,
        rolled_back.used,
        rollback_vm.global_data_frames,
        rollback_vm.global_table_frames,
        rollback_vm.resident_pages,
        attempts,
        fired,
        installed,
        undone,
        active
    );
    // A failed copyout must not consume either half of a wrapped read.
    let mut ends = [0; 2];
    assert_eq!(pipe(&mut ends), 0);
    let mut pad = [0; 1024 - 8];
    assert_eq!(write(ends[1], &pad), pad.len() as isize);
    let drain = pad.len() - 1;
    assert_eq!(read(ends[0], &mut pad[..drain]), drain as isize);
    let data = b"0123456789abcdef";
    assert_eq!(write(ends[1], data), 16);
    assert_eq!(read(ends[0], &mut pad[..1]), 1);
    assert_eq!(close(ends[1]), 0);
    assert_eq!(syscall(1100, [18, 1, 0]), 0);
    assert_eq!(syscall(READ, [ends[0], address, 16]), ENOMEM);
    assert_eq!(syscall(1100, [13, 0, 0]), 1);
    assert_eq!(read(ends[0], &mut pad[..16]), 16);
    assert_eq!(&pad[..16], data);
    assert_eq!(close(ends[0]), 0);
    println!("USER pipe wrapped read=-12 fired=1 retry=0123456789abcdef");

    let mut values = [0usize; 2];
    assert_eq!(syscall(PIPE, [address, 0, 0]), 0);
    unsafe {
        values.copy_from_slice(core::slice::from_raw_parts(address as *const usize, 2));
    }
    assert!(values[0] >= 3 && values[1] > values[0]);
    let retry = snapshot();
    let retry_vm = vm_snapshot();
    let mut second_values = [0usize; 2];
    assert_eq!(syscall(PIPE, [address, 0, 0]), 0);
    unsafe {
        second_values.copy_from_slice(core::slice::from_raw_parts(address as *const usize, 2));
    }
    assert!(second_values[0] >= 3 && second_values[1] > second_values[0]);
    let repeated = snapshot();
    let repeated_vm = vm_snapshot();
    assert_eq!(repeated.frames, retry.frames);
    assert_eq!(repeated.used, retry.used);
    assert_eq!(repeated_vm.global_data_frames, retry_vm.global_data_frames);
    assert_eq!(
        repeated_vm.global_table_frames,
        retry_vm.global_table_frames
    );
    assert_eq!(repeated_vm.resident_pages, retry_vm.resident_pages);
    assert_eq!(close(values[0]), 0);
    assert_eq!(close(values[1]), 0);
    assert_eq!(close(second_values[0]), 0);
    assert_eq!(close(second_values[1]), 0);
    assert_eq!(brk(old as usize), old);
    let shrunk_vm = vm_snapshot();
    assert_eq!(shrunk_vm.global_data_frames, vm_baseline.global_data_frames);
    assert_eq!(shrunk_vm.resident_pages, vm_baseline.resident_pages);
    assert_eq!(
        shrunk_vm.global_table_frames,
        vm_baseline.global_table_frames + 2
    );
    println!(
        "USER pipe cross-page retry repeated=no-growth data={} tables={} leaves={} retained-empty-tables=2 shrink=ok",
        shrunk_vm.global_data_frames,
        shrunk_vm.global_table_frames,
        shrunk_vm.resident_pages
    );

    assert_eq!(syscall(1101, [1, 0, 0]), 0);
    let mut pair = [99usize; 2];
    assert_eq!(pipe(&mut pair), ENOMEM);
    assert_eq!(active_pipes(), 0);
    assert_eq!(pipe(&mut pair), 0);
    assert_eq!(close(pair[0]), 0);
    assert_eq!(close(pair[1]), 0);
    assert_eq!(active_pipes(), 0);
    println!("USER pipe publish-failure injected=1 released=ok retry=ok active=0");
}

fn cow_pipe_buffer() {
    let mut ends = [0usize; 2];
    assert_eq!(pipe(&mut ends), 0);
    let mut buffer = *b"PPPP";
    let child = fork();
    assert!(child >= 0);
    if child == 0 {
        close(ends[1]);
        assert_eq!(read(ends[0], &mut buffer), 4);
        assert_eq!(&buffer, b"COW!");
        exit(0);
    }
    close(ends[0]);
    assert_eq!(write_all(ends[1], b"COW!"), Ok(()));
    close(ends[1]);
    let mut status = -1;
    assert_eq!(waitpid(child as usize, &mut status), child);
    assert_eq!(status, 0);
    assert_eq!(&buffer, b"PPPP");
}

fn wait_for_readers(children: &[usize]) {
    let mut tasks = [TaskInfo::default(); 8];
    for _ in 0..128 {
        let n = syscall(TASKINFO, [0, tasks.as_mut_ptr() as usize, tasks.len()]);
        assert_eq!(n, children.len() as isize + 1);
        let live = &tasks[..n as usize];
        if children.iter().all(|pid| {
            live.iter()
                .any(|t| t.pid == *pid && t.state == TASK_WAITING)
        }) {
            return;
        }
        yield_now();
    }
    panic!("startup gate: readers did not all block");
}

fn saturated_launch_gate() {
    let base = snapshot();
    println!("USER pipe startup-gate begin blockers=6");
    let mut release = [0usize; 2];
    assert_eq!(pipe(&mut release), 0);
    let mut children = [0usize; 6];
    for slot in &mut children {
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            assert_eq!(dup2(release[0], 0), 0);
            close(release[0]);
            close(release[1]);
            let mut token = [0];
            assert_eq!(read(0, &mut token), 1);
            exit(0);
        }
        *slot = child as usize;
    }
    assert_eq!(close(release[0]), 0);
    wait_for_readers(&children);
    println!("USER pipe startup-gate all-waiting=6");
    let pipeline =
        learning_core::pipeline::Pipeline::parse("gateprobe a|gateprobe b|gateprobe c|gateprobe d")
            .unwrap();
    assert_eq!(launch_pipeline(&pipeline), EAGAIN);
    assert_eq!(active_pipes(), 1);
    assert_eq!(open("gate-ran.txt", OPEN_READ_ONLY), ENOENT);
    assert_eq!(write_all(release[1], &[1; 6]), Ok(()));
    assert_eq!(close(release[1]), 0);
    for pid in children {
        let mut status = -1;
        assert_eq!(waitpid(pid, &mut status), pid as isize);
        assert_eq!(status, 0);
    }
    assert_eq!(active_pipes(), 0);
    let final_state = snapshot();
    assert_eq!(final_state.frames, base.frames);
    assert_eq!(final_state.used, base.used);
    println!("USER pipe startup-gate partial-fork=EAGAIN children=1 started=0 blockers=6 reaped=ok gates=0 resources=restored");
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let fd = open(
        "pipe-fd-space.txt",
        OPEN_WRITE_ONLY | OPEN_CREATE | OPEN_TRUNCATE,
    );
    assert!(fd >= 3);
    assert_eq!(close(fd as usize), 0);
    fd_capacity();
    pipe_array_failures();
    let baseline = snapshot();
    println!(
        "USER pipe failure baseline frames={} heap={}",
        baseline.frames, baseline.used
    );
    cow_pipe_buffer();
    pool_exhaustion();
    saturated_launch_gate();
    let final_state = snapshot();
    assert_eq!(final_state.frames, baseline.frames);
    assert_eq!(final_state.used, baseline.used);
    println!(
        "USER pipe failure paths=fd-capacity,cow,cross-page,ENOMEM,pool,startup-gate resources=restored frames={} heap={}",
        final_state.frames,
        final_state.used
    );
    0
}
