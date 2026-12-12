//! VirtIO block transport for the identity-mapped MiniOS kernel.
extern crate alloc;
use crate::fs::BLOCKS;
use alloc::alloc::{alloc_zeroed, dealloc};
use alloc::sync::Arc;
use core::{alloc::Layout, ptr::NonNull};
use easy_fs::{BlockDevice, BLOCK_SZ};
use spin::Mutex;
use virtio_drivers::{Hal, MmioTransport, PhysAddr, VirtAddr, VirtIOBlk, VirtIOHeader};

struct IdentityHal;
impl Hal for IdentityHal {
    fn dma_alloc(pages: usize) -> PhysAddr {
        let Some(size) = pages.checked_mul(4096) else {
            return 0;
        };
        let Ok(layout) = Layout::from_size_align(size, 4096) else {
            return 0;
        };
        if size == 0 {
            return 0;
        }
        // The supervisor heap is physically contiguous and identity mapped. The
        // driver's DMA guard owns the pages until its matching deallocation.
        unsafe { alloc_zeroed(layout) as usize }
    }
    fn dma_dealloc(address: PhysAddr, pages: usize) -> i32 {
        let Some(size) = pages.checked_mul(4096) else {
            return -1;
        };
        let Ok(layout) = Layout::from_size_align(size, 4096) else {
            return -1;
        };
        if address == 0 || size == 0 {
            return -1;
        }
        unsafe {
            dealloc(address as *mut u8, layout);
        }
        0
    }
    fn phys_to_virt(address: PhysAddr) -> VirtAddr {
        address
    }
    fn virt_to_phys(address: VirtAddr) -> PhysAddr {
        address
    }
}

struct DeviceBlock(Mutex<VirtIOBlk<IdentityHal, MmioTransport>>);
// The MMIO and queue pointers remain valid for this device's lifetime. All
// accesses are serialized by the mutex, on one hart with SIE off in the kernel.
unsafe impl Send for DeviceBlock {}
unsafe impl Sync for DeviceBlock {}

impl BlockDevice for DeviceBlock {
    fn read_block(&self, block: usize, bytes: &mut [u8]) {
        assert!(block < BLOCKS && bytes.len() == BLOCK_SZ);
        let mut driver = self.0.lock();
        driver.read_block(block, bytes).expect("VirtIO block read");
        driver.ack_interrupt();
    }
    fn write_block(&self, block: usize, bytes: &[u8]) {
        assert!(block < BLOCKS && bytes.len() == BLOCK_SZ);
        let mut driver = self.0.lock();
        driver
            .write_block(block, bytes)
            .expect("VirtIO block write");
        driver.ack_interrupt();
    }
}

/// Mount the existing fixed-size image. Missing devices/images keep M1 usable.
pub fn init() -> bool {
    if crate::fs::mounted_root().is_some() {
        return true;
    }
    for address in (0x1000_1000usize..=0x1000_8000).step_by(4096) {
        // QEMU may place its first attached disk at the last virtio-mmio slot.
        let magic = unsafe { (address as *const u32).read_volatile() };
        let device = unsafe { ((address + 8) as *const u32).read_volatile() };
        if magic != 0x7472_6976 || device != 2 {
            continue;
        }
        let capacity = unsafe {
            ((address + 0x100) as *const u32).read_volatile() as u64
                | (((address + 0x104) as *const u32).read_volatile() as u64) << 32
        };
        if capacity < BLOCKS as u64 {
            return false;
        }
        let header = NonNull::new(address as *mut VirtIOHeader).unwrap();
        let Ok(transport) = (unsafe { MmioTransport::new(header) }) else {
            return false;
        };
        let Ok(driver) = VirtIOBlk::<IdentityHal, _>::new(transport) else {
            return false;
        };
        let disk: Arc<dyn BlockDevice> = Arc::new(DeviceBlock(Mutex::new(driver)));
        return crate::fs::mount(disk);
    }
    false
}
