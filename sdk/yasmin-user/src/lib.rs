//! SDK Oficial `no_std` em Rust para Aplicativos Ring 3 do Yasmin OS v4.1!
//! Permite escrever apps graficos Aero, clientes/servidores TCP e sintetizadores AC'97 em Rust puro.

#![no_std]

use core::arch::asm;

#[inline(always)]
pub unsafe fn syscall1(n: u64, a1: u64) -> i64 {
    let ret: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") n => ret,
            in("rdi") a1,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    ret
}

#[inline(always)]
pub unsafe fn syscall2(n: u64, a1: u64, a2: u64) -> i64 {
    let ret: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") n => ret,
            in("rdi") a1,
            in("rsi") a2,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    ret
}

#[inline(always)]
pub unsafe fn syscall3(n: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let ret: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") n => ret,
            in("rdi") a1,
            in("rsi") a2,
            in("rdx") a3,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    ret
}

#[inline(always)]
pub unsafe fn syscall5(n: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> i64 {
    let ret: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") n => ret,
            in("rdi") a1,
            in("rsi") a2,
            in("rdx") a3,
            in("r10") a4,
            in("r8") a5,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    ret
}

/// Imprime bytes no stdout (fd=1)
pub fn write_stdout(msg: &str) {
    unsafe {
        let _ = syscall3(1, 1, msg.as_ptr() as u64, msg.len() as u64);
    }
}

/// Encerra o processo Ring 3 com codigo de saida
pub fn exit(code: i32) -> ! {
    unsafe {
        let _ = syscall1(231, code as u64);
    }
    loop {}
}

/// Abre uma janela grafica nativa Aero (title precisa terminar em `\0`)
pub fn create_window(title_cstr: &[u8], w: u32, h: u32) -> bool {
    unsafe { syscall3(500, title_cstr.as_ptr() as u64, w as u64, h as u64) > 0 }
}

/// Desenha retangulo preenchido (cor RGB 0xRRGGBB)
pub fn fill_rect(x: i32, y: i32, w: i32, h: i32, rgb: u32) {
    unsafe {
        let _ = syscall5(501, x as u64, y as u64, w as u64, h as u64, rgb as u64);
    }
}

/// Atualiza o canvas da janela no compositor Aero
pub fn present() {
    unsafe {
        let _ = syscall3(503, 0, 0, 0);
    }
}

/// Toca um tom sintetizado no hardware de audio (Intel AC'97 DMA / PC Speaker)
pub fn play_tone(freq_hz: u32, duration_ms: u32) {
    unsafe {
        let _ = syscall2(516, freq_hz as u64, duration_ms as u64);
    }
}

/// Escuta uma porta TCP local (ex: porta 80 ou 21) e aceita conexao cliente
pub fn tcp_accept(local_port: u16, timeout_ms: u64) -> i64 {
    unsafe { syscall2(517, local_port as u64, timeout_ms) }
}

// ---- Puter-inspired App SDK Helpers ----

/// Caminho padrao do banco Key-Value unificado do Yasmin OS.
pub const KV_STORE_PATH: &str = "C:\\YASMIN\\KV.INI";

/// Escreve uma linha no stdout (fd=1).
pub fn println(msg: &str) {
    write_stdout(msg);
    write_stdout("\n");
}

/// Desenha um card simples com borda 1px (RGB 0xRRGGBB).
pub fn draw_card(x: i32, y: i32, w: i32, h: i32, border_rgb: u32, fill_rgb: u32) {
    fill_rect(x, y, w, h, border_rgb);
    if w > 2 && h > 2 {
        fill_rect(x + 1, y + 1, w - 2, h - 2, fill_rgb);
    }
}

/// Builder ergonomico para abrir janelas no compositor Aero / Aurora.
pub struct WindowBuilder<'a> {
    title_cstr: &'a [u8],
    width: u32,
    height: u32,
}

impl<'a> WindowBuilder<'a> {
    pub const fn new(title_cstr: &'a [u8]) -> Self {
        Self {
            title_cstr,
            width: 480,
            height: 320,
        }
    }

    pub const fn size(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn open(self) -> bool {
        create_window(self.title_cstr, self.width, self.height)
    }
}
