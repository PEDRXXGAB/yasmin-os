//! Testes unitários de host para lógica pura do Yasmin OS (sem dependência de hardware).

#[cfg(test)]
mod tests {
    // 1. Checksum IPv4 / RFC 1071 (idêntico ao usado em kernel/src/net/mod.rs)
    fn ipv4_checksum(data: &[u8]) -> u16 {
        let mut sum: u32 = 0;
        let mut i = 0;
        while i + 1 < data.len() {
            sum += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
            i += 2;
        }
        if i < data.len() {
            sum += (data[i] as u32) << 8;
        }
        while (sum >> 16) != 0 {
            sum = (sum & 0xFFFF) + (sum >> 16);
        }
        !(sum as u16)
    }

    // 2. Parser TLV DER mínimo (idêntico ao de kernel/src/net/tls_verify.rs)
    fn read_tlv_len(buf: &[u8]) -> Option<(u8, &[u8], &[u8])> {
        let tag = *buf.first()?;
        if tag & 0x1F == 0x1F {
            return None;
        }
        let first = *buf.get(1)?;
        let (len, hdr) = if first & 0x80 == 0 {
            (first as usize, 2)
        } else {
            let n = (first & 0x7F) as usize;
            if n == 0 || n > 4 {
                return None;
            }
            let mut len = 0usize;
            for i in 0..n {
                len = (len << 8) | *buf.get(2 + i)? as usize;
            }
            (len, 2 + n)
        };
        let end = hdr.checked_add(len)?;
        if end > buf.len() {
            return None;
        }
        Some((tag, &buf[hdr..end], &buf[end..]))
    }

    // 3. Calendário RTC (idêntico ao de kernel/src/drivers/rtc.rs)
    fn days_in_month(year: u16, month: u8) -> u8 {
        match month {
            2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    #[test]
    fn rfc1071_ipv4_header_checksum() {
        // Cabeçalho IPv4 clássico da RFC 1071 / exemplo padrão (checksum = 0xb861)
        let mut hdr = [
            0x45, 0x00, 0x00, 0x73, 0x00, 0x00, 0x40, 0x00, 0x40, 0x11,
            0x00, 0x00, 0xc0, 0xa8, 0x00, 0x01, 0xc0, 0xa8, 0x00, 0xc7,
        ];
        let csum = ipv4_checksum(&hdr);
        assert_eq!(csum, 0xb861);
        hdr[10..12].copy_from_slice(&csum.to_be_bytes());
        assert_eq!(ipv4_checksum(&hdr), 0);
    }

    #[test]
    fn der_tlv_parses_long_and_rejects_malformed() {
        let buf = [0x30, 0x81, 0x02, 0xAA, 0xBB, 0xCC];
        let (tag, val, rest) = read_tlv_len(&buf).unwrap();
        assert_eq!(tag, 0x30);
        assert_eq!(val, &[0xAA, 0xBB]);
        assert_eq!(rest, &[0xCC]);

        assert!(read_tlv_len(&[0x30, 0x05, 0x00]).is_none());
        assert!(read_tlv_len(&[0x30, 0x85, 0, 0, 0, 0, 1]).is_none());
        assert!(read_tlv_len(&[0x1F, 0x01, 0x00]).is_none());
    }

    #[test]
    fn rtc_leap_years_correct() {
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 4), 30);
    }

    #[test]
    fn heap_usage_percent_bounds() {
        let calc = |used: usize, total: usize| -> u8 {
            if total == 0 { 0 } else { ((used * 100) / total).min(100) as u8 }
        };
        assert_eq!(calc(0, 0), 0);
        assert_eq!(calc(32, 64), 50);
        assert_eq!(calc(100, 64), 100);
    }

    #[test]
    fn vfat_lfn_checksum_and_roundtrip() {
        fn lfn_checksum(raw_83: &[u8; 11]) -> u8 {
            let mut sum = 0u8;
            for &b in raw_83 {
                sum = (if (sum & 1) != 0 { 0x80u8 } else { 0u8 })
                    .wrapping_add(sum >> 1)
                    .wrapping_add(b);
            }
            sum
        }
        assert_eq!(lfn_checksum(b"LIMINE  CON"), 0x7E);
        let name = "Meu Documento Longo.txt";
        let units: Vec<u16> = name.encode_utf16().collect();
        let decoded = String::from_utf16_lossy(&units);
        assert_eq!(decoded, name);
    }

    #[test]
    fn deb_path_normalization_and_arch_check() {
        fn is_supported_deb_arch(arch: &str) -> bool {
            matches!(arch.trim(), "amd64" | "all")
        }
        fn normalize_tar_path_safe(raw: &str) -> Option<String> {
            if raw.contains('\0') || raw.contains('\\') {
                return None;
            }
            let mut p = raw.trim();
            while let Some(rest) = p.strip_prefix("./") {
                p = rest;
            }
            p = p.trim_start_matches('/').trim_end_matches('/');
            if p.is_empty() {
                return Some(String::from("/"));
            }
            let mut clean = Vec::new();
            for seg in p.split('/') {
                if seg.is_empty() || seg == "." {
                    continue;
                }
                if seg == ".." {
                    return None;
                }
                clean.push(seg);
            }
            if clean.is_empty() {
                Some(String::from("/"))
            } else {
                Some(format!("/{}", clean.join("/")))
            }
        }
        assert!(is_supported_deb_arch("amd64"));
        assert!(is_supported_deb_arch("all"));
        assert!(!is_supported_deb_arch("arm64"));
        assert!(!is_supported_deb_arch("i386"));
        assert_eq!(normalize_tar_path_safe("./usr/bin/hello"), Some(String::from("/usr/bin/hello")));
        assert_eq!(normalize_tar_path_safe("./"), Some(String::from("/")));
        assert!(normalize_tar_path_safe("../../etc/passwd").is_none());
        assert!(normalize_tar_path_safe("usr/bin/../../../tmp/x").is_none());
        assert!(normalize_tar_path_safe("usr\\bin\\x").is_none());
    }

    #[test]
    fn futex_deadline_and_bitset_semantics() {
        fn parse_timespec_ticks(secs: i64, nsecs: i64) -> Option<u64> {
            if secs < 0 || !(0..1_000_000_000).contains(&nsecs) {
                return None;
            }
            let ms = (secs as u64)
                .saturating_mul(1000)
                .saturating_add((nsecs as u64).div_ceil(1_000_000));
            Some(ms.div_ceil(10))
        }
        // Sem clamp de 500 ms: 2500 ms = 250 ticks (100 Hz)
        assert_eq!(parse_timespec_ticks(2, 500_000_000), Some(250));
        assert_eq!(parse_timespec_ticks(0, 0), Some(0));
        assert!(parse_timespec_ticks(-1, 0).is_none());
        assert!(parse_timespec_ticks(0, 1_000_000_000).is_none());

        // Bitset matching
        let waiter_bits = 0b0101u32;
        assert_ne!(waiter_bits & 0b0100, 0);
        assert_eq!(waiter_bits & 0b1010, 0);
    }

    #[test]
    fn sigmask_protects_sigkill_and_sigstop() {
        const SIG_UNBLOCKABLE: u64 = (1u64 << 8) | (1u64 << 18);
        let apply = |old: u64, how: i32, set: u64| -> u64 {
            let raw = match how {
                0 => old | set,
                1 => old & !set,
                2 => set,
                _ => old,
            };
            raw & !SIG_UNBLOCKABLE
        };
        let m = apply(0, 0, SIG_UNBLOCKABLE | (1 << 14));
        assert_eq!(m & (1 << 8), 0);  // SIGKILL(9) nunca bloqueado
        assert_eq!(m & (1 << 18), 0); // SIGSTOP(19) nunca bloqueado
        assert_ne!(m & (1 << 14), 0); // SIGTERM(15) bloqueado
        assert_eq!(apply(m, 1, 1 << 14), 0);
    }

    #[test]
    fn epoll_timeout_and_oneshot_mask() {
        const EPOLLONESHOT: u32 = 1 << 30;
        let to_deadline = |now: u64, timeout_ms: i32| -> Option<u64> {
            if timeout_ms == 0 {
                Some(now)
            } else if timeout_ms < 0 {
                None
            } else {
                Some(now.saturating_add((timeout_ms as u64).div_ceil(10).max(1)))
            }
        };
        assert_eq!(to_deadline(100, 0), Some(100));
        assert_eq!(to_deadline(100, -1), None);
        assert_eq!(to_deadline(100, 2000), Some(300)); // sem clamp de 50 ms

        let mut watch_mask = 1u32 | EPOLLONESHOT;
        if (watch_mask & EPOLLONESHOT) != 0 {
            watch_mask = 0;
        }
        assert_eq!(watch_mask, 0);
    }
}
