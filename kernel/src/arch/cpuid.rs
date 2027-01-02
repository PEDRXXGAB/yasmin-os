use core::arch::x86_64::__cpuid;

pub struct CpuBrand {
    buf: [u8; 48],
    len: usize,
}

impl CpuBrand {
    pub fn detect() -> Self {
        let mut raw = [0u8; 48];
        #[allow(unused_unsafe)]
        let max_ext = unsafe { __cpuid(0x8000_0000) }.eax;

        if max_ext >= 0x8000_0004 {
            for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
                #[allow(unused_unsafe)]
                let res = unsafe { __cpuid(*leaf) };
                let base = i * 16;
                raw[base..base + 4].copy_from_slice(&res.eax.to_le_bytes());
                raw[base + 4..base + 8].copy_from_slice(&res.ebx.to_le_bytes());
                raw[base + 8..base + 12].copy_from_slice(&res.ecx.to_le_bytes());
                raw[base + 12..base + 16].copy_from_slice(&res.edx.to_le_bytes());
            }
        } else {
            let fallback = b"AMD64 PROCESSOR";
            raw[..fallback.len()].copy_from_slice(fallback);
        }

        // Remove espacos repetidos, espacos no inicio e bytes nulos
        let mut clean = [0u8; 48];
        let mut len = 0usize;
        let mut prev_space = true;
        for &b in &raw {
            if b == 0 {
                break;
            }
            let ch = if b.is_ascii_graphic() || b == b' ' { b } else { b' ' };
            if ch == b' ' {
                if !prev_space && len < clean.len() {
                    clean[len] = b' ';
                    len += 1;
                }
                prev_space = true;
            } else if len < clean.len() {
                clean[len] = ch.to_ascii_uppercase();
                len += 1;
                prev_space = false;
            }
        }
        while len > 0 && clean[len - 1] == b' ' {
            len -= 1;
        }

        Self { buf: clean, len }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("AMD64 CPU")
    }
}

/// Reads package/core temperature in Celsius via `IA32_THERM_STATUS` (0x19C)
/// and `IA32_TEMPERATURE_TARGET` (0x1A2) when supported by CPUID leaf 6.
#[allow(dead_code)]
pub fn read_cpu_temp_celsius() -> Option<u32> {
    let max_leaf = __cpuid(0).eax;
    if max_leaf < 6 {
        return None;
    }
    let leaf6 = __cpuid(6);
    if (leaf6.eax & 1) == 0 {
        return None; // Digital Thermal Sensor (DTS) indisponivel
    }
    use x86_64::registers::model_specific::Msr;
    let status = unsafe { Msr::new(0x19C).read() };
    if (status & (1 << 31)) == 0 {
        return None; // Reading Valid bit = 0
    }
    let digital_readout = ((status >> 16) & 0x7F) as u32;
    let tj_max_raw = unsafe { (Msr::new(0x1A2).read() >> 16) & 0xFF } as u32;
    let tj_max = if (60..=125).contains(&tj_max_raw) { tj_max_raw } else { 100 };
    Some(tj_max.saturating_sub(digital_readout))
}
