//! A bounded lexer for MiniOS pipelines and file redirections.
use crate::command::{Command, CommandError};

const MAX_LINE: usize = 255;
const MAX_STAGES: usize = 4;
const MAX_FILENAME: usize = 255;
const MAX_COMPONENT: usize = 27;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineError {
    InputTooLong,
    EmbeddedNul,
    TooManyArgs,
    TooManyStages,
    EmptyStage,
    UnclosedQuote,
    TrailingEscape,
    MissingRedirectTarget,
    DuplicateInput,
    DuplicateOutput,
    InputNotFirst,
    OutputNotLast,
    InvalidFilename,
    UnsupportedOperator,
}

#[cfg(test)]
mod directory_redirect_tests {
    extern crate std;
    use super::*;

    #[test]
    fn redirects_preserve_real_path_components() {
        for path in [
            "/work/sub/data",
            "./data",
            "missing/../data",
            "file/../data",
            "//work//sub/",
            "/",
            ".",
            "..",
        ] {
            let line = std::format!("cat < '{}' > '{}'", path, path);
            let pipeline = Pipeline::parse(&line).unwrap();
            assert_eq!(pipeline.stage(0).unwrap().input(), Some(path));
            assert_eq!(pipeline.stage(0).unwrap().output(), Some(path));
        }
    }

    #[test]
    fn redirection_path_storage_and_component_bounds() {
        let component = "a".repeat(27);
        let path = std::format!("/{}/{}", component, component);
        let pipeline = Pipeline::parse(&std::format!("cat < {}", path)).unwrap();
        assert_eq!(pipeline.stage(0).unwrap().input(), Some(path.as_str()));
        for path in ["a".repeat(28), "a/b?".into(), "".into()] {
            assert_eq!(
                Pipeline::parse(&std::format!("cat < '{}'", path)),
                Err(PipelineError::InvalidFilename)
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filename {
    bytes: [u8; MAX_FILENAME],
    len: u8,
}

impl Filename {
    fn parse(bytes: &[u8]) -> Result<Self, PipelineError> {
        if bytes.is_empty()
            || bytes.len() > MAX_FILENAME
            || !bytes
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(byte))
            || bytes
                .split(|byte| *byte == b'/')
                .any(|component| component.len() > MAX_COMPONENT)
        {
            return Err(PipelineError::InvalidFilename);
        }
        let mut name = Self {
            bytes: [0; MAX_FILENAME],
            len: bytes.len() as u8,
        };
        name.bytes[..bytes.len()].copy_from_slice(bytes);
        Ok(name)
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineStage {
    pub command: Command,
    input: Option<Filename>,
    output: Option<Filename>,
    append: bool,
}

impl PipelineStage {
    const EMPTY: Self = Self {
        command: Command::empty(),
        input: None,
        output: None,
        append: false,
    };

    pub fn input(&self) -> Option<&str> {
        self.input.as_ref().map(Filename::as_str)
    }

    pub fn output(&self) -> Option<&str> {
        self.output.as_ref().map(Filename::as_str)
    }

    pub fn append(&self) -> bool {
        self.append
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pipeline {
    stages: [PipelineStage; MAX_STAGES],
    len: usize,
}

impl Pipeline {
    pub fn parse(line: &str) -> Result<Self, PipelineError> {
        if line.len() > MAX_LINE {
            return Err(PipelineError::InputTooLong);
        }

        let mut result = Self {
            stages: [PipelineStage::EMPTY; MAX_STAGES],
            len: 1,
        };
        let mut word = [0u8; MAX_LINE];
        let (mut word_len, mut active, mut quote, mut escape, mut redirect) =
            (0usize, false, 0u8, false, 0u8);
        let mut index = 0usize;

        let bytes = line.as_bytes();
        let mut cursor = 0usize;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            if byte == 0 {
                return Err(PipelineError::EmbeddedNul);
            }
            if escape {
                word[word_len] = byte;
                word_len += 1;
                escape = false;
                cursor += 1;
                continue;
            }
            if byte == b'\\' && quote != b'\'' {
                active = true;
                escape = true;
                cursor += 1;
                continue;
            }
            if quote != 0 {
                if byte == quote {
                    quote = 0;
                } else {
                    word[word_len] = byte;
                    word_len += 1;
                }
                cursor += 1;
                continue;
            }
            if byte == b'\'' || byte == b'"' {
                active = true;
                quote = byte;
                cursor += 1;
            } else if byte.is_ascii_whitespace() {
                Self::finish_word(
                    &mut result,
                    index,
                    &word,
                    &mut word_len,
                    &mut active,
                    &mut redirect,
                )?;
                cursor += 1;
            } else if byte == b'|' {
                Self::finish_word(
                    &mut result,
                    index,
                    &word,
                    &mut word_len,
                    &mut active,
                    &mut redirect,
                )?;
                if redirect != 0 {
                    return Err(PipelineError::MissingRedirectTarget);
                }
                if result.stages[index].command.is_empty() {
                    return Err(PipelineError::EmptyStage);
                }
                if result.len == MAX_STAGES {
                    return Err(PipelineError::TooManyStages);
                }
                index += 1;
                result.len += 1;
                cursor += 1;
            } else if byte == b'<' || byte == b'>' {
                Self::finish_word(
                    &mut result,
                    index,
                    &word,
                    &mut word_len,
                    &mut active,
                    &mut redirect,
                )?;
                if redirect != 0 {
                    return Err(PipelineError::MissingRedirectTarget);
                }
                let stage = &mut result.stages[index];
                if byte == b'<' {
                    if stage.input.is_some() {
                        return Err(PipelineError::DuplicateInput);
                    }
                    redirect = 1;
                } else {
                    if stage.output.is_some() {
                        return Err(PipelineError::DuplicateOutput);
                    }
                    redirect = 2;
                    if cursor + 1 < bytes.len() && bytes[cursor + 1] == b'>' {
                        redirect = 3;
                        cursor += 1;
                    }
                }
                cursor += 1;
            } else if byte == b'&' || byte == b';' {
                return Err(PipelineError::UnsupportedOperator);
            } else {
                word[word_len] = byte;
                word_len += 1;
                active = true;
                cursor += 1;
            }
        }

        if escape {
            return Err(PipelineError::TrailingEscape);
        }
        if quote != 0 {
            return Err(PipelineError::UnclosedQuote);
        }
        Self::finish_word(
            &mut result,
            index,
            &word,
            &mut word_len,
            &mut active,
            &mut redirect,
        )?;
        if redirect != 0 {
            return Err(PipelineError::MissingRedirectTarget);
        }
        for stage_index in 0..result.len {
            let stage = &result.stages[stage_index];
            if stage.command.is_empty() {
                return Err(PipelineError::EmptyStage);
            }
            if stage.input.is_some() && stage_index != 0 {
                return Err(PipelineError::InputNotFirst);
            }
            if stage.output.is_some() && stage_index + 1 != result.len {
                return Err(PipelineError::OutputNotLast);
            }
        }
        Ok(result)
    }

    fn finish_word(
        result: &mut Self,
        index: usize,
        word: &[u8; MAX_LINE],
        word_len: &mut usize,
        active: &mut bool,
        redirect: &mut u8,
    ) -> Result<(), PipelineError> {
        if !*active {
            return Ok(());
        }
        let stage = &mut result.stages[index];
        if *redirect == 0 {
            stage
                .command
                .push_word(&word[..*word_len])
                .map_err(Self::map_command_error)?;
        } else {
            let filename = Filename::parse(&word[..*word_len])?;
            match *redirect {
                1 => stage.input = Some(filename),
                2 => stage.output = Some(filename),
                3 => {
                    stage.output = Some(filename);
                    stage.append = true;
                }
                _ => return Err(PipelineError::UnsupportedOperator),
            }
            *redirect = 0;
        }
        *word_len = 0;
        *active = false;
        Ok(())
    }

    fn map_command_error(error: CommandError) -> PipelineError {
        match error {
            CommandError::InputTooLong => PipelineError::InputTooLong,
            CommandError::TooManyArgs => PipelineError::TooManyArgs,
            CommandError::UnclosedQuote => PipelineError::UnclosedQuote,
            CommandError::TrailingEscape => PipelineError::TrailingEscape,
            CommandError::EmbeddedNul => PipelineError::EmbeddedNul,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn stage(&self, index: usize) -> Option<&PipelineStage> {
        self.stages.get(index).filter(|_| index < self.len)
    }
}
