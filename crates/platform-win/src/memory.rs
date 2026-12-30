use core::ffi::c_void;
use windows::Win32::System::Memory::{VirtualLock, VirtualUnlock};

/// Attempts to pin a dedicated, fixed-size, non-moving buffer (such as `WordBuffer`'s
/// `Box<[KeyEvent; 64]>` or `VirtualAlloc` pages) into physical memory so keystrokes are not paged
/// to disk.
///
/// # Usage contract
/// Only pass slices whose backing allocation is fixed-size and will NOT reallocate or move before
/// `virtual_unlock_fixed` is called (never pass a growable `Vec` or short-lived stack slice).
pub fn try_virtual_lock_fixed<T>(buf: &mut [T]) -> bool {
    let byte_len = core::mem::size_of_val(buf);
    if byte_len == 0 {
        return true;
    }
    // SAFETY: `buf` points to `byte_len` valid, contiguous bytes owned exclusively by the caller.
    // `VirtualLock` only marks those pages non-pageable and does not read, write, or retain the
    // pointer past the call. Callers must unlock before freeing/moving per the contract above.
    unsafe { VirtualLock(buf.as_mut_ptr().cast::<c_void>(), byte_len).is_ok() }
}

/// Unlocks a buffer previously locked with `try_virtual_lock_fixed`.
///
/// # Usage contract
/// Pass the exact same non-moving backing region that was locked by `try_virtual_lock_fixed`.
pub fn virtual_unlock_fixed<T>(buf: &mut [T]) {
    let byte_len = core::mem::size_of_val(buf);
    if byte_len == 0 {
        return;
    }
    // SAFETY: `buf` points to `byte_len` valid, contiguous bytes owned exclusively by the caller.
    // `VirtualUnlock` only clears the working-set lock on those pages; ignoring failure handles
    // cases where `try_virtual_lock_fixed` failed (e.g. working-set quota).
    unsafe {
        let _ = VirtualUnlock(buf.as_mut_ptr().cast::<c_void>(), byte_len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_virtual_lock_unlock_fixed_box_slice() {
        let mut fixed: Box<[u8; 64]> = Box::new([0u8; 64]);
        let locked = try_virtual_lock_fixed(&mut fixed[..]);
        if locked {
            virtual_unlock_fixed(&mut fixed[..]);
        }
        let mut empty: [u8; 0] = [];
        assert!(try_virtual_lock_fixed(&mut empty));
        virtual_unlock_fixed(&mut empty);
    }
}
