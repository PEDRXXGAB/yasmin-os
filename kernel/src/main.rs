#![no_std]
#![no_main]

mod aero;

use core::arch::asm;
use core::panic::PanicInfo;
use limine::request::FramebufferRequest;
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};

#[used]
#[unsafe(link_section = ".requests_start_marker")]
static _START_MARKER: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".requests")]
static BASE_REVISION: BaseRevision = BaseRevision::new();

#[used]
#[unsafe(link_section = ".requests")]
static FRAMEBUFFER_REQUEST: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".requests_end_marker")]
static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

fn serial_log(s: &str) {
    for b in s.bytes() {
        unsafe {
            asm!("out dx, al", in("dx") 0x3F8u16, in("al") b, options(nomem, nostack));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kmain() -> ! {
    serial_log("\n[Yasmin OS] Kernel AMD64 iniciado!\n");

    let rev_ok = BASE_REVISION.is_supported()
        || BASE_REVISION.actual_revision().is_some_and(|r| r >= 4);

    if !rev_ok {
        serial_log("[Yasmin OS] ERRO: Revisao do Limine nao suportada.\n");
        hcf();
    }

    if let Some(response) = FRAMEBUFFER_REQUEST.response() {
        if let Some(fb) = response.framebuffers().first() {
            serial_log("[Yasmin OS] Framebuffer UEFI obtido! Desenhando AeroLite...\n");
            if let Some(mut screen) = aero::Screen::from_limine(fb) {
                screen.draw_vista_desktop();
                serial_log("[Yasmin OS] Desktop AeroLite desenhado! Entrando em HLT.\n");
            } else {
                serial_log("[Yasmin OS] ERRO: Formato de pixel nao suportado.\n");
            }
        } else {
            serial_log("[Yasmin OS] ERRO: Nenhum framebuffer retornado.\n");
        }
    } else {
        serial_log("[Yasmin OS] ERRO: Sem resposta de framebuffer do Limine.\n");
    }

    hcf();
}

fn hcf() -> ! {
    loop {
        unsafe {
            asm!("cli; hlt", options(nomem, nostack));
        }
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    serial_log("[Yasmin OS] KERNEL PANIC!\n");
    hcf();
}
