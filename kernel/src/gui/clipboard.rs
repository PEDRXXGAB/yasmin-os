//! Area de Transferencia Global (Clipboard) do Yasmin OS v7.0
//! Compartilhada entre janelas nativas (Ctrl+C / Ctrl+V) e apps Ring 3 (syscalls 518/519).

use alloc::string::String;
use spin::Mutex;

static HISTORY: Mutex<alloc::vec::Vec<String>> = Mutex::new(alloc::vec::Vec::new());
pub fn set_text(text: &str) {
    let mut end = text.len().min(4096);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = &text[..end];
    let mut history = HISTORY.lock();
    history.retain(|item| item != text);
    history.insert(0, String::from(text));
    history.truncate(10);
}
pub fn history() -> alloc::vec::Vec<String> {
    HISTORY.lock().clone()
}
pub fn clear() {
    HISTORY.lock().clear();
}
pub fn get_text() -> String {
    HISTORY.lock().first().cloned().unwrap_or_default()
}
