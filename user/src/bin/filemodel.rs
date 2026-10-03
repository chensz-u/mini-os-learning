#![no_std]
#![no_main]
use mini_user::*;

const SEED: u32 = 0x5eed1234;
const OPERATIONS: usize = 600;
const NAMES: [&str; 2] = ["filemodel-a.txt", "filemodel-b.txt"];
// Every syscall, including setup and final checks, is retained. Four bytes per
// entry keeps the history below 3 KiB on the 16 KiB user stack.
const HISTORY: usize = 720;

#[derive(Clone, Copy)]
struct Operation {
    kind: u8, // 0=open, 1=read, 2=write, 3=close, 4=create+truncate
    fd: u8,
    file: u8,
    arg: u8, // access mode or byte count
}
const EMPTY_OP: Operation = Operation {
    kind: 0,
    fd: 0,
    file: 0,
    arg: 0,
};

#[derive(Clone, Copy)]
struct Descriptor {
    live: bool,
    file: usize,
    mode: usize,
    offset: usize,
}
const CLOSED: Descriptor = Descriptor {
    live: false,
    file: 0,
    mode: 0,
    offset: 0,
};

struct Model {
    bytes: [[u8; 128]; 2],
    lengths: [usize; 2],
    // fd 0, 1 and 2 are reserved; index zero models fd 3.
    fds: [Descriptor; 13],
    history: [Operation; HISTORY],
    count: usize,
}

impl Model {
    fn record(&mut self, kind: u8, fd: usize, file: usize, arg: usize) {
        if self.count == HISTORY {
            self.fail("history capacity", self.count as isize, HISTORY as isize);
        }
        self.history[self.count] = Operation {
            kind,
            fd: fd as u8,
            file: file as u8,
            arg: arg as u8,
        };
        self.count += 1;
    }

    #[inline(never)]
    fn fail(&self, reason: &str, actual: isize, expected: isize) -> ! {
        println!(
            "USER filemodel FAIL seed={} op={} {} actual={} expected={}",
            SEED,
            self.count.saturating_sub(1),
            reason,
            actual,
            expected
        );
        println!("history kind: 0=open 1=read 2=write 3=close 4=create+truncate");
        println!("write byte[j]=(seed_low + op*17 + j*29) mod 256");
        for (index, op) in self.history[..self.count].iter().enumerate() {
            println!(
                "op={} kind={} fd={} file={} arg={}",
                index, op.kind, op.fd, op.file, op.arg
            );
        }
        exit(1)
    }

    fn check(&self, actual: isize, expected: isize, reason: &str) {
        if actual != expected {
            self.fail(reason, actual, expected);
        }
    }

    fn open_file(&mut self, file: usize, mode: usize, initialize: bool) -> isize {
        let slot = self.fds.iter().position(|fd| !fd.live);
        let expected = slot.map_or(EMFILE, |index| (index + 3) as isize);
        self.record(if initialize { 4 } else { 0 }, 0, file, mode);
        let flags = mode | if initialize { 512 | 1024 } else { 0 };
        let actual = open(NAMES[file], flags);
        self.check(actual, expected, "open/lowest free fd");
        if let Some(index) = slot {
            if initialize {
                self.bytes[file] = [0; 128];
                self.lengths[file] = 0;
            }
            self.fds[index] = Descriptor {
                live: true,
                file,
                mode,
                offset: 0,
            };
        }
        actual
    }

    fn read_file(&mut self, fd: usize, length: usize) {
        let state = self.fds[fd - 3];
        let allowed = state.live && state.mode != 1;
        let count = if allowed {
            core::cmp::min(length, self.lengths[state.file] - state.offset)
        } else {
            0
        };
        self.record(1, fd, state.file, length);
        let mut actual = [0xa5; 16];
        let result = read(fd, &mut actual[..length]);
        self.check(
            result,
            if allowed { count as isize } else { EBADF },
            "read count/mode",
        );
        for (index, &byte) in actual.iter().enumerate() {
            let expected = if index < count {
                self.bytes[state.file][state.offset + index]
            } else {
                0xa5
            };
            self.check(
                byte as isize,
                expected as isize,
                "read content/buffer boundary",
            );
        }
        if allowed {
            self.fds[fd - 3].offset += count;
        }
    }

    fn write_file(&mut self, fd: usize, requested: usize) {
        let state = self.fds[fd - 3];
        let allowed = state.live && state.mode != 0;
        let length = if allowed {
            core::cmp::min(requested, 128 - state.offset)
        } else {
            requested
        };
        self.record(2, fd, state.file, length);
        let mut payload = [0; 16];
        let index = self.count - 1;
        for (j, byte) in payload.iter_mut().enumerate() {
            *byte = (SEED as u8)
                .wrapping_add((index as u8).wrapping_mul(17))
                .wrapping_add((j as u8).wrapping_mul(29));
        }
        self.check(
            write(fd, &payload[..length]),
            if allowed { length as isize } else { EBADF },
            "write count/mode",
        );
        if allowed && length != 0 {
            let end = state.offset + length;
            self.bytes[state.file][state.offset..end].copy_from_slice(&payload[..length]);
            self.lengths[state.file] = core::cmp::max(self.lengths[state.file], end);
            self.fds[fd - 3].offset = end;
        }
    }

    fn close_file(&mut self, fd: usize) {
        let state = self.fds[fd - 3];
        self.record(3, fd, state.file, 0);
        self.check(close(fd), if state.live { 0 } else { EBADF }, "close");
        self.fds[fd - 3] = CLOSED;
    }

    fn close_all(&mut self) {
        for fd in 3..16 {
            if self.fds[fd - 3].live {
                self.close_file(fd);
            }
        }
    }
}

fn next(seed: &mut u32) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut model = Model {
        bytes: [[0; 128]; 2],
        lengths: [0; 2],
        fds: [CLOSED; 13],
        history: [EMPTY_OP; HISTORY],
        count: 0,
    };
    for file in 0..2 {
        let fd = model.open_file(file, 2, true) as usize;
        for _ in 0..4 {
            model.write_file(fd, 16);
        }
        model.close_file(fd);
    }
    // These directed operations guarantee both permission failures and distinct
    // offsets for simultaneous opens, even if the random sequence changes.
    let reader = model.open_file(0, 0, false) as usize;
    let writer = model.open_file(0, 1, false) as usize;
    let both = model.open_file(0, 2, false) as usize;
    model.write_file(reader, 1);
    model.read_file(writer, 1);
    model.read_file(reader, 3);
    model.write_file(writer, 7);
    model.read_file(both, 16);
    model.read_file(reader, 16);
    model.read_file(both, 0);
    model.write_file(both, 0);
    model.close_all();

    let mut seed = SEED;
    for _ in 0..OPERATIONS {
        let kind = next(&mut seed) % 4;
        let fd = 3 + (next(&mut seed) % 13) as usize;
        let file = (next(&mut seed) % 2) as usize;
        let arg = next(&mut seed) as usize;
        match kind {
            0 => {
                model.open_file(file, arg % 3, false);
            }
            1 => model.read_file(fd, arg % 17),
            2 => model.write_file(fd, arg % 17),
            _ => model.close_file(fd),
        }
    }
    model.close_all();
    // Exhaust every file slot, observe EMFILE, then reuse the exact freed slot.
    for _ in 0..13 {
        model.open_file(0, 0, false);
    }
    model.open_file(1, 2, false);
    model.close_file(9);
    let reused = model.open_file(1, 2, false);
    model.check(reused, 9, "fd reuse");
    model.close_all();
    // Fresh opens must start at zero. Compare all final bytes in chunks and
    // perform repeated EOF reads, which must leave the buffer untouched.
    for file in 0..2 {
        let fd = model.open_file(file, 0, false) as usize;
        while model.fds[fd - 3].offset < model.lengths[file] {
            model.read_file(fd, 16);
        }
        model.read_file(fd, 16);
        model.read_file(fd, 1);
        model.close_file(fd);
    }
    println!(
        "USER filemodel seed={} operations={} content=ok offset=ok permissions=ok fds=ok",
        SEED, OPERATIONS
    );
    0
}
