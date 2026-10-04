//! Single-hart identity kernel address space; no user-VA aliases and no SUM.
use super::*;
static mut KERNEL: Option<Memory> = None;
static mut BASE_FRAMES: usize = 0;
extern "C" {
    static stext: u8;
    static etext: u8;
    static strampoline: u8;
    static etrampoline: u8;
    static srodata: u8;
    static erodata: u8;
    static sdata: u8;
    static edata: u8;
    static sheap: u8;
    static eheap: u8;
    static stransition: u8;
    static etransition: u8;
    static sguard: u8;
    static eguard: u8;
    static boot_stack_bottom: u8;
    static boot_stack_top: u8;
    static emergency_bottom: u8;
    static emergency_top: u8;
    static mut transition: u8;
    fn kernel_trap();
}
macro_rules! addr {
    ($s:ident) => {
        core::ptr::addr_of!($s) as usize
    };
}
fn ranges() -> [(usize, usize, usize); 9] {
    [
        (addr!(stext), addr!(etext), R | X),
        (addr!(strampoline), addr!(etrampoline), R | X),
        (addr!(srodata), addr!(erodata), R),
        (addr!(sdata), addr!(edata), R | W),
        (addr!(sheap), addr!(eheap), R | W),
        (addr!(stransition), addr!(etransition), R | W),
        (addr!(boot_stack_bottom), addr!(boot_stack_top), R | W),
        (addr!(emergency_bottom), addr!(emergency_top), R | W),
        (0x10001000, 0x10009000, R | W),
    ]
}
pub fn token() -> usize {
    unsafe {
        (&*core::ptr::addr_of!(KERNEL))
            .as_ref()
            .map_or(0, Memory::token)
    }
}
pub fn baseline() -> usize {
    unsafe { BASE_FRAMES }
}
pub fn current() -> usize {
    let v;
    unsafe {
        asm!("csrr {}, satp",out(reg)v);
    }
    v
}
pub fn assert_active() {
    let expected = token();
    if expected != 0 {
        assert_eq!(current(), expected);
    } else {
        assert!(!crate::task::paged());
    }
}
pub fn user_transition(mem: &mut Memory) -> Result<(), ()> {
    for (start, end, flags) in [ranges()[1], ranges()[5]] {
        for va in (start..end).step_by(PAGE) {
            mem.map(va, va, flags)?;
        }
    }
    Ok(())
}
pub fn select(mem: &Memory) {
    assert_active();
    unsafe {
        (core::ptr::addr_of_mut!(transition) as *mut usize)
            .add(35)
            .write(mem.token());
    }
}
pub fn init() {
    let mut mem = Memory::empty().expect("kernel root");
    for (start, end, flags) in ranges() {
        assert_eq!(start % PAGE, 0);
        assert_eq!(end % PAGE, 0);
        for va in (start..end).step_by(PAGE) {
            mem.map(va, va, flags).expect("kernel map");
        }
    }
    unsafe {
        let data = core::ptr::addr_of_mut!(transition) as *mut usize;
        data.add(34).write(mem.token());
        data.add(36).write(addr!(boot_stack_top));
        data.add(37).write(crate::trap::trap_handler as usize);
        data.add(38).write(kernel_trap as usize);
        let gp: usize;
        let tp: usize;
        asm!("mv {}, gp",out(reg)gp);
        asm!("mv {}, tp",out(reg)tp);
        data.add(39).write(gp);
        data.add(40).write(tp);
        KERNEL = Some(mem);
        BASE_FRAMES = frame_count();
        asm!("csrw stvec, {}",in(reg)kernel_trap as usize);
        asm!("csrc sstatus, {}",in(reg)(1usize<<18)|(1<<1));
        asm!("csrw satp, {}", "sfence.vma",in(reg)token());
    }
    audit();
    crate::println!(
        "[kmap] active satp={:#x} resident_frames={} transition=static stack=static",
        current(),
        baseline()
    );
}
fn expected(va: usize) -> Option<usize> {
    ranges()
        .into_iter()
        .find(|(s, e, _)| (*s..*e).contains(&va))
        .map(|(_, _, p)| p)
}
// Walk the installed tree, not just the intended map. No huge leaves or aliases.
unsafe fn walk(pa: usize, level: usize, prefix: usize) -> usize {
    let mut leaves = 0;
    for i in 0..512 {
        let p = table(pa)[i];
        if p & 1 == 0 {
            assert_eq!(p, 0);
            continue;
        }
        let va = prefix | (i << (12 + 9 * level));
        let physical = (p >> 10) << 12;
        if p & (R | W | X) != 0 {
            assert_eq!(level, 0);
            assert_eq!(va, physical);
            let flags = expected(va).expect("unexpected kernel leaf");
            assert_eq!(p & 1023, flags | 1 | 64 | 128);
            assert_eq!(p & U, 0);
            assert_ne!(flags, R | W | X);
            leaves += 1;
        } else {
            assert!(level > 0);
            assert_eq!(p & 1023, 1);
            leaves += walk(physical, level - 1, va);
        }
    }
    leaves
}
pub fn audit() {
    assert_active();
    let mem = unsafe { (&*core::ptr::addr_of!(KERNEL)).as_ref().unwrap() };
    let leaves = unsafe { walk(mem.root, 2, 0) };
    assert_eq!(
        leaves,
        ranges().iter().map(|(s, e, _)| (e - s) / PAGE).sum()
    );
    assert!(mem.lookup(0x10000).is_none());
    for va in (addr!(sguard)..addr!(eguard)).step_by(PAGE) {
        assert!(mem.lookup(va).is_none());
    }
    for (start, end, flags) in ranges() {
        crate::println!(
            "[kmap] range start={:#x} end={:#x} flags={:#x}",
            start,
            end,
            flags | 1 | 64 | 128
        );
    }
    crate::println!(
        "[kmap] audit leaves={} aliases=0 rwx=0 user=0 guard=unmapped",
        leaves
    );
    let mut stack_word = 123usize;
    unsafe {
        let _ = (addr!(stext) as *const usize).read_volatile();
        let _ = (addr!(srodata) as *const usize).read_volatile();
        core::ptr::addr_of_mut!(stack_word).write_volatile(456);
        let p = alloc_zeroed(Layout::from_size_align(PAGE, PAGE).unwrap());
        assert!(!p.is_null());
        p.write_volatile(77);
        assert_eq!(p.read_volatile(), 77);
        dealloc(p, Layout::from_size_align(PAGE, PAGE).unwrap());
    }
    assert_eq!(stack_word, 456);
    crate::println!("[kmap] access text-ro=ok data-heap-stack=ok mmio=ready");
}
impl Memory {
    pub fn token(&self) -> usize {
        (8usize << 60) | (self.root >> 12)
    }
    pub fn lookup(&self, va: usize) -> Option<(usize, usize)> {
        let mut at = self.root;
        for level in (0..=2).rev() {
            let p = unsafe { table(at)[(va >> (12 + 9 * level)) & 511] };
            if p & 1 == 0 {
                return None;
            }
            if p & (R | W | X) != 0 {
                return Some(((p >> 10) << 12, p & 1023));
            }
            at = (p >> 10) << 12;
        }
        None
    }
    pub fn audit_user(&self) {
        unsafe fn visit(mem: &Memory, at: usize, level: usize, prefix: usize) -> usize {
            let mut count = 0;
            for i in 0..512 {
                let p = table(at)[i];
                if p & 1 == 0 {
                    assert_eq!(p, 0);
                    continue;
                }
                let va = prefix | (i << (12 + 9 * level));
                let pa = (p >> 10) << 12;
                if p & (R | W | X) == 0 {
                    assert!(level > 0);
                    count += visit(mem, pa, level - 1, va);
                    continue;
                }
                assert_eq!(level, 0);
                if va < USER_END {
                    let page = mem.page(va).expect("user leaf owner");
                    assert_eq!(page.frame.address, pa);
                    assert_ne!(p & U, 0);
                    assert_ne!(p & (W | X), W | X);
                    let flags = if page.cow {
                        (page.flags & !W) | COW
                    } else {
                        page.flags
                    };
                    assert_eq!(p & 1023, flags | 1 | 64 | 128);
                } else {
                    let flags = if (ranges()[1].0..ranges()[1].1).contains(&va) {
                        R | X
                    } else {
                        assert!((ranges()[5].0..ranges()[5].1).contains(&va));
                        R | W
                    };
                    assert_eq!(pa, va);
                    assert_eq!(p & 1023, flags | 1 | 64 | 128);
                }
                count += 1;
            }
            count
        }
        assert_eq!(
            unsafe { visit(self, self.root, 2, 0) },
            self.pages.len() + 2
        );
    }
}
