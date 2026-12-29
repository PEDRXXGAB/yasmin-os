use core::sync::atomic::{AtomicI16, Ordering};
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

static OFFSET_MINUTES: AtomicI16 = AtomicI16::new(0);

pub fn set_offset_minutes(minutes: i16) {
    OFFSET_MINUTES.store(minutes.clamp(-14 * 60, 14 * 60), Ordering::Relaxed);
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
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
    // Bound CMOS UIP spin so modern UEFI PCs without legacy RTC never hang at boot.
    for _ in 0..10_000 {
        if !update_in_progress() {
            break;
        }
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
fn read_utc() -> DateTime {
    let mut a = read_raw();
    for _ in 0..8 {
        let b = read_raw();
        if a == b {
            break;
        }
        a = b;
    }

    let (mut sec, mut min, mut hour, mut day, mut month, mut year, reg_b) = a;
    if reg_b == 0xFF && year == 0xFF {
        return DateTime { year: 2026, month: 1, day: 1, hour: 0, minute: 0, second: 0 };
    }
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

    let mut date = DateTime {
        year: 2000 + (year as u16),
        month: month.clamp(1, 12),
        day: day.clamp(1, 31),
        hour: hour % 24,
        minute: min % 60,
        second: sec % 60,
    };
    date.day = date.day.min(days_in_month(date.year, date.month));
    date
}

// The virtual RTC runs in UTC. Keep local display offsets out of Linux wall time.
pub fn unix_seconds(ticks: u64) -> u64 {
    static BOOT_EPOCH: spin::Once<u64> = spin::Once::new();
    let epoch = BOOT_EPOCH.call_once(|| {
        let date = read_utc();
        let mut days = u64::from(date.day - 1);
        for year in 1970..date.year {
            days += 337 + u64::from(days_in_month(year, 2));
        }
        for month in 1..date.month {
            days += u64::from(days_in_month(date.year, month));
        }
        let seconds = days * 86400 + u64::from(date.hour) * 3600
            + u64::from(date.minute) * 60 + u64::from(date.second);
        seconds.saturating_sub(ticks / 100)
    });
    *epoch + ticks / 100
}

pub fn read_datetime() -> DateTime {
    let mut date = read_utc();
    let minute = i16::from(date.hour) * 60 + i16::from(date.minute) + OFFSET_MINUTES.load(Ordering::Relaxed);
    let day_delta = minute.div_euclid(1440);
    let local = minute.rem_euclid(1440);
    date.hour = (local / 60) as u8;
    date.minute = (local % 60) as u8;
    if day_delta < 0 {
        if date.day == 1 {
            if date.month == 1 {
                date.year -= 1;
                date.month = 12;
            } else {
                date.month -= 1;
            }
            date.day = days_in_month(date.year,date.month);
        } else {
            date.day -= 1;
        }
    } else if day_delta > 0 {
        if date.day == days_in_month(date.year,date.month) {
            date.day = 1;
            if date.month == 12 {
                date.year += 1;
                date.month = 1;
            } else {
                date.month += 1;
            }
        } else {
            date.day += 1;
        }
    }
    date
}

pub fn month_short(month: u8) -> &'static str {
    match month {
        1 => "Jan", 2 => "Fev", 3 => "Mar", 4 => "Abr",
        5 => "Mai", 6 => "Jun", 7 => "Jul", 8 => "Ago",
        9 => "Set", 10 => "Out", 11 => "Nov", _ => "Dez",
    }
}

/// Converts Unix epoch seconds (e.g. from SNTP/NTP UDP 123) into a UTC `DateTime`.
#[allow(dead_code)]
pub fn datetime_from_unix_secs(unix_secs: u64) -> DateTime {
    let secs_in_day = unix_secs % 86_400;
    let mut days = unix_secs / 86_400;
    let hour = (secs_in_day / 3_600) as u8;
    let minute = ((secs_in_day % 3_600) / 60) as u8;
    let second = (secs_in_day % 60) as u8;

    let mut year: u16 = 1970;
    loop {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let ydays = if leap { 366 } else { 365 };
        if days >= ydays {
            days -= ydays;
            year += 1;
        } else {
            break;
        }
    }
    let mut month: u8 = 1;
    loop {
        let md = days_in_month(year, month) as u64;
        if days >= md {
            days -= md;
            month += 1;
        } else {
            break;
        }
    }
    DateTime {
        year,
        month,
        day: (days + 1) as u8,
        hour,
        minute,
        second,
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
