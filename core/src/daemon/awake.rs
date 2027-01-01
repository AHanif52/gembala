//! FR-46 (TECH 79.2): the Mac stays awake while agents work. The daemon holds it, not the UI, because agents keep
//! working after the app is closed.
//!
//! While the rule holds, the daemon owns one `/usr/bin/caffeinate -i -w <daemon pid>`. `-i` only stops idle sleep: the
//! display may still turn off and a closed lid still puts the Mac to sleep. `-w` makes it let go when the daemon dies,
//! however it dies. Agents on a host never count: each daemon only sees its own panes.

use super::*;
use std::process::{Child, Command, Stdio};
use std::time::Instant;

/// `[awake]` as configured
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rule {
    pub on: bool,
    pub ac_only: bool,
    pub release: Duration,
}

/// Should the Mac be held awake? `busy` = panes working or waiting for an answer (a blocked agent still counts as
/// working); `quiet` = how long ago the last of them stopped (`None` = none has worked since the daemon started).
pub fn hold(rule: &Rule, busy: usize, quiet: Option<Duration>, ac: bool) -> bool {
    rule.on && (busy > 0 || quiet.is_some_and(|q| q < rule.release)) && (!rule.ac_only || ac)
}

/// `pmset -g batt` starts with "Now drawing from 'AC Power'" or "'Battery Power'"; a Mac without a battery says AC.
pub fn on_ac(pmset: &str) -> bool {
    pmset.lines().next().is_some_and(|l| l.contains("AC Power"))
}

fn rule(st: &State) -> Rule {
    let cfg = st.config.lock().unwrap();
    let a = &cfg["values"]["awake"];
    Rule { on: a["on"].as_bool() == Some(true), ac_only: a["ac_only"].as_bool() != Some(false), release: Duration::from_secs(a["release_mins"].as_u64().unwrap_or(10) * 60) }
}

struct Keeper {
    child: Option<Child>,
    last_busy: Option<Instant>,
    ac: bool,
    ac_read: Option<Instant>,
    /// what the UI was last told: held, agents, ac
    told: (bool, usize, bool),
}
static KEEPER: Mutex<Keeper> = Mutex::new(Keeper { child: None, last_busy: None, ac: true, ac_read: None, told: (false, 0, true) });

/// Is the Mac on mains power? Read at most every 30 seconds, and only while something could hold it.
fn read_ac() -> bool {
    // tests say so themselves, in a file they can rewrite: the machine running them may be on battery
    if let Ok(path) = std::env::var("GEMBALA_AWAKE_AC") {
        return std::fs::read_to_string(path).is_ok_and(|v| v.trim() != "0");
    }
    Command::new("/usr/bin/pmset").args(["-g", "batt"]).output().map(|o| on_ac(&String::from_utf8_lossy(&o.stdout))).unwrap_or(true)
}

fn release(k: &mut Keeper) {
    if let Some(mut c) = k.child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Once a second from `screen_watch`: take or drop the hold, and tell the UI when what it shows changed.
pub fn tick(st: &State, busy: usize) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let r = rule(st);
    let mut k = KEEPER.lock().unwrap();
    if busy > 0 {
        k.last_busy = Some(Instant::now());
    }
    let active = r.on && (busy > 0 || k.last_busy.is_some_and(|t| t.elapsed() < r.release));
    if !active {
        k.ac_read = None; // the next agent reads the power source at once
    } else if r.ac_only && k.ac_read.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
        k.ac = read_ac();
        k.ac_read = Some(Instant::now());
    }
    let want = hold(&r, busy, k.last_busy.map(|t| t.elapsed()), k.ac);
    // a keeper that died on its own (killed from outside) is replaced on the next tick
    if k.child.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
        k.child = None;
    }
    if want && k.child.is_none() {
        k.child = Command::new("/usr/bin/caffeinate").args(["-i", "-w", &std::process::id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok();
    } else if !want {
        release(&mut k);
    }
    let now = (k.child.is_some(), busy, k.ac);
    if now != k.told {
        k.told = now;
        drop(k);
        ui_broadcast(st, &line(json!({"event": "awake.changed", "params": status_of(now)})));
    }
}

fn status_of((held, agents, ac): (bool, usize, bool)) -> Value {
    json!({"held": held, "agents": agents, "ac": ac})
}

/// `awake.status`: what Settings shows when it opens
pub fn status() -> Value {
    status_of(KEEPER.lock().unwrap().told)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);
    const RULE: Rule = Rule { on: true, ac_only: true, release: Duration::from_secs(600) };

    #[test]
    fn held_while_an_agent_works_or_waits_and_ten_minutes_after() {
        // working and waiting for an answer both arrive here as `busy`
        assert!(hold(&RULE, 2, Some(Duration::ZERO), true));
        assert!(hold(&RULE, 1, None, true));
        // all quiet: still held at 9 minutes, let go at 10 and at 11
        assert!(hold(&RULE, 0, Some(9 * MIN), true));
        assert!(!hold(&RULE, 0, Some(10 * MIN), true));
        assert!(!hold(&RULE, 0, Some(11 * MIN), true));
        // nothing has worked since the daemon started
        assert!(!hold(&RULE, 0, None, true));
    }

    #[test]
    fn unplugged_lets_go_at_once_unless_battery_is_allowed() {
        assert!(!hold(&RULE, 3, Some(Duration::ZERO), false));
        assert!(!hold(&RULE, 0, Some(MIN), false));
        assert!(hold(&Rule { ac_only: false, ..RULE }, 3, Some(Duration::ZERO), false));
    }

    #[test]
    fn off_never_holds_and_the_release_time_is_the_users() {
        assert!(!hold(&Rule { on: false, ..RULE }, 5, Some(Duration::ZERO), true));
        let short = Rule { release: MIN, ..RULE };
        assert!(hold(&short, 0, Some(Duration::from_secs(59)), true));
        assert!(!hold(&short, 0, Some(MIN), true));
    }

    #[test]
    fn power_source_from_pmset() {
        assert!(on_ac("Now drawing from 'AC Power'\n -InternalBattery-0 (id=1234)\t100%; charged; 0:00 remaining present: true\n"));
        assert!(!on_ac("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1234)\t81%; discharging; 4:10 remaining present: true\n"));
        // a Mac mini: no battery line at all
        assert!(on_ac("Now drawing from 'AC Power'\n"));
        assert!(!on_ac(""));
    }
}
