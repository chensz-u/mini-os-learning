//! Bounded shell words. Backslash escapes outside single quotes; no expansion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandError {
    InputTooLong,
    TooManyArgs,
    UnclosedQuote,
    TrailingEscape,
    EmbeddedNul,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    bytes: [u8; 255],
    ranges: [(usize, usize); 16],
    len: usize,
    used: usize,
}
impl Command {
    pub fn parse(input: &str) -> Result<Self, CommandError> {
        if input.len() > 255 {
            return Err(CommandError::InputTooLong);
        }
        let mut result = Self::empty();
        let (mut out, mut start, mut active, mut quote, mut escape) = (0, 0, false, 0u8, false);
        for byte in input.bytes() {
            if byte == 0 {
                return Err(CommandError::EmbeddedNul);
            }
            if escape {
                result.bytes[out] = byte;
                out += 1;
                escape = false;
                continue;
            }
            if byte == b'\\' && quote != b'\'' {
                if !active {
                    active = true;
                    start = out;
                }
                escape = true;
                continue;
            }
            if quote != 0 {
                if byte == quote {
                    quote = 0;
                } else {
                    result.bytes[out] = byte;
                    out += 1;
                }
                continue;
            }
            if byte == b'\'' || byte == b'"' {
                if !active {
                    active = true;
                    start = out;
                }
                quote = byte;
            } else if byte.is_ascii_whitespace() {
                if active {
                    result.push(start, out)?;
                    active = false;
                }
            } else {
                if !active {
                    active = true;
                    start = out;
                }
                result.bytes[out] = byte;
                out += 1;
            }
        }
        if escape {
            return Err(CommandError::TrailingEscape);
        }
        if quote != 0 {
            return Err(CommandError::UnclosedQuote);
        }
        if active {
            result.push(start, out)?;
        }
        Ok(result)
    }
    fn push(&mut self, start: usize, end: usize) -> Result<(), CommandError> {
        if self.len == 16 {
            return Err(CommandError::TooManyArgs);
        }
        self.ranges[self.len] = (start, end);
        self.len += 1;
        self.used = end;
        Ok(())
    }
    pub(crate) const fn empty() -> Self {
        Self {
            bytes: [0; 255],
            ranges: [(0, 0); 16],
            len: 0,
            used: 0,
        }
    }
    pub(crate) fn push_word(&mut self, word: &[u8]) -> Result<(), CommandError> {
        if self.len == 16 {
            return Err(CommandError::TooManyArgs);
        }
        let end = self
            .used
            .checked_add(word.len())
            .ok_or(CommandError::InputTooLong)?;
        if end > self.bytes.len() {
            return Err(CommandError::InputTooLong);
        }
        self.bytes[self.used..end].copy_from_slice(word);
        self.ranges[self.len] = (self.used, end);
        self.len += 1;
        self.used = end;
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn args(&self) -> [&str; 16] {
        let mut args = [""; 16];
        for (i, &(start, end)) in self.ranges[..self.len].iter().enumerate() {
            args[i] = core::str::from_utf8(&self.bytes[start..end]).unwrap();
        }
        args
    }
}
