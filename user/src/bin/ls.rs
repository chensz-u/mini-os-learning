#![no_std]
#![no_main]
use mini_user::*;
#[path = "../file_output.rs"]
mod file_output;
#[no_mangle]
pub extern "C" fn main(argc: usize, argv: usize) -> i32 {
    if argc > 2 {
        let _ = file_output::output(2, format_args!("usage: ls [PATH]\n"));
        return 1;
    }
    let path = if argc == 2 {
        let Some(path) = (unsafe { arg(1, argc, argv) }) else {
            return 1;
        };
        path
    } else {
        "."
    };
    let mut entries = [DirEntryInfo::default(); 16];
    let mut start = 0;
    loop {
        let count = readdir_at(path, start, &mut entries);
        if count < 0 {
            let _ = file_output::output(
                2,
                format_args!("ls: {}: {} ({})\n", path, count, errno_name(count)),
            );
            return 1;
        }
        if count == 0 {
            return 0;
        }
        if count as usize > entries.len() {
            return 1;
        }
        for entry in &entries[..count as usize] {
            let len = entry.name.iter().position(|&b| b == 0).unwrap_or(32);
            let name = core::str::from_utf8(&entry.name[..len]).unwrap_or("?");
            let result = match entry.kind {
                DIRENT_DIRECTORY => file_output::output(1, format_args!("{}/ 0\n", name)),
                DIRENT_FILE => file_output::output(1, format_args!("{} {}\n", name, entry.size)),
                _ => return 1,
            };
            if result.is_err() {
                return 1;
            }
        }
        start += count as usize;
    }
}
