use x86_64::instructions::port::Port;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn cmos_read(reg: u8) -> u8 {
    unsafe {
        let mut idx: Port<u8> = Port::new(0x70);
        let mut data: Port<u8> = Port::new(0x71);
        idx.write(reg & 0x7F);
        data.read()
    }
}

fn update_in_progress() -> bool {
    (cmos_read(0x0A) & 0x80) != 0
}

fn bcd_to_bin(v: u8) -> u8 {
    (v & 0x0F) + ((v >> 4) * 10)
}

fn read_raw() -> (u8, u8, u8, u8, u8, u8, u8) {
    while update_in_progress() {
        core::hint::spin_loop();
    }
    let sec = cmos_read(0x00);
    let min = cmos_read(0x02);
    let hour = cmos_read(0x04);
    let day = cmos_read(0x07);
    let month = cmos_read(0x08);
    let year = cmos_read(0x09);
    let reg_b = cmos_read(0x0B);
    (sec, min, hour, day, month, year, reg_b)
}

/// Le data e hora reais do chip CMOS RTC da placa-mae (com dupla leitura anti-glitches)
pub fn read_datetime() -> DateTime {
    let mut a = read_raw();
    for _ in 0..8 {
        let b = read_raw();
        if a == b {
            break;
        }
        a = b;
    }

    let (mut sec, mut min, mut hour, mut day, mut month, mut year, reg_b) = a;
    let is_binary = (reg_b & 0x04) != 0;
    let is_24h = (reg_b & 0x02) != 0;
    let pm = (hour & 0x80) != 0;

    if !is_binary {
        sec = bcd_to_bin(sec);
        min = bcd_to_bin(min);
        hour = bcd_to_bin(hour & 0x7F);
        day = bcd_to_bin(day);
        month = bcd_to_bin(month);
        year = bcd_to_bin(year);
    } else {
        hour &= 0x7F;
    }

    if !is_24h && pm {
        hour = (hour % 12) + 12;
    } else if !is_24h && !pm && hour == 12 {
        hour = 0;
    }

    DateTime {
        year: 2000 + (year as u16),
        month: month.clamp(1, 12),
        day: day.clamp(1, 31),
        hour: hour % 24,
        minute: min % 60,
        second: sec % 60,
    }
}

pub fn month_short(month: u8) -> &'static str {
    match month {
        1 => "Jan", 2 => "Fev", 3 => "Mar", 4 => "Abr",
        5 => "Mai", 6 => "Jun", 7 => "Jul", 8 => "Ago",
        9 => "Set", 10 => "Out", 11 => "Nov", _ => "Dez",
    }
}

/// Algoritmo de Sakamoto para dia da semana exato em qualquer data do calendario gregoriano
pub fn weekday_pt(year: u16, month: u8, day: u8) -> &'static str {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year as i32;
    let m = (month as i32).clamp(1, 12);
    let d = day as i32;
    if m < 3 {
        y -= 1;
    }
    let idx = ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d) % 7) as usize;
    match idx {
        0 => "Domingo",
        1 => "Segunda",
        2 => "Terça-feira",
        3 => "Quarta-feira",
        4 => "Quinta-feira",
        5 => "Sexta-feira",
        _ => "Sábado",
    }
}
