#![no_std]

use allocator::{AllocError, AllocResult, BaseAllocator, ByteAllocator, PageAllocator};
use core::{alloc::Layout, ptr::NonNull};

/// Early memory allocator
/// Use it before formal bytes-allocator and pages-allocator can work!
/// This is a double-end memory range:
/// - Alloc bytes forward
/// - Alloc pages backward
///
/// [ bytes-used | avail-area | pages-used ]
/// |            | -->    <-- |            |
/// start       b_pos        p_pos       end
///
/// For bytes area, 'count' records number of allocations.
/// When it goes down to ZERO, free bytes-used area.
/// For pages area, it will never be freed!
pub struct EarlyAllocator<const SIZE: usize> {
    start: usize,
    end: usize,
    byte_pos: usize,
    page_pos: usize,
    allocations: usize,
}

impl<const SIZE: usize> EarlyAllocator<SIZE> {
    pub const fn new() -> Self {
        assert!(SIZE.is_power_of_two());
        Self {
            start: 0,
            end: 0,
            byte_pos: 0,
            page_pos: 0,
            allocations: 0,
        }
    }

    fn align_up(addr: usize, align: usize) -> Option<usize> {
        addr.checked_add(align - 1).map(|addr| addr & !(align - 1))
    }

    fn pages_in(start: usize, end: usize) -> usize {
        let end = end & !(SIZE - 1);
        Self::align_up(start, SIZE)
            .map(|start| end.saturating_sub(start) / SIZE)
            .unwrap_or(0)
    }
}

impl<const SIZE: usize> BaseAllocator for EarlyAllocator<SIZE> {
    fn init(&mut self, start: usize, size: usize) {
        let end = start.checked_add(size).expect("memory region overflow");
        self.start = start;
        self.end = end;
        self.byte_pos = start;
        self.page_pos = end;
        self.allocations = 0;
    }

    fn add_memory(&mut self, start: usize, size: usize) -> AllocResult {
        let end = start.checked_add(size).ok_or(AllocError::InvalidParam)?;
        if size == 0 {
            return Err(AllocError::InvalidParam);
        }
        if self.start == self.end {
            self.init(start, size);
        } else if start < self.end && self.start < end {
            return Err(AllocError::MemoryOverlap);
        } else if start == self.end && self.page_pos == self.end {
            self.end = end;
            self.page_pos = end;
        } else if end == self.start && self.allocations == 0 {
            self.start = start;
            self.byte_pos = start;
        } else {
            return Err(AllocError::NoMemory);
        }
        Ok(())
    }
}

impl<const SIZE: usize> ByteAllocator for EarlyAllocator<SIZE> {
    fn alloc(&mut self, layout: Layout) -> AllocResult<NonNull<u8>> {
        if layout.size() == 0 {
            return Ok(NonNull::new(layout.align() as *mut u8).unwrap());
        }
        let start =
            Self::align_up(self.byte_pos.max(1), layout.align()).ok_or(AllocError::NoMemory)?;
        let end = start
            .checked_add(layout.size())
            .ok_or(AllocError::NoMemory)?;
        if end > self.page_pos {
            return Err(AllocError::NoMemory);
        }
        self.byte_pos = end;
        self.allocations += 1;
        Ok(NonNull::new(start as *mut u8).unwrap())
    }

    fn dealloc(&mut self, pos: NonNull<u8>, layout: Layout) {
        if layout.size() == 0 {
            return;
        }
        let start = pos.as_ptr() as usize;
        assert!(self.allocations > 0 && start >= self.start && start < self.byte_pos);
        assert!(layout.size() <= self.byte_pos - start);
        assert!(start & (layout.align() - 1) == 0);
        self.allocations -= 1;
        if self.allocations == 0 {
            self.byte_pos = self.start;
        }
    }

    fn total_bytes(&self) -> usize {
        self.end - self.start
    }

    fn used_bytes(&self) -> usize {
        self.byte_pos - self.start
    }

    fn available_bytes(&self) -> usize {
        self.page_pos - self.byte_pos
    }
}

impl<const SIZE: usize> PageAllocator for EarlyAllocator<SIZE> {
    const PAGE_SIZE: usize = SIZE;

    fn alloc_pages(&mut self, num_pages: usize, align_pow2: usize) -> AllocResult<usize> {
        if num_pages == 0 || !align_pow2.is_power_of_two() || align_pow2 < SIZE {
            return Err(AllocError::InvalidParam);
        }
        let size = num_pages.checked_mul(SIZE).ok_or(AllocError::NoMemory)?;
        let start = self
            .page_pos
            .checked_sub(size)
            .ok_or(AllocError::NoMemory)?
            & !(align_pow2 - 1);
        if start < self.byte_pos {
            return Err(AllocError::NoMemory);
        }
        self.page_pos = start;
        Ok(start)
    }

    fn dealloc_pages(&mut self, _pos: usize, _num_pages: usize) {
        // Early page allocations are permanent; only the byte front is recycled.
    }

    fn total_pages(&self) -> usize {
        Self::pages_in(self.start, self.end)
    }

    fn used_pages(&self) -> usize {
        Self::pages_in(self.page_pos, self.end)
    }

    fn available_pages(&self) -> usize {
        Self::pages_in(self.byte_pos, self.page_pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn bytes_and_pages_obey_alignment_without_overlapping() {
        let mut allocator = EarlyAllocator::<4096>::new();
        allocator.init(0x1003, 0x9000);
        let bytes = allocator.alloc(layout(17, 32)).unwrap();
        let pages = allocator.alloc_pages(2, 8192).unwrap();
        assert_eq!(bytes.as_ptr() as usize, 0x1020);
        assert_eq!(pages, 0x8000);
        assert!(bytes.as_ptr() as usize + 17 <= pages);
        assert_eq!(allocator.available_bytes(), 0x8000 - 0x1031);
        assert_eq!(allocator.available_pages(), 6);
    }

    #[test]
    fn last_byte_free_recycles_all_byte_allocations() {
        let mut allocator = EarlyAllocator::<4096>::new();
        allocator.init(0x1003, 0x9000);
        let page = allocator.alloc_pages(1, 4096).unwrap();
        let first = allocator.alloc(layout(17, 32)).unwrap();
        let second = allocator.alloc(layout(100, 128)).unwrap();
        allocator.dealloc(first, layout(17, 32));
        allocator.dealloc(second, layout(100, 128));
        assert_eq!(allocator.used_bytes(), 0);
        assert_eq!(allocator.available_bytes(), page - 0x1003);
    }
}
