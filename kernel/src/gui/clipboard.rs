//! Area de Transferencia Global (Clipboard) do Yasmin OS v7.0
//! Compartilhada entre janelas nativas (Ctrl+C / Ctrl+V) e apps Ring 3 (syscalls 518/519).

use alloc::string::String;
use spin::Mutex;

static CLIPBOARD: Mutex<String> = Mutex::new(String::new());

pub fn set_text(s: &str) {
    let mut guard = CLIPBOARD.lock();
    guard.clear();
    let max_len = s.len().min(4096);
    guard.push_str(&s[..max_len]);
}

pub fn get_text() -> String {
    CLIPBOARD.lock().clone()
}
