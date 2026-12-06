use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::arch::{idt, pic};
use crate::drivers::keyboard::KeyEvent;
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
        s.push_line("YASMIN OS V0.2 - TERMINAL AEROLITE (RUST AMD64)");
        s.push_line("KERNEL INDEPENDENTE | HEAP 512 KB | IRQ TIMER + TECLADO OK");
        s.push_line("DIGITE 'HELP' PARA VER OS COMANDOS DISPONIVEIS.");
        s.push_line("");
        s
    }

    pub fn push_line(&mut self, text: &str) {
        self.lines.push(text.to_string());
        while self.lines.len() > self.max_lines {
            self.lines.remove(0);
        }
    }

    /// Retorna true se a tela do terminal precisa ser redesenhada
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
                let echo = format!("C:\\> {}", cmd);
                self.push_line(&echo);
                self.input.clear();
                self.execute(&cmd);
                true
            }
        }
    }

    fn execute(&mut self, cmd: &str) {
        match cmd {
            "" => {}
            "HELP" => {
                self.push_line("COMANDOS DISPONIVEIS:");
                self.push_line("  INFO   - DADOS DA CPU, VIDEO E PROTECAO");
                self.push_line("  MEM    - CONSUMO REAL DE RAM (PMM + HEAP)");
                self.push_line("  UPTIME - TEMPO LIGADO (TIMER PIT 100HZ)");
                self.push_line("  DIR    - UNIDADES DE DISCO (FASE 3: C:\\)");
                self.push_line("  CLEAR  - LIMPA O TERMINAL");
                self.push_line("  REBOOT - REINICIA O COMPUTADOR");
            }
            "INFO" => {
                self.push_line(&format!("CPU: {}", self.cpu_brand));
                self.push_line(&format!("VIDEO: {}X{} 32-BIT UEFI GOP", self.video_w, self.video_h));
                self.push_line("NUCLEO: YASMIN KERNEL HIBRIDO V0.2 (GPLV3)");
                self.push_line("HARDWARE: GDT + TSS + IDT + PIC 8259 + PIT 100HZ");
            }
            "MEM" => {
                if let Some(m) = pmm::current_stats() {
                    let free_mb = m.free_bytes / (1024 * 1024);
                    let total_mb = m.total_usable_bytes / (1024 * 1024);
                    let kernel_kb = m.allocated_by_kernel_bytes / 1024;
                    let heap_used = heap::used_bytes();
                    let heap_free = heap::free_bytes() / 1024;
                    self.push_line(&format!("RAM FISICA: {} MB LIVRE / {} MB TOTAL", free_mb, total_mb));
                    self.push_line(&format!("TOTAL ALOCADO (PMM+HEAP): {} KB", kernel_kb));
                    self.push_line(&format!("HEAP RUST: {} BYTES USADOS | {} KB LIVRES", heap_used, heap_free));

                    // Teste real de alocacao dinamica (Vec no Heap!)
                    let mut v: Vec<u32> = Vec::with_capacity(64);
                    for i in 0..64 { v.push(i * i); }
                    self.push_line(&format!("TESTE VEC DINAMICO: OK (LEN={}, SOMA={})", v.len(), v.iter().sum::<u32>()));
                }
            }
            "UPTIME" => {
                let secs = idt::uptime_seconds();
                let mins = secs / 60;
                let rem = secs % 60;
                self.push_line(&format!("UPTIME: {:02}:{:02} ({} TICKS A 100 HZ)", mins, rem, idt::ticks()));
            }
            "DIR" | "LS" => {
                self.push_line("UNIDADE C:\\ (DRIVER AHCI SATA NA FASE 3)");
                self.push_line("  [DIR]  YASMIN");
                self.push_line("  [DIR]  SUBSISTEMAS  (WIN32 / LINUX - FUTURO)");
                self.push_line("  [SYS]  YASMIN-KERNEL.ELF");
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
