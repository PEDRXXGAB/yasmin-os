//! Yasmin Routines — Local Rule-Based Automation Engine (`C:\YASMIN\ROUTINES.INI`).
//! Evaluates simple "When X -> Do Y" rules backed by transactional FAT32 saves and Yasmin Guard.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

use crate::net::{self, FirewallProfile};
use crate::sched::{self, PerformanceProfile};
use crate::subsystems::audit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoutineTrigger {
    BatteryBelow(u8),
    UnknownNetwork,
    HeavyAppLaunch,
    LowFreeRamPct(u8),
    IdleMinutes(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoutineAction {
    SetEcoMode,
    SetGuardProfilePublic,
    SetGuardProfileStrict,
    PurgeStandbyCache,
    LockSession,
    LogNotice(String),
}

#[derive(Clone, Debug)]
pub struct RoutineRule {
    pub id: String,
    pub enabled: bool,
    pub trigger: RoutineTrigger,
    pub action: RoutineAction,
    pub last_fired_tick: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct RoutineContext {
    pub battery_pct: Option<u8>,
    pub unknown_network: bool,
    pub heavy_app_launched: bool,
    pub free_ram_pct: u8,
    pub idle_minutes: u16,
    pub now_tick: u64,
}

static ROUTINES: Mutex<Vec<RoutineRule>> = Mutex::new(Vec::new());
const COOLDOWN_TICKS: u64 = 3_000; // 30s at 100 Hz

fn default_rules() -> Vec<RoutineRule> {
    alloc::vec![
        RoutineRule {
            id: String::from("battery_low_eco"),
            enabled: true,
            trigger: RoutineTrigger::BatteryBelow(20),
            action: RoutineAction::SetEcoMode,
            last_fired_tick: 0,
        },
        RoutineRule {
            id: String::from("unknown_net_public_guard"),
            enabled: true,
            trigger: RoutineTrigger::UnknownNetwork,
            action: RoutineAction::SetGuardProfilePublic,
            last_fired_tick: 0,
        },
        RoutineRule {
            id: String::from("heavy_app_purge_cache"),
            enabled: true,
            trigger: RoutineTrigger::HeavyAppLaunch,
            action: RoutineAction::PurgeStandbyCache,
            last_fired_tick: 0,
        },
    ]
}

fn ensure_loaded(rules: &mut Vec<RoutineRule>) {
    if rules.is_empty() {
        *rules = default_rules();
    }
}

fn trigger_to_str(t: &RoutineTrigger) -> String {
    match t {
        RoutineTrigger::BatteryBelow(p) => format!("BATTERY_LT:{}", p),
        RoutineTrigger::UnknownNetwork => String::from("UNKNOWN_NET"),
        RoutineTrigger::HeavyAppLaunch => String::from("HEAVY_APP"),
        RoutineTrigger::LowFreeRamPct(p) => format!("LOW_RAM_PCT:{}", p),
        RoutineTrigger::IdleMinutes(m) => format!("IDLE_MIN:{}", m),
    }
}

fn parse_trigger(s: &str) -> Option<RoutineTrigger> {
    let t = s.trim();
    if let Some(v) = t.strip_prefix("BATTERY_LT:") {
        Some(RoutineTrigger::BatteryBelow(v.parse::<u8>().ok()?.clamp(1, 99)))
    } else if t.eq_ignore_ascii_case("UNKNOWN_NET") {
        Some(RoutineTrigger::UnknownNetwork)
    } else if t.eq_ignore_ascii_case("HEAVY_APP") {
        Some(RoutineTrigger::HeavyAppLaunch)
    } else if let Some(v) = t.strip_prefix("LOW_RAM_PCT:") {
        Some(RoutineTrigger::LowFreeRamPct(v.parse::<u8>().ok()?.clamp(1, 90)))
    } else if let Some(v) = t.strip_prefix("IDLE_MIN:") {
        Some(RoutineTrigger::IdleMinutes(v.parse::<u16>().ok()?.max(1)))
    } else {
        None
    }
}

fn action_to_str(a: &RoutineAction) -> String {
    match a {
        RoutineAction::SetEcoMode => String::from("ECO_MODE"),
        RoutineAction::SetGuardProfilePublic => String::from("GUARD_PUBLIC"),
        RoutineAction::SetGuardProfileStrict => String::from("GUARD_STRICT"),
        RoutineAction::PurgeStandbyCache => String::from("PURGE_CACHE"),
        RoutineAction::LockSession => String::from("LOCK_SESSION"),
        RoutineAction::LogNotice(msg) => format!("NOTICE:{}", msg),
    }
}

fn parse_action(s: &str) -> Option<RoutineAction> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("ECO_MODE") {
        Some(RoutineAction::SetEcoMode)
    } else if t.eq_ignore_ascii_case("GUARD_PUBLIC") {
        Some(RoutineAction::SetGuardProfilePublic)
    } else if t.eq_ignore_ascii_case("GUARD_STRICT") {
        Some(RoutineAction::SetGuardProfileStrict)
    } else if t.eq_ignore_ascii_case("PURGE_CACHE") {
        Some(RoutineAction::PurgeStandbyCache)
    } else if t.eq_ignore_ascii_case("LOCK_SESSION") {
        Some(RoutineAction::LockSession)
    } else if let Some(msg) = t.strip_prefix("NOTICE:") {
        Some(RoutineAction::LogNotice(String::from(msg.trim())))
    } else {
        None
    }
}

#[allow(dead_code)]
pub fn export_ini() -> String {
    let mut rules = ROUTINES.lock();
    ensure_loaded(&mut rules);
    let mut out = String::new();
    for r in rules.iter() {
        out.push_str(&format!(
            "RULE={}|{}|{}|{}\n",
            r.id,
            if r.enabled { 1 } else { 0 },
            trigger_to_str(&r.trigger),
            action_to_str(&r.action)
        ));
    }
    out
}

#[allow(dead_code)]
pub fn import_ini(raw: &str) {
    let mut loaded = Vec::new();
    for line in raw.lines() {
        let Some(spec) = line.trim().strip_prefix("RULE=") else { continue; };
        let mut it = spec.split('|');
        let (Some(id), Some(en), Some(tr), Some(ac)) = (it.next(), it.next(), it.next(), it.next()) else {
            continue;
        };
        if let (Some(trigger), Some(action)) = (parse_trigger(tr), parse_action(ac)) {
            if loaded.len() < 32 {
                loaded.push(RoutineRule {
                    id: String::from(id.trim()),
                    enabled: en.trim() == "1",
                    trigger,
                    action,
                    last_fired_tick: 0,
                });
            }
        }
    }
    if !loaded.is_empty() {
        *ROUTINES.lock() = loaded;
    }
}

#[allow(dead_code)]
pub fn save_to_disk() -> Result<(), &'static str> {
    let ini = export_ini();
    crate::fs::journal::atomic_save_file("C:/YASMIN", "ROUTINES.INI", ini.as_bytes())
}

#[allow(dead_code)]
pub fn load_from_disk() {
    if let Ok(dir) = crate::fs::fat32::directory("C:/YASMIN") {
        if let Some(ent) = crate::fs::fat32::find_entry(dir, "ROUTINES.INI") {
            if let Ok(bytes) = crate::fs::fat32::read_complete(&ent, 16 * 1024) {
                if let Ok(text) = core::str::from_utf8(&bytes) {
                    import_ini(text);
                }
            }
        }
    }
}

#[allow(dead_code)]
pub fn toggle_rule(id: &str) -> Option<bool> {
    let mut rules = ROUTINES.lock();
    ensure_loaded(&mut rules);
    let rule = rules.iter_mut().find(|r| r.id.eq_ignore_ascii_case(id))?;
    rule.enabled = !rule.enabled;
    Some(rule.enabled)
}

fn matches_trigger(trigger: &RoutineTrigger, ctx: &RoutineContext) -> bool {
    match *trigger {
        RoutineTrigger::BatteryBelow(pct) => ctx.battery_pct.is_some_and(|b| b < pct),
        RoutineTrigger::UnknownNetwork => ctx.unknown_network,
        RoutineTrigger::HeavyAppLaunch => ctx.heavy_app_launched,
        RoutineTrigger::LowFreeRamPct(pct) => ctx.free_ram_pct < pct,
        RoutineTrigger::IdleMinutes(mins) => ctx.idle_minutes >= mins,
    }
}

/// Evaluates all enabled routines against `ctx`, executes matching actions, and returns fired IDs.
#[allow(dead_code)]
pub fn evaluate(ctx: &RoutineContext) -> Vec<String> {
    let mut actions_to_run: Vec<(String, RoutineAction)> = Vec::new();
    {
        let mut rules = ROUTINES.lock();
        ensure_loaded(&mut rules);
        for r in rules.iter_mut() {
            if !r.enabled {
                continue;
            }
            if r.last_fired_tick != 0 && ctx.now_tick.saturating_sub(r.last_fired_tick) < COOLDOWN_TICKS {
                continue;
            }
            if matches_trigger(&r.trigger, ctx) {
                r.last_fired_tick = ctx.now_tick;
                actions_to_run.push((r.id.clone(), r.action.clone()));
            }
        }
    }
    let mut fired = Vec::new();
    for (id, action) in actions_to_run {
        match action {
            RoutineAction::SetEcoMode => {
                sched::set_performance_profile(PerformanceProfile::Work);
                audit::record("ROUTINE", sched::current_pid(), &format!("{}: modo Eco ativado", id));
            }
            RoutineAction::SetGuardProfilePublic => {
                net::set_firewall_profile(FirewallProfile::Public);
                let _ = net::save_firewall_rules_to_disk();
                audit::record("ROUTINE", sched::current_pid(), &format!("{}: Guard -> Public", id));
            }
            RoutineAction::SetGuardProfileStrict => {
                net::set_firewall_profile(FirewallProfile::Strict);
                let _ = net::save_firewall_rules_to_disk();
                audit::record("ROUTINE", sched::current_pid(), &format!("{}: Guard -> Strict", id));
            }
            RoutineAction::PurgeStandbyCache => {
                let freed = sched::purge_standby_caches();
                audit::record("ROUTINE", sched::current_pid(), &format!("{}: cache limpo ({} bl)", id, freed));
            }
            RoutineAction::LockSession => {
                audit::record("ROUTINE", sched::current_pid(), &format!("{}: bloqueio solicitado", id));
            }
            RoutineAction::LogNotice(msg) => {
                audit::record("ROUTINE", sched::current_pid(), &msg);
            }
        }
        fired.push(id);
    }
    fired
}

#[allow(dead_code)]
pub fn format_summary() -> String {
    let mut rules = ROUTINES.lock();
    ensure_loaded(&mut rules);
    let mut out = format!("Yasmin Routines ({} regras):\n", rules.len());
    for r in rules.iter() {
        out.push_str(&format!(
            "- [{}] {} : {} -> {}\n",
            if r.enabled { "ON " } else { "OFF" },
            r.id,
            trigger_to_str(&r.trigger),
            action_to_str(&r.action)
        ));
    }
    out
}
