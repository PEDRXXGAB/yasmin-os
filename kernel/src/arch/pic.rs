use x86_64::instructions::port::Port;

use crate::drivers::{keyboard, mouse};
use crate::serial_println;

#[inline]
unsafe fn io_wait() {
    let mut wait_port: Port<u8> = Port::new(0x80);
    unsafe { wait_port.write(0); }
}

fn ps2_wait_write() {
    let mut status: Port<u8> = Port::new(0x64);
    for _ in 0..100_000 {
        if unsafe { status.read() & 0x02 } == 0 {
            return;
        }
    }
}

fn ps2_wait_read() -> bool {
    let mut status: Port<u8> = Port::new(0x64);
    for _ in 0..100_000 {
        if unsafe { status.read() & 0x01 } != 0 {
            return true;
        }
    }
    false
}

unsafe fn ps2_mouse_write(byte: u8) -> u8 {
    let mut cmd: Port<u8> = Port::new(0x64);
    let mut data: Port<u8> = Port::new(0x60);
    ps2_wait_write();
    unsafe { cmd.write(0xD4); }
    ps2_wait_write();
    unsafe { data.write(byte); }
    if ps2_wait_read() {
        unsafe { data.read() }
    } else {
        0x00
    }
}

pub fn flush_ps2() {
    unsafe {
        let mut status: Port<u8> = Port::new(0x64);
        let mut data: Port<u8> = Port::new(0x60);
        for _ in 0..64 {
            if (status.read() & 0x01) != 0 {
                let _ = data.read();
            } else {
                break;
            }
        }
    }
}

/// Drena com seguranca qualquer byte pendente no i8042 (deve ser chamado com interrupcoes desabilitadas)
pub fn drain_pending_to_drivers() {
    let mut status_port: Port<u8> = Port::new(0x64);
    let mut data_port: Port<u8> = Port::new(0x60);
    for _ in 0..32 {
        let status = unsafe { status_port.read() };
        if (status & 0x01) == 0 {
            break;
        }
        let byte = unsafe { data_port.read() };
        if (status & 0x20) != 0 {
            mouse::handle_byte(byte);
        } else {
            keyboard::handle_scancode(byte);
        }
    }
}

pub fn disable_legacy_pic_and_init_ps2() {
    unsafe {
        let mut pic1_cmd: Port<u8> = Port::new(0x20);
        let mut pic1_data: Port<u8> = Port::new(0x21);
        let mut pic2_cmd: Port<u8> = Port::new(0xA0);
        let mut pic2_data: Port<u8> = Port::new(0xA1);

        pic1_cmd.write(0x11); io_wait();
        pic2_cmd.write(0x11); io_wait();
        pic1_data.write(32);  io_wait();
        pic2_data.write(40);  io_wait();
        pic1_data.write(4);   io_wait();
        pic2_data.write(2);   io_wait();
        pic1_data.write(0x01); io_wait();
        pic2_data.write(0x01); io_wait();

        pic1_data.write(0xFF);
        pic2_data.write(0xFF);

        let mut cmd: Port<u8> = Port::new(0x64);
        let mut data: Port<u8> = Port::new(0x60);

        // 1. Desliga as duas portas PS/2 durante a configuracao
        ps2_wait_write(); cmd.write(0xAD);
        ps2_wait_write(); cmd.write(0xA7);
        flush_ps2();

        // 2. Configura IRQ1 + IRQ12 + Set-1 Translation e habilita clocks
        ps2_wait_write(); cmd.write(0x20);
        let mut cfg = if ps2_wait_read() { data.read() } else { 0x47 };
        cfg |= 0x01 | 0x02 | 0x40;
        cfg &= !(0x10 | 0x20);

        ps2_wait_write(); cmd.write(0x60);
        ps2_wait_write(); data.write(cfg);

        // 3. Religa Porta 1 (Teclado) e Porta 2 (Mouse)
        ps2_wait_write(); cmd.write(0xAE);
        ps2_wait_write(); cmd.write(0xA8);

        // 4. Ativa Teclado
        ps2_wait_write(); data.write(0xF4);
        let kbd_ack = if ps2_wait_read() { data.read() } else { 0x00 };

        // 5. Configura e ativa Mouse PS/2 + sequencia ImPS/2 para Scroll Wheel (4 bytes)
        let m_f6 = ps2_mouse_write(0xF6);
        let _ = ps2_mouse_write(0xF3); let _ = ps2_mouse_write(200);
        let _ = ps2_mouse_write(0xF3); let _ = ps2_mouse_write(100);
        let _ = ps2_mouse_write(0xF3); let _ = ps2_mouse_write(80);
        let _ = ps2_mouse_write(0xF2);
        let mouse_id = if ps2_wait_read() { data.read() } else { 0 };
        if mouse_id == 3 {
            crate::drivers::mouse::set_wheel_enabled(true);
        }
        let m_f4 = ps2_mouse_write(0xF4);
        flush_ps2();

        serial_println!(
            "[PS2] cfg={:#x} | kbd_ack={:#x} | mouse_f6={:#x} | mouse_f4={:#x} | wheel={}",
            cfg, kbd_ack, m_f6, m_f4, mouse_id == 3
        );
    }
}

pub fn reboot() -> ! {
    x86_64::instructions::interrupts::disable();
    unsafe {
        let mut status: Port<u8> = Port::new(0x64);
        for _ in 0..10_000 {
            if (status.read() & 0x02) == 0 { break; }
        }
        status.write(0xFE);

        let mut cf9: Port<u8> = Port::new(0xCF9);
        cf9.write(0x06);
    }
    loop {
        x86_64::instructions::hlt();
    }
}

/// Desligamento real ACPI S5 (QEMU q35/i440fx, Bochs, VirtualBox e PM1a padrao)
pub fn poweroff() -> ! {
    x86_64::instructions::interrupts::disable();
    serial_println!("[ACPI] Desligando sistema (estado S5)...");
    unsafe {
        let mut p604: Port<u16> = Port::new(0x0604);
        p604.write(0x2000);
        let mut pb004: Port<u16> = Port::new(0xB004);
        pb004.write(0x2000);
        let mut p4004: Port<u16> = Port::new(0x4004);
        p4004.write(0x3400);
    }
    loop {
        x86_64::instructions::hlt();
    }
}
