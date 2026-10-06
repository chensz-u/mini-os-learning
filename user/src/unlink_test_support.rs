#![allow(dead_code)]
use mini_user::*;
#[path = "file_output.rs"]
mod file_output;
pub fn line(args: core::fmt::Arguments<'_>) {
    assert_eq!(file_output::output(1, args), Ok(()));
}
pub fn stats() -> FsInfo {
    let mut s = FsInfo::default();
    assert_eq!(statfs(&mut s), 0);
    assert_eq!(s.version, 1);
    assert_eq!(s.struct_size, 112);
    s
}
pub fn probe(op: usize, fd: usize) -> u64 {
    let n = syscall(1102, [op, fd, 0]);
    assert!(n >= 0);
    n as u64
}
pub fn opened(name: &str, flags: usize) -> usize {
    let fd = open(name, flags);
    assert!(fd >= 3, "open {}: {}", name, fd);
    fd as usize
}
pub fn create(name: &str, bytes: &[u8]) -> usize {
    let fd = opened(name, OPEN_CREATE | OPEN_TRUNCATE | OPEN_READ_WRITE);
    assert_eq!(write(fd, bytes), bytes.len() as isize);
    fd
}
pub fn byte(fd: usize, value: u8) {
    let mut b = [0];
    assert_eq!(read(fd, &mut b), 1);
    assert_eq!(b[0], value);
}
pub fn reap(pid: isize, expected: i32) {
    let mut status = 999;
    assert_eq!(waitpid(pid as usize, &mut status), pid);
    assert_eq!(status, expected);
    assert_eq!(waitpid(pid as usize, &mut status), ECHILD);
}
pub fn tasks() -> ([TaskInfo; 8], usize) {
    let mut t = [TaskInfo::default(); 8];
    let n = syscall(TASKINFO, [0, t.as_mut_ptr() as usize, 8]);
    assert!((1..=8).contains(&n));
    (t, n as usize)
}
pub fn waiting(pid: usize) {
    for _ in 0..128 {
        let (t, n) = tasks();
        if t[..n]
            .iter()
            .any(|t| t.pid == pid && t.state == TASK_WAITING)
        {
            return;
        }
        yield_now();
    }
    panic!("pid {} failed to wait", pid);
}
pub fn memory() -> MemoryInfo {
    let mut m = MemoryInfo::default();
    assert_eq!(syscall(MEMINFO, [&mut m as *mut _ as usize, 0, 0]), 0);
    m
}
pub fn same_disk(a: FsInfo, b: FsInfo) {
    assert_eq!(a.free_data_blocks, b.free_data_blocks);
    assert_eq!(a.free_inodes, b.free_inodes);
    assert_eq!(a.visible_files, b.visible_files);
    assert_eq!(a.logical_bytes, b.logical_bytes);
}
pub fn restored(a: FsInfo) {
    let b = stats();
    same_disk(a, b);
    assert_eq!(a.unlinked_files, b.unlinked_files);
    assert_eq!(a.open_descriptions, b.open_descriptions);
    assert_eq!(a.open_file_fds, b.open_file_fds);
}
pub fn event(stage: &str, inode: u64, refs: u64, descriptions: u64) {
    let s = stats();
    line(format_args!("USER unlink event stage={} inode={} refs={} descriptions={} free_blocks={} free_inodes={} visible={} logical={} unlinked={} opens={} fds={} reclaimed={}\n",stage,inode,refs,descriptions,s.free_data_blocks,s.free_inodes,s.visible_files,s.logical_bytes,s.unlinked_files,s.open_descriptions,s.open_file_fds,probe(4,0)));
}
pub fn absent(name: &str) {
    assert_eq!(open(name, 0), ENOENT);
    let mut e = [FileInfo::default(); 64];
    let n = syscall(READDIR, [0, e.as_mut_ptr() as usize, 64]);
    assert!(n >= 0);
    assert!(!e[..n as usize].iter().any(|e| {
        let l = e.name.iter().position(|b| *b == 0).unwrap_or(32);
        &e.name[..l] == name.as_bytes()
    }));
}
pub fn warm(name: &str) {
    let fd = opened(name, 0);
    let mut b = [0; 512];
    loop {
        let n = read(fd, &mut b);
        assert!(n >= 0);
        if n == 0 {
            break;
        }
    }
    assert_eq!(close(fd), 0);
}
pub fn commands() {
    for stage in [
        "rm-multiple",
        "rm-stdout",
        "rm-stderr",
        "df-stdout",
        "df-readonly",
    ] {
        for name in ["uc-a", "uc-b"] {
            let fd = create(name, b"command-data");
            assert_eq!(close(fd), 0);
        }
        let parent = getpid() as usize;
        let child = fork();
        assert!(child >= 0);
        if child == 0 {
            waiting(parent);
            match stage {
                "rm-multiple" => {
                    assert_eq!(execv(&["rm", "uc-a", "uc-missing", "uc-b"]), ENOENT);
                }
                "rm-stdout" => {
                    assert_eq!(close(1), 0);
                    let r = execv(&["rm", "uc-a", "uc-b"]);
                    panic!("rm exec {}", r);
                }
                "rm-stderr" => {
                    assert_eq!(close(2), 0);
                    let r = execv(&["rm", "uc-missing", "uc-a", "uc-b"]);
                    panic!("rm exec {}", r);
                }
                "df-stdout" => {
                    assert_eq!(close(1), 0);
                    let r = exec("df");
                    panic!("df exec {}", r);
                }
                _ => {
                    let fd = opened("uc-a", 0);
                    assert_eq!(dup2(fd, 1), 1);
                    assert_eq!(close(fd), 0);
                    let r = exec("df");
                    panic!("df exec {}", r);
                }
            }
            panic!("command exec returned");
        }
        line(format_args!(
            "USER unlink command stage={} parent={} child={} status=1\n",
            stage, parent, child
        ));
        reap(child, 1);
        if stage.starts_with("rm") {
            absent("uc-a");
            absent("uc-b");
        } else {
            assert_eq!(unlink("uc-a"), 0);
            assert_eq!(unlink("uc-b"), 0);
        }
        line(format_args!(
            "USER unlink command-done stage={} child={} status=1\n",
            stage, child
        ));
    }
}
