use x86_64::instructions::port::Port;

pub const PIC1_OFFSET: u8 = 32;
pub const PIC2_OFFSET: u8 = 40;

#[inline]
unsafe fn io_wait() {
    let mut wait_port: Port<u8> = Port::new(0x80);
    unsafe { wait_port.write(0); }
}

pub fn init() {
    unsafe {
        let mut pic1_cmd: Port<u8> = Port::new(0x20);
        let mut pic1_data: Port<u8> = Port::new(0x21);
        let mut pic2_cmd: Port<u8> = Port::new(0xA0);
        let mut pic2_data: Port<u8> = Port::new(0xA1);

        // Inicia remapeamento do PIC 8259 (ICW1..ICW4)
        pic1_cmd.write(0x11); io_wait();
        pic2_cmd.write(0x11); io_wait();

        pic1_data.write(PIC1_OFFSET); io_wait();
        pic2_data.write(PIC2_OFFSET); io_wait();

        pic1_data.write(4); io_wait();
        pic2_data.write(2); io_wait();

        pic1_data.write(0x01); io_wait();
        pic2_data.write(0x01); io_wait();

        // Desmascara APENAS IRQ0 (Timer) e IRQ1 (Teclado PS/2)
        pic1_data.write(0b1111_1100);
        pic2_data.write(0b1111_1111);

        // Configura o Timer PIT (Canal 0) para 100 Hz (10ms por tick)
        let divisor: u16 = 11932;
        let mut pit_cmd: Port<u8> = Port::new(0x43);
        let mut pit_ch0: Port<u8> = Port::new(0x40);
        pit_cmd.write(0x36);
        pit_ch0.write((divisor & 0xFF) as u8);
        pit_ch0.write((divisor >> 8) as u8);

        // Limpa teclas antigas presas no buffer PS/2 do UEFI/Limine (essencial em notebooks reais!)
        let mut ps2_status: Port<u8> = Port::new(0x64);
        let mut ps2_data: Port<u8> = Port::new(0x60);
        for _ in 0..64 {
            if (ps2_status.read() & 0x01) != 0 {
                let _ = ps2_data.read();
            } else {
                break;
            }
        }
    }
}

pub fn end_of_interrupt(irq: u8) {
    unsafe {
        if irq >= 8 {
            let mut pic2_cmd: Port<u8> = Port::new(0xA0);
            pic2_cmd.write(0x20);
        }
        let mut pic1_cmd: Port<u8> = Port::new(0x20);
        pic1_cmd.write(0x20);
    }
}

pub fn reboot() -> ! {
    x86_64::instructions::interrupts::disable();
    unsafe {
        // 1. Tenta reset padrao via controlador PS/2 (0x64)
        let mut status: Port<u8> = Port::new(0x64);
        for _ in 0..10_000 {
            if (status.read() & 0x02) == 0 {
                break;
            }
        }
        status.write(0xFE);

        // 2. Fallback moderno para chipsets Intel PCH (porta PCI 0xCF9)
        let mut cf9: Port<u8> = Port::new(0xCF9);
        cf9.write(0x06);
    }
    loop {
        x86_64::instructions::hlt();
    }
}
