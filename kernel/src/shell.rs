use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::arch::{idt, pic};
use crate::drivers::{ahci, keyboard::KeyEvent, pci};
use crate::fs::fat32;
use crate::memory::{heap, pmm};

pub struct Shell {
    pub lines: Vec<String>,
    pub input: String,
    pub cwd_path: String,
    cwd_cluster: u32,
    cpu_brand: String,
    video_w: usize,
    video_h: usize,
    max_lines: usize,
}

impl Shell {
    pub fn new(cpu_brand: &str, video_w: usize, video_h: usize, max_lines: usize) -> Self {
        let mut s = Self {
            lines: Vec::new(),
            input: String::new(),
            cwd_path: String::from("C:\\"),
            cwd_cluster: fat32::root_cluster(),
            cpu_brand: cpu_brand.to_string(),
            video_w,
            video_h,
            max_lines: max_lines.max(6),
        };
        s.push_line("YASMIN OS V0.3B - AEROLITE + SATA AHCI + FAT32 (C:\\)");
        if let Some(label) = fat32::volume_label() {
            s.push_line(&format!("DISCO C:\\ MONTADO COM SUCESSO! VOLUME: {}", label));
        } else {
            s.push_line("AVISO: NENHUMA PARTICAO FAT32 MONTADA EM C:\\");
        }
        s.push_line("DIGITE 'DIR', 'TYPE LEIAME.TXT', 'CD YASMIN' OU 'HELP'.");
        s.push_line("");
        s
    }

    pub fn prompt_prefix(&self) -> String {
        format!("{}> ", self.cwd_path)
    }

    pub fn push_line(&mut self, text: &str) {
        self.lines.push(text.to_string());
        while self.lines.len() > self.max_lines {
            self.lines.remove(0);
        }
    }

    pub fn run_command(&mut self, cmd: &str) {
        let echo = format!("{}{}", self.prompt_prefix(), cmd);
        self.push_line(&echo);
        self.execute(cmd);
    }

    pub fn handle_key(&mut self, ev: KeyEvent) -> bool {
        match ev {
            KeyEvent::Char(ch) => {
                if self.input.len() < 46 {
                    self.input.push(ch);
                    return true;
                }
                false
            }
            KeyEvent::Backspace => self.input.pop().is_some(),
            KeyEvent::Enter => {
                let cmd = self.input.trim().to_string();
                self.input.clear();
                self.run_command(&cmd);
                true
            }
        }
    }

    fn execute(&mut self, raw_cmd: &str) {
        let mut parts = raw_cmd.split_whitespace();
        let Some(cmd) = parts.next() else { return; };
        let arg = parts.next().unwrap_or("");

        match cmd {
            "HELP" => {
                self.push_line("COMANDOS DISPONIVEIS:");
                self.push_line("  DIR          - LISTA ARQUIVOS REAIS EM C:\\");
                self.push_line("  CD <PASTA>   - ENTRA NA PASTA (EX: CD YASMIN / CD ..)");
                self.push_line("  TYPE <ARQ>   - LE ARQUIVO REAL (EX: TYPE LEIAME.TXT)");
                self.push_line("  PCI          - LISTA HARDWARE DO BARRAMENTO PCI");
                self.push_line("  MEM / INFO   - RAM, CPU, AHCI E APIC/IOAPIC");
                self.push_line("  UPTIME / CLS - TEMPO LIGADO / LIMPA TELA");
                self.push_line("  REBOOT       - REINICIA O COMPUTADOR");
            }
            "DIR" | "LS" => {
                let Some(entries) = fat32::list_dir(self.cwd_cluster) else {
                    self.push_line("ERRO: UNIDADE C:\\ NAO MONTADA.");
                    return;
                };
                let label = fat32::volume_label().unwrap_or_else(|| "FAT32".to_string());
                self.push_line(&format!("DIRETORIO DE {} (VOLUME: {})", self.cwd_path, label));
                if entries.is_empty() {
                    self.push_line("  (PASTA VAZIA)");
                } else {
                    for e in entries.iter().take(12) {
                        if e.is_dir {
                            self.push_line(&format!("  [DIR]  {}", e.name));
                        } else {
                            self.push_line(&format!("  [ARQ]  {:16}  {} BYTES", e.name, e.size));
                        }
                    }
                }
            }
            "CD" => {
                if arg.is_empty() || arg == "\\" || arg == "/" {
                    self.cwd_cluster = fat32::root_cluster();
                    self.cwd_path = String::from("C:\\");
                    return;
                }
                if arg == ".." {
                    if let Some(parent) = fat32::find_entry(self.cwd_cluster, "..") {
                        self.cwd_cluster = parent.first_cluster;
                        if self.cwd_cluster == fat32::root_cluster() {
                            self.cwd_path = String::from("C:\\");
                        } else if let Some(pos) = self.cwd_path.trim_end_matches('\\').rfind('\\') {
                            self.cwd_path = format!("{}\\", &self.cwd_path[..pos]);
                        }
                    } else {
                        self.cwd_cluster = fat32::root_cluster();
                        self.cwd_path = String::from("C:\\");
                    }
                    return;
                }
                match fat32::find_entry(self.cwd_cluster, arg) {
                    Some(e) if e.is_dir => {
                        self.cwd_cluster = e.first_cluster;
                        if self.cwd_path == "C:\\" {
                            self.cwd_path = format!("C:\\{}", e.name);
                        } else {
                            self.cwd_path = format!("{}\\{}", self.cwd_path, e.name);
                        }
                    }
                    Some(_) => self.push_line("ERRO: ISSO E UM ARQUIVO, NAO UMA PASTA."),
                    None => self.push_line(&format!("PASTA NAO ENCONTRADA: {}", arg)),
                }
            }
            "TYPE" | "CAT" => {
                if arg.is_empty() {
                    self.push_line("USO: TYPE <NOME_DO_ARQUIVO> (EX: TYPE LEIAME.TXT)");
                    return;
                }
                let Some(entry) = fat32::find_entry(self.cwd_cluster, arg) else {
                    self.push_line(&format!("ARQUIVO NAO ENCONTRADO: {}", arg));
                    return;
                };
                match fat32::read_file(&entry, 4096) {
                    Ok(bytes) => {
                        let text = core::str::from_utf8(&bytes).unwrap_or("(ARQUIVO BINARIO)");
                        for line in text.split('\n').take(12) {
                            let clean = line.trim_end_matches('\r');
                            self.push_line(clean);
                        }
                    }
                    Err(msg) => self.push_line(&format!("ERRO AO LER: {}", msg)),
                }
            }
            "PCI" => {
                let devs = pci::devices_snapshot();
                self.push_line(&format!("BARRAMENTO PCI: {} DISPOSITIVOS", devs.len()));
                for d in devs.iter().take(10) {
                    if d.is_ahci() {
                        self.push_line(&format!(
                            "  {:02X}:{:02X}.{} {} {} [BAR5={:#X}]",
                            d.bus, d.dev, d.func, d.vendor_name(), d.class_name(), d.bar5 & !0xF
                        ));
                    } else {
                        self.push_line(&format!(
                            "  {:02X}:{:02X}.{} {} {} ({:04X}:{:04X})",
                            d.bus, d.dev, d.func, d.vendor_name(), d.class_name(), d.vendor_id, d.device_id
                        ));
                    }
                }
            }
            "INFO" => {
                self.push_line(&format!("CPU: {}", self.cpu_brand));
                self.push_line(&format!("VIDEO: {}X{} 32-BIT UEFI GOP", self.video_w, self.video_h));
                match ahci::active_port() {
                    Some(p) => self.push_line(&format!("DISCO: SATA AHCI PORTA {} | FAT32 SOMENTE-LEITURA", p)),
                    None => self.push_line("DISCO: NENHUM HD/SSD SATA AHCI DETECTADO"),
                }
                self.push_line("NUCLEO: YASMIN KERNEL HIBRIDO V0.3B (GPLV3)");
            }
            "MEM" => {
                if let Some(m) = pmm::current_stats() {
                    let free_mb = m.free_bytes / (1024 * 1024);
                    let total_mb = m.total_usable_bytes / (1024 * 1024);
                    let kernel_kb = m.allocated_by_kernel_bytes / 1024;
                    self.push_line(&format!("RAM FISICA: {} MB LIVRE / {} MB TOTAL", free_mb, total_mb));
                    self.push_line(&format!("CONSUMO KERNEL (PMM+VMM+AHCI+HEAP): {} KB", kernel_kb));
                    self.push_line(&format!("HEAP: {} BYTES USADOS | {} KB LIVRES", heap::used_bytes(), heap::free_bytes() / 1024));
                }
            }
            "UPTIME" => {
                let secs = idt::uptime_seconds();
                self.push_line(&format!("UPTIME: {:02}:{:02} ({} TICKS)", secs / 60, secs % 60, idt::ticks()));
            }
            "CLEAR" | "CLS" => self.lines.clear(),
            "REBOOT" => {
                self.push_line("REINICIANDO O COMPUTADOR...");
                pic::reboot();
            }
            _ => self.push_line(&format!("COMANDO DESCONHECIDO: '{}'. DIGITE 'HELP'.", cmd)),
        }
    }
}
