#![no_std]
use core::{
    arch::asm,
    fmt::{self, Write},
};
pub use mini_abi::*;
#[cfg(reg_entry)]
mod register_entry;
pub mod vm_support;
#[cfg(reg_entry)]
core::arch::global_asm!(include_str!("register_entry.S"));

pub fn syscall(id: usize, args: [usize; 3]) -> isize {
    let result: isize;
    unsafe {
        asm!("ecall", inlateout("a0") args[0] => result,
        in("a1") args[1], in("a2") args[2], in("a7") id, options(nostack));
    }
    result
}
pub fn write(fd: usize, bytes: &[u8]) -> isize {
    syscall(WRITE, [fd, bytes.as_ptr() as usize, bytes.len()])
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteError {
    pub written: usize,
    pub errno: isize,
}
pub fn write_all(fd: usize, bytes: &[u8]) -> Result<(), WriteError> {
    let mut written = 0;
    while written < bytes.len() {
        let result = write(fd, &bytes[written..]);
        if result < 0 {
            return Err(WriteError {
                written,
                errno: result,
            });
        }
        if result == 0 {
            return Err(WriteError {
                written,
                errno: EIO,
            });
        }
        written += result as usize;
    }
    Ok(())
}
pub fn pipe(fds: &mut [usize; 2]) -> isize {
    syscall(PIPE, [fds.as_mut_ptr() as usize, 0, 0])
}
pub fn dup2(oldfd: usize, newfd: usize) -> isize {
    syscall(DUP2, [oldfd, newfd, 0])
}
pub fn yield_now() {
    syscall(YIELD, [0; 3]);
}
pub fn exit(code: i32) -> ! {
    syscall(EXIT, [code as usize, 0, 0]);
    loop {
        core::hint::spin_loop();
    }
}
pub fn getpid() -> isize {
    syscall(GETPID, [0; 3])
}
pub fn fork() -> isize {
    syscall(FORK, [0; 3])
}
pub fn exec(command: &str) -> isize {
    syscall(EXEC, [command.as_ptr() as usize, command.len(), 0])
}
pub fn execv(args: &[&str]) -> isize {
    if args.is_empty() || args.len() > 16 {
        return EINVAL;
    }
    let mut storage = [[0u8; 256]; 16];
    let mut pointers = [0usize; 16];
    for (index, argument) in args.iter().enumerate() {
        if argument.len() > 255 || argument.as_bytes().contains(&0) {
            return EINVAL;
        }
        storage[index][..argument.len()].copy_from_slice(argument.as_bytes());
        pointers[index] = storage[index].as_ptr() as usize;
    }
    syscall(EXECV, [pointers.as_ptr() as usize, args.len(), 0])
}
pub fn brk(address: usize) -> isize {
    syscall(BRK, [address, 0, 0])
}
pub fn sbrk(increment: isize) -> isize {
    let old = brk(0);
    if old < 0 {
        return old;
    }
    let next = if increment >= 0 {
        (old as usize).checked_add(increment as usize)
    } else {
        (old as usize).checked_sub(increment.unsigned_abs())
    };
    let Some(next) = next else {
        return EINVAL;
    };
    // Zero is BRK's query selector, never an adjustment destination.
    if next == 0 {
        return EINVAL;
    }
    let result = brk(next);
    if result < 0 {
        result
    } else if result as usize == next {
        old
    } else {
        EINVAL
    }
}
/// Map private or shared pages at a kernel-selected address. Offset is in bytes.
/// Anonymous mappings take fd = usize::MAX, offset = 0. With MAP_SHARED,
/// fork shares even offsets neither process has touched yet.
/// Returns a page-aligned address or a negative errno.
pub fn mmap(len: usize, prot: usize, flags: usize, fd: usize, offset: usize) -> isize {
    let result: isize;
    unsafe {
        asm!("ecall", inlateout("a0") 0usize => result, in("a1") len,
            in("a2") prot, in("a3") flags, in("a4") fd, in("a5") offset,
            in("a7") MMAP, options(nostack));
    }
    result
}

/// Sleep while registering an aligned shared anonymous word equal to expected.
/// A mismatch returns EAGAIN. Losing the last peer returns EPIPE. Recheck
/// the application condition after waking. A store alone is not a wake.
pub fn wait_word(address: usize, expected: u32) -> isize {
    syscall(WAIT_WORD, [address, expected as usize, 0])
}

/// Read the same clock used by wait_word_until. The epoch is boot-specific.
pub fn monotonic_ns() -> Result<usize, isize> {
    let value = syscall(MONOTONIC_NS, [0; 3]);
    usize::try_from(value).map_err(|_| value)
}

/// Block until notified, the last peer detaches, or the deadline expires.
/// Keep the original deadline when retrying after a change of the word.
pub fn wait_word_until(address: usize, expected: u32, deadline_ns: usize) -> isize {
    syscall(WAIT_WORD_UNTIL, [address, expected as usize, deadline_ns])
}

/// Wake up to limit registered waiters on this word and return their count.
/// Use a release store before waking and an acquire load before consuming data.
pub fn wake_word(address: usize, limit: usize) -> isize {
    syscall(WAKE_WORD, [address, limit, 0])
}

/// Write back shared file pages in this range and wait for storage sync.
pub fn msync(address: usize, len: usize) -> isize {
    syscall(MSYNC, [address, len, MS_SYNC])
}

/// One 0/1 residency byte per mapped page, sampled before writing the output.
pub fn mincore(address: usize, len: usize, output: &mut [u8]) -> isize {
    if output.len() < len.div_ceil(4096) {
        return EINVAL;
    }
    syscall(MINCORE, [address, len, output.as_mut_ptr() as usize])
}

/// Remove resident translations and discard private changes. Shared anonymous
/// bytes survive as long as that offset is mapped, even without resident PTEs.
///
/// # Safety
/// No live reference may depend on the contents of discarded pages.
pub unsafe fn madvise(address: usize, len: usize, advice: usize) -> isize {
    syscall(MADVISE, [address, len, advice])
}

/// Change mapping permissions for this process. Only readable data pages are supported.
///
/// # Safety
/// Outstanding references must remain valid with the new permissions.
pub unsafe fn mprotect(address: usize, len: usize, prot: usize) -> isize {
    syscall(MPROTECT, [address, len, prot])
}

/// # Safety
/// The caller must stop using all pointers into pages removed by this call.
pub unsafe fn munmap(address: usize, len: usize) -> isize {
    syscall(MUNMAP, [address, len, 0])
}

pub fn vmstat() -> VmInfo {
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
    assert_eq!(info.version, 1);
    info
}
pub fn waitpid(pid: usize, status: &mut i32) -> isize {
    let result = syscall(WAITPID_BLOCK, [pid, status as *mut i32 as usize, 0]);
    if result != ENOSYS {
        return result;
    }
    // New applications can still run against an older kernel.
    loop {
        let r = syscall(WAITPID, [pid, status as *mut i32 as usize, 0]);
        if r != EAGAIN {
            return r;
        }
        yield_now();
    }
}
/// A timeout never consumes the child's status. A ready child takes
/// precedence over the deadline. Older kernels return ENOSYS.
pub fn waitpid_until(pid: usize, status: &mut i32, deadline_ns: usize) -> isize {
    syscall(
        WAITPID_UNTIL,
        [pid, status as *mut i32 as usize, deadline_ns],
    )
}
pub unsafe fn arg<'a>(index: usize, argc: usize, argv: usize) -> Option<&'a str> {
    if index >= argc {
        return None;
    }
    let pointer = (argv as *const usize).add(index).read() as *const u8;
    let mut len = 0;
    while len < 256 && pointer.add(len).read() != 0 {
        len += 1;
    }
    core::str::from_utf8(core::slice::from_raw_parts(pointer, len)).ok()
}
pub fn print(args: fmt::Arguments) {
    print_to(1, args);
}
pub fn print_to(fd: usize, args: fmt::Arguments) {
    struct Buffer {
        data: [u8; 512],
        len: usize,
    }
    impl Write for Buffer {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            let count = core::cmp::min(s.len(), 512 - self.len);
            self.data[self.len..self.len + count].copy_from_slice(&s.as_bytes()[..count]);
            self.len += count;
            if count < s.len() {
                Err(fmt::Error)
            } else {
                Ok(())
            }
        }
    }
    let mut buffer = Buffer {
        data: [0; 512],
        len: 0,
    };
    let _ = buffer.write_fmt(args);
    let _ = write_all(fd, &buffer.data[..buffer.len]);
}
pub fn println_to(fd: usize, args: fmt::Arguments) {
    print_to(fd, format_args!("{}\n", args));
}
pub fn read(fd: usize, bytes: &mut [u8]) -> isize {
    syscall(READ, [fd, bytes.as_mut_ptr() as usize, bytes.len()])
}
pub fn read_wait(fd: usize, bytes: &mut [u8]) -> isize {
    syscall(READ_WAIT, [fd, bytes.as_mut_ptr() as usize, bytes.len()])
}
pub fn open(name: &str, flags: usize) -> isize {
    syscall(OPEN, [name.as_ptr() as usize, name.len(), flags])
}
pub fn fstat(fd: usize) -> Result<FileStat, isize> {
    let mut info = FileStat::default();
    let result = syscall(
        FSTAT,
        [
            fd,
            core::ptr::addr_of_mut!(info) as usize,
            core::mem::size_of::<FileStat>(),
        ],
    );
    if result < 0 {
        Err(result)
    } else if result != 0 || info.version != 1 {
        Err(EIO)
    } else {
        Ok(info)
    }
}
/// Includes the file's dirty MAP_SHARED pages in other address spaces.
pub fn fsync(fd: usize) -> isize {
    syscall(FSYNC, [fd, 0, 0])
}
pub fn close(fd: usize) -> isize {
    syscall(CLOSE, [fd, 0, 0])
}
pub fn launch_pipeline(pipeline: &learning_core::pipeline::Pipeline) -> isize {
    if pipeline.is_empty() || pipeline.len() > 4 {
        return EINVAL;
    }
    let stages = pipeline.len();
    let mut data_pipes = [[usize::MAX; 2]; 3];
    for index in 0..stages.saturating_sub(1) {
        let result = pipe(&mut data_pipes[index]);
        if result < 0 {
            close_pipeline_fds(&data_pipes, index, None, None);
            println_to(2, format_args!("[shell] pipe allocation failed"));
            return result;
        }
    }
    let mut gate = [usize::MAX; 2];
    let gate_result = pipe(&mut gate);
    if gate_result < 0 {
        close_pipeline_fds(&data_pipes, stages.saturating_sub(1), None, None);
        println_to(2, format_args!("[shell] startup gate allocation failed"));
        return gate_result;
    }
    let input = if let Some(name) = pipeline.stage(0).unwrap().input() {
        let fd = open(name, OPEN_READ_ONLY);
        if fd < 0 {
            close_pipeline_fds(&data_pipes, stages.saturating_sub(1), Some(gate), None);
            println_to(
                2,
                format_args!("[shell] input open failed={} ({})", fd, errno_name(fd)),
            );
            return fd;
        }
        Some(fd as usize)
    } else {
        None
    };
    let output = if let Some(last) = pipeline.stage(stages - 1) {
        if let Some(name) = last.output() {
            let flags = OPEN_WRITE_ONLY
                | OPEN_CREATE
                | if last.append() {
                    OPEN_APPEND
                } else {
                    OPEN_TRUNCATE
                };
            let fd = open(name, flags);
            if fd < 0 {
                close_pipeline_fds(&data_pipes, stages.saturating_sub(1), Some(gate), input);
                println_to(
                    2,
                    format_args!("[shell] output open failed={} ({})", fd, errno_name(fd)),
                );
                return fd;
            }
            Some(fd as usize)
        } else {
            None
        }
    } else {
        None
    };

    let mut children = [0usize; 4];
    let mut started = 0usize;
    for index in 0..stages {
        let child = fork();
        if child < 0 {
            close(gate[1]);
            close(gate[0]);
            close_pipeline_fds(&data_pipes, stages.saturating_sub(1), None, None);
            if let Some(fd) = input {
                close(fd);
            }
            if let Some(fd) = output {
                close(fd);
            }
            for &pid in &children[..started] {
                let mut status = 0;
                let _ = waitpid(pid, &mut status);
                println_to(
                    1,
                    format_args!("[shell] cancelled child={} exit={}", pid, status),
                );
            }
            println_to(
                2,
                format_args!(
                    "[shell] fork stage {} failed={} ({})",
                    index,
                    child,
                    errno_name(child)
                ),
            );
            return child;
        }
        if child == 0 {
            run_pipeline_child(index, stages, pipeline, &data_pipes, gate, input, output);
        }
        children[started] = child as usize;
        started += 1;
    }

    close(gate[0]);
    close_pipeline_fds(&data_pipes, stages.saturating_sub(1), None, None);
    if let Some(fd) = input {
        close(fd);
    }
    if let Some(fd) = output {
        close(fd);
    }
    let permits = [1u8; 4];
    let sent = write_all(gate[1], &permits[..started]);
    close(gate[1]);
    if let Err(error) = sent {
        println_to(
            2,
            format_args!("[shell] startup gate failed={}", error.errno),
        );
    }

    let mut final_status = 0;
    for (index, &pid) in children[..started].iter().enumerate() {
        let mut status = 0;
        let result = waitpid(pid, &mut status);
        if result < 0 {
            println_to(
                2,
                format_args!("[shell] wait child={} failed={}", pid, result),
            );
            final_status = result as i32;
        } else {
            println_to(
                1,
                format_args!("[shell] stage={} child={} exit={}", index, pid, status),
            );
            if index + 1 == started {
                final_status = status;
            }
        }
    }
    final_status as isize
}

fn close_pipeline_fds(
    pipes: &[[usize; 2]; 3],
    count: usize,
    gate: Option<[usize; 2]>,
    extra: Option<usize>,
) {
    for pair in &pipes[..count] {
        close(pair[0]);
        close(pair[1]);
    }
    if let Some(pair) = gate {
        close(pair[0]);
        close(pair[1]);
    }
    if let Some(fd) = extra {
        close(fd);
    }
}

fn run_pipeline_child(
    index: usize,
    stages: usize,
    pipeline: &learning_core::pipeline::Pipeline,
    pipes: &[[usize; 2]; 3],
    gate: [usize; 2],
    input: Option<usize>,
    output: Option<usize>,
) -> ! {
    close(gate[1]);
    let mut permit = [0u8; 1];
    if read(gate[0], &mut permit) != 1 {
        exit(125);
    }
    close(gate[0]);

    let stage = pipeline.stage(index).unwrap();
    let input_fd = if index == 0 {
        input
    } else {
        Some(pipes[index - 1][0])
    };
    let output_fd = if index + 1 == stages {
        output
    } else {
        Some(pipes[index][1])
    };
    if let Some(fd) = input_fd {
        if dup2(fd, 0) != 0 {
            println_to(2, format_args!("[shell] stdin setup failed"));
            exit(126);
        }
    }
    if let Some(fd) = output_fd {
        if dup2(fd, 1) != 1 {
            println_to(2, format_args!("[shell] stdout setup failed"));
            exit(126);
        }
    }
    for fd in 3..16 {
        close(fd);
    }
    let args = stage.command.args();
    let result = execv(&args[..stage.command.len()]);
    println_to(
        2,
        format_args!("[shell] exec failed={} ({})", result, errno_name(result)),
    );
    exit(127)
}
#[macro_export]
macro_rules! print { ($($a:tt)*) => { $crate::print(format_args!($($a)*)) }; }
#[macro_export]
macro_rules! println { () => { $crate::print!("\n") }; ($($a:tt)*) => { $crate::print(format_args!("{}\n", format_args!($($a)*))) }; }
#[no_mangle]
#[link_section = ".text.entry"]
#[cfg(not(reg_entry))]
pub extern "C" fn _start(argc: usize, argv: usize) -> ! {
    extern "C" {
        fn main(argc: usize, argv: usize) -> i32;
    }
    exit(unsafe { main(argc, argv) });
}
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("USER PANIC: {}", info);
    exit(101)
}

pub fn unlink(name: &str) -> isize {
    syscall(UNLINK, [name.as_ptr() as usize, name.len(), 0])
}
pub fn statfs(info: &mut FsInfo) -> isize {
    syscall(
        STATFS,
        [info as *mut _ as usize, core::mem::size_of::<FsInfo>(), 1],
    )
}

pub fn mkdir(path: &str) -> isize {
    syscall(MKDIR, [path.as_ptr() as usize, path.len(), 0])
}
pub fn rmdir(path: &str) -> isize {
    syscall(RMDIR, [path.as_ptr() as usize, path.len(), 0])
}
pub fn chdir(path: &str) -> isize {
    syscall(CHDIR, [path.as_ptr() as usize, path.len(), 0])
}
/// Returns the canonical path byte length, without a terminating NUL.
pub fn getcwd(output: &mut [u8]) -> isize {
    syscall(GETCWD, [output.as_mut_ptr() as usize, output.len(), 0])
}
/// `start` indexes visible names; concurrent mutation can move later pages.
pub fn readdir_at(path: &str, start: usize, entries: &mut [DirEntryInfo]) -> isize {
    let request = ReadDirRequest {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        start: start as u64,
        out_ptr: entries.as_mut_ptr() as u64,
        capacity: entries.len() as u64,
        reserved: 0,
    };
    syscall(
        READDIRAT,
        [
            &request as *const _ as usize,
            core::mem::size_of::<ReadDirRequest>(),
            DIRECTORY_ABI_VERSION,
        ],
    )
}
