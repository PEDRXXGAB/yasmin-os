//! Cursor shape manager for Aero, Aurora, and Hyper compositors.

use core::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CursorKind {
    Arrow = 0,
    IBeam = 1,
    ResizeNS = 2,
    ResizeEW = 3,
    ResizeNWSE = 4,
    ResizeNESW = 5,
    Crosshair = 6,
    Wait = 7,
    Hand = 8,
}

impl CursorKind {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::IBeam,
            2 => Self::ResizeNS,
            3 => Self::ResizeEW,
            4 => Self::ResizeNWSE,
            5 => Self::ResizeNESW,
            6 => Self::Crosshair,
            7 => Self::Wait,
            8 => Self::Hand,
            _ => Self::Arrow,
        }
    }
}

static CURRENT_CURSOR: AtomicU8 = AtomicU8::new(0);

#[allow(dead_code)]
pub fn set_cursor(kind: CursorKind) {
    CURRENT_CURSOR.store(kind as u8, Ordering::Release);
}

#[allow(dead_code)]
pub fn current_cursor() -> CursorKind {
    CursorKind::from_u8(CURRENT_CURSOR.load(Ordering::Acquire))
}

/// Returns the animated spinner frame index (0..8) for `CursorKind::Wait`.
#[allow(dead_code)]
pub fn wait_spinner_frame(ticks_100hz: u64) -> u8 {
    ((ticks_100hz / 8) % 8) as u8
}

/// Maps resize edge codes (`1=N/S, 2=E/W, 3=NW/SE, 4=NE/SW`) to their corresponding cursor shape.
#[allow(dead_code)]
pub fn cursor_for_resize_edge(edge_code: u8) -> CursorKind {
    match edge_code {
        1 => CursorKind::ResizeNS,
        2 => CursorKind::ResizeEW,
        3 => CursorKind::ResizeNWSE,
        4 => CursorKind::ResizeNESW,
        _ => CursorKind::Arrow,
    }
}
