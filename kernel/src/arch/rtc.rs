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

unsafe fn cmos_read(reg: u8) -> u8 {
    let mut idx: Port<u8> = Port::new(0x70);
    let mut data: Port<u8> = Port::new(0x71);
    unsafe {
        idx.write(reg);
        data.read()
    }
}

fn bcd_to_bin(v: u8) -> u8 {
    ((v >> 4) * 10) + (v & 0x0F)
}

pub fn read_datetime() -> DateTime {
    unsafe {
        for _ in 0..10_000 {
            if (cmos_read(0x0A) & 0x80) == 0 {
                break;
            }
        }
        let mut sec = cmos_read(0x00);
        let mut min = cmos_read(0x02);
        let mut hour = cmos_read(0x04);
        let mut day = cmos_read(0x07);
        let mut month = cmos_read(0x08);
        let mut year = cmos_read(0x09);
        let reg_b = cmos_read(0x0B);

        if (reg_b & 0x04) == 0 {
            sec = bcd_to_bin(sec);
            min = bcd_to_bin(min);
            let pm = (hour & 0x80) != 0;
            hour = bcd_to_bin(hour & 0x7F);
            if (reg_b & 0x02) == 0 && pm {
                hour = (hour + 12) % 24;
            }
            day = bcd_to_bin(day);
            month = bcd_to_bin(month);
            year = bcd_to_bin(year);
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
}

pub fn month_name(m: u8) -> &'static str {
    match m {
        1 => "Janeiro", 2 => "Fevereiro", 3 => "Marco", 4 => "Abril",
        5 => "Maio", 6 => "Junho", 7 => "Julho", 8 => "Agosto",
        9 => "Setembro", 10 => "Outubro", 11 => "Novembro", _ => "Dezembro",
    }
}
