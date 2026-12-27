//! Freed memory really goes back to the system.
//!
//! The interface locks its memory in RAM (mlockall in main.rs) so a full
//! tablet never swaps it out. The kernel refuses madvise(MADV_DONTNEED) on
//! locked memory, which is how the allocator gives back what was freed: every
//! picture and page opened once kept its place for good (240 MB on 24/12/2026).
//! Linux 5.18 has its own request for locked memory. This madvise stands in
//! for libc's in the whole program and asks that way when refused.

const DONTNEED_LOCKED: libc::c_int = 24;

/// # Safety
/// As libc's madvise.
#[no_mangle]
pub unsafe extern "C" fn madvise(addr: *mut libc::c_void, len: libc::size_t, advice: libc::c_int) -> libc::c_int {
    let r = libc::syscall(libc::SYS_madvise, addr, len, advice);
    if r != 0 && advice == libc::MADV_DONTNEED && *libc::__errno_location() == libc::EINVAL {
        return libc::syscall(libc::SYS_madvise, addr, len, DONTNEED_LOCKED) as libc::c_int;
    }
    r as libc::c_int
}

#[cfg(test)]
mod tests {
    #[test]
    fn locked_memory_goes_back() {
        const N: usize = 16 * 4096;
        unsafe {
            let p = libc::mmap(std::ptr::null_mut(), N, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0);
            assert_ne!(p, libc::MAP_FAILED);
            assert_eq!(libc::mlock(p, N), 0);
            std::ptr::write_bytes(p as *mut u8, 7, N);
            // libc's name: what the allocator calls
            assert_eq!(libc::madvise(p, N, libc::MADV_DONTNEED), 0, "refused");
            // given back: the next read finds a fresh, empty page
            assert!((0..N).step_by(4096).all(|i| *(p as *const u8).add(i) == 0));
            // a wrong request is still refused
            assert_eq!(libc::madvise((p as usize + 1) as *mut _, N, libc::MADV_DONTNEED), -1);
            libc::munmap(p, N);
        }
    }
}
