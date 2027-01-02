use alloc::format;
use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use spin::Mutex;

use crate::drivers;
use crate::fs::partition;
use crate::serial_println;

#[derive(Clone, Debug)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u32,
    pub first_cluster: u32,
    pub modified: u16,
}

pub struct Fat32Volume {
    pub label: String,
    pub part_lba: u64,
    pub total_sectors: u64,
    sectors_per_cluster: u32,
    num_fats: u64,
    fat_size_32: u64,
    fat_start_lba: u64,
    data_start_lba: u64,
    pub root_cluster: u32,
}

fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

fn wr_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Converte nome para 8.3 (MAIUSCULO). `default_txt` mantem o comportamento legado do
/// Bloco de Notas (sem extensao => .TXT); o VFS usa `false` para aceitar nomes sem extensao.
fn format_83_name(input: &str, default_txt: bool) -> Result<([u8; 11], String), &'static str> {
    let clean_in = input.split(" (").next().unwrap_or(input).trim();
    if clean_in.is_empty() || clean_in == "." || clean_in == ".." {
        return Err("NOME DE ARQUIVO INVALIDO");
    }
    let (raw_base, raw_ext) = match clean_in.rfind('.') {
        Some(pos) if pos > 0 => (&clean_in[..pos], &clean_in[pos + 1..]),
        _ => (clean_in, if default_txt { "TXT" } else { "" }),
    };

    let mut out = [b' '; 11];
    let mut b_len = 0usize;
    for ch in raw_base.chars() {
        let u = ch.to_ascii_uppercase();
        if (u.is_ascii_alphanumeric() || u == '_' || u == '-' || u == '~') && b_len < 8 {
            out[b_len] = u as u8;
            b_len += 1;
        }
    }
    if b_len == 0 {
        if default_txt {
            out[0..4].copy_from_slice(b"NOTA");
        } else {
            return Err("NOME DE ARQUIVO INVALIDO");
        }
    }

    let mut e_len = 0usize;
    for ch in raw_ext.chars() {
        let u = ch.to_ascii_uppercase();
        if (u.is_ascii_alphanumeric() || u == '_' || u == '-') && e_len < 3 {
            out[8 + e_len] = u as u8;
            e_len += 1;
        }
    }

    let display = parse_83_name(&out);
    Ok((out, display))
}

fn parse_83_name(raw: &[u8]) -> String {
    let base = core::str::from_utf8(&raw[0..8]).unwrap_or("").trim();
    let ext = core::str::from_utf8(&raw[8..11]).unwrap_or("").trim();
    if ext.is_empty() { base.to_string() } else { format!("{}.{}", base, ext) }
}

/// Localizacao fisica de uma entrada de 32 bytes dentro de um diretorio.
struct SlotLoc {
    cluster: u32,
    offset: usize,
}

impl Fat32Volume {
    fn mount() -> Option<Self> {
        let parts = partition::scan_disk();
        let part = parts
            .iter()
            .find(|p| p.is_fat32 && !p.type_name.contains("EFI") && !p.name.contains("EFI"))
            .or_else(|| parts.iter().find(|p| p.is_fat32))?;
        let vol = mount_partition(part)?;
        serial_println!(
            "[FAT32] Unidade C:\\ montada (R/W)! Label='{}' | Particao {} #{} | LBA={} | SPC={} | {} MB",
            vol.label, part.scheme.label(), part.index, vol.part_lba, vol.sectors_per_cluster,
            (vol.total_sectors * 512) / (1024 * 1024)
        );
        Some(vol)
    }

    pub fn mount_at_lba(part_lba: u64) -> Option<Self> {
        let mut bpb = [0u8; 512];
        drivers::read_sectors(part_lba, 1, &mut bpb).ok()?;
        if !partition::is_fat32_bpb(&bpb) {
            return None;
        }
        let sectors_per_cluster = bpb[13] as u32;
        let reserved_sectors = rd_u16(&bpb, 14) as u64;
        let num_fats = bpb[16] as u64;
        let total_sectors = rd_u32(&bpb, 32) as u64;
        let fat_size_32 = rd_u32(&bpb, 36) as u64;
        let root_cluster = rd_u32(&bpb, 44);
        let fat_start_lba = part_lba.checked_add(reserved_sectors)?;
        let data_start_lba = fat_start_lba.checked_add(num_fats.checked_mul(fat_size_32)?)?;
        let metadata_sectors = data_start_lba.checked_sub(part_lba)?;
        let data_sectors = total_sectors.checked_sub(metadata_sectors)?;
        let clusters = data_sectors / u64::from(sectors_per_cluster.max(1));
        let fat_entries = fat_size_32.checked_mul(128)?;
        let needed_entries = clusters.checked_add(2)?;
        let _volume_last_lba = part_lba.checked_add(total_sectors.checked_sub(1)?)?;
        if sectors_per_cluster == 0 || sectors_per_cluster > 128 || !sectors_per_cluster.is_power_of_two()
            || num_fats == 0 || fat_size_32 == 0 || total_sectors <= metadata_sectors
            || fat_entries < needed_entries || u64::from(root_cluster) < 2 || u64::from(root_cluster) >= needed_entries
        {
            return None;
        }
        let label = core::str::from_utf8(&bpb[71..82]).unwrap_or("EFI").trim().to_string();
        Some(Self {
            label, part_lba, total_sectors, sectors_per_cluster, num_fats, fat_size_32,
            fat_start_lba, data_start_lba, root_cluster,
        })
    }

    fn lfn_checksum(raw_83: &[u8; 11]) -> u8 {
        let mut sum = 0u8;
        for &b in raw_83 {
            sum = (if (sum & 1) != 0 { 0x80u8 } else { 0u8 }).wrapping_add(sum >> 1).wrapping_add(b);
        }
        sum
    }

    fn make_lfn_entries(name: &str, csum: u8) -> Vec<[u8; 32]> {
        let mut units: Vec<u16> = name.encode_utf16().take(255).collect();
        if units.len() % 13 != 0 || units.is_empty() {
            units.push(0x0000);
        }
        let n_entries = (units.len() + 12) / 13;
        let offsets = [1usize, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
        let mut out = Vec::with_capacity(n_entries);
        for rev in (0..n_entries).rev() {
            let mut e = [0xFFu8; 32];
            let seq = (rev + 1) as u8;
            e[0] = if rev + 1 == n_entries { 0x40 | seq } else { seq };
            e[11] = 0x0F; // ATTR_LONG_NAME
            e[12] = 0;
            e[13] = csum;
            e[26] = 0;
            e[27] = 0;
            let start = rev * 13;
            for (i, &off) in offsets.iter().enumerate() {
                let val = if start + i < units.len() { units[start + i] } else { 0xFFFF };
                wr_u16(&mut e, off, val);
            }
            out.push(e);
        }
        out
    }

    pub fn write_lfn_file(&self, dir_cluster: u32, lfn_name: &str, data: &[u8]) -> Result<(), &'static str> {
        let (raw_83, display) = format_83_name(lfn_name, false)?;
        let lfn_entries = Self::make_lfn_entries(lfn_name, Self::lfn_checksum(&raw_83));
        let need = lfn_entries.len() + 1;
        if let Some((loc, entry)) = self.find_slot(dir_cluster, &raw_83)? {
            if loc.offset < lfn_entries.len() * 32 || entry[11] & 0x10 != 0 {
                return Err("Conflito com nome longo na partição EFI");
            }
            let mut buf = vec![0; self.cluster_bytes()];
            self.read_cluster(loc.cluster, &mut buf)?;
            for (k, expected) in lfn_entries.iter().enumerate() {
                let pos = loc.offset - (lfn_entries.len() - k) * 32;
                if &buf[pos..pos + 32] != expected {
                    return Err("Conflito com nome longo na partição EFI");
                }
            }
            self.write_file_in_dir(dir_cluster, &display, data, false)?;
            return Ok(());
        }
        let first_clus = self.alloc_chain_with_data(data)?;
        let cb = self.cluster_bytes();
        let mut buf = vec![0u8; cb];
        let dir = self.norm_dir(dir_cluster);
        self.read_cluster(dir, &mut buf)?;
        let max_off = cb.saturating_sub(need * 32);
        for off in (0..=max_off).step_by(32) {
            if (0..need).all(|k| buf[off + k * 32] == 0x00) {
                for (k, ent) in lfn_entries.iter().enumerate() {
                    buf[off + k * 32..off + (k + 1) * 32].copy_from_slice(ent);
                }
                let sf_off = off + lfn_entries.len() * 32;
                buf[sf_off..sf_off + 32].copy_from_slice(&Self::make_entry(&raw_83, 0x20, first_clus, data.len() as u32));
                self.write_cluster(dir, &buf)?;
                return Ok(());
            }
        }
        self.free_chain(first_clus);
        Err("DIRETORIO SEM ESPACO PARA LFN")
    }

    pub fn ensure_dir_path(&self, dirs: &[&str]) -> Result<u32, &'static str> {
        let mut cur = self.root_cluster;
        for &d in dirs {
            if let Some(ent) = self.find_entry(cur, d) {
                if !ent.is_dir {
                    return Err("CONFLITO COM ARQUIVO");
                }
                cur = ent.first_cluster;
            } else {
                let _ = self.create_dir(cur, d)?;
                let ent = self.find_entry(cur, d).ok_or("FALHA AO ABRIR PASTA CRIADA")?;
                cur = ent.first_cluster;
            }
        }
        Ok(cur)
    }

    #[inline]
    fn cluster_bytes(&self) -> usize {
        (self.sectors_per_cluster as usize) * 512
    }

    #[inline]
    fn norm_dir(&self, c: u32) -> u32 {
        if c < 2 { self.root_cluster } else { c }
    }

    fn cluster_to_lba(&self, cluster: u32) -> u64 {
        self.data_start_lba + ((cluster as u64).saturating_sub(2)) * (self.sectors_per_cluster as u64)
    }

    fn read_cluster(&self, c: u32, buf: &mut [u8]) -> Result<(), &'static str> {
        if !(2..=self.max_cluster()).contains(&c) { return Err("Cluster FAT32 inválido"); }
        drivers::read_sectors(self.cluster_to_lba(c), self.sectors_per_cluster as u16, buf)
    }

    fn write_cluster(&self, c: u32, buf: &[u8]) -> Result<(), &'static str> {
        if !(2..=self.max_cluster()).contains(&c) { return Err("Cluster FAT32 inválido"); }
        drivers::write_sectors(self.cluster_to_lba(c), self.sectors_per_cluster as u16, buf)
    }

    fn next_cluster(&self, cluster: u32) -> Option<u32> {
        let fat_offset = (cluster as u64) * 4;
        let fat_sector = self.fat_start_lba + (fat_offset / 512);
        let ent_offset = (fat_offset % 512) as usize;

        let mut sec = [0u8; 512];
        drivers::read_sectors(fat_sector, 1, &mut sec).ok()?;
        let val = rd_u32(&sec, ent_offset) & 0x0FFF_FFFF;
        (val != cluster && (2..=self.max_cluster()).contains(&val) && val < 0x0FFF_FFF0).then_some(val)
    }

    fn write_fat_entry(&self, cluster: u32, value: u32) -> Result<(), &'static str> {
        let fat_offset = (cluster as u64) * 4;
        let sec_rel = fat_offset / 512;
        let ent_off = (fat_offset % 512) as usize;

        let mut sec = [0u8; 512];
        for f in 0..self.num_fats {
            let lba = self.fat_start_lba + f * self.fat_size_32 + sec_rel;
            drivers::read_sectors(lba, 1, &mut sec)?;
            let old = rd_u32(&sec, ent_off);
            let new_val = (old & 0xF000_0000) | (value & 0x0FFF_FFFF);
            wr_u32(&mut sec, ent_off, new_val);
            drivers::write_sectors(lba, 1, &sec)?;
        }
        Ok(())
    }

    fn max_cluster(&self) -> u32 {
        let data_sectors = self.total_sectors.saturating_sub(self.data_start_lba - self.part_lba);
        ((data_sectors / self.sectors_per_cluster as u64) + 1).min(self.fat_size_32.saturating_mul(128).saturating_sub(1)) as u32
    }

    fn alloc_cluster(&self, hint: u32) -> Result<u32, &'static str> {
        let max_clus = self.max_cluster();
        let start_sec = ((hint.max(2) as u64) * 4) / 512;
        let total_secs = (u64::from(max_clus) + 1).div_ceil(128);
        let mut sec = [0u8; 512];

        // Varre a partir do hint e depois da posicao 0 ate o hint (busca circular)
        for pass in 0..2 {
            let (from, to) = if pass == 0 { (start_sec, total_secs) } else { (0, start_sec) };
            for s in from..to {
                drivers::read_sectors(self.fat_start_lba + s, 1, &mut sec)?;
                for i in 0..128 {
                    let clus = (s as u32) * 128 + (i as u32);
                    if clus < 2 || clus > max_clus { continue; }
                    if rd_u32(&sec, i * 4) & 0x0FFF_FFFF == 0 {
                        self.write_fat_entry(clus, 0x0FFF_FFFF)?;
                        return Ok(clus);
                    }
                }
            }
        }
        Err("DISCO FAT32 CHEIO")
    }

    fn free_chain(&self, start: u32) {
        let mut cur = Some(start);
        for _ in 0..(1u32 << 20) {
            let Some(c) = cur else { break; };
            if c < 2 { break; }
            let next = self.next_cluster(c);
            let _ = self.write_fat_entry(c, 0);
            cur = next;
        }
    }

    /// Procura uma entrada pelo nome 8.3 no diretorio (retorna local fisico + bytes da entrada).
    fn find_slot(&self, dir_cluster: u32, raw: &[u8; 11]) -> Result<Option<(SlotLoc, [u8; 32])>, &'static str> {
        let cb = self.cluster_bytes();
        let mut buf = vec![0u8; cb];
        let mut cur = Some(self.norm_dir(dir_cluster));
        for _ in 0..4096 {
            let Some(c) = cur else { break; };
            self.read_cluster(c, &mut buf)?;
            for off in (0..cb).step_by(32) {
                let b0 = buf[off];
                if b0 == 0x00 {
                    return Ok(None);
                }
                if b0 == 0xE5 || buf[off + 11] == 0x0F || (buf[off + 11] & 0x08) != 0 {
                    continue;
                }
                if &buf[off..off + 11] == raw {
                    let mut ent = [0u8; 32];
                    ent.copy_from_slice(&buf[off..off + 32]);
                    return Ok(Some((SlotLoc { cluster: c, offset: off }, ent)));
                }
            }
            cur = self.next_cluster(c);
        }
        Ok(None)
    }

    /// Encontra slot livre no diretorio; se estiver cheio, encadeia um cluster novo (diretorio cresce!).
    fn free_slot(&self, dir_cluster: u32) -> Result<SlotLoc, &'static str> {
        let cb = self.cluster_bytes();
        let mut buf = vec![0u8; cb];
        let mut cur = self.norm_dir(dir_cluster);
        for _ in 0..4096 {
            self.read_cluster(cur, &mut buf)?;
            for off in (0..cb).step_by(32) {
                if buf[off] == 0x00 || buf[off] == 0xE5 {
                    return Ok(SlotLoc { cluster: cur, offset: off });
                }
            }
            match self.next_cluster(cur) {
                Some(n) => cur = n,
                None => {
                    let newc = self.alloc_cluster(cur + 1)?;
                    self.write_cluster(newc, &vec![0u8; cb])?;
                    self.write_fat_entry(cur, newc)?;
                    return Ok(SlotLoc { cluster: newc, offset: 0 });
                }
            }
        }
        Err("DIRETORIO FAT32 SEM SLOTS LIVRES")
    }

    fn write_slot(&self, loc: &SlotLoc, ent: &[u8; 32]) -> Result<(), &'static str> {
        let mut buf = vec![0u8; self.cluster_bytes()];
        self.read_cluster(loc.cluster, &mut buf)?;
        buf[loc.offset..loc.offset + 32].copy_from_slice(ent);
        self.write_cluster(loc.cluster, &buf)
    }

    fn alloc_cluster_no_flush(&self, hint: u32, sec_buf: &mut [u8; 512], cached_sec: &mut u64) -> Result<u32, &'static str> {
        let max_clus = self.max_cluster();
        let start_sec = ((hint.max(2) as u64) * 4) / 512;
        let total_secs = (u64::from(max_clus) + 1).div_ceil(128);

        for pass in 0..2 {
            let (from, to) = if pass == 0 { (start_sec, total_secs) } else { (0, start_sec) };
            for s in from..to {
                if *cached_sec != s {
                    drivers::read_sectors(self.fat_start_lba + s, 1, sec_buf)?;
                    *cached_sec = s;
                }
                for i in 0..128 {
                    let clus = (s as u32) * 128 + (i as u32);
                    if clus < 2 || clus > max_clus { continue; }
                    if rd_u32(sec_buf, i * 4) & 0x0FFF_FFFF == 0 {
                        // Marca em cache para nao re-alocar na proxima iteracao
                        wr_u32(sec_buf, i * 4, 0x0FFF_FFFF);
                        return Ok(clus);
                    }
                }
            }
        }
        Err("DISCO FAT32 CHEIO")
    }

    fn alloc_chain_with_data(&self, data: &[u8]) -> Result<u32, &'static str> {
        let cb = self.cluster_bytes();
        let needed = data.len().max(1).div_ceil(cb);
        let mut clusters: Vec<u32> = Vec::with_capacity(needed);
        let mut hint = 2u32;
        let mut fat_sec = [0u8; 512];
        let mut cached_sec = u64::MAX;

        // 1. Reserva todos os clusters em RAM e grava a cadeia na FAT em lote (1 escrita por setor FAT!)
        for _ in 0..needed {
            let c = self.alloc_cluster_no_flush(hint, &mut fat_sec, &mut cached_sec)?;
            hint = c + 1;
            clusters.push(c);
        }

        // Grava os setores da FAT modificados de uma so vez nas 2 FATs
        let mut cur_sec = u64::MAX;
        let mut out_sec = [0u8; 512];
        for (idx, &c) in clusters.iter().enumerate() {
            let next_val = if idx + 1 < clusters.len() { clusters[idx + 1] } else { 0x0FFF_FFFF };
            let fat_off = (c as u64) * 4;
            let s_rel = fat_off / 512;
            let e_off = (fat_off % 512) as usize;
            if s_rel != cur_sec {
                if cur_sec != u64::MAX {
                    for f in 0..self.num_fats {
                        drivers::write_sectors(self.fat_start_lba + f * self.fat_size_32 + cur_sec, 1, &out_sec)?;
                    }
                }
                drivers::read_sectors(self.fat_start_lba + s_rel, 1, &mut out_sec)?;
                cur_sec = s_rel;
            }
            let old = rd_u32(&out_sec, e_off);
            wr_u32(&mut out_sec, e_off, (old & 0xF000_0000) | (next_val & 0x0FFF_FFFF));
        }
        if cur_sec != u64::MAX {
            for f in 0..self.num_fats {
                drivers::write_sectors(self.fat_start_lba + f * self.fat_size_32 + cur_sec, 1, &out_sec)?;
            }
        }

        // Send contiguous clusters in one request to avoid flushing on every sector.
        let mut first = 0;
        let mut tail = Vec::new();
        while first < clusters.len() {
            let mut end = first + 1;
            while end < clusters.len()
                && end - first < 128
                && clusters[end] == clusters[end - 1] + 1
            {
                end += 1;
            }
            let offset = first * cb;
            let len = (end - first) * cb;
            let source = data.get(offset..(offset + len).min(data.len())).unwrap_or(&[]);
            let bytes = if source.len() == len {
                source
            } else {
                tail.resize(len, 0);
                tail.fill(0);
                tail[..source.len()].copy_from_slice(source);
                &tail
            };
            if let Err(err) = drivers::write_sectors(
                self.cluster_to_lba(clusters[first]), (len / 512) as u16, bytes,
            ) {
                self.free_chain(clusters[0]);
                return Err(err);
            }
            first = end;
        }
        Ok(clusters[0])
    }

    fn stamp_modified(entry: &mut [u8; 32]) {
        let now = crate::drivers::rtc::read_datetime();
        let date = (now.year.clamp(1980, 2107) - 1980) << 9
            | u16::from(now.month) << 5 | u16::from(now.day);
        let time = u16::from(now.hour) << 11 | u16::from(now.minute) << 5
            | u16::from(now.second) / 2;
        wr_u16(entry, 22, time);
        wr_u16(entry, 24, date);
    }

    fn make_entry(raw: &[u8; 11], attr: u8, first_clus: u32, size: u32) -> [u8; 32] {
        let mut e = [0u8; 32];
        e[0..11].copy_from_slice(raw);
        e[11] = attr;
        wr_u16(&mut e, 20, (first_clus >> 16) as u16);
        wr_u16(&mut e, 26, (first_clus & 0xFFFF) as u16);
        wr_u32(&mut e, 28, size);
        Self::stamp_modified(&mut e);
        e
    }

    /// Grava (cria ou sobrescreve) um arquivo real na pasta `dir_cluster` do disco SATA FAT32!
    pub fn write_file_in_dir(&self, dir_cluster: u32, filename: &str, data: &[u8], default_txt: bool) -> Result<String, &'static str> {
        let (raw_83, display_name) = format_83_name(filename, default_txt)?;
        let existing = self.find_slot(dir_cluster, &raw_83)?;
        if let Some((_, ent)) = &existing {
            if ent[11] & 0x10 != 0 {
                return Err("JA EXISTE UMA PASTA COM ESSE NOME");
            }
        }

        // 1. Grava os dados numa cadeia nova primeiro (seguro contra queda de energia!)
        let first_clus = self.alloc_chain_with_data(data)?;

        // 2. Aponta a entrada de diretorio para a nova cadeia e libera a antiga
        match existing {
            Some((loc, mut ent)) => {
                let old_clus = ((rd_u16(&ent, 20) as u32) << 16) | (rd_u16(&ent, 26) as u32);
                ent[11] = 0x20;
                wr_u16(&mut ent, 20, (first_clus >> 16) as u16);
                wr_u16(&mut ent, 26, (first_clus & 0xFFFF) as u16);
                wr_u32(&mut ent, 28, data.len() as u32);
                Self::stamp_modified(&mut ent);
                self.write_slot(&loc, &ent)?;
                if old_clus >= 2 && old_clus != first_clus {
                    self.free_chain(old_clus);
                }
            }
            None => {
                let loc = match self.free_slot(dir_cluster) {
                    Ok(l) => l,
                    Err(e) => {
                        self.free_chain(first_clus);
                        return Err(e);
                    }
                };
                self.write_slot(&loc, &Self::make_entry(&raw_83, 0x20, first_clus, data.len() as u32))?;
            }
        }
        serial_println!("[FAT32] '{}' gravado no disco ({} bytes)", display_name, data.len());
        Ok(display_name)
    }

    /// Cria uma subpasta real (com entradas `.` e `..`) dentro de `parent_cluster`.
    pub fn create_dir(&self, parent_cluster: u32, name: &str) -> Result<String, &'static str> {
        let (raw, display) = format_83_name(name, false)?;
        if self.find_slot(parent_cluster, &raw)?.is_some() {
            return Err("JA EXISTE");
        }
        let cb = self.cluster_bytes();
        let newc = self.alloc_cluster(2)?;
        let parent = self.norm_dir(parent_cluster);
        let parent_ref = if parent == self.root_cluster { 0 } else { parent };

        let mut buf = vec![0u8; cb];
        let mut dot = [b' '; 11];
        dot[0] = b'.';
        let mut dotdot = [b' '; 11];
        dotdot[0] = b'.';
        dotdot[1] = b'.';
        buf[0..32].copy_from_slice(&Self::make_entry(&dot, 0x10, newc, 0));
        buf[32..64].copy_from_slice(&Self::make_entry(&dotdot, 0x10, parent_ref, 0));
        if let Err(e) = self.write_cluster(newc, &buf) {
            let _ = self.write_fat_entry(newc, 0);
            return Err(e);
        }

        let loc = match self.free_slot(parent) {
            Ok(l) => l,
            Err(e) => {
                self.free_chain(newc);
                return Err(e);
            }
        };
        self.write_slot(&loc, &Self::make_entry(&raw, 0x10, newc, 0))?;
        serial_println!("[FAT32] Pasta '{}' criada (cluster {})", display, newc);
        Ok(display)
    }

    /// Remove arquivo (ou pasta vazia, se `want_dir`) liberando a cadeia de clusters.
    pub fn remove_entry(&self, parent_cluster: u32, name: &str, want_dir: bool) -> Result<(), &'static str> {
        let (raw, _) = format_83_name(name, false)?;
        let Some((loc, mut ent)) = self.find_slot(parent_cluster, &raw)? else {
            return Err("NAO ENCONTRADO");
        };
        let is_dir = ent[11] & 0x10 != 0;
        if is_dir != want_dir {
            return Err(if is_dir { "E UMA PASTA" } else { "NAO E UMA PASTA" });
        }
        let first = ((rd_u16(&ent, 20) as u32) << 16) | (rd_u16(&ent, 26) as u32);
        if is_dir {
            let has_children = self.list_dir(first).iter().any(|e| e.name != "..");
            if has_children {
                return Err("PASTA NAO ESTA VAZIA");
            }
        }
        ent[0] = 0xE5;
        self.write_slot(&loc, &ent)?;
        if first >= 2 {
            self.free_chain(first);
        }
        Ok(())
    }

    /// Remove recursivamente uma pasta e todo o seu conteudo (com limite de profundidade).
    #[allow(dead_code)]
    pub fn delete_tree(&self, parent_cluster: u32, name: &str) -> Result<(), &'static str> {
        if name == "." || name == ".." || name.is_empty() {
            return Err("NOME INVALIDO");
        }
        self.delete_tree_inner(parent_cluster, name, 0)
    }

    fn delete_tree_inner(&self, parent_cluster: u32, name: &str, depth: usize) -> Result<(), &'static str> {
        if depth > 32 {
            return Err("PROFUNDIDADE MAXIMA");
        }
        let (raw, _) = format_83_name(name, false)?;
        let Some((loc, mut ent)) = self.find_slot(parent_cluster, &raw)? else {
            return Err("ARQUIVO NAO ENCONTRADO");
        };
        let is_dir = ent[11] & 0x10 != 0;
        let first = ((rd_u16(&ent, 20) as u32) << 16) | (rd_u16(&ent, 26) as u32);
        if is_dir && first >= 2 {
            let children = self.list_dir(first);
            for child in children {
                if child.name == "." || child.name == ".." {
                    continue;
                }
                self.delete_tree_inner(first, &child.name, depth + 1)?;
            }
        }
        ent[0] = 0xE5;
        self.write_slot(&loc, &ent)?;
        if first >= 2 {
            self.free_chain(first);
        }
        Ok(())
    }

    pub fn rename_file(&self, parent_cluster: u32, old_name: &str, new_name: &str) -> Result<(), &'static str> {
        if old_name == "." || old_name == ".." || new_name == "." || new_name == ".." {
            return Err("NOME INVALIDO");
        }
        let (old_raw, _) = format_83_name(old_name, false)?;
        let (new_raw, _) = format_83_name(new_name, false)?;
        let Some((old_loc, mut entry)) = self.find_slot(parent_cluster, &old_raw)? else {
            return Err("ARQUIVO NAO ENCONTRADO");
        };
        if old_raw != new_raw && self.find_slot(parent_cluster, &new_raw)?.is_some() {
            return Err("NOME JA EXISTE");
        }
        entry[0..11].copy_from_slice(&new_raw);
        self.write_slot(&old_loc, &entry)
    }

    pub fn list_dir(&self, start_cluster: u32) -> Vec<DirEntry> {
        let mut entries = Vec::new();
        let cb = self.cluster_bytes();
        let mut buf = vec![0u8; cb];
        let mut lfn_parts: Vec<(u8, [u16; 13])> = Vec::new();
        let mut lfn_csum: u8 = 0;

        let mut cur = Some(self.norm_dir(start_cluster));
        for _ in 0..4096 {
            let Some(c) = cur else { break; };
            if self.read_cluster(c, &mut buf).is_err() {
                break;
            }
            for chunk in buf.chunks_exact(32) {
                if chunk[0] == 0x00 { return entries; }
                if chunk[0] == 0xE5 {
                    lfn_parts.clear();
                    continue;
                }
                let attr = chunk[11];
                if attr == 0x0F {
                    let ord = chunk[0];
                    let seq = ord & 0x1F;
                    if (ord & 0x40) != 0 {
                        lfn_parts.clear();
                        lfn_csum = chunk[13];
                    }
                    if seq >= 1 && chunk[13] == lfn_csum {
                        let offsets = [1usize, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
                        let mut chars = [0xFFFFu16; 13];
                        for (i, &off) in offsets.iter().enumerate() {
                            chars[i] = rd_u16(chunk, off);
                        }
                        lfn_parts.push((seq, chars));
                    } else {
                        lfn_parts.clear();
                    }
                    continue;
                }
                if (attr & 0x08) != 0 {
                    lfn_parts.clear();
                    continue;
                }
                let raw_83: [u8; 11] = chunk[0..11].try_into().unwrap_or([b' '; 11]);
                let lfn_name = if !lfn_parts.is_empty() && lfn_csum == Self::lfn_checksum(&raw_83) {
                    lfn_parts.sort_by_key(|(seq, _)| *seq);
                    let mut utf16 = Vec::new();
                    'outer: for (_, chars) in &lfn_parts {
                        for &u in chars {
                            if u == 0x0000 || u == 0xFFFF {
                                break 'outer;
                            }
                            utf16.push(u);
                        }
                    }
                    let s = String::from_utf16_lossy(&utf16);
                    (!s.is_empty()).then_some(s)
                } else {
                    None
                };
                lfn_parts.clear();
                let name = lfn_name.unwrap_or_else(|| parse_83_name(&chunk[0..11]));
                if name.is_empty() || name == "." { continue; }
                let mut first_cluster = ((rd_u16(chunk, 20) as u32) << 16) | (rd_u16(chunk, 26) as u32);
                if first_cluster == 0 { first_cluster = self.root_cluster; }
                entries.push(DirEntry {
                    name,
                    is_dir: (attr & 0x10) != 0,
                    size: rd_u32(chunk, 28),
                    modified: rd_u16(chunk, 24),
                    first_cluster,
                });
            }
            cur = self.next_cluster(c);
        }
        entries
    }

    pub fn find_entry(&self, dir_cluster: u32, target: &str) -> Option<DirEntry> {
        let t = target.trim();
        self.list_dir(dir_cluster).into_iter().find(|e| e.name.eq_ignore_ascii_case(t))
    }

    pub fn read_file(&self, entry: &DirEntry, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
        if entry.is_dir { return Err("E UM DIRETORIO"); }
        let target_size = (entry.size as usize).min(max_bytes);
        let mut out = Vec::new();
        out.try_reserve_exact(target_size)
            .map_err(|_| "Memoria insuficiente")?;
        if target_size == 0 {
            return Ok(out);
        }
        let cb = self.cluster_bytes();
        let mut buf = vec![0u8; cb];
        let mut seen = BTreeSet::new();

        let mut cur = Some(entry.first_cluster);
        while let Some(c) = cur {
            if out.len() >= target_size { break; }
            if !seen.insert(c) {
                return Err("Cadeia FAT32 contem ciclo");
            }
            self.read_cluster(c, &mut buf)?;
            let take = (target_size - out.len()).min(cb);
            out.extend_from_slice(&buf[..take]);
            cur = self.next_cluster(c);
        }
        if out.len() != target_size {
            return Err("Cadeia FAT32 termina antes do tamanho declarado");
        }
        Ok(out)
    }
}

static VOLUME_C: Mutex<Option<Fat32Volume>> = Mutex::new(None);

pub fn init_drive_c() -> Option<(String, u32)> {
    let vol = match super::installer::boot_target() {
        Some(lba) => partition::scan_disk().iter().find(|p| p.first_lba == lba && p.is_fat32 && !super::installer::is_esp(p))
            .and_then(mount_partition)?,
        None => Fat32Volume::mount()?,
    };
    let info = (vol.label.clone(), vol.root_cluster);
    *VOLUME_C.lock() = Some(vol);
    Some(info)
}

pub fn mounted_lba() -> Option<u64> {
    VOLUME_C.lock().as_ref().map(|v| v.part_lba)
}

/// Check that the volume described by the BPB fits inside the partition.
pub fn mount_partition(p: &partition::Partition) -> Option<Fat32Volume> {
    let vol = Fat32Volume::mount_at_lba(p.first_lba)?;
    let metadata = vol.data_start_lba.checked_sub(p.first_lba)?;
    let data_sectors = vol.total_sectors.checked_sub(metadata)?;
    let clusters = data_sectors / u64::from(vol.sectors_per_cluster);
    let end = p.first_lba.checked_add(vol.total_sectors.checked_sub(1)?)?;
    let required_clusters = clusters.checked_add(2)?;
    let fat_entries = vol.fat_size_32.checked_mul(128)?;
    if p.last_lba < p.first_lba || end > p.last_lba || vol.fat_start_lba <= p.first_lba
        || vol.num_fats == 0 || fat_entries < required_clusters
        || u64::from(vol.root_cluster) < 2 || u64::from(vol.root_cluster) >= required_clusters
    {
        return None;
    }
    Some(vol)
}

pub fn volume_label() -> Option<String> {
    VOLUME_C.lock().as_ref().map(|v| v.label.clone())
}

pub fn volume_size_mb() -> u64 {
    VOLUME_C.lock().as_ref().map_or(0, |v| (v.total_sectors * 512) / (1024 * 1024))
}

pub fn volume_space_bytes() -> Option<(u64, u64)> {
    let guard = VOLUME_C.lock();
    let volume = guard.as_ref()?;
    let mut sector = [0u8; 512];
    let mut cached_lba = u64::MAX;
    let mut free_clusters = 0u64;
    for cluster in 2..=volume.max_cluster() {
        let offset = cluster as u64 * 4;
        let lba = volume.fat_start_lba + offset / 512;
        if lba != cached_lba {
            drivers::read_sectors(lba, 1, &mut sector).ok()?;
            cached_lba = lba;
        }
        if rd_u32(&sector, (offset % 512) as usize) & 0x0FFF_FFFF == 0 {
            free_clusters += 1;
        }
    }
    let cluster_bytes = volume.cluster_bytes() as u64;
    let total = (volume.max_cluster().saturating_sub(1) as u64) * cluster_bytes;
    Some((total.saturating_sub(free_clusters * cluster_bytes), free_clusters * cluster_bytes))
}

pub fn is_mounted() -> bool {
    VOLUME_C.lock().is_some()
}

pub fn root_cluster() -> u32 {
    VOLUME_C.lock().as_ref().map_or(2, |v| v.root_cluster)
}

pub fn list_dir(cluster: u32) -> Option<Vec<DirEntry>> {
    VOLUME_C.lock().as_ref().map(|v| v.list_dir(cluster))
}

pub fn find_entry(cluster: u32, name: &str) -> Option<DirEntry> {
    VOLUME_C.lock().as_ref().and_then(|v| v.find_entry(cluster, name))
}

pub fn read_file(entry: &DirEntry, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.read_file(entry, max_bytes)
}

/// Gravacao legada (Bloco de Notas / comando `write`): sem extensao => `.TXT`.
#[allow(dead_code)]
pub fn save_file(dir_cluster: u32, filename: &str, data: &[u8]) -> Result<String, &'static str> {
    VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.write_file_in_dir(dir_cluster, filename, data, true)
}

/// Gravacao exata usada pelo VFS (preserva nomes sem extensao).
static FS_EVENTS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

fn record_fs_event(op: &str, name: &str) {
    if let Some(mut evs) = FS_EVENTS.try_lock() {
        if evs.len() >= 12 {
            evs.remove(0);
        }
        evs.push((String::from(op), String::from(name)));
    }
}

pub fn recent_fs_events() -> Vec<(String, String)> {
    FS_EVENTS.lock().clone()
}

pub fn clear_fs_events() {
    FS_EVENTS.lock().clear();
}

pub fn save_file_exact(dir_cluster: u32, filename: &str, data: &[u8]) -> Result<String, &'static str> {
    let res = VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.write_file_in_dir(dir_cluster, filename, data, false);
    if let Ok(ref saved) = res {
        record_fs_event("SAVE", saved);
    }
    res
}

pub fn create_dir(parent_cluster: u32, name: &str) -> Result<String, &'static str> {
    let res = VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.create_dir(parent_cluster, name);
    if let Ok(ref created) = res {
        record_fs_event("MKDIR", created);
    }
    res
}

pub fn remove(parent_cluster: u32, name: &str, is_dir: bool) -> Result<(), &'static str> {
    VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.remove_entry(parent_cluster, name, is_dir)
}

pub fn rename_file(parent_cluster: u32, old_name: &str, new_name: &str) -> Result<(), &'static str> {
    VOLUME_C.lock().as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?.rename_file(parent_cluster, old_name, new_name)
}

pub fn write_files_to_partition(part_lba: u64, files: &[(&[&str], &str, &[u8])]) -> Result<(), &'static str> {
    let vol = Fat32Volume::mount_at_lba(part_lba).ok_or("PARTICAO EFI NAO E FAT32")?;
    write_volume_files(&vol, files)
}

pub(super) fn write_volume_files(vol: &Fat32Volume, files: &[(&[&str], &str, &[u8])]) -> Result<(), &'static str> {
    for &(dirs, name, data) in files {
        let dir_c = vol.ensure_dir_path(dirs)?;
        if let Some((_, ext)) = name.rsplit_once('.') {
            if ext.len() > 3 && name.len() <= 12 {
                vol.write_lfn_file(dir_c, name, data)?;
                continue;
            }
        }
        let _ = vol.write_file_in_dir(dir_c, name, data, false)?;
    }
    Ok(())
}

pub fn directory(path: &str) -> Result<u32, &'static str> {
    if !is_mounted() {
        return Err("FAT32 indisponivel");
    }
    let mut dir = root_cluster();
    for name in super::vfs::normalize_components("/", path) {
        dir = find_entry(dir, &name)
            .filter(|e| e.is_dir)
            .ok_or("Pasta inexistente")?
            .first_cluster;
    }
    Ok(dir)
}

pub fn file_location(path: &str) -> Result<(u32, &str), &'static str> {
    let (parent, name) = path
        .rsplit_once(['/', '\\'])
        .ok_or("Informe o caminho completo")?;
    let (_, canonical) = format_83_name(name, false)?;
    if !canonical.eq_ignore_ascii_case(name) {
        return Err("Use um nome FAT32 8.3");
    }
    Ok((directory(parent)?, name))
}

pub fn read_complete(entry: &DirEntry, limit: usize) -> Result<Vec<u8>, &'static str> {
    if entry.size as usize > limit {
        return Err("Arquivo muito grande");
    }
    let data = read_file(entry, limit)?;
    if data.len() != entry.size as usize {
        return Err("Leitura incompleta");
    }
    Ok(data)
}

/// Read-only FAT32 consistency check (boot sector `0x55AA`, root cluster, and mount state).
#[allow(dead_code)]
pub fn check_consistency() -> Result<String, &'static str> {
    let guard = VOLUME_C.lock();
    let vol = guard.as_ref().ok_or("UNIDADE C:\\ NAO MONTADA")?;
    let mut bpb = [0u8; 512];
    crate::drivers::read_sectors(vol.part_lba, 1, &mut bpb)?;
    if bpb[510] != 0x55 || bpb[511] != 0xAA {
        return Err("ASSINATURA_BOOT_FAT32_INVALIDA");
    }
    if vol.root_cluster < 2 {
        return Err("CLUSTER_RAIZ_INVALIDO");
    }
    Ok(alloc::format!(
        "FAT32 OK: LBA={} root_cluster={} bytes/setor=512 setores/cluster={}",
        vol.part_lba, vol.root_cluster, vol.sectors_per_cluster
    ))
}

pub struct CopyJob {
    source:u32, dest:u32, dest_path:String, entry:DirEntry, next:u32, first:u32,last:u32,
    pub written:usize,
}
impl CopyJob {
    pub fn start(source:u32,dest_path:&str,entry:DirEntry)->Result<Self,&'static str>{
        if dest_path.starts_with("D:"){return Err("Volume sem suporte a gravacao");}
        let dest=directory(dest_path)?;
        if entry.is_dir || source==dest {return Err("Escolha outra pasta de destino");}
        if find_entry(dest,&entry.name).is_some(){return Err("Nome ja existe no destino");}
        Ok(Self{source,dest,dest_path:dest_path.into(),next:entry.first_cluster,entry,first:0,last:0,written:0})
    }
    pub fn total(&self)->usize{self.entry.size as usize}
    pub fn name(&self)->&str{&self.entry.name}
    pub fn dest_path(&self)->&str{&self.dest_path}
    pub fn step(&mut self)->Result<bool,&'static str>{
        if directory(&self.dest_path)?!=self.dest{return Err("Pasta de destino alterada");}
        let guard=VOLUME_C.lock();
        let v=guard.as_ref().ok_or("Disco ausente")?;
        let current=v.find_entry(self.source,&self.entry.name).ok_or("Origem removida")?;
        if current.size!=self.entry.size || current.first_cluster!=self.entry.first_cluster{return Err("Origem alterada");}
        let mut block=vec![0;v.cluster_bytes()];
        for _ in 0..16 {
            if self.written>=self.total(){break;}
            if self.next<2{return Err("Arquivo de origem incompleto");}
            v.read_cluster(self.next,&mut block)?;
            let c=v.alloc_cluster(self.last.max(2))?;
            if self.first==0{self.first=c;}else if let Err(e)=v.write_fat_entry(self.last,c){v.free_chain(c);return Err(e);}
            self.last=c;
            v.write_cluster(c,&block)?;
            self.written+=block.len().min(self.total()-self.written);
            self.next=v.next_cluster(self.next).unwrap_or(0);
        }
        if self.written!=self.total(){return Ok(false);}
        let (raw,_)=format_83_name(&self.entry.name,false)?;
        if v.find_slot(self.dest,&raw)?.is_some(){return Err("Nome ja existe no destino");}
        let loc=v.free_slot(self.dest)?;
        v.write_slot(&loc,&Fat32Volume::make_entry(&raw,0x20,self.first,self.entry.size))?;
        self.first=0;
        Ok(true)
    }
}
impl Drop for CopyJob {
    fn drop(&mut self){if self.first>=2 {if let Some(v)=VOLUME_C.lock().as_ref(){v.free_chain(self.first);}}}
}
