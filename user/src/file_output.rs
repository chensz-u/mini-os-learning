use core::fmt::{self, Write};

pub fn output(fd: usize, args: fmt::Arguments<'_>) -> Result<(), isize> {
    struct Buffer {
        bytes: [u8; 512],
        len: usize,
    }
    impl Write for Buffer {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            if text.len() > self.bytes.len() - self.len {
                return Err(fmt::Error);
            }
            self.bytes[self.len..self.len + text.len()].copy_from_slice(text.as_bytes());
            self.len += text.len();
            Ok(())
        }
    }
    let mut buffer = Buffer {
        bytes: [0; 512],
        len: 0,
    };
    buffer.write_fmt(args).map_err(|_| mini_user::EIO)?;
    mini_user::write_all(fd, &buffer.bytes[..buffer.len]).map_err(|e| e.errno)
}
