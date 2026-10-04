#![no_std]
#![no_main]
use mini_user::*;
#[no_mangle]
pub extern "C" fn main(_: usize, _: usize) -> i32 {
    let m = vmstat();
    println!(
        "vmstat v{}: physical={} data={} tables={} peak={}",
        m.version, m.global_frames, m.global_data_frames, m.global_table_frames, m.peak_frames
    );
    println!(
        "process: resident={} shared={} cow={} heap_virtual={} heap_resident={}",
        m.resident_pages, m.shared_pages, m.cow_pages, m.heap_reserved_pages, m.heap_resident_pages
    );
    println!("events: global_copies={} unique_reuses={} lazy={} process_copies={} process_lazy={} mode={}", m.cow_copies, m.cow_reuses, m.lazy_allocations, m.process_cow_copies, m.process_lazy, m.fork_mode);
    println!(
        "heap: base={:#x} break={:#x} limit={:#x}",
        m.heap_base, m.brk, m.heap_limit
    );
    0
}
