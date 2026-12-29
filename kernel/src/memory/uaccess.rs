//! Acesso seguro a memoria de usuario (Ring 3) a partir das syscalls.
//! Todo ponteiro vindo de um processo e validado contra a tabela CR3 ativa
//! antes de ser lido/escrito, evitando #PF dentro do kernel.

use alloc::string::String;
use alloc::vec::Vec;

use crate::memory::vmm;

const MAX_UACCESS_BYTES: usize = 16 * 1024 * 1024;
const MAX_CSTR_BYTES: usize = 4096;

struct SmapGuard(bool);

impl SmapGuard {
    #[inline]
    fn enter() -> Self {
        let active = crate::arch::smap_active();
        if active {
            unsafe { core::arch::asm!("stac", options(nostack, nomem)); }
        }
        Self(active)
    }
}

impl Drop for SmapGuard {
    #[inline]
    fn drop(&mut self) {
        if self.0 {
            unsafe { core::arch::asm!("clac", options(nostack, nomem)); }
        }
    }
}

pub fn read_bytes(ptr: u64, len: usize) -> Option<Vec<u8>> {
    if len == 0 {
        return Some(Vec::new());
    }
    if len > MAX_UACCESS_BYTES || ptr == 0 || !vmm::user_range_ok(ptr, len, false) {
        return None;
    }
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let _smap = SmapGuard::enter();
    unsafe {
        out.extend_from_slice(core::slice::from_raw_parts(ptr as *const u8, len));
    }
    Some(out)
}

pub fn write_bytes(ptr: u64, data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    if data.len() > MAX_UACCESS_BYTES || ptr == 0 || !vmm::user_range_ok(ptr, data.len(), true) {
        return false;
    }
    let _smap = SmapGuard::enter();
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len());
    }
    true
}

/// Le string C terminada em NUL (no maximo `max` bytes), validando pagina a pagina.
pub fn read_cstr(ptr: u64, max: usize) -> Option<String> {
    if ptr == 0 || max == 0 || max > MAX_CSTR_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(max.min(128)).ok()?;
    let mut checked_page = u64::MAX;
    for i in 0..max as u64 {
        let addr = ptr.checked_add(i)?;
        let page = addr & !0xFFF;
        if page != checked_page {
            if !vmm::user_range_ok(addr, 1, false) {
                return None;
            }
            checked_page = page;
        }
        let _smap = SmapGuard::enter();
        let c = unsafe { (addr as *const u8).read() };
        drop(_smap);
        if c == 0 {
            return Some(String::from_utf8_lossy(&bytes).into_owned());
        }
        if bytes.len() == bytes.capacity() {
            bytes.try_reserve(1).ok()?;
        }
        bytes.push(c);
    }
    // C strings supplied by user space must be NUL-terminated within the
    // requested bound. Treat a missing terminator as an invalid pointer input.
    None
}

pub fn read_u64(ptr: u64) -> Option<u64> {
    let b = read_bytes(ptr, 8)?;
    Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

pub fn read_i32(ptr: u64) -> Option<i32> {
    let b = read_bytes(ptr, 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn write_u32(ptr: u64, v: u32) -> bool {
    write_bytes(ptr, &v.to_le_bytes())
}

pub fn write_u64(ptr: u64, v: u64) -> bool {
    write_bytes(ptr, &v.to_le_bytes())
}

pub fn write_i32(ptr: u64, v: i32) -> bool {
    write_bytes(ptr, &v.to_le_bytes())
}
