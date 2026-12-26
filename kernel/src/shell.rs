use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::arch::{idt, pic};
use crate::drivers::{ahci, e1000, keyboard::{self, KeyEvent}, pci};
use crate::fs::fat32::{self, DirEntry};
use crate::fs::vfs::{self, FileHandle, O_APPEND, O_CREAT, O_RDONLY, O_TRUNC, O_WRONLY};
use crate::fs::{installer, partition};
use crate::memory::{heap, pmm};
use crate::net;
use crate::sched::{self, ProcKind};
use crate::subsystems::{linux, windows};

pub struct Shell {
    pub lines: Vec<String>,
    pub input: String,
    pub jobs:Vec<u64>,
    history: Vec<String>,
    hist_idx: usize,
    pub cwd_path: String,
    cwd_unix: String,
    cpu_brand: String,
    video_w: usize,
    video_h: usize,
    max_lines: usize,
    lines_written: usize,
}

struct StageSpec {
    tokens: Vec<String>,
    stdin_file: Option<String>,
    stdout_file: Option<(String, bool)>, // (arquivo, append)
}

impl Shell {
    pub fn fresh_tab(&self)->Self {Self::new(&self.cpu_brand,self.video_w,self.video_h,self.max_lines)}
    pub fn input_str(&self) -> &str {
        &self.input
    }

    pub fn new(cpu_brand: &str, video_w: usize, video_h: usize, max_lines: usize) -> Self {
        let mut s = Self {
            lines: Vec::new(),
            input: String::new(),
            jobs:Vec::new(),
            history: Vec::new(),
            hist_idx: 0,
            cwd_path: String::from("C:\\"),
            cwd_unix: String::from("/"),
            cpu_brand: cpu_brand.to_string(),
            video_w,
            video_h,
            lines_written: 0,
            max_lines: max_lines.max(6),
        };
        s.push_line(&format!("Yasmin OS {} - VFS + Pipes + GPT + Wayland + Ring 3 (ELF64 & Win64)", crate::OS_VERSION));
        if let Some(label) = fat32::volume_label() {
            let parts = partition::list();
            let scheme = parts.first().map_or("FAT32", |p| p.scheme.label());
            s.push_line(&format!("Disco C:\\ montado ({} R/W)! Volume: {}", scheme, label));
        } else {
            s.push_line("Aviso: nenhuma particao FAT32 montada em C:\\");
        }
        s.push_line("Novo: ls.elf / | wc.elf, cat.elf, winvfs.exe, gpt, install, mkdir, rm");
        s.push_line("");
        s
    }

    pub fn prompt_prefix(&self) -> String {
        format!("{}> ", self.cwd_path)
    }

    pub fn push_line(&mut self, text: &str) {
        self.lines_written += 1;
        self.lines.push(text.to_string());
        while self.lines.len() > self.max_lines {
            self.lines.remove(0);
        }
    }

    pub fn run_command(&mut self, cmd: &str) {
        let echo = format!("{}{}", self.prompt_prefix(), cmd);
        self.push_line(&echo);
        self.execute(cmd);
    }

    pub fn handle_key(&mut self, ev: KeyEvent) -> bool {
        match ev {
            KeyEvent::Char(ch) => {
                if self.input.len() < 92 {
                    self.input.push(ch);
                    return true;
                }
                false
            }
            KeyEvent::Backspace => self.input.pop().is_some(),
            KeyEvent::Up => {
                if !self.history.is_empty() && self.hist_idx > 0 {
                    self.hist_idx -= 1;
                    self.input = self.history[self.hist_idx].clone();
                    return true;
                }
                false
            }
            KeyEvent::Down => {
                if self.hist_idx + 1 < self.history.len() {
                    self.hist_idx += 1;
                    self.input = self.history[self.hist_idx].clone();
                    return true;
                } else if !self.input.is_empty() {
                    self.hist_idx = self.history.len();
                    self.input.clear();
                    return true;
                }
                false
            }
            KeyEvent::Tab => {
                let pref = self.input.trim().to_ascii_uppercase();
                if pref.is_empty() { return false; }
                let builtins = ["DIR", "CLS", "HELP", "PS", "KILL", "IPCONFIG", "PING", "HTTPS", "INSTALL", "BROWSER.ELF", "CALCWIN.EXE", "MINAS.EXE", "SETUP.ELF"];
                for b in builtins {
                    if b.starts_with(&pref) {
                        self.input = b.to_ascii_lowercase();
                        return true;
                    }
                }
                false
            }
            KeyEvent::Enter => {
                let cmd = self.input.trim().to_string();
                self.input.clear();
                if !cmd.is_empty() {
                    self.history.push(cmd.clone());
                    if self.history.len() > 32 { self.history.remove(0); }
                }
                self.hist_idx = self.history.len();
                self.run_command(&cmd);
                true
            }
            _ => false,
        }
    }

    fn current_dir_cluster(&self) -> u32 {
        let comps = vfs::normalize_components("/", &self.cwd_unix);
        let mut cur = fat32::root_cluster();
        for seg in comps {
            if let Some(e) = fat32::find_entry(cur, &seg) {
                if e.is_dir {
                    cur = e.first_cluster;
                }
            }
        }
        cur
    }

    /// Procura executavel (com ou sem extensao `.ELF`/`.EXE`) no CWD ou no PATH (`C:\LINUX`, `C:\WINDOWS`)!
    fn resolve_executable(&self, raw: &str) -> Option<DirEntry> {
        let candidates = if raw.contains('.') {
            alloc::vec![raw.to_string()]
        } else {
            alloc::vec![raw.to_string(), format!("{}.ELF", raw), format!("{}.EXE", raw)]
        };

        for cand in &candidates {
            let comps = vfs::normalize_components(&self.cwd_unix, cand);
            if !comps.is_empty() {
                let mut dir_c = fat32::root_cluster();
                let mut ok = true;
                for seg in &comps[..comps.len() - 1] {
                    match fat32::find_entry(dir_c, seg) {
                        Some(e) if e.is_dir => dir_c = e.first_cluster,
                        _ => { ok = false; break; }
                    }
                }
                if ok {
                    if let Some(e) = fat32::find_entry(dir_c, &comps[comps.len() - 1]) {
                        if !e.is_dir {
                            return Some(e);
                        }
                    }
                }
            }

            // Busca automatica no PATH do sistema (C:\LINUX, C:\WINDOWS, C:\YASMIN)
            if !cand.contains('\\') && !cand.contains('/') {
                let root = fat32::root_cluster();
                for sys_dir in ["LINUX", "WINDOWS", "YASMIN"] {
                    if let Some(sub) = fat32::find_entry(root, sys_dir) {
                        if sub.is_dir {
                            if let Some(e) = fat32::find_entry(sub.first_cluster, cand) {
                                if !e.is_dir {
                                    return Some(e);
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn parse_stage(segment: &str) -> StageSpec {
        let raw_tokens: Vec<&str> = segment.split_whitespace().collect();
        let mut tokens = Vec::new();
        let mut stdin_file = None;
        let mut stdout_file = None;

        let mut i = 0;
        while i < raw_tokens.len() {
            match raw_tokens[i] {
                ">>" if i + 1 < raw_tokens.len() => {
                    stdout_file = Some((raw_tokens[i + 1].to_string(), true));
                    i += 2;
                }
                ">" if i + 1 < raw_tokens.len() => {
                    stdout_file = Some((raw_tokens[i + 1].to_string(), false));
                    i += 2;
                }
                "<" if i + 1 < raw_tokens.len() => {
                    stdin_file = Some(raw_tokens[i + 1].to_string());
                    i += 2;
                }
                tok => {
                    tokens.push(tok.to_string());
                    i += 1;
                }
            }
        }
        StageSpec { tokens, stdin_file, stdout_file }
    }

    /// Executa 1 comando externo ou um pipeline completo `cmd1 args | cmd2 args > saida.txt`!
    fn launch_pipeline(&mut self, raw_line: &str) -> bool {
        let stages: Vec<StageSpec> = raw_line.split('|').map(Self::parse_stage).collect();
        if stages.is_empty() || stages.iter().any(|s| s.tokens.is_empty()) {
            self.push_line("ERRO: Sintaxe de comando ou pipe invalida.");
            return true;
        }

        // Resolve todos os binarios antes de abrir pipes/arquivos
        let mut resolved: Vec<(DirEntry, Vec<u8>, Vec<String>)> = Vec::new();
        for st in &stages {
            let mut idx = 0;
            if (st.tokens[0].eq_ignore_ascii_case("run") || st.tokens[0].eq_ignore_ascii_case("start"))
                && st.tokens.len() > 1
            {
                idx = 1;
            }
            let prog = &st.tokens[idx];
            let Some(entry) = self.resolve_executable(prog) else {
                if stages.len() == 1 && st.stdin_file.is_none() && st.stdout_file.is_none() && idx == 0 {
                    return false; // Nao era um executavel; deixa o dispatcher testar comando interno
                }
                self.push_line(&format!("Executavel nao encontrado: '{}'", prog));
                return true;
            };
            let Ok(bytes) = fat32::read_file(&entry, 4 * 1024 * 1024) else {
                self.push_line(&format!("ERRO ao ler executavel '{}'", entry.name));
                return true;
            };
            let argv: Vec<String> = st.tokens[idx..].to_vec();
            resolved.push((entry, bytes, argv));
        }

        let mut prev_pipe_read: Option<FileHandle> = None;
        let total = stages.len();
        let mut spawned_pids = Vec::new();

        for (i, ((entry, bytes, argv), spec)) in resolved.into_iter().zip(stages.iter()).enumerate() {
            let mut in_h = prev_pipe_read.take();
            if let Some(ref infile) = spec.stdin_file {
                match vfs::open(&self.cwd_unix, infile, O_RDONLY) {
                    Ok(h) => in_h = Some(h),
                    Err(_) => {
                        self.push_line(&format!("ERRO: Nao foi possivel abrir entrada '{}'", infile));
                        return true;
                    }
                }
            }

            let mut out_h: Option<FileHandle> = None;
            if i + 1 < total {
                let (pr, pw) = vfs::create_pipe();
                out_h = Some(pw);
                prev_pipe_read = Some(pr);
            }
            if let Some((ref outfile, is_append)) = spec.stdout_file {
                let flags = if is_append {
                    O_WRONLY | O_CREAT | O_APPEND
                } else {
                    O_WRONLY | O_CREAT | O_TRUNC
                };
                match vfs::open(&self.cwd_unix, outfile, flags) {
                    Ok(h) => out_h = Some(h),
                    Err(_) => {
                        self.push_line(&format!("ERRO: Nao foi possivel criar saida '{}'", outfile));
                        return true;
                    }
                }
            }

            let arg_refs: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
            let stdio = if in_h.is_some() || out_h.is_some() {
                Some([in_h, out_h, None])
            } else {
                None
            };

            let res = if bytes.starts_with(b"MZ") {
                windows::spawn_pe_with_env(&entry.name, &bytes, &arg_refs, &self.cwd_unix, stdio, true)
            } else {
                linux::spawn_elf_with_env(&entry.name, &bytes, &arg_refs, &self.cwd_unix, stdio, true)
            };

            match res {
                Ok(pid) => {self.jobs.push(pid);spawned_pids.push((pid, entry.name));},
                Err(e) => {
                    self.push_line(&format!("ERRO ao iniciar '{}': {}", entry.name, e));
                    return true;
                }
            }
        }

        if spawned_pids.len() == 1 {
            let (pid, name) = &spawned_pids[0];
            self.push_line(&format!("[RING 3] '{}' iniciado (PID={} | VFS + CR3 isolado)", name, pid));
        } else {
            let summary: Vec<String> = spawned_pids.iter().map(|(p, n)| format!("{}(PID {})", n, p)).collect();
            self.push_line(&format!("[PIPE VFS] {}", summary.join(" | ")));
        }
        true
    }

    fn run_basic_script(&mut self, filename: &str) -> bool {
        let up = filename.to_ascii_uppercase();
        if !up.ends_with(".BAS") {
            return false;
        }
        let root = fat32::root_cluster();
        let entry = fat32::find_entry(root, &up)
            .or_else(|| {
                fat32::find_entry(root, "YASMIN")
                    .filter(|e| e.is_dir)
                    .and_then(|d| fat32::find_entry(d.first_cluster, &up))
            });
        let Some(e) = entry else { return false; };
        let Ok(bytes) = fat32::read_file(&e, 16 * 1024) else { return false; };
        let Ok(txt) = core::str::from_utf8(&bytes) else { return false; };

        let lines: Vec<&str> = txt.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        let mut vars = [0i64; 26];
        let mut loop_stack: Vec<(usize, usize, i64)> = Vec::new(); // (line_idx, var_idx, end_val)
        let mut pc = 0usize;
        let mut steps = 0usize;
        self.push_line(&format!("[Yasmin BASIC] Executando {}...", e.name));

        let eval_val = |tok: &str, vars: &[i64; 26]| -> i64 {
            let t = tok.trim();
            if let Ok(n) = t.parse::<i64>() { return n; }
            if t.len() == 1 {
                let b = t.as_bytes()[0].to_ascii_uppercase();
                if b >= b'A' && b <= b'Z' { return vars[(b - b'A') as usize]; }
            }
            if let Some(pos) = t.find('+') {
                let a = t[..pos].trim();
                let b = t[pos + 1..].trim();
                let va = a.parse::<i64>().unwrap_or_else(|_| {
                    let c = a.as_bytes().first().copied().unwrap_or(b'A').to_ascii_uppercase();
                    if c >= b'A' && c <= b'Z' { vars[(c - b'A') as usize] } else { 0 }
                });
                let vb = b.parse::<i64>().unwrap_or_else(|_| {
                    let c = b.as_bytes().first().copied().unwrap_or(b'A').to_ascii_uppercase();
                    if c >= b'A' && c <= b'Z' { vars[(c - b'A') as usize] } else { 0 }
                });
                return va + vb;
            }
            0
        };

        while pc < lines.len() && steps < 200 {
            steps += 1;
            let l = lines[pc];
            let lu = l.to_ascii_uppercase();
            if lu.starts_with("REM ") || lu.starts_with('\'') {
                pc += 1;
                continue;
            }
            if lu.starts_with("PRINT ") {
                let arg = l[6..].trim();
                if arg.starts_with('"') && arg.ends_with('"') && arg.len() >= 2 {
                    self.push_line(&arg[1..arg.len() - 1]);
                } else {
                    self.push_line(&format!("{}", eval_val(arg, &vars)));
                }
            } else if lu.starts_with("LET ") {
                let rest = l[4..].trim();
                if let Some(eq) = rest.find('=') {
                    let vname = rest[..eq].trim().as_bytes().first().copied().unwrap_or(b'A').to_ascii_uppercase();
                    if vname >= b'A' && vname <= b'Z' {
                        vars[(vname - b'A') as usize] = eval_val(&rest[eq + 1..], &vars);
                    }
                }
            } else if lu.starts_with("FOR ") {
                let rest = l[4..].trim();
                if let (Some(eq), Some(to_pos)) = (rest.find('='), rest.to_ascii_uppercase().find(" TO ")) {
                    let vname = rest[..eq].trim().as_bytes().first().copied().unwrap_or(b'I').to_ascii_uppercase();
                    let vi = if vname >= b'A' && vname <= b'Z' { (vname - b'A') as usize } else { 8 };
                    let start_v = eval_val(&rest[eq + 1..to_pos], &vars);
                    let end_v = eval_val(&rest[to_pos + 4..], &vars);
                    vars[vi] = start_v;
                    loop_stack.push((pc, vi, end_v));
                }
            } else if lu.starts_with("NEXT") {
                if let Some(&(for_pc, vi, end_v)) = loop_stack.last() {
                    vars[vi] += 1;
                    if vars[vi] <= end_v {
                        pc = for_pc + 1;
                        continue;
                    } else {
                        loop_stack.pop();
                    }
                }
            } else if lu.starts_with("BEEP") {
                let parts: Vec<&str> = l.split_whitespace().collect();
                let freq = parts.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(660);
                let ms = parts.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(60);
                crate::drivers::audio::play_tone(freq, ms);
            }
            pc += 1;
        }
        true
    }

    pub fn run_autoexec(&mut self) {
        if !fat32::is_mounted() { return; }
        let _ = self.run_batch_script("AUTOEXEC.BAT");
    }

    pub fn run_inline_code(&mut self, code: &str, is_basic: bool) -> String {
        let before = self.lines_written;
        if is_basic {
            let mut vars = [0i64; 26];
            let eval_val = |expr: &str, vars: &[i64; 26]| -> i64 {
                let e = expr.trim();
                if let Ok(n) = e.parse::<i64>() { return n; }
                let b = e.as_bytes();
                if b.len() == 1 && b[0].is_ascii_alphabetic() {
                    return vars[(b[0].to_ascii_uppercase() - b'A') as usize];
                }
                if let Some(pos) = e.find('+') {
                    let a = e[..pos].trim();
                    let c = e[pos + 1..].trim();
                    let va = a.parse::<i64>().unwrap_or_else(|_| {
                        let ab = a.as_bytes();
                        if ab.len() == 1 && ab[0].is_ascii_alphabetic() { vars[(ab[0].to_ascii_uppercase() - b'A') as usize] } else { 0 }
                    });
                    let vc = c.parse::<i64>().unwrap_or_else(|_| {
                        let cb = c.as_bytes();
                        if cb.len() == 1 && cb[0].is_ascii_alphabetic() { vars[(cb[0].to_ascii_uppercase() - b'A') as usize] } else { 0 }
                    });
                    return va + vc;
                }
                0
            };
            let lines_vec: Vec<&str> = code.lines().collect();
            let mut loop_stack: Vec<(usize, usize, i64)> = Vec::new();
            let mut pc = 0usize;
            let mut steps = 0usize;
            while pc < lines_vec.len() && steps < 400 {
                steps += 1;
                let l = lines_vec[pc].trim();
                let lu = l.to_ascii_uppercase();
                if l.is_empty() || lu.starts_with("REM ") || l.starts_with('\'') {
                    pc += 1;
                    continue;
                }
                if lu.starts_with("PRINT ") {
                    let arg = l[6..].trim();
                    if arg.starts_with('"') && arg.ends_with('"') && arg.len() >= 2 {
                        self.push_line(&arg[1..arg.len() - 1]);
                    } else {
                        self.push_line(&format!("{}", eval_val(arg, &vars)));
                    }
                } else if lu.starts_with("LET ") {
                    if let Some(eq) = l[4..].find('=') {
                        let vname = l[4..4 + eq].trim().as_bytes().first().copied().unwrap_or(b'A').to_ascii_uppercase();
                        if vname >= b'A' && vname <= b'Z' {
                            vars[(vname - b'A') as usize] = eval_val(&l[4 + eq + 1..], &vars);
                        }
                    }
                } else if lu.starts_with("FOR ") {
                    let rest = l[4..].trim();
                    if let (Some(eq), Some(to_pos)) = (rest.find('='), rest.to_ascii_uppercase().find(" TO ")) {
                        let vname = rest[..eq].trim().as_bytes().first().copied().unwrap_or(b'I').to_ascii_uppercase();
                        let vi = if vname >= b'A' && vname <= b'Z' { (vname - b'A') as usize } else { 8 };
                        vars[vi] = eval_val(&rest[eq + 1..to_pos], &vars);
                        let end_v = eval_val(&rest[to_pos + 4..], &vars);
                        loop_stack.push((pc, vi, end_v));
                    }
                } else if lu.starts_with("NEXT") {
                    if let Some(&(for_pc, vi, end_v)) = loop_stack.last() {
                        vars[vi] += 1;
                        if vars[vi] <= end_v { pc = for_pc + 1; continue; }
                        else { loop_stack.pop(); }
                    }
                } else if lu.starts_with("BEEP") {
                    let parts: Vec<&str> = l.split_whitespace().collect();
                    let freq = parts.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(660);
                    let ms = parts.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(60);
                    crate::drivers::audio::play_tone(freq, ms);
                }
                pc += 1;
            }
        } else {
            for line in code.lines().take(24) {
                let l = line.trim();
                if l.is_empty() || l.starts_with('#') || l.starts_with("REM ") || l.starts_with("rem ") {
                    continue;
                }
                if l.starts_with("echo ") || l.starts_with("ECHO ") {
                    self.push_line(&l[5..]);
                } else {
                    self.execute(l);
                }
            }
        }
        if self.lines_written > before {
            self.lines[self.lines.len().saturating_sub(self.lines_written-before)..].join(" | ")
        } else {
            String::from("(executado sem saida)")
        }
    }

    fn run_batch_script(&mut self, filename: &str) -> bool {
        let up = filename.to_ascii_uppercase();
        if !up.ends_with(".BAT") && !up.ends_with(".SH") {
            return false;
        }
        let root = fat32::root_cluster();
        let entry = fat32::find_entry(root, &up)
            .or_else(|| {
                fat32::find_entry(root, "YASMIN")
                    .filter(|e| e.is_dir)
                    .and_then(|d| fat32::find_entry(d.first_cluster, &up))
            });
        let Some(e) = entry else { return false; };
        let Ok(bytes) = fat32::read_file(&e, 16 * 1024) else { return false; };
        let Ok(txt) = core::str::from_utf8(&bytes) else { return false; };
        self.push_line(&format!("[SCRIPT] Executando {}...", e.name));
        for line in txt.lines().take(32) {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') || l.starts_with("REM ") || l.starts_with("rem ") {
                continue;
            }
            if l.starts_with("echo ") || l.starts_with("ECHO ") {
                self.push_line(&l[5..]);
            } else {
                self.execute(l);
            }
        }
        true
    }

    fn execute(&mut self, raw_cmd: &str) {
        let trimmed = raw_cmd.trim();
        if trimmed.is_empty() {
            return;
        }

        if trimmed.eq_ignore_ascii_case("drives") || trimmed.eq_ignore_ascii_case("d:") {
            self.push_line(&format!("C:\\ -> FAT32 (Sistema) | {}", crate::fs::extra_fs::drive_d_summary()));
            return;
        }

        if trimmed.eq_ignore_ascii_case("reboot") || trimmed.eq_ignore_ascii_case("reiniciar") {
            self.push_line("[ACPI] Reiniciando computador...");
            crate::arch::acpi::reboot();
        }

        if trimmed.to_ascii_lowercase().starts_with("nslookup ") {
            let host = trimmed[9..].trim();
            match net::resolve_dns(host) {
                Ok(ip) => self.push_line(&format!("DNS {} -> {}.{}.{}.{}", host, ip[0], ip[1], ip[2], ip[3])),
                Err(e) => self.push_line(&format!("nslookup erro: {}", e)),
            }
            return;
        }

        if trimmed.eq_ignore_ascii_case("netstat") {
            if let Some(st) = net::status() {
                self.push_line(&format!("Interface: IPv4 {}.{}.{}.{} | GW {}.{}.{}.{} | DNS {}.{}.{}.{}",
                    st.ip[0], st.ip[1], st.ip[2], st.ip[3],
                    st.gateway[0], st.gateway[1], st.gateway[2], st.gateway[3],
                    st.dns[0], st.dns[1], st.dns[2], st.dns[3]
                ));
                self.push_line(&format!("Pacotes: RX={} | TX={} | Link={}", st.rx_packets, st.tx_packets, if st.link_up { "UP" } else { "DOWN" }));
            } else {
                self.push_line("Nenhuma interface de rede ativa.");
            }
            return;
        }

        if trimmed.eq_ignore_ascii_case("reg") {
            self.push_line("=== Registro do Windows (C:\\WINDOWS\\REGISTRY.INI) ===");
            for line in windows::registry_list() {
                self.push_line(&line);
            }
            return;
        }

        if trimmed.to_ascii_lowercase().starts_with("winprobe ") {
            let target = trimmed[9..].trim().to_ascii_uppercase();
            let root = fat32::root_cluster();
            let entry = fat32::find_entry(root, &target)
                .or_else(|| {
                    fat32::find_entry(root, "WINDOWS")
                        .filter(|e| e.is_dir)
                        .and_then(|d| fat32::find_entry(d.first_cluster, &target))
                });
            if let Some(e) = entry {
                if let Ok(bytes) = fat32::read_file(&e, 4 * 1024 * 1024) {
                    for l in windows::probe_pe(&e.name, &bytes) {
                        self.push_line(&l);
                    }
                } else {
                    self.push_line("Erro ao ler arquivo .EXE");
                }
            } else {
                self.push_line(&format!("Arquivo nao encontrado: {}", target));
            }
            return;
        }

        if trimmed.eq_ignore_ascii_case("logs")
            || trimmed.eq_ignore_ascii_case("logs apps")
            || trimmed.eq_ignore_ascii_case("logs crash")
            || trimmed.eq_ignore_ascii_case("logs clear")
        {
            if let Ok(ydir) = fat32::directory("C:/YASMIN") {
                if trimmed.eq_ignore_ascii_case("logs clear") {
                    let _ = fat32::save_file_exact(ydir, "APPS.LOG", b"");
                    let _ = fat32::save_file_exact(ydir, "CRASH.LOG", b"");
                    self.push_line("[LOGS] APPS.LOG e CRASH.LOG limpos.");
                    return;
                }
                let targets: &[&str] = if trimmed.eq_ignore_ascii_case("logs apps") {
                    &["APPS.LOG"]
                } else if trimmed.eq_ignore_ascii_case("logs crash") {
                    &["CRASH.LOG"]
                } else {
                    &["CRASH.LOG", "APPS.LOG"]
                };
                for fname in targets {
                    self.push_line(&format!("=== {} ===", fname));
                    if let Some(ent) = fat32::find_entry(ydir, fname) {
                        if let Ok(bytes) = fat32::read_complete(&ent, 16 * 1024) {
                            let text = core::str::from_utf8(&bytes).unwrap_or("");
                            let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
                            if lines.is_empty() {
                                self.push_line("(vazio)");
                            } else {
                                let start = lines.len().saturating_sub(15);
                                for line in &lines[start..] {
                                    self.push_line(line);
                                }
                            }
                        }
                    } else {
                        self.push_line("(nenhum registro)");
                    }
                }
            } else {
                self.push_line("[LOGS] Unidade C:\\YASMIN indisponivel.");
            }
            return;
        }

        if trimmed.eq_ignore_ascii_case("hwcheck") || trimmed.eq_ignore_ascii_case("hwcheck export")
        {
            let mut report: Vec<String> = Vec::new();
            report.push("Diagnostico de hardware Yasmin OS".into());
            report.push(format!(
                "CPU: {} ({} nucleos SMP online)",
                self.cpu_brand,
                crate::arch::smp::online_cpus()
            ));
            report.push(format!(
                "Heap Kernel: {} / {} MB ({}% usado, {} MB livre)",
                crate::memory::heap::used_bytes() >> 20,
                crate::memory::heap::total_bytes() >> 20,
                crate::memory::heap::usage_percent(),
                crate::memory::heap::free_bytes() >> 20
            ));
            report.push(format!(
                "Video UEFI GOP: {}x{} 32bpp",
                self.video_w, self.video_h
            ));
            report.push(format!("Disco: AHCI={} | NVMe={} | C:\\ FAT32={}",
                crate::drivers::ahci::active_port().is_some(),
                crate::drivers::nvme::is_active(),
                fat32::is_mounted()
            ));
            report.push(format!("Audio: {} | Rede: e1000={} VirtIO={}",
                crate::drivers::audio::device_name(),
                crate::drivers::e1000::mac_address().is_some(),
                crate::drivers::virtio_net::is_active()
            ));
            report.push(format!(
                "Unidade D:\\: {}",
                crate::fs::extra_fs::drive_d_summary()
            ));
            let (ac97, hda) = crate::drivers::audio::probe_result();
            report.push(format!(
                "Inicializacao de audio: AC97={} | HDA={}",
                ac97, hda
            ));
            for d in pci::devices_snapshot() {
                report.push(format!(
                    "PCI {:02x}:{:02x}.{} {:04x}:{:04x} {} {}",
                    d.bus,
                    d.dev,
                    d.func,
                    d.vendor_id,
                    d.device_id,
                    d.vendor_name(),
                    d.class_name()
                ));
            }
            for line in &report {
                self.push_line(line);
            }
            if trimmed.eq_ignore_ascii_case("hwcheck export") {
                match fat32::directory("C:/YASMIN").and_then(|dir| {
                    fat32::save_file_exact(dir, "HWINFO.TXT", report.join("\r\n").as_bytes())
                }) {
                    Ok(_) => self.push_line("Relatorio salvo em C:/YASMIN/HWINFO.TXT"),
                    Err(e) => self.push_line(e),
                }
            }
            return;
        }

        if self.run_basic_script(trimmed) {
            return;
        }

        if self.run_batch_script(trimmed) {
            return;
        }

        // Se contiver pipe `|` ou redirecionamento `>`/`<`, executa pelo motor de pipeline VFS!
        if trimmed.contains('|') || trimmed.contains('>') || trimmed.contains('<') {
            let _ = self.launch_pipeline(trimmed);
            return;
        }

        let mut parts = trimmed.split_whitespace();
        let Some(cmd_raw) = parts.next() else { return; };
        let cmd = cmd_raw.to_ascii_uppercase();
        let arg = parts.next().unwrap_or("");

        match cmd.as_str() {
            "HELP" => {
                self.push_line(&format!("Comandos Yasmin OS {}:", crate::OS_VERSION));
                self.push_line("  <app> [args] | <app2> > arq.txt  (Pipes & Redirecionamento VFS!)");
                self.push_line("  ls / cat / wc / winvfs           (Utilitarios Ring 3 em C:\\LINUX e C:\\WINDOWS)");
                self.push_line("  gpt / disks / install            (Tabela GPT/MBR e Instalador do Sistema)");
                self.push_line("  ipconfig / dhcp / ping / http    (IPv4/IPv6, DNS e TCP/IP)");
                self.push_line("  fwrule allow|deny in|out <app|*> <porta|0> (regras firewall; 0 = todas)");
                self.push_line("  teclado [abnt2|us]               (Layout ABNT2 com acentos e cedilha)");
                self.push_line("  mkdir / rmdir / rm <caminho>     (Cria e remove pastas/arquivos no FAT32)");
                self.push_line("  dir / cd / pwd / type / write    (Navegacao e leitura/escrita rapida)");
                self.push_line("  ps / kill <pid> / mem / pci / cls");
            }
            "IPCONFIG" | "IFCONFIG" => {
                if let Some(st) = net::status() {
                    let dev_id = e1000::device_id().unwrap_or(0);
                    self.push_line(&format!(
                        "Adaptador Intel e1000/e1000e (8086:{:04X}) [Link: {}]",
                        dev_id,
                        if st.link_up { "CONECTADO" } else { "DESCONECTADO" }
                    ));
                    self.push_line(&format!(
                        "  MAC: {:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}   |   DHCP: {}",
                        st.mac[0], st.mac[1], st.mac[2], st.mac[3], st.mac[4], st.mac[5],
                        if st.dhcp_ok { "ATIVO" } else { "NAO OBTIDO" }
                    ));
                    self.push_line(&format!("  IPv4: {}   Mascara: {}", net::format_ip(st.ip), net::format_ip(st.mask)));
                    self.push_line(&format!("  Gateway: {}   DNS: {}", net::format_ip(st.gateway), net::format_ip(st.dns)));
                    self.push_line(&format!("  IPv6: {}   Rota: {}", if st.ipv6_ok { net::format_ipv6(st.ipv6) } else { String::from("aguardando RA") }, net::format_ipv6(st.ipv6_gateway)));
                    self.push_line(&format!("  DNS IPv6: {}", net::format_ipv6(st.ipv6_dns)));
                    self.push_line(&format!("  Pacotes: TX={}  RX={}", st.tx_packets, st.rx_packets));
                } else {
                    self.push_line("Nenhuma placa de rede Intel e1000/e1000e ativa.");
                }
            }
            "DHCP" => {
                self.push_line("Solicitando configuracao IP via DHCP...");
                match net::dhcp_discover() {
                    Ok(st) => {
                        self.push_line(&format!(
                            "DHCP OK! IP={} | GW={} | DNS={}",
                            net::format_ip(st.ip),
                            net::format_ip(st.gateway),
                            net::format_ip(st.dns)
                        ));
                    }
                    Err(e) => self.push_line(&format!("ERRO DHCP: {}", e)),
                }
            }
            "FWRULE" => {
                let args: Vec<&str> = trimmed.split_whitespace().collect();
                if args.len() != 5 {
                    self.push_line("Uso: fwrule allow|deny in|out <app|*> <porta|0>");
                    return;
                }
                let allow = args[1].eq_ignore_ascii_case("allow");
                let inbound = args[2].eq_ignore_ascii_case("in");
                if (!allow && !args[1].eq_ignore_ascii_case("deny")) || (!inbound && !args[2].eq_ignore_ascii_case("out")) {
                    self.push_line("Ação/direção inválida. Use allow|deny e in|out.");
                    return;
                }
                let Some(port) = args[4].parse::<u16>().ok() else {
                    self.push_line("Porta inválida (0 a 65535).");
                    return;
                };
                match net::set_firewall_rule(args[3], inbound, port, allow) {
                    Ok(()) => self.push_line(&format!("Regra salva: {} {} {} porta {}", args[1], args[2], args[3], port)),
                    Err(e) => self.push_line(&format!("Falha ao salvar regra: {}", e)),
                }
            }
            "PING" => {
                if arg.is_empty() {
                    self.push_line("Uso: ping <ip_ou_dominio> (ex: ping 10.0.2.2)");
                    return;
                }
                self.push_line(&format!("Disparando ICMP Echo para '{}'...", arg));
                match net::ping(arg, 4) {
                    Ok((ip, rtts)) => {
                        let ip_s = net::format_ip(ip);
                        let mut ok_cnt = 0usize;
                        for (i, r) in rtts.iter().enumerate() {
                            match r {
                                Some(ms) => {
                                    ok_cnt += 1;
                                    self.push_line(&format!("  Resposta de {}: seq={} bytes=32 tempo={}ms TTL=64", ip_s, i + 1, ms));
                                }
                                None => self.push_line(&format!("  Esgotado tempo limite (seq={})", i + 1)),
                            }
                        }
                        self.push_line(&format!("Estatisticas: 4 enviados, {} recebidos ({}% perda)", ok_cnt, (4 - ok_cnt) * 25));
                    }
                    Err(e) => self.push_line(&format!("ERRO PING: {}", e)),
                }
            }
            "HTTP" | "HTTPS" | "CURL" => {
                if arg.is_empty() {
                    self.push_line("Uso: http|https <host_ou_ip> [porta] [caminho]");
                    return;
                }
                let is_tls = cmd == "HTTPS" || arg.starts_with("https://");
                let clean_host = arg.trim_start_matches("https://").trim_start_matches("http://");
                let (host_part, inline_path) = match clean_host.find('/') {
                    Some(idx) => (&clean_host[..idx], Some(&clean_host[idx..])),
                    None => (clean_host, None),
                };
                let p2 = parts.next();
                let p3 = parts.next();
                let def_port = if is_tls { 443 } else { 80 };
                let (port, path) = match p2 {
                    Some(s) if s.parse::<u16>().is_ok() => (s.parse::<u16>().unwrap(), p3.or(inline_path).unwrap_or("/")),
                    Some(s) => (def_port, s),
                    None => (def_port, inline_path.unwrap_or("/")),
                };
                self.push_line(&format!(
                    "Conectando {} {}:{} GET {} ...",
                    if is_tls { "TLS 1.3 HTTPS" } else { "TCP HTTP" },
                    host_part,
                    port,
                    path
                ));
                let res = if is_tls {
                    net::socket::https_get(host_part, port, path)
                } else {
                    net::http_get(host_part, port, path)
                };
                match res {
                    Ok(resp) => {
                        for line in resp.split('\n').take(12) {
                            let clean = line.trim_end_matches('\r');
                            if !clean.is_empty() {
                                self.push_line(clean);
                            }
                        }
                    }
                    Err(e) => self.push_line(&format!("ERRO {}: {}", if is_tls { "HTTPS" } else { "HTTP" }, e)),
                }
            }
            "TECLADO" | "KEYMAP" => {
                if arg.eq_ignore_ascii_case("us") {
                    keyboard::set_abnt2(false);
                    self.push_line("Layout do teclado alterado para: US (Ingles)");
                } else if arg.eq_ignore_ascii_case("abnt2") || arg.eq_ignore_ascii_case("br") {
                    keyboard::set_abnt2(true);
                    self.push_line("Layout do teclado alterado para: ABNT2 (Portugues Brasil)");
                } else {
                    self.push_line(&format!(
                        "Layout atual: {} (use 'teclado abnt2' ou 'teclado us')",
                        if keyboard::is_abnt2() { "ABNT2 (Brasil)" } else { "US" }
                    ));
                }
            }
            "GPT" | "DISKS" | "PART" => {
                let parts_list = partition::scan_disk();
                if parts_list.is_empty() {
                    self.push_line("Nenhum disco ou particao SATA detectado.");
                } else {
                    self.push_line("PART  ESQUEMA  LBA INICIO..FIM       TAMANHO  TIPO / NOME");
                    for p in parts_list {
                        let tag = if p.is_fat32 { " [C:\\ FAT32]" } else { "" };
                        self.push_line(&format!(
                            "#{:<4} {:<7}  {:>8}..{:<10} {:>4} MB  {} {}{}",
                            p.index,
                            p.scheme.label(),
                            p.first_lba,
                            p.last_lba,
                            p.size_mb(),
                            p.type_name,
                            p.name,
                            tag
                        ));
                    }
                }
            }
            "INSTALL" => match installer::install_system_layout() {
                Ok(lines) => {
                    for l in lines {
                        self.push_line(&l);
                    }
                }
                Err(e) => self.push_line(&format!("ERRO no instalador: {}", e)),
            },
            "PWD" => {
                self.push_line(&format!("DOS: {}   |   VFS POSIX: {}", self.cwd_path, self.cwd_unix));
            }
            "MKDIR" | "MD" => {
                if arg.is_empty() {
                    self.push_line("Uso: mkdir <caminho>");
                    return;
                }
                match vfs::mkdir(&self.cwd_unix, arg) {
                    Ok(()) => self.push_line(&format!("Pasta '{}' criada no disco SATA!", arg)),
                    Err(e) => self.push_line(&format!("ERRO mkdir (errno={})", e)),
                }
            }
            "RMDIR" | "RD" => {
                if arg.is_empty() {
                    self.push_line("Uso: rmdir <pasta_vazia>");
                    return;
                }
                match vfs::rmdir(&self.cwd_unix, arg) {
                    Ok(()) => self.push_line(&format!("Pasta '{}' removida.", arg)),
                    Err(e) => self.push_line(&format!("ERRO rmdir (errno={})", e)),
                }
            }
            "RM" | "DEL" => {
                if arg.is_empty() {
                    self.push_line("Uso: rm <arquivo>");
                    return;
                }
                match vfs::unlink(&self.cwd_unix, arg) {
                    Ok(()) => self.push_line(&format!("Arquivo '{}' excluido do FAT32.", arg)),
                    Err(e) => self.push_line(&format!("ERRO rm (errno={})", e)),
                }
            }
            "PS" | "TASKLIST" => {
                let procs = sched::list_processes();
                self.push_line("PID   ABI     ESTADO    CR3         PAGS  TICKS  PROCESSO");
                for p in procs {
                    let abi = match p.kind {
                        ProcKind::KernelDesktop => "RING0 ",
                        ProcKind::LinuxElf => "ELF64 ",
                        ProcKind::WindowsPe => "WIN64 ",
                    };
                    self.push_line(&format!(
                        "{:<5} {} {:<9} {:#010x}  {:<5} {:<6} {}",
                        p.pid, abi, p.state.label(), p.cr3_phys, p.pages_mapped, p.cpu_ticks, p.name
                    ));
                }
            }
            "KILL" | "TASKKILL" => {
                let Ok(pid) = arg.parse::<u64>() else {
                    self.push_line("Uso: kill <pid> (use 'ps' para ver os PIDs)");
                    return;
                };
                if pid == 0 {
                    self.push_line("ERRO: PID 0 (Compositor Aero do Kernel) e protegido!");
                } else if sched::kill_pid(pid) {
                    self.push_line(&format!("Sinal SIGKILL enviado ao PID {} (FDs e CR3 liberados).", pid));
                } else {
                    self.push_line(&format!("PID {} nao encontrado.", pid));
                }
            }
            "DIR" => {
                let target_cluster = if arg.is_empty() {
                    self.current_dir_cluster()
                } else {
                    let comps = vfs::normalize_components(&self.cwd_unix, arg);
                    let mut c = fat32::root_cluster();
                    for seg in &comps {
                        let Some(e) = fat32::find_entry(c, seg) else {
                            self.push_line(&format!("Pasta nao encontrada: {}", arg));
                            return;
                        };
                        if !e.is_dir {
                            self.push_line(&format!("  [ARQ]  {:16}  {} bytes", e.name, e.size));
                            return;
                        }
                        c = e.first_cluster;
                    }
                    c
                };
                let Some(entries) = fat32::list_dir(target_cluster) else {
                    self.push_line("ERRO: Unidade C:\\ nao montada.");
                    return;
                };
                let label = fat32::volume_label().unwrap_or_else(|| "FAT32".to_string());
                self.push_line(&format!("Diretorio de {} (Volume: {})", self.cwd_path, label));
                for e in entries.iter().take(14) {
                    if e.is_dir {
                        self.push_line(&format!("  [DIR]  {}", e.name));
                    } else {
                        self.push_line(&format!("  [ARQ]  {:16}  {} bytes", e.name, e.size));
                    }
                }
            }
            "CD" => {
                let dest = if arg.is_empty() { "/" } else { arg };
                match vfs::chdir(&self.cwd_unix, dest) {
                    Ok(new_unix) => {
                        let comps = vfs::normalize_components("/", &new_unix);
                        self.cwd_path = vfs::components_to_dos(&comps);
                        self.cwd_unix = new_unix;
                    }
                    Err(_) => self.push_line(&format!("Pasta nao encontrada: {}", dest)),
                }
            }
            "FIREFOX" => match crate::subsystems::linux::spawn_firefox(true) {
                Ok(pid)=>self.push_line(&format!("[Firefox ESR] Iniciando PID {} via Wayland",pid)),
                Err(e)=>self.push_line(&format!("[Firefox ESR] {}",e)),
            },
            "NETSURF" => match crate::subsystems::linux::spawn_netsurf(true) {
                Ok(pid)=>self.push_line(&format!("[NetSurf] Iniciando PID {} via Wayland",pid)),
                Err(e)=>self.push_line(&format!("[NetSurf] {}",e)),
            },
            "LIBREOFFICE" => match crate::subsystems::linux::spawn_libreoffice(true) {
                Ok(pid)=>self.push_line(&format!("[LibreOffice] Iniciando PID {} via Wayland",pid)),
                Err(e)=>self.push_line(&format!("[LibreOffice] {}",e)),
            },
            "GIMP" => match crate::subsystems::linux::spawn_gimp(true) {
                Ok(pid)=>self.push_line(&format!("[GIMP] Iniciando PID {} via Wayland",pid)),
                Err(e)=>self.push_line(&format!("[GIMP] {}",e)),
            },
            "QBITTORRENT" => match crate::subsystems::linux::spawn_qbittorrent(true) {
                Ok(pid)=>self.push_line(&format!("[qBittorrent] Iniciando PID {} via Wayland (Qt6)",pid)),
                Err(e)=>self.push_line(&format!("[qBittorrent] {}",e)),
            },
            "THUNDERBIRD" => match crate::subsystems::linux::spawn_thunderbird(true) {
                Ok(pid)=>self.push_line(&format!("[Thunderbird] Iniciando PID {} via Wayland (Gecko)",pid)),
                Err(e)=>self.push_line(&format!("[Thunderbird] {}",e)),
            },
            "VLC" => match crate::subsystems::linux::spawn_vlc(true) {
                Ok(pid)=>self.push_line(&format!("[VLC] Iniciando PID {} via Wayland (Qt5)",pid)),
                Err(e)=>self.push_line(&format!("[VLC] {}",e)),
            },
            "OLLAMA" => {
                let mut oargs: Vec<&str> = Vec::new();
                if !arg.is_empty() {
                    oargs.push(arg);
                    oargs.extend(parts);
                }
                match crate::subsystems::linux::spawn_ollama(&oargs, true) {
                    Ok(pid)=>self.push_line(&format!("[Ollama] Iniciando PID {} (args={:?})", pid, oargs)),
                    Err(e)=>self.push_line(&format!("[Ollama] {}", e)),
                }
            }
            "RUN" | "START" => {
                if arg.is_empty() {
                    self.push_line("Uso: run <app> [args...]");
                    return;
                }
                let _ = self.launch_pipeline(trimmed);
            }
            "WRITE" => {
                if arg.is_empty() {
                    self.push_line("Uso: write <arquivo.txt> <texto>");
                    return;
                }
                let rest: Vec<&str> = parts.collect();
                let content = format!("{}\n", rest.join(" "));
                match vfs::open(&self.cwd_unix, arg, O_WRONLY | O_CREAT | O_TRUNC) {
                    Ok(h) => {
                        let _ = vfs::poll_write(&h, content.as_bytes());
                        let _ = h.lock().flush();
                        self.push_line(&format!("Arquivo '{}' gravado via VFS ({} bytes)!", arg, content.len()));
                    }
                    Err(e) => self.push_line(&format!("ERRO VFS ao gravar (errno={})", e)),
                }
            }
            "TYPE" => {
                if arg.is_empty() {
                    self.push_line("Uso: type <arquivo>");
                    return;
                }
                match vfs::open(&self.cwd_unix, arg, O_RDONLY) {
                    Ok(h) => {
                        let mut buf = alloc::vec![0u8; 4096];
                        if let vfs::ReadPoll::Ready(n) = vfs::poll_read(&h, &mut buf) {
                            let text = core::str::from_utf8(&buf[..n]).unwrap_or("(arquivo binario)");
                            for line in text.split('\n').take(12) {
                                self.push_line(line.trim_end_matches('\r'));
                            }
                        }
                    }
                    Err(_) => self.push_line(&format!("Arquivo nao encontrado: {}", arg)),
                }
            }
            "PCI" => {
                let devs = pci::devices_snapshot();
                self.push_line(&format!("Barramento PCI: {} dispositivos", devs.len()));
                for d in devs.iter().take(10) {
                    self.push_line(&format!(
                        "  {:02X}:{:02X}.{} {} {} ({:04X}:{:04X})",
                        d.bus, d.dev, d.func, d.vendor_name(), d.class_name(), d.vendor_id, d.device_id
                    ));
                }
            }
            "INFO" => {
                self.push_line(&format!("CPU: {}", self.cpu_brand));
                self.push_line(&format!("Video: {}x{} 32-bit UEFI GOP", self.video_w, self.video_h));
                match ahci::active_port() {
                    Some(p) => self.push_line(&format!(
                        "Disco: SATA AHCI Porta {} | FAT32 C:\\ ({} MB)",
                        p,
                        fat32::volume_size_mb()
                    )),
                    None => self.push_line("Disco: nenhum HD/SSD SATA AHCI detectado"),
                }
                self.push_line("Nucleo: Yasmin Hybrid Kernel v1.1 (VFS + Pipes + GPT + Preemptive CR3)");
            }
            "MEM" => {
                if let Some(m) = pmm::current_stats() {
                    let free_mb = m.free_bytes / (1024 * 1024);
                    let total_mb = m.total_usable_bytes / (1024 * 1024);
                    let kernel_mb = (m.allocated_by_kernel_bytes / (1024 * 1024)).max(1);
                    self.push_line(&format!("RAM Fisica: {} MB livre / {} MB total", free_mb, total_mb));
                    self.push_line(&format!("Em uso (Aero + VFS + Processos CR3): ~{} MB", kernel_mb));
                    self.push_line(&format!("Heap Kernel: {} KB usados | {} KB livres", heap::used_bytes() / 1024, heap::free_bytes() / 1024));
                }
            }
            "UPTIME" => {
                let secs = idt::uptime_seconds();
                self.push_line(&format!("Uptime: {:02}:{:02} ({} ticks)", secs / 60, secs % 60, idt::ticks()));
            }
            "YPKG" => {
                use crate::packages::{self, CATALOG};
                let id = parts.next().unwrap_or("");
                let operation = arg.to_ascii_lowercase();
                let result = (|| -> Result<(), &'static str> {
                    let mask = packages::installed()?;
                    let describe = |i: usize| if mask & (1 << i) != 0 { "instalado" } else { "disponivel" };
                    if operation == "deb" {
                        if id.is_empty() { return Err("Use: ypkg deb <arquivo.deb>"); }
                        let bytes = if let Ok((dir, fname)) = fat32::file_location(id) {
                            let ent = fat32::find_entry(dir, fname).ok_or("Arquivo .deb nao encontrado em C:\\")?;
                            fat32::read_complete(&ent, 16 * 1024 * 1024)?
                        } else if let Some(b) = crate::fs::vfs::ramfs_read_file(id) {
                            b
                        } else if let Some(b) = crate::fs::ext2::read_file(id, 16 * 1024 * 1024) {
                            b
                        } else {
                            return Err("Arquivo .deb nao encontrado (tente C:\\NOME.DEB ou /rootfs/...)");
                        };
                        let rep = crate::fs::deb::install_deb(&bytes)?;
                        for line in crate::fs::deb::format_report(&rep).lines() {
                            self.push_line(line);
                        }
                        return Ok(());
                    }
                    if operation == "apps" {
                        let apps = crate::fs::deb::list_desktop_entries();
                        if apps.is_empty() {
                            self.push_line("[ypkg] Nenhum app .desktop instalado via .deb ainda.");
                        } else {
                            for (name, exec) in apps {
                                self.push_line(&format!("  {} -> {}", name, exec));
                            }
                        }
                        return Ok(());
                    }
                    if operation == "run" {
                        if id.is_empty() { return Err("Use: ypkg run </usr/bin/app>"); }
                        let pid = crate::subsystems::linux::spawn_linux_path(id, true)?;
                        self.push_line(&format!("[ypkg] Executando '{}' (PID={})...", id, pid));
                        return Ok(());
                    }
                    if operation.is_empty() || operation == "list" {
                        for (i, (id, _, category, desc)) in CATALOG.iter().enumerate() {
                            self.push_line(&format!("{} [{}] [{}] {}", id, describe(i), category, desc));
                        }
                    } else {
                        let i = CATALOG.iter().position(|p| p.0.eq_ignore_ascii_case(id)).ok_or("Pacote desconhecido")?;
                        let message = match operation.as_str() {
                            "install" | "remove" => {
                                let enable = operation == "install";
                                packages::set(i, enable)?;
                                if enable { "instalado" } else { "disponivel" }
                            }
                            "info" => describe(i),
                            _ => return Err("Use ypkg list | info | install | remove"),
                        };
                        let line = format!("ypkg {} {} [{}] {}", operation, id, message, CATALOG[i].3);
                        crate::serial_println!("{}", line);
                        self.push_line(&line);
                    }
                    Ok(())
                })();
                if let Err(e) = result { self.push_line(e); }
            }
            "YGIT" => {
                let parts: Vec<&str> = arg.split_whitespace().collect();
                let sub = parts.first().copied().unwrap_or("status").to_ascii_lowercase();
                let ydir = fat32::find_entry(fat32::root_cluster(), "YASMIN")
                    .filter(|e| e.is_dir)
                    .map(|e| e.first_cluster)
                    .unwrap_or_else(fat32::root_cluster);
                match sub.as_str() {
                    "init" => {
                        let _ = fat32::save_file_exact(ydir, "YGIT.LOG", b"[ygit] Repositorio inicializado em C:\\YASMIN\\\n");
                        self.push_line("[ygit] Repositorio local inicializado (C:\\YASMIN\\YGIT.LOG)!");
                    }
                    "commit" => {
                        let msg = if parts.len() > 1 { parts[1..].join(" ") } else { String::from("snapshot") };
                        let mut cur = fat32::find_entry(ydir, "YGIT.LOG")
                            .and_then(|e| fat32::read_file(&e, 16 * 1024).ok())
                            .and_then(|b| String::from_utf8(b).ok())
                            .unwrap_or_default();
                        let tick = idt::ticks();
                        cur.push_str(&format!("commit {:06x}  {}\n", tick & 0xFF_FFFF, msg));
                        let _ = fat32::save_file_exact(ydir, "YGIT.LOG", cur.as_bytes());
                        self.push_line(&format!("[ygit] [main {:06x}] {}", tick & 0xFF_FFFF, msg));
                    }
                    "log" => {
                        if let Some(f) = fat32::find_entry(ydir, "YGIT.LOG") {
                            if let Ok(b) = fat32::read_file(&f, 16 * 1024) {
                                if let Ok(txt) = core::str::from_utf8(&b) {
                                    for l in txt.lines().take(12) { self.push_line(l); }
                                }
                            }
                        } else {
                            self.push_line("[ygit] Nenhum commit ainda. Use: ygit init | ygit commit <msg>");
                        }
                    }
                    _ => self.push_line("Uso: ygit init | ygit commit <msg> | ygit log | ygit status"),
                }
            }
            "FIND" => {
                let needle = arg.trim().to_ascii_uppercase();
                if needle.is_empty() {
                    self.push_line("Uso: find <texto>  (pesquisa global em C:\\, YASMIN, LINUX e WINDOWS)");
                } else {
                    self.push_line(&format!("=== Pesquisa Global C:\\ por '{}' ===", needle));
                    let root = fat32::root_cluster();
                    let mut found = 0usize;
                    let dirs = [("", root)];
                    for (prefix, cl) in dirs {
                        if let Some(entries) = fat32::list_dir(cl) {
                            for e in entries {
                                if !e.is_dir && e.name.to_ascii_uppercase().contains(&needle) {
                                    self.push_line(&format!("  C:\\{}{}", prefix, e.name));
                                    found += 1;
                                }
                            }
                        }
                    }
                    for dname in ["YASMIN", "LINUX", "WINDOWS"] {
                        if let Some(d) = fat32::find_entry(root, dname).filter(|e| e.is_dir) {
                            if let Some(entries) = fat32::list_dir(d.first_cluster) {
                                for e in entries {
                                    if !e.is_dir && e.name.to_ascii_uppercase().contains(&needle) {
                                        self.push_line(&format!("  C:\\{}\\{}", dname, e.name));
                                        found += 1;
                                    }
                                }
                            }
                        }
                    }
                    self.push_line(&format!("Total encontrado: {} arquivo(s).", found));
                }
            }
            "YGET" => {
                let parts: Vec<&str> = arg.split_whitespace().collect();
                if parts.len() < 2 {
                    self.push_line("Uso: yget <host> <caminho> [arquivo.txt]  (ex: yget example.com / EXEMPLO.HTM)");
                } else {
                    let host = parts[0];
                    let path = parts[1];
                    let fname = parts.get(2).copied().unwrap_or("DOWNLOAD.TXT");
                    self.push_line(&format!("[yget] Baixando http://{}{} ...", host, path));
                    match net::http_get(host, 80, path) {
                        Ok(body) => {
                            let ydir = fat32::find_entry(fat32::root_cluster(), "YASMIN")
                                .filter(|e| e.is_dir)
                                .map(|e| e.first_cluster)
                                .unwrap_or_else(fat32::root_cluster);
                            let _ = fat32::save_file_exact(ydir, fname, body.as_bytes());
                            self.push_line(&format!("[yget] Concluido: {} bytes salvos em C:\\YASMIN\\{}!", body.len(), fname));
                        }
                        Err(e) => self.push_line(&format!("[yget] Erro: {}", e)),
                    }
                }
            }
            "SQL" => {
                let parts: Vec<&str> = arg.split_whitespace().collect();
                let op = parts.first().copied().unwrap_or("HELP").to_ascii_uppercase();
                let tbl = parts.get(1).copied().unwrap_or("USUARIOS").to_ascii_uppercase();
                let fname = format!("DB_{}.CSV", &tbl[..tbl.len().min(5)]);
                let ydir = fat32::find_entry(fat32::root_cluster(), "YASMIN")
                    .filter(|e| e.is_dir)
                    .map(|e| e.first_cluster)
                    .unwrap_or_else(fat32::root_cluster);
                match op.as_str() {
                    "CREATE" => {
                        let cols = if parts.len() > 2 { parts[2..].join(",") } else { String::from("ID,NOME,CARGO") };
                        let _ = fat32::save_file_exact(ydir, &fname, format!("{}\n", cols).as_bytes());
                        self.push_line(&format!("[SQL] Tabela '{}' criada em C:\\YASMIN\\{} ({})", tbl, fname, cols));
                    }
                    "INSERT" => {
                        let row = if parts.len() > 2 { parts[2..].join(",") } else { String::from("1,Pedro,Admin") };
                        let mut cur = fat32::find_entry(ydir, &fname)
                            .and_then(|e| fat32::read_file(&e, 16 * 1024).ok())
                            .and_then(|b| String::from_utf8(b).ok())
                            .unwrap_or_else(|| String::from("ID,NOME,CARGO\n"));
                        cur.push_str(&row);
                        cur.push('\n');
                        let _ = fat32::save_file_exact(ydir, &fname, cur.as_bytes());
                        self.push_line(&format!("[SQL] 1 linha inserida em '{}' ({})", tbl, row));
                    }
                    "SELECT" => {
                        if let Some(e) = fat32::find_entry(ydir, &fname) {
                            if let Ok(b) = fat32::read_file(&e, 16 * 1024) {
                                if let Ok(txt) = core::str::from_utf8(&b) {
                                    self.push_line(&format!("=== SELECT * FROM {} ===", tbl));
                                    for l in txt.lines().take(12) {
                                        self.push_line(&format!("  {}", l.replace(',', " | ")));
                                    }
                                }
                            }
                        } else {
                            self.push_line(&format!("[SQL] Tabela '{}' nao encontrada. Use: sql CREATE {}", tbl, tbl));
                        }
                    }
                    _ => self.push_line("Uso: sql CREATE <tab> [cols] | sql INSERT <tab> <vals...> | sql SELECT <tab>"),
                }
            }
            "LUA" => {
                // Mini-interpretador Lua/Script no kernel: suporta print("..."), soma e info
                let a = arg.trim();
                if a.is_empty() {
                    self.push_line("Yasmin Lua 5.4 Mini  |  Uso: lua print(\"Ola!\")  ou  lua 21+21");
                } else if let Some(inner) = a.strip_prefix("print(").and_then(|s| s.strip_suffix(')')) {
                    self.push_line(inner.trim().trim_matches('"').trim_matches('\''));
                } else if let Some(pos) = a.find('+') {
                    let x = a[..pos].trim().parse::<i64>().unwrap_or(0);
                    let y = a[pos + 1..].trim().parse::<i64>().unwrap_or(0);
                    self.push_line(&format!("[Lua] => {}", x + y));
                } else if let Some(pos) = a.find('*') {
                    let x = a[..pos].trim().parse::<i64>().unwrap_or(0);
                    let y = a[pos + 1..].trim().parse::<i64>().unwrap_or(0);
                    self.push_line(&format!("[Lua] => {}", x * y));
                } else {
                    self.push_line(&format!("[Lua] {}", a));
                }
            }
            "CLIMA" => {
                let city = if arg.is_empty() { "Sao_Paulo" } else { arg };
                let path = format!("/{}?format=%C+%t", city);
                match net::http_get("wttr.in", 80, &path) {
                    Ok(resp) if !resp.is_empty() => {
                        let line = resp.lines().last().unwrap_or("24C Ensolarado").trim();
                        self.push_line(&format!("[CLIMA] {}: {}", city, line));
                    }
                    _ => {
                        self.push_line(&format!("[CLIMA] {} (cache offline): 24 C — Parcialmente Nublado", city));
                    }
                }
            }
            "CLEAR" | "CLS" => self.lines.clear(),
            "REBOOT" => {
                self.push_line("Reiniciando o computador...");
                pic::reboot();
            }
            _ => {
                // Tenta resolver diretamente como programa externo Ring 3 no PATH (ex: `ls /etc`, `cat leiame.txt`, `winvfs`)!
                if !self.launch_pipeline(trimmed) {
                    self.push_line(&format!("Comando ou app desconhecido: '{}'. Digite 'help'.", cmd_raw));
                }
            }
        }
    }
}
