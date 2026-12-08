use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::arch::{idt, pic};
use crate::drivers::{ahci, keyboard::KeyEvent, pci};
use crate::fs::fat32;
use crate::memory::{heap, pmm};
use crate::subsystems::{linux, windows};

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
        s.push_line("Yasmin OS v0.5 - Windows Vista Aero + Ring 3 Linux ELF64");
        if let Some(label) = fat32::volume_label() {
            s.push_line(&format!("Disco C:\\ montado com sucesso! Volume: {}", label));
        } else {
            s.push_line("Aviso: nenhuma particao FAT32 montada em C:\\");
        }
        s.push_line("Digite 'dir', 'cd linux', 'run ola.elf', 'run calc.elf' ou 'help'.");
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
                if self.input.len() < 56 {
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
        let Some(cmd_raw) = parts.next() else { return; };
        let cmd = cmd_raw.to_ascii_uppercase();
        let arg = parts.next().unwrap_or("");

        match cmd.as_str() {
            "HELP" => {
                self.push_line("Comandos disponiveis:");
                self.push_line("  dir          - Lista pastas e arquivos reais em C:\\");
                self.push_line("  cd <pasta>   - Entra em pasta (ex: cd linux / cd ..)");
                self.push_line("  type <arq>   - Le arquivo texto (ex: type leiame.txt)");
                self.push_line("  run <arq>    - Executa app Linux (.ELF) ou Windows (.EXE)!");
                self.push_line("  write <f> <t>- Grava arquivo real no disco SATA FAT32!");
                self.push_line("  pci          - Lista hardware real do barramento PCI");
                self.push_line("  mem / info   - RAM, CPU, AHCI, SSE2 e APIC/IOAPIC");
                self.push_line("  uptime / cls - Tempo ligado / limpa a tela");
                self.push_line("  reboot       - Reinicia o computador");
            }
            "DIR" | "LS" => {
                let Some(entries) = fat32::list_dir(self.cwd_cluster) else {
                    self.push_line("ERRO: Unidade C:\\ nao montada.");
                    return;
                };
                let label = fat32::volume_label().unwrap_or_else(|| "FAT32".to_string());
                self.push_line(&format!("Diretorio de {} (Volume: {})", self.cwd_path, label));
                if entries.is_empty() {
                    self.push_line("  (pasta vazia)");
                } else {
                    for e in entries.iter().take(12) {
                        if e.is_dir {
                            self.push_line(&format!("  [DIR]  {}", e.name));
                        } else {
                            self.push_line(&format!("  [ARQ]  {:16}  {} bytes", e.name, e.size));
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
                    Some(_) => self.push_line("ERRO: Isso e um arquivo, nao uma pasta."),
                    None => self.push_line(&format!("Pasta nao encontrada: {}", arg)),
                }
            }
            "RUN" => {
                if arg.is_empty() {
                    self.push_line("Uso: run <arquivo.elf> (ex: cd linux -> run ola.elf)");
                    return;
                }
                let Some(entry) = fat32::find_entry(self.cwd_cluster, arg) else {
                    self.push_line(&format!("Executavel nao encontrado: {}", arg));
                    return;
                };
                match fat32::read_file(&entry, 256 * 1024) {
                    Ok(bytes) if bytes.starts_with(b"MZ") => match windows::run_pe(&entry.name, &bytes) {
                        Ok(res) => {
                            self.push_line(&format!(
                                "[WIN32 RING 3] PID={} | IAT={} | Exit={}",
                                res.pid, res.imports_resolved, res.exit_code
                            ));
                            for line in res.output.split('\n').take(12) {
                                self.push_line(line.trim_end_matches('\r'));
                            }
                        }
                        Err(e) => self.push_line(&format!("ERRO PE64: {}", e)),
                    },
                    Ok(bytes) => match linux::run_elf(&entry.name, &bytes) {
                        Ok(res) => {
                            self.push_line(&format!(
                                "[LINUX RING 3] PID={} | Exit={} | {} paginas",
                                res.pid, res.exit_code, res.pages_used
                            ));
                            for line in res.output.split('\n').take(12) {
                                self.push_line(line.trim_end_matches('\r'));
                            }
                        }
                        Err(e) => self.push_line(&format!("ERRO ELF64: {}", e)),
                    },
                    Err(e) => self.push_line(&format!("ERRO ao ler: {}", e)),
                }
            }
            "WRITE" => {
                if arg.is_empty() {
                    self.push_line("Uso: write <arquivo.txt> <texto>");
                    return;
                }
                let rest: Vec<&str> = parts.collect();
                let content = rest.join(" ");
                match fat32::save_file(self.cwd_cluster, arg, content.as_bytes()) {
                    Ok(saved) => self.push_line(&format!("Arquivo '{}' gravado no disco SATA ({} bytes)!", saved, content.len())),
                    Err(e) => self.push_line(&format!("ERRO ao gravar: {}", e)),
                }
            }
            "TYPE" | "CAT" => {
                if arg.is_empty() {
                    self.push_line("Uso: type <arquivo> (ex: type leiame.txt)");
                    return;
                }
                let Some(entry) = fat32::find_entry(self.cwd_cluster, arg) else {
                    self.push_line(&format!("Arquivo nao encontrado: {}", arg));
                    return;
                };
                match fat32::read_file(&entry, 4096) {
                    Ok(bytes) => {
                        let text = core::str::from_utf8(&bytes).unwrap_or("(arquivo binario)");
                        for line in text.split('\n').take(12) {
                            self.push_line(line.trim_end_matches('\r'));
                        }
                    }
                    Err(msg) => self.push_line(&format!("ERRO ao ler: {}", msg)),
                }
            }
            "PCI" => {
                let devs = pci::devices_snapshot();
                self.push_line(&format!("Barramento PCI: {} dispositivos", devs.len()));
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
                self.push_line(&format!("Video: {}x{} 32-bit UEFI GOP", self.video_w, self.video_h));
                match ahci::active_port() {
                    Some(p) => self.push_line(&format!("Disco: SATA AHCI Porta {} | FAT32 C:\\", p)),
                    None => self.push_line("Disco: nenhum HD/SSD SATA AHCI detectado"),
                }
                self.push_line("Nucleo: Yasmin Hybrid Kernel v0.5 (Ring 3 + SYSCALL + SSE2)");
            }
            "MEM" => {
                if let Some(m) = pmm::current_stats() {
                    let free_mb = m.free_bytes / (1024 * 1024);
                    let total_mb = m.total_usable_bytes / (1024 * 1024);
                    let kernel_mb = (m.allocated_by_kernel_bytes / (1024 * 1024)).max(1);
                    self.push_line(&format!("RAM Fisica: {} MB livre / {} MB total", free_mb, total_mb));
                    self.push_line(&format!("Consumo total (Aero + Kernel + Heap): ~{} MB", kernel_mb));
                    self.push_line(&format!("Heap Rust: {} bytes usados | {} KB livres", heap::used_bytes(), heap::free_bytes() / 1024));
                }
            }
            "UPTIME" => {
                let secs = idt::uptime_seconds();
                self.push_line(&format!("Uptime: {:02}:{:02} ({} ticks)", secs / 60, secs % 60, idt::ticks()));
            }
            "CLEAR" | "CLS" => self.lines.clear(),
            "REBOOT" => {
                self.push_line("Reiniciando o computador...");
                pic::reboot();
            }
            _ => self.push_line(&format!("Comando desconhecido: '{}'. Digite 'help'.", cmd_raw)),
        }
    }
}
