#![no_std]
#![no_main]

use core::fmt::{self, Write};
use mini_user::*;

struct SummaryBuffer {
    bytes: [u8; 64],
    len: usize,
}

impl Write for SummaryBuffer {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let Some(end) = self.len.checked_add(value.len()) else {
            return Err(fmt::Error);
        };
        if end > self.bytes.len() {
            return Err(fmt::Error);
        }
        self.bytes[self.len..end].copy_from_slice(value.as_bytes());
        self.len = end;
        Ok(())
    }
}

#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut buffer = [0u8; 512];
    let (mut bytes, mut lines) = (0usize, 0usize);
    loop {
        let count = read(0, &mut buffer);
        if count == 0 {
            break;
        }
        if count < 0 {
            println_to(2, format_args!("wc: read failed={}", count));
            return 1;
        }
        let chunk = &buffer[..count as usize];
        bytes = match bytes.checked_add(chunk.len()) {
            Some(value) => value,
            None => return 1,
        };
        lines = match lines.checked_add(chunk.iter().filter(|&&byte| byte == b'\n').count()) {
            Some(value) => value,
            None => return 1,
        };
    }
    let mut summary = SummaryBuffer {
        bytes: [0; 64],
        len: 0,
    };
    if write!(summary, "bytes={} lines={}\n", bytes, lines).is_err() {
        println_to(2, format_args!("wc: output formatting failed"));
        return 1;
    }
    match write_all(1, &summary.bytes[..summary.len]) {
        Ok(()) => 0,
        Err(error) => {
            println_to(2, format_args!("wc: output failed={}", error.errno));
            1
        }
    }
}
