use alloc::sync::Arc;

pub type FileHandle = Arc<spin::Mutex<crate::fs::OpenFile>>;

#[derive(Clone)]
pub enum Entry {
    ConsoleIn,
    ConsoleOut,
    ConsoleErr,
    File(FileHandle),
    Pipe(crate::pipe::PipeEnd),
}

impl Entry {
    pub fn standard() -> [Option<Self>; 16] {
        let mut files = [const { None }; 16];
        files[0] = Some(Self::ConsoleIn);
        files[1] = Some(Self::ConsoleOut);
        files[2] = Some(Self::ConsoleErr);
        files
    }
}
