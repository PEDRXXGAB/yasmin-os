use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::arch::{idt, pic};
use crate::drivers::keyboard::KeyEvent;
use crate::drivers::pci;
use crate::memory::{heap, pmm};

pub struct Shell {
    pub lines: Vec<String>,
    pub input: String,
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
            cpu_brand: cpu_brand.to_string(),
            video_w,
            video_h,
            max_lines: max_lines.max(6),
        };
        s.push_line("YASMIN OS V0.3A - AEROLITE INTERATIVO + SCANNER PCI");
        s.push_line("ARRASTE A JANELA COM O MOUSE OU CLIQUE NO BOTAO ORB!");
        s.push_line("DIGITE 'HELP' OU 'PCI' PARA VER OS DISPOSITIVOS.");
        s.push_line("");
        s
    }

    pub fn push_line(&mut self, text: &str) {
        self.lines.push(text.to_string());
        while self.lines.len() > self.max_lines {
            self.lines.remove(0);
        }
    }

    pub fn run_command(&mut self, cmd: &str) {
        let echo = format!("C:\\> {}", cmd);
        self.push_line(&echo);
        self.execute(cmd);
    }

    pub fn handle_key(&mut self, ev: KeyEvent) -> bool {
        match ev {
            KeyEvent::Char(ch) => {
                if self.input.len() < 48 {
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

    fn execute(&mut self, cmd: &str) {
        match cmd {
            "" => {}
            "HELP" => {
                self.push_line("COMANDOS DISPONIVEIS:");
                self.push_line("  PCI    - LISTA HARDWARE REAL DO BARRAMENTO PCI");
                self.push_line("  INFO   - DADOS DA CPU, VIDEO E APIC/IOAPIC");
                self.push_line("  MEM    - CONSUMO REAL DE RAM (PMM + HEAP)");
                self.push_line("  UPTIME - TEMPO LIGADO (LAPIC TIMER 100HZ)");
                self.push_line("  DIR    - UNIDADE C:\\ (DRIVER AHCI NA PARTE 2)");
                self.push_line("  CLEAR  - LIMPA O TERMINAL");
                self.push_line("  REBOOT - REINICIA O COMPUTADOR");
            }
            "PCI" => {
                let devs = pci::devices_snapshot();
                self.push_line(&format!("BARRAMENTO PCI: {} DISPOSITIVOS DETECTADOS", devs.len()));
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
                if devs.len() > 10 {
                    self.push_line(&format!("  ... (+{} DISPOSITIVOS NO LOG SERIAL)", devs.len() - 10));
                }
            }
            "INFO" => {
                self.push_line(&format!("CPU: {}", self.cpu_brand));
                self.push_line(&format!("VIDEO: {}X{} 32-BIT UEFI GOP", self.video_w, self.video_h));
                self.push_line("NUCLEO: YASMIN KERNEL HIBRIDO V0.3A (GPLV3)");
                self.push_line("IRQS: LOCAL APIC 100HZ + I/O APIC (TECLADO + MOUSE)");
            }
            "MEM" => {
                if let Some(m) = pmm::current_stats() {
                    let free_mb = m.free_bytes / (1024 * 1024);
                    let total_mb = m.total_usable_bytes / (1024 * 1024);
                    let kernel_kb = m.allocated_by_kernel_bytes / 1024;
                    let heap_used = heap::used_bytes();
                    let heap_free = heap::free_bytes() / 1024;
                    self.push_line(&format!("RAM FISICA: {} MB LIVRE / {} MB TOTAL", free_mb, total_mb));
                    self.push_line(&format!("TOTAL ALOCADO (PMM+VMM+HEAP): {} KB", kernel_kb));
                    self.push_line(&format!("HEAP RUST: {} BYTES USADOS | {} KB LIVRES", heap_used, heap_free));
                }
            }
            "UPTIME" => {
                let secs = idt::uptime_seconds();
                self.push_line(&format!(
                    "UPTIME: {:02}:{:02} ({} TICKS A 100 HZ)",
                    secs / 60, secs % 60, idt::ticks()
                ));
            }
            "DIR" | "LS" => {
                if let Some(ahci) = pci::find_ahci() {
                    self.push_line(&format!(
                        "CONTROLADORA SATA AHCI PRONTA EM {:02X}:{:02X}.{} (BAR5={:#X})",
                        ahci.bus, ahci.dev, ahci.func, ahci.bar5 & !0xF
                    ));
                }
                self.push_line("UNIDADE C:\\ (LEITURA REAL FAT32 ENTRA NO BLOCO 3B)");
            }
            "CLEAR" | "CLS" => {
                self.lines.clear();
            }
            "REBOOT" => {
                self.push_line("REINICIANDO O COMPUTADOR...");
                pic::reboot();
            }
            _ => {
                self.push_line(&format!("COMANDO DESCONHECIDO: '{}'. DIGITE 'HELP'.", cmd));
            }
        }
    }
}
