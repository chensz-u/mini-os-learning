#![no_std]
#![no_main]
use mini_user::*;
#[path = "../file_output.rs"]
mod file_output;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let mut s = FsInfo::default();
    let result = statfs(&mut s);
    if result < 0 {
        let _ = file_output::output(2, format_args!("df: {} ({})\n", result, errno_name(result)));
        return 1;
    }
    i32::from(file_output::output(1,format_args!("df snapshot version={} (before output writes)\nphysical bitmap: block_size={} total_blocks={} free_blocks={} used_blocks={}\ninodes: total={} free={} visible_files={}\nlogical quota: used_bytes={} quota_bytes={} file_limit_bytes={}\nopen deleted: files={} descriptions={} file_fds={}\n",s.version,s.block_size,s.data_blocks,s.free_data_blocks,s.data_blocks-s.free_data_blocks,s.inodes,s.free_inodes,s.visible_files,s.logical_bytes,s.quota_bytes,s.file_limit_bytes,s.unlinked_files,s.open_descriptions,s.open_file_fds)).is_err())
}
