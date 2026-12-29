//! Transactional FAT32 staging & rollback journal inspired by WinRust `install/journal.rs`.
//! Backups original file contents before applying mutations and rolls back cleanly on failure.

use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::fat32;
use crate::subsystems::audit;

struct StagedWrite {
    dir_path: String,
    filename: String,
    new_bytes: Vec<u8>,
    backup_bytes: Option<Vec<u8>>,
    applied: bool,
}

/// Multi-file atomic-style transaction over FAT32 with automatic rollback on partial failure.
pub struct FsTransaction {
    label: &'static str,
    ops: Vec<StagedWrite>,
}

impl FsTransaction {
    pub fn begin(label: &'static str) -> Self {
        Self { label, ops: Vec::new() }
    }

    /// Stages a file write, capturing any existing file bytes as a rollback backup.
    pub fn stage_write(&mut self, dir_path: &str, filename: &str, new_bytes: &[u8]) -> Result<(), &'static str> {
        let dir = fat32::directory(dir_path)?;
        let backup_bytes = fat32::find_entry(dir, filename)
            .and_then(|ent| fat32::read_complete(&ent, 2 * 1024 * 1024).ok());
        self.ops.push(StagedWrite {
            dir_path: String::from(dir_path),
            filename: String::from(filename),
            new_bytes: new_bytes.to_vec(),
            backup_bytes,
            applied: false,
        });
        Ok(())
    }

    /// Applies all staged writes; automatically rolls back previously applied files if any fails.
    pub fn commit(mut self) -> Result<usize, &'static str> {
        let mut applied_count = 0usize;
        for i in 0..self.ops.len() {
            let dir = match fat32::directory(&self.ops[i].dir_path) {
                Ok(d) => d,
                Err(e) => {
                    self.rollback();
                    return Err(e);
                }
            };
            if let Err(e) = fat32::save_file_exact(dir, &self.ops[i].filename, &self.ops[i].new_bytes) {
                self.rollback();
                return Err(e);
            }
            self.ops[i].applied = true;
            applied_count += 1;
        }
        audit::record("JOURNAL", crate::sched::current_pid(), self.label);
        Ok(applied_count)
    }

    /// Restores every already-applied file back to its pre-transaction backup.
    pub fn rollback(&mut self) {
        for op in self.ops.iter_mut().rev() {
            if !op.applied {
                continue;
            }
            if let Ok(dir) = fat32::directory(&op.dir_path) {
                if let Some(ref orig) = op.backup_bytes {
                    let _ = fat32::save_file_exact(dir, &op.filename, orig);
                } else {
                    let _ = fat32::remove(dir, &op.filename, false);
                }
            }
            op.applied = false;
        }
        audit::record("JOURNAL_RB", crate::sched::current_pid(), self.label);
    }
}

/// Convenience helper for single-file transactional save with automatic backup/rollback.
pub fn atomic_save_file(dir_path: &str, filename: &str, data: &[u8]) -> Result<(), &'static str> {
    let mut tx = FsTransaction::begin("ATOMIC_SAVE");
    tx.stage_write(dir_path, filename, data)?;
    tx.commit().map(|_| ())
}
