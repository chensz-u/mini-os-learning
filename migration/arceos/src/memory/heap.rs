use super::*;

pub(super) const LIMIT: usize = crate::userspace::STACK_BOTTOM - 4096;

impl UserMemory {
    pub fn init_heap(&mut self, base: usize) -> AxResult {
        if base == 0 || base > LIMIT || base & 4095 != 0 {
            return Err(AxError::InvalidInput);
        }
        self.heap_base = base;
        self.program_break = base;
        Ok(())
    }

    pub fn brk(&mut self, address: usize) -> isize {
        if address == 0 {
            return self.program_break as isize;
        }
        if self.heap_base == 0 || !(self.heap_base..=self.heap_limit()).contains(&address) {
            return mini_abi::EINVAL;
        }
        if address < self.program_break {
            let first = (address + 4095) & !4095;
            self.remove_leaves(first, self.program_break);
        }
        self.program_break = address;
        address as isize
    }
}
