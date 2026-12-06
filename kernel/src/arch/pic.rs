use x86_64::instructions::port::Port;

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

/// Remapeia e mascara totalmente o PIC 8259 antigo (agora usamos APIC/IOAPIC)
/// e inicializa o controlador PS/2 (i8042) para o teclado.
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

        // Mascara 100% do PIC 8259 legado
        pic1_data.write(0xFF);
        pic2_data.write(0xFF);

        // Inicializa o controlador PS/2 (teclado na porta 1)
        let mut cmd: Port<u8> = Port::new(0x64);
        let mut data: Port<u8> = Port::new(0x60);
        let mut status: Port<u8> = Port::new(0x64);

        for _ in 0..64 {
            if (status.read() & 0x01) != 0 { let _ = data.read(); } else { break; }
        }

        ps2_wait_write();
        cmd.write(0xAE);

        ps2_wait_write();
        cmd.write(0x20);
        let mut cfg = if ps2_wait_read() { data.read() } else { 0x45 };
        cfg |= 0x01 | 0x40;
        cfg &= !0x10;

        ps2_wait_write();
        cmd.write(0x60);
        ps2_wait_write();
        data.write(cfg);

        ps2_wait_write();
        data.write(0xF4);
        if ps2_wait_read() { let _ = data.read(); }

        for _ in 0..16 {
            if (status.read() & 0x01) != 0 { let _ = data.read(); } else { break; }
        }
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
