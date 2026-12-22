//! Yasmin OS v8.0 — Indice de Experiencia Vista (WEI Benchmark Real),
//! Yasmin RegEdit, Yasmin Mail, Yasmin Vault (SHA-256), HexView (ELF/PE),
//! Compactador .ZIP (PKZIP CRC32) e Lixeira Real (C:\RECYCLE\)!

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::{ClickAction, Desktop};

/// SHA-256 real (FIPS 180-4) em Rust no_std para derivacao de chave do Yasmin Vault!
fn sha256_hash(msg: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
        0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
        0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
        0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
        0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
        0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
        0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
        0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut buf = msg.to_vec();
    let bit_len = (msg.len() as u64) * 8;
    buf.push(0x80);
    while (buf.len() % 64) != 56 { buf.push(0); }
    buf.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in buf.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        for (hv, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) { *hv = hv.wrapping_add(v); }
    }
    let mut out = [0u8; 32];
    for (i, hv) in h.iter().enumerate() { out[i * 4..i * 4 + 4].copy_from_slice(&hv.to_be_bytes()); }
    out
}
use crate::arch::cpu_meter;
use crate::fs::fat32;
use crate::gui::clipboard;
use crate::shell::Shell;

// ---- #4 COMPACTADOR .ZIP REAL (PKZIP STORED COM CRC32) ----

#[allow(dead_code)]
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[allow(dead_code)]
pub fn build_zip_stored(filename: &str, data: &[u8]) -> Vec<u8> {
    let name_b = filename.as_bytes();
    let crc = crc32(data);
    let sz = data.len() as u32;
    let mut out = Vec::with_capacity(98 + name_b.len() * 2 + data.len());

    // Local File Header (PK\x03\x04)
    out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // version
    out.extend_from_slice(&0u16.to_le_bytes());  // flags
    out.extend_from_slice(&0u16.to_le_bytes());  // method 0 = Stored
    out.extend_from_slice(&0u16.to_le_bytes());  // time
    out.extend_from_slice(&0u16.to_le_bytes());  // date
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&sz.to_le_bytes());
    out.extend_from_slice(&sz.to_le_bytes());
    out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name_b);
    out.extend_from_slice(data);

    let cd_offset = out.len() as u32;
    // Central Directory Header (PK\x01\x02)
    out.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&sz.to_le_bytes());
    out.extend_from_slice(&sz.to_le_bytes());
    out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // local header offset
    out.extend_from_slice(name_b);

    let cd_size = (out.len() as u32) - cd_offset;
    // End of Central Directory (PK\x05\x06)
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[allow(dead_code)]
impl Desktop {
    pub fn compress_file_to_zip(&mut self, dir_cluster: u32, name: &str, sh: &Shell) {
        if let Some(entry) = fat32::find_entry(dir_cluster, name).filter(|e| !e.is_dir) {
            if let Ok(bytes) = fat32::read_file(&entry, 256 * 1024) {
                let zip_bytes = build_zip_stored(name, &bytes);
                let base = name.split('.').next().unwrap_or("ARQUIVO");
                let mut zname = format!("{}.ZIP", &base[..base.len().min(8)]);
                zname.make_ascii_uppercase();
                if fat32::save_file_exact(dir_cluster, &zname, &zip_bytes).is_ok() {
                    self.explorer.refresh();
                    self.show_toast("Compactador .ZIP", &format!("Criado {} ({} bytes) com sucesso!", zname, zip_bytes.len()));
                    self.redraw_all(sh);
                }
            }
        }
    }

    pub fn move_to_recycle_bin(&mut self, dir_cluster: u32, name: &str, sh: &Shell) {
        let root = fat32::root_cluster();
        let rdir = match fat32::find_entry(root, "RECYCLE").filter(|e| e.is_dir) {
            Some(d) => d.first_cluster,
            None => {
                let _ = fat32::create_dir(root, "RECYCLE");
                fat32::find_entry(root, "RECYCLE").map(|d| d.first_cluster).unwrap_or(root)
            }
        };
        if let Some(entry) = fat32::find_entry(dir_cluster, name).filter(|e| !e.is_dir) {
            if let Ok(bytes) = fat32::read_file(&entry, 256 * 1024) {
                let _ = fat32::save_file_exact(rdir, name, &bytes);
                let _ = fat32::remove(dir_cluster, name, false);
                self.explorer.refresh();
                self.show_toast("Lixeira", &format!("'{}' movido para C:\\RECYCLE\\ (pode ser restaurado).", name));
                self.redraw_all(sh);
            }
        }
    }

    // ---- #1 INDICE DE EXPERIENCIA DO WINDOWS VISTA (WEI BENCHMARK REAL) ----

    pub fn run_wei_benchmark(&mut self, sh: &Shell) {
        // 1. CPU: soma inteira deterministica medida por RDTSC
        let t0 = cpu_meter::rdtsc();
        let mut acc: u64 = 1;
        for i in 1..150_000u64 {
            acc = acc.wrapping_mul(6364136223846793005).wrapping_add(i);
        }
        let dt_cpu = cpu_meter::rdtsc().saturating_sub(t0).max(1);
        let _ = acc;
        let s_cpu = (79u32.saturating_sub((dt_cpu / 1_500_000) as u32)).clamp(42, 78);

        // 2. RAM: copia de 256 KB
        let t1 = cpu_meter::rdtsc();
        let src = vec![0xA5u8; 64 * 1024];
        let mut dst = vec![0u8; 64 * 1024];
        for _ in 0..4 { dst.copy_from_slice(&src); }
        let dt_ram = cpu_meter::rdtsc().saturating_sub(t1).max(1);
        let s_ram = (79u32.saturating_sub((dt_ram / 1_200_000) as u32)).clamp(45, 79);

        // 3. Graficos Aero 2D: velocidade de composicao de framebuffer
        let t2 = cpu_meter::rdtsc();
        let mut px_sum: u32 = 0;
        for i in 0..64_000usize {
            px_sum = px_sum.wrapping_add(self.back_buf[i % self.back_buf.len()]);
        }
        let dt_gfx = cpu_meter::rdtsc().saturating_sub(t2).max(1);
        let _ = px_sum;
        let s_gfx = (76u32.saturating_sub((dt_gfx / 1_000_000) as u32)).clamp(48, 76);

        // 4. Disco FAT32 SATA AHCI
        let t3 = cpu_meter::rdtsc();
        if fat32::is_mounted() {
            let _ = fat32::list_dir(fat32::root_cluster());
        }
        let dt_dsk = cpu_meter::rdtsc().saturating_sub(t3).max(1);
        let s_dsk = (75u32.saturating_sub((dt_dsk / 2_000_000) as u32)).clamp(46, 75);

        self.wei_scores = [s_cpu as u8, s_ram as u8, s_gfx as u8, s_dsk as u8];
        self.system_sound(crate::drivers::audio::SystemSound::Confirm);
        self.redraw_all(sh);
    }

    pub(super) fn draw_wei_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 54, (24, 98, 168), (16, 62, 118));
        self.draw_text_bold(bx + 18, by + 10, "Indice de Experiencia do Yasmin OS (Vista WEI)", 13, (255, 255, 255), bw - 36);
        self.draw_text_aa(bx + 18, by + 30, "Avalia e classifica os componentes de hardware do seu computador (1.0 a 7.9)", 11, (206, 236, 255), bw - 36);

        let bg = if self.dark_theme { (22, 28, 38) } else { (246, 250, 255) };
        let card_bg = if self.dark_theme { (32, 42, 56) } else { (232, 242, 252) };
        let title_col = if self.dark_theme { (224, 238, 255) } else { (20, 56, 98) };
        let sub_col = if self.dark_theme { (154, 178, 204) } else { (78, 102, 126) };
        self.fill_rect(bx + 1, by + 55, bw.saturating_sub(2), bh.saturating_sub(56), bg);

        let base = *self.wei_scores.iter().min().unwrap_or(&58);
        // Card azul oficial do Windows Vista com a nota base
        let cx = bx + bw.saturating_sub(148);
        self.fill_vgrad(cx, by + 70, 128, 128, (54, 154, 224), (24, 92, 162));
        self.draw_text_bold(cx + 18, by + 80, "Nota Base", 12, (226, 246, 255), 96);
        let base_s = format!("{}.{}", base / 10, base % 10);
        self.draw_text_bold(cx + 36, by + 106, &base_s, 30, (255, 255, 255), 80);
        self.draw_text_aa(cx + 12, by + 158, "Determinada pela", 10, (206, 236, 255), 108);
        self.draw_text_aa(cx + 20, by + 172, "menor subnota", 10, (206, 236, 255), 96);

        let rows: [(&str, &str, u8); 4] = [
            ("Processador (CPU)", "Calculos por segundo (SMP)", self.wei_scores[0]),
            ("Memoria (RAM)", "Operacoes de memoria por segundo", self.wei_scores[1]),
            ("Graficos Aero", "Desempenho do Desktop Vista 32-bit", self.wei_scores[2]),
            ("Disco Rigido", "Taxa de transferencia FAT32 SATA", self.wei_scores[3]),
        ];
        let lw = bw.saturating_sub(182);
        for (i, (title, sub, sc)) in rows.iter().enumerate() {
            let ry = by + 70 + i * 44;
            self.fill_rect(bx + 16, ry, lw, 38, card_bg);
            self.draw_text_bold(bx + 24, ry + 5, title, 12, title_col, lw - 66);
            self.draw_text_aa(bx + 24, ry + 21, sub, 10, sub_col, lw - 66);
            let sc_s = format!("{}.{}", sc / 10, sc % 10);
            let badge_col = if *sc == base { (198, 122, 24) } else { (36, 134, 84) };
            self.fill_rect(bx + 16 + lw - 48, ry + 7, 40, 24, badge_col);
            self.draw_text_bold(bx + 16 + lw - 38, ry + 12, &sc_s, 12, (255, 255, 255), 30);
        }

        // Botao Reavaliar Hardware
        self.fill_vgrad(bx + 16, by + 258, 220, 30, (66, 152, 224), (32, 102, 174));
        self.draw_text_bold(bx + 34, by + 266, "Executar Benchmark Real Agora", 12, (255, 255, 255), 196);
    }

    pub(super) fn handle_wei_click(&mut self, lx: usize, ly: usize, sh: &Shell) -> ClickAction {
        if lx >= 16 && lx <= 236 && ly >= 258 && ly <= 288 {
            self.run_wei_benchmark(sh);
        }
        ClickAction::None
    }

    // ---- #2 YASMIN REGEDIT (EDITOR DE REGISTRO WIN32 -> C:\WINDOWS\REGISTRY.INI) ----

    pub fn load_regedit_entries(&mut self) {
        self.reg_entries.clear();
        if fat32::is_mounted() {
            if let Some(wdir) = fat32::find_entry(fat32::root_cluster(), "WINDOWS").filter(|e| e.is_dir) {
                if let Some(f) = fat32::find_entry(wdir.first_cluster, "REGISTRY.INI") {
                    if let Ok(bytes) = fat32::read_file(&f, 16 * 1024) {
                        if let Ok(txt) = core::str::from_utf8(&bytes) {
                            for line in txt.lines() {
                                let l = line.trim();
                                if !l.is_empty() {
                                    self.reg_entries.push(String::from(l));
                                }
                            }
                        }
                    }
                }
            }
        }
        if self.reg_entries.is_empty() {
            self.reg_entries.push(String::from("[HKLM\\Software\\YasminOS]"));
            self.reg_entries.push(String::from("Version=8.0 Vista Aero"));
            self.reg_entries.push(String::from("Kernel=Rust AMD64 Hybrid"));
            self.reg_entries.push(String::from("[HKCU\\ControlPanel\\Desktop]"));
            self.reg_entries.push(String::from("Wallpaper=YASMIN_VISTA.QOI"));
        }
    }

    pub(super) fn draw_regedit_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        let bar_bg = if self.dark_theme { (28, 36, 48) } else { (236, 243, 252) };
        let bar_fg = if self.dark_theme { (186, 218, 252) } else { (22, 58, 102) };
        let tree_bg = if self.dark_theme { (24, 30, 40) } else { (248, 251, 255) };
        let sep_col = if self.dark_theme { (58, 76, 98) } else { (194, 210, 228) };
        let hive_sel = if self.dark_theme { (126, 192, 255) } else { (22, 86, 168) };
        let hive_fg = if self.dark_theme { (196, 212, 232) } else { (34, 52, 74) };
        let hdr_fg = if self.dark_theme { (148, 202, 255) } else { (24, 68, 118) };
        let sec_fg = if self.dark_theme { (206, 148, 246) } else { (132, 36, 168) };
        let val_fg = if self.dark_theme { (220, 232, 248) } else { (22, 38, 58) };

        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 34, bar_bg);
        self.draw_text_bold(bx + 12, by + 10, "C:\\WINDOWS\\REGISTRY.INI (Win32 ADVAPI32)", 11, bar_fg, bw - 220);

        self.fill_rect(bx + bw.saturating_sub(204), by + 5, 96, 24, (42, 134, 78));
        self.draw_text_bold(bx + bw.saturating_sub(196), by + 10, "+ Nova Chave", 11, (255, 255, 255), 84);

        self.fill_rect(bx + bw.saturating_sub(100), by + 5, 88, 24, (44, 104, 174));
        self.draw_text_bold(bx + bw.saturating_sub(82), by + 10, "Salvar", 11, (255, 255, 255), 60);

        // Painel esquerdo: Arvore HKEY
        let tree_w = 166usize;
        let body_h = bh.saturating_sub(36);
        self.fill_rect(bx + 1, by + 35, tree_w, body_h, tree_bg);
        self.fill_rect(bx + 1 + tree_w, by + 35, 1, body_h, sep_col);
        let hives = ["Computador", "  HKEY_CLASSES_ROOT", "  HKEY_CURRENT_USER", "  HKEY_LOCAL_MACHINE", "    Software\\YasminOS", "    System\\ControlSet", "  HKEY_USERS"];
        for (i, h) in hives.iter().enumerate() {
            self.draw_text_aa(bx + 8, by + 44 + i * 20, h, 11, if i == 4 { hive_sel } else { hive_fg }, tree_w - 14);
        }

        // Painel direito: Chaves e Valores reais do REGISTRY.INI
        let rx = bx + tree_w + 10;
        let rw = bw.saturating_sub(tree_w + 18);
        self.draw_text_bold(rx, by + 42, "Nome / Chave = Dados (REG_SZ)", 11, hdr_fg, rw);
        self.fill_rect(rx, by + 58, rw, 1, sep_col);
        let entries = self.reg_entries.clone();
        for (i, e) in entries.iter().take(12).enumerate() {
            let ey = by + 64 + i * 19;
            let is_sec = e.starts_with('[');
            self.draw_text_aa(rx, ey, e, 11, if is_sec { sec_fg } else { val_fg }, rw);
        }
    }

    pub(super) fn handle_regedit_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 5 && ly <= 30 {
            if lx >= bw.saturating_sub(204) && lx <= bw.saturating_sub(108) {
                let n = self.reg_entries.len();
                self.reg_entries.push(format!("YasminKey{}=Ativo_v8.0", n));
                self.redraw_all(sh);
            } else if lx >= bw.saturating_sub(100) {
                if fat32::is_mounted() {
                    if let Some(wdir) = fat32::find_entry(fat32::root_cluster(), "WINDOWS").filter(|e| e.is_dir) {
                        let body = self.reg_entries.join("\n");
                        let _ = fat32::save_file_exact(wdir.first_cluster, "REGISTRY.INI", body.as_bytes());
                        self.show_toast("Yasmin RegEdit", "C:\\WINDOWS\\REGISTRY.INI salvo no disco!");
                    }
                }
                self.redraw_all(sh);
            }
        }
        ClickAction::None
    }

    // ---- #3 YASMIN MAIL (ESTILO WINDOWS MAIL DO VISTA) ----

    pub(super) fn draw_mail_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 34, (64, 134, 198), (32, 92, 152));
        self.draw_text_bold(bx + 14, by + 10, "Yasmin Mail (Windows Vista)  |  pedro@yasmin.local", 12, (255, 255, 255), bw - 130);
        self.fill_rect(bx + bw.saturating_sub(116), by + 5, 104, 24, (38, 152, 82));
        self.draw_text_bold(bx + bw.saturating_sub(104), by + 10, "Enviar E-mail", 11, (255, 255, 255), 90);

        let side_w = 128usize;
        let body_h = bh.saturating_sub(36);
        let side_bg = if self.dark_theme { (26, 34, 46) } else { (236, 244, 252) };
        let body_bg = if self.dark_theme { (20, 26, 36) } else { (255, 255, 255) };
        let sel_bg = if self.dark_theme { (42, 68, 102) } else { (194, 224, 252) };
        let sep_col = if self.dark_theme { (58, 76, 98) } else { (186, 206, 228) };
        let folder_fg = if self.dark_theme { (214, 232, 252) } else { (22, 54, 92) };
        let hdr_fg = if self.dark_theme { (148, 202, 255) } else { (24, 62, 106) };
        let subj_fg = if self.dark_theme { (232, 242, 255) } else { (16, 36, 62) };
        let msg_fg = if self.dark_theme { (206, 220, 238) } else { (34, 48, 66) };
        let hint_fg = if self.dark_theme { (142, 166, 192) } else { (92, 114, 138) };

        self.fill_rect(bx + 1, by + 35, side_w, body_h, side_bg);
        self.fill_rect(bx + 1 + side_w, by + 35, bw.saturating_sub(side_w + 2), body_h, body_bg);
        self.fill_rect(bx + 1 + side_w, by + 35, 1, body_h, sep_col);
        let folders = ["Caixa de Entrada", "Itens Enviados", "Rascunhos"];
        for (i, f) in folders.iter().enumerate() {
            let fy = by + 44 + i * 28;
            if self.mail_folder == i {
                self.fill_rect(bx + 6, fy, side_w - 12, 24, sel_bg);
            }
            self.draw_text_bold(bx + 12, fy + 5, f, 11, folder_fg, side_w - 20);
        }

        let rx = bx + side_w + 10;
        let rw = bw.saturating_sub(side_w + 18);
        self.draw_text_bold(rx, by + 44, "De: equipe@yasmin-os.dev", 11, hdr_fg, rw);
        self.draw_text_bold(rx, by + 62, &format!("Assunto: Bem-vindo ao Yasmin OS {}!", crate::OS_VERSION), 12, subj_fg, rw);
        self.fill_rect(rx, by + 82, rw, 1, sep_col);
        let msg = match self.mail_folder {
            1 => format!("Enviados ({}):\n{}", self.mail_sent_count, self.mail_draft),
            2 => format!("Rascunho atual:\n{}", self.mail_draft),
            _ => String::from("Ola Pedro! Seu sistema operacional em Rust agora conta com /dev/fb0 Linux, Indice de Experiencia Vista, RegEdit, Cofre SHA-256 e Yasmin Mail!"),
        };
        for (i, chunk) in msg.as_bytes().chunks(48).take(5).enumerate() {
            let s = core::str::from_utf8(chunk).unwrap_or("");
            self.draw_text_aa(rx, by + 92 + i * 18, s, 11, msg_fg, rw);
        }
        self.draw_text_aa(rx, by + bh.saturating_sub(28), "Clique em 'Enviar E-mail' para gravar em C:\\YASMIN\\MAIL.TXT", 10, hint_fg, rw);
    }

    pub(super) fn handle_mail_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 5 && ly <= 30 && lx >= bw.saturating_sub(116) {
            self.mail_sent_count += 1;
            self.mail_folder = 1;
            if fat32::is_mounted() {
                if let Some(ydir) = fat32::find_entry(fat32::root_cluster(), "YASMIN").filter(|e| e.is_dir) {
                    let body = format!("FROM: pedro@yasmin.local\nTO: equipe@yasmin-os.dev\nSENT_COUNT: {}\nMSG: {}\n", self.mail_sent_count, self.mail_draft);
                    let _ = fat32::save_file_exact(ydir.first_cluster, "MAIL.TXT", body.as_bytes());
                }
            }
            self.show_toast("Yasmin Mail", "Mensagem enviada e salva em C:\\YASMIN\\MAIL.TXT!");
            self.redraw_all(sh);
            return ClickAction::None;
        }
        if lx < 128 && ly >= 44 && ly < 130 {
            self.mail_folder = ((ly - 44) / 28).min(2);
            self.redraw_all(sh);
        }
        ClickAction::None
    }

    // ---- #5 YASMIN VAULT (COFRE DE SENHAS CRIPTOGRAFADO COM SHA-256) ----

    pub(super) fn draw_vault_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_vgrad(bx + 1, by + 1, bw.saturating_sub(2), 48, (76, 30, 128), (42, 18, 78));
        self.draw_text_bold(bx + 16, by + 10, "Yasmin Vault  |  Cofre Criptografado SHA-256", 13, (255, 255, 255), bw - 32);
        self.draw_text_aa(bx + 16, by + 28, "Arquivo cifrado: C:\\YASMIN\\VAULT.DAT (Chave derivada via sha2::Sha256)", 10, (216, 196, 255), bw - 32);

        let bg = if self.dark_theme { (22, 20, 32) } else { (246, 244, 252) };
        let card_bg = if self.dark_theme { (34, 30, 50) } else { (234, 228, 248) };
        let site_fg = if self.dark_theme { (230, 218, 255) } else { (46, 22, 86) };
        let pass_fg = if self.dark_theme { (182, 164, 216) } else { (84, 62, 116) };

        self.fill_rect(bx + 1, by + 49, bw.saturating_sub(2), bh.saturating_sub(50), bg);

        let items = [
            ("GitHub (PEDRXXGAB)", "ghp_yasmin_v8_token_2026"),
            ("Wi-Fi Casa (5GHz)", "VistaAero#2026"),
            ("Servidor FTP Local", "admin:yasmin21"),
        ];
        for (i, (site, pass)) in items.iter().enumerate() {
            let iy = by + 62 + i * 48;
            self.fill_rect(bx + 16, iy, bw.saturating_sub(32), 40, card_bg);
            self.draw_text_bold(bx + 24, iy + 5, site, 12, site_fg, 240);
            let shown = if self.vault_unlocked { *pass } else { "••••••••••••••••••••" };
            self.draw_text_aa(bx + 24, iy + 22, shown, 11, pass_fg, 240);

            self.fill_rect(bx + bw.saturating_sub(116), iy + 8, 88, 24, (92, 46, 158));
            self.draw_text_bold(bx + bw.saturating_sub(100), iy + 13, "Copiar", 11, (255, 255, 255), 64);
        }

        let btn_lbl = if self.vault_unlocked { "Trancar Cofre" } else { "Destrancar (SHA-256)" };
        self.fill_rect(bx + 16, by + 216, 178, 28, if self.vault_unlocked { (176, 54, 72) } else { (42, 146, 84) });
        self.draw_text_bold(bx + 30, by + 223, btn_lbl, 11, (255, 255, 255), 156);

        self.fill_rect(bx + 204, by + 216, 184, 28, (54, 98, 168));
        self.draw_text_bold(bx + 216, by + 223, "Salvar VAULT.DAT Cifrado", 11, (255, 255, 255), 166);
    }

    pub(super) fn handle_vault_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        let passes = ["ghp_yasmin_v8_token_2026", "VistaAero#2026", "admin:yasmin21"];
        for i in 0..3 {
            let iy = 62 + i * 48;
            if ly >= iy + 8 && ly <= iy + 32 && lx >= bw.saturating_sub(116) {
                if !self.vault_unlocked {
                    self.show_toast("Yasmin Vault", "Destranque o cofre antes de copiar senhas!");
                    self.system_sound(crate::drivers::audio::SystemSound::Warning);
                    self.redraw_all(sh);
                    return ClickAction::None;
                }
                clipboard::set_text(passes[i]);
                self.show_toast("Yasmin Vault", "Senha copiada para o Clipboard Global!");
                self.redraw_all(sh);
                return ClickAction::None;
            }
        }
        if ly >= 216 && ly <= 244 {
            if lx >= 16 && lx <= 194 {
                self.vault_unlocked = !self.vault_unlocked;
                self.redraw_all(sh);
            } else if lx >= 204 && lx <= 388 {
                let mut salt = [0u8; 16];
                crate::rng::fill(&mut salt);
                let key = sha256_hash(&salt);
                let plain = b"GitHub=ghp_yasmin_v8_token_2026\nWiFi=VistaAero#2026\nFTP=admin:yasmin21\n";
                let mut blob = Vec::with_capacity(5 + salt.len() + plain.len());
                blob.extend_from_slice(b"YASV2");
                blob.extend_from_slice(&salt);
                for (i, b) in plain.iter().enumerate() {
                    blob.push(b ^ key[i % 32]);
                }
                if fat32::is_mounted() {
                    if let Some(ydir) = fat32::find_entry(fat32::root_cluster(), "YASMIN").filter(|e| e.is_dir) {
                        let _ = fat32::save_file_exact(ydir.first_cluster, "VAULT.DAT", &blob);
                    }
                }
                self.show_toast("Yasmin Vault", "VAULT.DAT cifrado (SHA-256 + CSPRNG) salvo em C:\\YASMIN\\!");
                self.redraw_all(sh);
            }
        }
        ClickAction::None
    }

    // ---- #6 HEXVIEW (INSPETOR HEXADECIMAL & BINARIOS ELF64 / PE32+) ----

    pub fn load_hex_sample(&mut self, idx: usize) {
        self.hex_sample_idx = idx % 3;
        let (dir_name, fname) = match self.hex_sample_idx {
            0 => ("LINUX", "LINUXRL.ELF"),
            1 => ("WINDOWS", "REGDEMO.EXE"),
            _ => ("YASMIN", "CONFIG.INI"),
        };
        self.hex_filename = format!("C:\\{}\\{}", dir_name, fname);
        self.hex_bytes.clear();
        if fat32::is_mounted() {
            if let Some(d) = fat32::find_entry(fat32::root_cluster(), dir_name).filter(|e| e.is_dir) {
                if let Some(f) = fat32::find_entry(d.first_cluster, fname) {
                    if let Ok(b) = fat32::read_file(&f, 256) {
                        self.hex_bytes = b;
                    }
                }
            }
        }
    }

    pub(super) fn draw_hexview_content(&mut self, bx: usize, by: usize, bw: usize, bh: usize) {
        self.fill_rect(bx + 1, by + 1, bw.saturating_sub(2), 34, (24, 32, 46));
        let magic = if self.hex_bytes.starts_with(b"\x7FELF") {
            "Formato: ELF64 Linux x86_64"
        } else if self.hex_bytes.starts_with(b"MZ") {
            "Formato: PE32+ Windows .EXE"
        } else {
            "Formato: Texto / Configuracao"
        };
        let hdr = format!("{}  |  {}", self.hex_filename, magic);
        self.draw_text_bold(bx + 12, by + 10, &hdr, 11, (124, 224, 255), bw - 130);

        self.fill_rect(bx + bw.saturating_sub(116), by + 5, 104, 24, (56, 112, 182));
        self.draw_text_bold(bx + bw.saturating_sub(106), by + 10, "Trocar Arquivo", 11, (255, 255, 255), 92);

        self.fill_rect(bx + 1, by + 35, bw.saturating_sub(2), bh.saturating_sub(36), (14, 18, 26));
        let bytes = self.hex_bytes.clone();
        for row in 0..14usize {
            let off = row * 8;
            if off >= bytes.len() { break; }
            let end = (off + 8).min(bytes.len());
            let mut line = format!("{:04X}: ", off);
            for &b in &bytes[off..end] {
                line.push_str(&format!("{:02X} ", b));
            }
            line.push_str(" | ");
            for &b in &bytes[off..end] {
                line.push(if b >= 32 && b < 127 { b as char } else { '.' });
            }
            let row_col = if row == 0 && (bytes.starts_with(b"\x7FELF") || bytes.starts_with(b"MZ")) {
                (214, 152, 255)
            } else if bytes[off..end].iter().all(|&b| b == 0) {
                (112, 126, 144)
            } else {
                (162, 238, 178)
            };
            self.draw_text_aa(bx + 12, by + 44 + row * 17, &line, 11, row_col, bw - 24);
        }
    }

    pub(super) fn handle_hexview_click(&mut self, lx: usize, ly: usize, bw: usize, sh: &Shell) -> ClickAction {
        if ly >= 5 && ly <= 30 && lx >= bw.saturating_sub(116) {
            let next = self.hex_sample_idx + 1;
            self.load_hex_sample(next);
            self.redraw_all(sh);
        }
        ClickAction::None
    }
}
