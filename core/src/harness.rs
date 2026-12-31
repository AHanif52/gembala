//! FR-16, FR-17, FR-25, FR-26; SEC-30: the harness engine (TECH 12 and 15, plan H2). Pure: `Run::decide(now, event)`
//! returns the actions to perform and does no I/O, so every rule of BRD 8 can be tested without a PTY, a clock, or a
//! daemon. The H3 runner feeds it events from the daemon (pane status, exit, timer, verdicts of the pass checks) and
//! carries out the actions (open a pane, send through the message engine, run the test command, read an artifact).

use std::collections::HashMap;

use crate::recipe::{MAX_AGENTS, MAX_ROUNDS, MAX_TOTAL_SECS, Recipe};

/// BRD 8 rule 2: a pane that stays `unknown` this long triggers the fallback
pub const UNKNOWN_SECS: u64 = 120;
/// FR-25 `on_limit = "wait"`: without a reset time from the agent's hook, wait at most this long before the chain
pub const LIMIT_UNKNOWN_SECS: u64 = 30 * 60;
/// the "Perbaiki" turn is not a recipe step, so its limit lives here (BRD 8 defaults)
pub const FIX_TIMEOUT_SECS: u64 = 20 * 60;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Working,
    Idle,
    Blocked,
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Start,
    /// FR-99 P3 "Jalanin ulang": a fresh run that begins at `step` instead of the first. `worker` = the agent that did the
    /// last work stage before it in the earlier run, so a check stage still skips it (BRD 8 rule 4) and a fix round has someone to ask
    StartAt { step: usize, worker: Option<String> },
    /// status of the current stage's pane
    Status(Status),
    /// the stage's agent process ended, or (shell step) the test command finished with this code
    Exit(i32),
    /// result of `Action::Evaluate`: did the stage meet its pass condition
    Verdict(bool),
    /// the stage message reached the pane: the agent's turn starts here, not at the launch (B2: a folder-trust dialog
    /// can hold the message back)
    Delivered,
    /// timer; the runner sends it about once a second
    Tick,
    /// a verified limit signal for the stage's agent; `wait` = seconds until the reset the signal named, `None` = unknown
    Limit { wait: Option<u64> },
    /// the agent stopped on its own cost cap (omp `--max-cost`): never moves the cost to another agent
    #[allow(dead_code)]
    CostLimit,
    /// the user approved the gate (UI channel only, SEC-20)
    GateOk,
    /// FR-120 (TECH 68 butir 1): the user sent the gate's stage back to the same agent with notes; it comes back to this gate
    Revise,
    Stop,
    Takeover,
    Release,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Halt {
    Stopped,
    /// fix rounds used up and the recipe says `stop`
    MaxRounds,
    Total,
    Cost,
    /// no usable agent for the stage at all
    NoAgent(usize),
    /// every agent of a check stage is the one that did the work (BRD 8 rule 4)
    NoChecker(usize),
    /// the fallback chain ran out
    Exhausted(usize),
    /// a trigger that the recipe does not list in `fallback_on`
    Failed { step: usize, why: &'static str },
    /// a work stage ended without meeting its pass condition
    StepFailed(usize),
    Timeout(usize),
    FixFailed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Idle,
    Running,
    /// waiting for the user (a stage with `gate`, or Ship)
    Gate(usize),
    /// FR-25 `on_limit = "wait"`: the stage is held until the agent's limit resets (`until` = run seconds); `known` =
    /// the reset time came from the agent's own hook, so it can be shown and waited for
    WaitingReset { step: usize, until: u64, known: bool },
    TakenOver,
    Done,
    Halted(Halt),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Gate(usize),
    Blocked(usize),
    Done,
    Halted,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// open the stage's pane with this agent and send the stage message (same message after a fallback)
    Send { step: usize, agent: String },
    /// ask the work agent to fix what check step `failed` found
    SendFix { step: usize, agent: String, failed: usize },
    /// FR-120: ask the stage's agent to revise its result after the user's notes (pane reopened when it's gone)
    SendRevise { step: usize, agent: String },
    /// run the workspace test command in a shell, no AI
    RunShell { step: usize },
    /// check the stage's pass condition and answer with `Event::Verdict`
    Evaluate { step: usize },
    /// FR-25: after a reset, send the stage message again to the same agent in its existing pane
    Resend { step: usize, agent: String },
    /// release every driver lock (FR-17); panes stay open for reading
    Unlock,
    Notify(Notice),
}

/// one line of the event trail (FR-26, SEC-11): the runner writes these to the audit log
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub at: u64,
    pub code: &'static str,
    pub step: Option<usize>,
    pub agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum Task {
    Work { step: usize, agent: String },
    Fix { exec: usize, agent: String },
    Shell { step: usize },
}

#[derive(Debug, Clone, PartialEq)]
enum Phase {
    /// `seen`: the pane was seen working since the message went out, so a later `idle` means the turn ended
    Working { seen: bool },
    Blocked,
    Evaluating,
}

pub struct Run {
    pub recipe: Recipe,
    pub state: State,
    pub trace: Vec<Entry>,
    pub round: u32,
    task: Option<Task>,
    phase: Phase,
    held: Option<Phase>,
    now: u64,
    /// start of the current active interval; None while blocked, at a gate, or taken over
    since: Option<u64>,
    /// FR-25: start of the current limit wait; that time counts to the total, not to the stage
    wait_since: Option<u64>,
    step_spent: u64,
    total_spent: u64,
    unknown_since: Option<u64>,
    /// agents that failed per step, never tried again in this run
    failed: HashMap<usize, Vec<String>>,
    /// agent of the latest work stage, and that stage: what "Execute" means for rules 4 and 5
    worker: Option<String>,
    exec: Option<usize>,
    /// FR-120 (TECH 68 butir 3): stage ids the user let through without passing, carried to later runs; never run again
    pub accepted: Vec<String>,
}

impl Run {
    /// `installed` = agent kinds found on this Mac. SEC-30 is enforced again here, not trusted from the recipe.
    pub fn new(mut recipe: Recipe, installed: &[String]) -> Run {
        recipe.max_rounds = recipe.max_rounds.min(MAX_ROUNDS as u32);
        recipe.total_secs = recipe.total_secs.min(MAX_TOTAL_SECS);
        for s in &mut recipe.steps {
            // the model was written for the recipe's first agent: when that one isn't installed, no agent gets it
            if s.agents.first().is_some_and(|a| !installed.contains(a)) {
                s.model.clear();
            }
            s.agents.retain(|a| installed.contains(a));
            s.agents.truncate(MAX_AGENTS);
        }
        Run {
            recipe,
            state: State::Idle,
            trace: Vec::new(),
            round: 0,
            task: None,
            phase: Phase::Working { seen: false },
            held: None,
            now: 0,
            since: None,
            wait_since: None,
            step_spent: 0,
            total_spent: 0,
            unknown_since: None,
            failed: HashMap::new(),
            worker: None,
            exec: None,
            accepted: Vec::new(),
        }
    }

    /// FR-120: mark stages as let through by the user (trace code `accepted`, so the audit log and jejak.md show it)
    pub fn accept(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(i) = self.recipe.steps.iter().position(|s| &s.id == id) {
                self.log("accepted", Some(i), None);
                self.accepted.push(id.clone());
            }
        }
    }

    /// stage the UI should show as current, if any
    pub fn current(&self) -> Option<usize> {
        match (&self.state, &self.task) {
            (State::Gate(i), _) => Some(*i),
            (State::WaitingReset { step, .. }, _) => Some(*step),
            (_, Some(Task::Work { step, .. } | Task::Shell { step })) => Some(*step),
            (_, Some(Task::Fix { exec, .. })) => Some(*exec),
            _ => None,
        }
    }

    fn live(&self) -> bool {
        matches!(self.state, State::Idle | State::Running | State::Gate(_) | State::WaitingReset { .. } | State::TakenOver)
    }

    /// TECH 68: artifacts of the stages whose last verdict (`pass`/`fail`, `shell_pass`/`shell_fail`) failed. A shell
    /// stage's artifact is `test.log`; a stage fixed and passed later counts as passed.
    pub fn failed_artifacts(&self) -> Vec<String> {
        let mut last = HashMap::new();
        for e in &self.trace {
            match (e.step, e.code) {
                (Some(s), "pass" | "shell_pass") => last.insert(s, true),
                (Some(s), "fail" | "shell_fail") => last.insert(s, false),
                _ => None,
            };
        }
        let steps = self.recipe.steps.iter().enumerate();
        // a stage let through unpassed proves nothing either
        steps.filter(|(i, s)| last.get(i) == Some(&false) || self.accepted.contains(&s.id)).map(|(_, s)| if s.shell { "test.log".into() } else { s.output.clone() }).collect()
    }

    fn log(&mut self, code: &'static str, step: Option<usize>, agent: Option<&str>) {
        self.trace.push(Entry { at: self.now, code, step, agent: agent.map(String::from) });
    }

    pub fn decide(&mut self, now: u64, ev: Event) -> Vec<Action> {
        self.now = now;
        match (&self.state, ev) {
            (_, Event::Stop) if self.live() => self.halt(Halt::Stopped),
            (State::Idle, Event::Start) => {
                self.log("start", None, None);
                self.start_step(0)
            }
            // Ship is never a place to begin, except right after a stage the user let through (TECH 68 butir 3)
            (State::Idle, Event::StartAt { step, worker }) if step < self.recipe.steps.len() && (!self.recipe.steps[step].human || !self.accepted.is_empty()) => {
                self.log("restart", Some(step), worker.as_deref());
                // "Execute" for the fix rounds = the work stage right before the chosen one
                self.exec = (0..step).rev().find(|i| {
                    let s = &self.recipe.steps[*i];
                    s.kind == "work" && !s.human && !s.shell
                });
                self.worker = worker.filter(|_| self.exec.is_some());
                self.start_step(step)
            }
            (State::Gate(i), Event::GateOk) => {
                let i = *i;
                self.log("gate_ok", Some(i), None);
                self.next(i)
            }
            // Ship is the human's own stage: nothing to send back
            (State::Gate(i), Event::Revise) if !self.recipe.steps[*i].human => {
                let i = *i;
                // the agent whose result passed into this gate; the total clock runs again, so the 2 h cap still holds
                let by = self.trace.iter().rev().find(|e| e.step == Some(i) && e.code == "pass").and_then(|e| e.agent.clone());
                let Some(agent) = by.or_else(|| self.recipe.steps[i].agents.first().cloned()) else { return Vec::new() };
                self.log("revise", Some(i), Some(&agent));
                self.state = State::Running;
                self.task = Some(Task::Work { step: i, agent: agent.clone() });
                self.phase = Phase::Working { seen: false };
                self.step_spent = 0;
                self.unknown_since = None;
                self.since = Some(now);
                vec![Action::SendRevise { step: i, agent }]
            }
            (State::Running, Event::Takeover) if !matches!(self.task, Some(Task::Shell { .. })) => {
                self.bank();
                self.since = None;
                self.held = Some(self.phase.clone());
                self.state = State::TakenOver;
                self.log("takeover", self.current(), None);
                vec![Action::Unlock]
            }
            (State::TakenOver, Event::Release) => {
                self.state = State::Running;
                self.since = Some(now);
                self.unknown_since = None;
                self.log("release", self.current(), None);
                self.held = None;
                // the user may have finished the stage by hand: judge what is there instead of resending
                match self.task.clone() {
                    Some(Task::Fix { exec, .. }) => self.restart_checks(exec),
                    Some(Task::Work { step, .. }) => {
                        self.phase = Phase::Evaluating;
                        vec![Action::Evaluate { step }]
                    }
                    _ => Vec::new(),
                }
            }
            (State::Running, ev) => self.running(ev),
            (State::WaitingReset { .. }, ev) => self.waiting(ev),
            _ => Vec::new(),
        }
    }

    /// add the active interval to the stage and total clocks
    fn bank(&mut self) {
        if let Some(s) = self.since {
            let d = self.now.saturating_sub(s);
            self.step_spent += d;
            self.total_spent += d;
            self.since = Some(self.now);
        }
    }

    /// a limit wait adds to the total only; `bank` must not see it as stage time
    fn wait_bank(&mut self) {
        if let Some(s) = self.wait_since {
            self.total_spent += self.now.saturating_sub(s);
            self.wait_since = Some(self.now);
        }
    }

    fn running(&mut self, ev: Event) -> Vec<Action> {
        self.bank();
        let Some(task) = self.task.clone() else { return Vec::new() };
        if self.phase == Phase::Evaluating {
            return match ev {
                Event::Verdict(pass) => self.verdict(task, pass),
                Event::CostLimit => self.halt(Halt::Cost),
                _ => Vec::new(),
            };
        }
        if let Task::Shell { step } = task {
            return match ev {
                Event::Exit(0) => {
                    self.log("shell_pass", Some(step), None);
                    self.advance(step)
                }
                Event::Exit(_) => {
                    self.log("shell_fail", Some(step), None);
                    self.begin_fix(step)
                }
                Event::Tick => self.check_clocks(&task),
                _ => Vec::new(),
            };
        }
        match ev {
            Event::Status(s) => self.status(&task, s),
            Event::Delivered => {
                // a dialog shown before the message (folder trust) was not part of the turn
                if self.phase == Phase::Blocked {
                    self.since = Some(self.now);
                }
                self.phase = Phase::Working { seen: false };
                Vec::new()
            }
            Event::Exit(_) => self.trigger("exit"),
            Event::Limit { wait } => self.limit(wait),
            Event::CostLimit => self.halt(Halt::Cost),
            Event::Tick => self.check_clocks(&task),
            _ => Vec::new(),
        }
    }

    fn status(&mut self, task: &Task, s: Status) -> Vec<Action> {
        let blocked = self.phase == Phase::Blocked;
        let seen = blocked || self.phase == Phase::Working { seen: true };
        if s != Status::Unknown {
            self.unknown_since = None;
        }
        match s {
            Status::Unknown => {
                self.unknown_since.get_or_insert(self.now);
                Vec::new()
            }
            // BRD 8 rule 3: `blocked` is the user's dialog, so neither fallback nor the stage clock applies
            Status::Blocked => {
                if blocked {
                    return Vec::new();
                }
                self.since = None;
                self.phase = Phase::Blocked;
                self.log("blocked", self.current(), None);
                vec![Action::Notify(Notice::Blocked(self.current().unwrap_or(0)))]
            }
            Status::Working => {
                if blocked {
                    self.since = Some(self.now);
                }
                self.phase = Phase::Working { seen: true };
                Vec::new()
            }
            Status::Idle => {
                if !seen {
                    return Vec::new();
                }
                if blocked {
                    self.since = Some(self.now);
                }
                match task {
                    Task::Work { step, .. } => {
                        self.phase = Phase::Evaluating;
                        vec![Action::Evaluate { step: *step }]
                    }
                    Task::Fix { exec, .. } => {
                        let exec = *exec;
                        self.log("fix_done", Some(exec), None);
                        self.restart_checks(exec)
                    }
                    Task::Shell { .. } => Vec::new(),
                }
            }
        }
    }

    fn check_clocks(&mut self, task: &Task) -> Vec<Action> {
        if self.total_spent >= self.recipe.total_secs {
            return self.halt(Halt::Total);
        }
        let limit = match task {
            Task::Work { step, .. } | Task::Shell { step } => self.recipe.steps[*step].timeout_secs,
            Task::Fix { .. } => FIX_TIMEOUT_SECS,
        };
        if self.phase != Phase::Blocked {
            if limit > 0 && self.step_spent >= limit {
                return match task {
                    Task::Shell { step } => self.halt(Halt::Timeout(*step)),
                    _ => self.trigger("timeout"),
                };
            }
            if self.unknown_since.is_some_and(|u| self.now.saturating_sub(u) > UNKNOWN_SECS) {
                return self.trigger("unknown");
            }
        }
        Vec::new()
    }

    /// FR-25 limit trigger: `fallback` moves the stage to the next agent, `wait` holds it for the agent's own reset.
    fn limit(&mut self, wait: Option<u64>) -> Vec<Action> {
        let Some(Task::Work { step, agent }) = self.task.clone() else { return self.trigger("limit") };
        if self.recipe.on_limit != "wait" {
            return if self.recipe.fallback_on.iter().any(|t| t == "limit") { self.trigger("limit") } else { Vec::new() };
        }
        self.log("limit", Some(step), Some(&agent));
        let remaining = self.recipe.total_secs.saturating_sub(self.total_spent);
        let (secs, known) = match wait {
            // BRD 8: a reset after the time the run has left is not worth waiting for
            Some(w) if w < remaining => (w, true),
            Some(_) => return self.fallback_limit(),
            None => (LIMIT_UNKNOWN_SECS.min(remaining), false),
        };
        // waiting counts to the total duration only (SEC-30), never to the stage timeout
        self.bank();
        self.since = None;
        self.wait_since = Some(self.now);
        self.unknown_since = None;
        self.state = State::WaitingReset { step, until: self.now + secs, known };
        Vec::new()
    }

    /// a held stage: the wait ticks into the total, then the same agent gets the same stage message again
    fn waiting(&mut self, ev: Event) -> Vec<Action> {
        let Event::Tick = ev else { return Vec::new() };
        self.wait_bank();
        let State::WaitingReset { step, until, known } = self.state.clone() else { return Vec::new() };
        if self.total_spent >= self.recipe.total_secs {
            return self.halt(Halt::Total);
        }
        if self.now < until {
            return Vec::new();
        }
        // no reset time: after the cap the stage joins the chain instead of waiting blind
        if !known {
            return self.fallback_limit();
        }
        let Some(Task::Work { agent, .. }) = self.task.clone() else { return Vec::new() };
        self.state = State::Running;
        self.wait_since = None;
        self.since = Some(self.now);
        self.phase = Phase::Working { seen: false };
        self.unknown_since = None;
        self.log("retry", Some(step), Some(&agent));
        vec![Action::Resend { step, agent }]
    }

    /// start over with the next agent of the chain
    fn move_next(&mut self, why: &'static str) -> Vec<Action> {
        match self.task.clone() {
            Some(Task::Work { step, agent }) => {
                self.log(why, Some(step), Some(&agent));
                self.failed.entry(step).or_default().push(agent);
                self.start_step(step)
            }
            Some(Task::Fix { .. }) => self.halt(Halt::FixFailed),
            _ => Vec::new(),
        }
    }

    /// `on_limit = "wait"` whose wait is not usable: the chain is next even when `limit` is not in `fallback_on`, because
    /// the recipe asked for the reset instead of a stop
    fn fallback_limit(&mut self) -> Vec<Action> {
        if self.recipe.fallback_on.iter().any(|t| t == "limit") {
            return self.trigger("limit");
        }
        self.move_next("limit")
    }

    /// BRD 8 rule 2: an agent failed. Next agent of the chain, same message, or stop and call the user.
    fn trigger(&mut self, why: &'static str) -> Vec<Action> {
        if !self.recipe.fallback_on.iter().any(|t| t == why) {
            return match self.task.clone() {
                Some(Task::Work { step, .. }) => self.halt(Halt::Failed { step, why }),
                Some(Task::Fix { .. }) => self.halt(Halt::FixFailed),
                _ => Vec::new(),
            };
        }
        self.move_next(why)
    }

    fn verdict(&mut self, task: Task, pass: bool) -> Vec<Action> {
        let Task::Work { step, agent } = task else { return Vec::new() };
        self.log(if pass { "pass" } else { "fail" }, Some(step), Some(&agent));
        match (pass, self.recipe.steps[step].kind == "check") {
            (true, _) => self.advance(step),
            (false, true) => self.begin_fix(step),
            // a work stage with nothing to show is not a fallback trigger: the user decides
            (false, false) => self.halt(Halt::StepFailed(step)),
        }
    }

    /// stage `i` passed: a gate waits for the user, otherwise go on
    fn advance(&mut self, i: usize) -> Vec<Action> {
        if self.recipe.steps[i].gate && !self.recipe.steps[i].human {
            self.state = State::Gate(i);
            self.task = None;
            self.since = None;
            self.log("gate", Some(i), None);
            return vec![Action::Notify(Notice::Gate(i))];
        }
        self.next(i)
    }

    fn next(&mut self, i: usize) -> Vec<Action> {
        if i + 1 >= self.recipe.steps.len() {
            self.state = State::Done;
            self.task = None;
            self.since = None;
            self.log("done", None, None);
            return vec![Action::Unlock, Action::Notify(Notice::Done)];
        }
        self.start_step(i + 1)
    }

    fn start_step(&mut self, i: usize) -> Vec<Action> {
        self.state = State::Running;
        self.step_spent = 0;
        self.unknown_since = None;
        self.phase = Phase::Working { seen: false };
        let s = self.recipe.steps[i].clone();
        // Ship: the harness never commits, pushes, or opens a PR itself (SEC-30)
        if s.human {
            self.state = State::Gate(i);
            self.task = None;
            self.since = None;
            self.log("ship", Some(i), None);
            return vec![Action::Notify(Notice::Gate(i))];
        }
        self.since = Some(self.now);
        if s.shell {
            self.task = Some(Task::Shell { step: i });
            self.log("shell", Some(i), None);
            return vec![Action::RunShell { step: i }];
        }
        let tried = self.failed.get(&i).cloned().unwrap_or_default();
        let mut skipped_worker = false;
        let mut pick = None;
        for a in &s.agents {
            if tried.contains(a) {
                continue;
            }
            // BRD 8 rule 4: the checker is never the agent that did the work
            if s.kind == "check" && self.worker.as_deref() == Some(a.as_str()) {
                skipped_worker = true;
                self.log("skip_worker", Some(i), Some(a));
                continue;
            }
            pick = Some(a.clone());
            break;
        }
        let Some(agent) = pick else {
            return self.halt(if skipped_worker {
                Halt::NoChecker(i)
            } else if tried.is_empty() {
                Halt::NoAgent(i)
            } else {
                Halt::Exhausted(i)
            });
        };
        if s.kind == "work" {
            self.worker = Some(agent.clone());
            self.exec = Some(i);
        }
        self.log("send", Some(i), Some(&agent));
        self.task = Some(Task::Work { step: i, agent: agent.clone() });
        vec![Action::Send { step: i, agent }]
    }

    /// BRD 8 rule 5: a check failed. Fix round with the work agent, or the end of the rounds.
    fn begin_fix(&mut self, failed: usize) -> Vec<Action> {
        let (Some(exec), Some(agent)) = (self.exec, self.worker.clone()) else { return self.halt(Halt::StepFailed(failed)) };
        if self.round >= self.recipe.max_rounds {
            if self.recipe.after_max == "escalate" {
                self.log("escalate", Some(exec), Some(&agent));
                self.failed.entry(exec).or_default().push(agent);
                self.round = 0;
                return self.start_step(exec);
            }
            return self.halt(Halt::MaxRounds);
        }
        self.round += 1;
        self.log("fix", Some(failed), Some(&agent));
        self.step_spent = 0;
        self.unknown_since = None;
        self.since = Some(self.now);
        self.phase = Phase::Working { seen: false };
        self.task = Some(Task::Fix { exec, agent: agent.clone() });
        vec![Action::SendFix { step: exec, agent, failed }]
    }

    /// every check after Execute runs again, from the first one
    fn restart_checks(&mut self, exec: usize) -> Vec<Action> {
        // a check the user let through stays skipped, or the next fix round would run it again
        match self.recipe.steps.iter().enumerate().skip(exec + 1).find(|(_, s)| s.kind == "check" && !self.accepted.contains(&s.id)) {
            Some((i, _)) => self.start_step(i),
            None => self.next(exec),
        }
    }

    fn halt(&mut self, h: Halt) -> Vec<Action> {
        self.log("halt", self.current(), None);
        self.state = State::Halted(h);
        self.task = None;
        self.since = None;
        self.wait_since = None;
        vec![Action::Unlock, Action::Notify(Notice::Halted)]
    }
}

/// FR-94: one acceptance criterion of the task and what proves it
#[derive(Debug, Clone, PartialEq)]
pub struct Criterion {
    pub text: String,
    pub proof: Vec<String>,
    /// "proven", "failed" or "untested"; without a named artifact it is never "proven"
    pub status: &'static str,
}

/// FR-94 / TECH 47: the criteria are the bullets under a "Kriteria" or "Acceptance criteria" heading of the request;
/// `[bukti: a.md, test.log]` at the end of a bullet names the artifacts that prove it. `has` = artifact exists and is not empty;
/// `failed` = artifacts of stages whose last verdict failed ([`Run::failed_artifacts`]): a criterion proven by one of
/// them is "failed", never "proven", even though the file exists (TECH 68: `security.md` holding FAIL is not proof).
pub fn criteria(request: &str, has: impl Fn(&str) -> bool, failed: &[String]) -> Vec<Criterion> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in request.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            let h = t.trim_start_matches('#').trim().to_lowercase();
            inside = h.starts_with("kriteria") || h.starts_with("acceptance criteria");
            continue;
        }
        let Some(item) = inside.then(|| t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))).flatten() else { continue };
        let (text, names) = match item.rfind("[bukti:") {
            Some(i) if item.ends_with(']') => (item[..i].trim(), &item[i + 7..item.len() - 1]),
            _ => (item.trim(), ""),
        };
        let proof: Vec<String> = names.split(',').map(str::trim).filter(|n| !n.is_empty() && n.len() <= 64 && !n.contains('/') && !n.starts_with('.')).take(5).map(String::from).collect();
        let status = if proof.iter().any(|n| failed.contains(n)) {
            "failed"
        } else if !proof.is_empty() && proof.iter().all(|n| has(n)) {
            "proven"
        } else {
            "untested"
        };
        if !text.is_empty() {
            out.push(Criterion { text: text.chars().take(300).collect(), proof, status });
        }
        if out.len() >= 20 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn recipe(extra: &str, steps: &str) -> Recipe {
        let text = format!("{extra}\n{steps}");
        let p = crate::recipe::parse(&text, "t", None);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        p.recipe.unwrap()
    }

    fn all() -> Vec<String> {
        crate::profile::agent_ids().map(String::from).collect()
    }

    const FEATURE: &str = r#"
[[step]]
id = "plan"
agents = ["claude"]
output = "plan.md"
gate = true
timeout = "10m"
[[step]]
id = "execute"
agents = ["claude", "codex", "omp"]
inputs = ["plan.md"]
timeout = "60s"
[[step]]
id = "test"
kind = "check"
shell = true
[[step]]
id = "scan"
kind = "check"
agents = ["claude", "codex"]
output = "scan.md"
[[step]]
id = "ship"
human = true
"#;

    fn feature(extra: &str) -> Run {
        Run::new(recipe(extra, FEATURE), &all())
    }

    fn send(step: usize, agent: &str) -> Action {
        Send { step, agent: agent.into() }
    }

    /// drive a stage's agent through one finished turn: working, then idle
    fn turn(r: &mut Run, t: u64) -> Vec<Action> {
        r.decide(t, Event::Status(Status::Working));
        r.decide(t + 1, Event::Status(Status::Idle))
    }

    /// run up to the Execute stage with claude, ready for its turn
    fn at_execute(r: &mut Run) {
        assert_eq!(r.decide(0, Event::Start), vec![send(0, "claude")]);
        assert_eq!(turn(r, 1), vec![Evaluate { step: 0 }]);
        assert_eq!(r.decide(3, Event::Verdict(true)), vec![Notify(Notice::Gate(0))]);
        assert_eq!(r.state, State::Gate(0));
        assert_eq!(r.decide(100, Event::GateOk), vec![send(1, "claude")]);
    }

    #[test]
    fn restart_at_a_stage_skips_the_earlier_ones_and_keeps_the_worker_rules() {
        // from Execute: same as after the gate
        let mut r = feature("");
        assert_eq!(r.decide(0, Event::StartAt { step: 1, worker: None }), vec![send(1, "claude")]);
        assert!(r.trace.iter().any(|e| e.code == "restart" && e.step == Some(1)));
        // from the check: the checker is not the agent that did the work earlier, and a failed check can start a fix round
        let mut r = feature("");
        assert_eq!(r.decide(0, Event::StartAt { step: 3, worker: Some("claude".into()) }), vec![send(3, "codex")]);
        assert_eq!(turn(&mut r, 1), vec![Evaluate { step: 3 }]);
        assert_eq!(r.decide(3, Event::Verdict(false)), vec![SendFix { step: 1, agent: "claude".into(), failed: 3 }]);
        // Ship is never a place to begin, a started run cannot restart
        let mut r = feature("");
        assert_eq!(r.decide(0, Event::StartAt { step: 4, worker: None }), vec![]);
        assert_eq!(r.decide(0, Event::StartAt { step: 9, worker: None }), vec![]);
        assert_eq!(r.state, State::Idle);
        r.decide(0, Event::Start);
        assert_eq!(r.decide(1, Event::StartAt { step: 1, worker: None }), vec![]);
    }

    #[test]
    fn revise_goes_back_to_the_same_gate_and_never_at_ship() {
        let mut r = feature("");
        assert_eq!(r.decide(0, Event::Start), vec![send(0, "claude")]);
        turn(&mut r, 1);
        assert_eq!(r.decide(3, Event::Verdict(true)), vec![Notify(Notice::Gate(0))]);
        assert_eq!(r.decide(10, Event::Revise), vec![SendRevise { step: 0, agent: "claude".into() }]);
        assert_eq!(r.state, State::Running);
        assert_eq!(turn(&mut r, 11), vec![Evaluate { step: 0 }]);
        assert_eq!(r.decide(13, Event::Verdict(true)), vec![Notify(Notice::Gate(0))]);
        assert_eq!(r.state, State::Gate(0));
        assert!(r.trace.iter().any(|e| e.code == "revise" && e.step == Some(0)));
        // approving after a revision goes on as usual
        assert_eq!(r.decide(20, Event::GateOk), vec![send(1, "claude")]);
        // Ship: no revise
        let mut r = feature("");
        r.decide(0, Event::StartAt { step: 3, worker: Some("claude".into()) });
        turn(&mut r, 1);
        r.decide(3, Event::Verdict(true));
        assert_eq!(r.state, State::Gate(4));
        assert_eq!(r.decide(4, Event::Revise), vec![]);
        assert_eq!(r.state, State::Gate(4));
    }

    #[test]
    fn an_accepted_check_is_never_run_again_and_proves_nothing() {
        // test (2) let through: the run starts at scan; a failed scan's fix round re-runs scan only, not test
        let mut r = feature("");
        r.accept(&["test".to_string()]);
        assert!(r.trace.iter().any(|e| e.code == "accepted" && e.step == Some(2)));
        assert_eq!(r.decide(0, Event::StartAt { step: 3, worker: Some("claude".into()) }), vec![send(3, "codex")]);
        turn(&mut r, 1);
        assert_eq!(r.decide(3, Event::Verdict(false)), vec![SendFix { step: 1, agent: "claude".into(), failed: 3 }]);
        assert_eq!(turn(&mut r, 4), vec![send(3, "codex")], "the fix round skips the accepted test stage");
        assert!(r.failed_artifacts().contains(&"test.log".to_string()));
        // letting the last check through lands on Ship
        let mut r = feature("");
        r.accept(&["scan".to_string()]);
        assert_eq!(r.decide(0, Event::StartAt { step: 4, worker: None }), vec![Notify(Notice::Gate(4))]);
        // without an accepted stage Ship is still no place to begin
        let mut r = feature("");
        assert_eq!(r.decide(0, Event::StartAt { step: 4, worker: None }), vec![]);
    }

    #[test]
    fn failed_artifacts_follow_the_last_verdict_of_each_stage() {
        // a check that failed: its artifact, not the worker's
        let mut r = feature("");
        r.decide(0, Event::StartAt { step: 3, worker: Some("claude".into()) });
        turn(&mut r, 1);
        r.decide(3, Event::Verdict(false));
        assert_eq!(r.failed_artifacts(), ["scan.md"]);
        // the same check passing later clears it
        r.trace.push(Entry { at: 9, code: "pass", step: Some(3), agent: Some("codex".into()) });
        assert!(r.failed_artifacts().is_empty());
        // a shell stage's artifact is test.log
        let mut r = feature("");
        at_execute(&mut r);
        turn(&mut r, 101);
        assert_eq!(r.decide(103, Event::Verdict(true)), vec![RunShell { step: 2 }]);
        r.decide(104, Event::Exit(1));
        assert_eq!(r.failed_artifacts(), ["test.log"]);
    }

    #[test]
    fn happy_path_ends_at_the_ship_gate_then_done() {
        let mut r = feature("");
        at_execute(&mut r);
        assert_eq!(turn(&mut r, 101), vec![Evaluate { step: 1 }]);
        assert_eq!(r.decide(103, Event::Verdict(true)), vec![RunShell { step: 2 }]);
        assert_eq!(r.decide(110, Event::Exit(0)), vec![send(3, "codex")]); // checker is not the worker
        assert_eq!(turn(&mut r, 111), vec![Evaluate { step: 3 }]);
        assert_eq!(r.decide(113, Event::Verdict(true)), vec![Notify(Notice::Gate(4))]);
        assert_eq!(r.state, State::Gate(4));
        assert_eq!(r.decide(500, Event::GateOk), vec![Unlock, Notify(Notice::Done)]);
        assert_eq!(r.state, State::Done);
        assert!(r.trace.iter().any(|e| e.code == "skip_worker" && e.agent.as_deref() == Some("claude")));
    }

    #[test]
    fn nothing_but_the_user_gets_past_a_gate() {
        let mut r = feature("");
        at_execute(&mut r);
        r.decide(101, Event::Status(Status::Working));
        r.decide(102, Event::Status(Status::Idle));
        r.decide(103, Event::Verdict(true));
        r.decide(104, Event::Exit(0));
        r.decide(105, Event::Status(Status::Working));
        r.decide(106, Event::Status(Status::Idle));
        r.decide(107, Event::Verdict(true));
        assert_eq!(r.state, State::Gate(4));
        for ev in [Event::Tick, Event::Verdict(true), Event::Exit(0), Event::Status(Status::Idle), Event::Release, Event::Start, Event::Takeover] {
            assert_eq!(r.decide(99999, ev), vec![]);
            assert_eq!(r.state, State::Gate(4));
        }
        // a gate ignores the clocks: 3 hours at the gate do not trip the 2 hour total
        assert_eq!(r.decide(99999 + 3 * 3600, Event::Tick), vec![]);
        assert_eq!(r.state, State::Gate(4));
    }

    #[test]
    fn killed_agent_falls_back_with_the_same_stage_and_never_returns() {
        let mut r = feature("");
        at_execute(&mut r);
        r.decide(101, Event::Status(Status::Working));
        assert_eq!(r.decide(110, Event::Exit(1)), vec![send(1, "codex")]);
        assert_eq!(r.decide(120, Event::Exit(1)), vec![send(1, "omp")]);
        assert_eq!(r.decide(130, Event::Exit(1)), vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::Exhausted(1)));
        assert_eq!(r.trace.iter().filter(|e| e.code == "exit").count(), 3);
    }

    #[test]
    fn a_trigger_missing_from_fallback_on_stops_instead() {
        let mut r = feature("fallback_on = [\"timeout\"]");
        at_execute(&mut r);
        r.decide(101, Event::Status(Status::Working));
        r.decide(110, Event::Exit(1));
        assert_eq!(r.state, State::Halted(Halt::Failed { step: 1, why: "exit" }));
    }

    #[test]
    fn blocked_never_falls_back_and_stops_the_stage_clock() {
        let mut r = feature(""); // execute timeout 60s
        at_execute(&mut r); // execute starts at t=100
        r.decide(110, Event::Status(Status::Working));
        assert_eq!(r.decide(130, Event::Status(Status::Blocked)), vec![Notify(Notice::Blocked(1))]);
        assert_eq!(r.decide(130, Event::Status(Status::Blocked)), vec![]);
        // hours at the dialog: no timeout, no fallback, no total-limit trip
        assert_eq!(r.decide(130 + 5 * 3600, Event::Tick), vec![]);
        assert_eq!(r.state, State::Running);
        assert_eq!(r.decide(130 + 5 * 3600, Event::Exit(0)), vec![send(1, "codex")]); // a real exit still counts
        // clock: 30s spent before the dialog (100..130); resume and the rest of the 60s is left
        let mut r = feature("");
        at_execute(&mut r);
        r.decide(110, Event::Status(Status::Working));
        r.decide(130, Event::Status(Status::Blocked));
        r.decide(1000, Event::Status(Status::Working));
        assert_eq!(r.decide(1029, Event::Tick), vec![]);
        assert_eq!(r.decide(1030, Event::Tick), vec![send(1, "codex")]);
        assert!(r.trace.iter().any(|e| e.code == "timeout"));
    }

    #[test]
    fn a_dialog_before_the_message_is_delivered_is_not_the_turn() {
        // B2: the agent's folder-trust dialog shows before the stage message can go in
        let mut r = feature("");
        at_execute(&mut r);
        assert_eq!(r.decide(105, Event::Status(Status::Blocked)), vec![Notify(Notice::Blocked(1))]);
        assert_eq!(r.decide(105 + 3600, Event::Tick), vec![]); // an hour at the dialog: no timeout
        assert_eq!(r.decide(3705, Event::Delivered), vec![]);
        // still idle right after delivery, before the agent picks the message up: not a finished turn
        assert_eq!(r.decide(3706, Event::Status(Status::Idle)), vec![]);
        assert_eq!(turn(&mut r, 3710), vec![Evaluate { step: 1 }]);
    }

    #[test]
    fn unknown_triggers_fallback_only_after_two_minutes() {
        let mut r = Run::new(recipe("", &FEATURE.replace("timeout = \"60s\"", "timeout = \"10m\"")), &all());
        at_execute(&mut r);
        r.decide(101, Event::Status(Status::Working));
        r.decide(102, Event::Status(Status::Unknown));
        assert_eq!(r.decide(102 + 120, Event::Tick), vec![]);
        assert_eq!(r.decide(102 + 121, Event::Tick), vec![send(1, "codex")]);
        assert!(r.trace.iter().any(|e| e.code == "unknown"));
        // any other status clears it
        let mut r = feature("");
        at_execute(&mut r);
        r.decide(102, Event::Status(Status::Unknown));
        r.decide(150, Event::Status(Status::Working));
        assert_eq!(r.decide(102 + 200, Event::Tick), vec![send(1, "codex")]); // 60s stage timeout, not unknown
        assert!(!r.trace.iter().any(|e| e.code == "unknown"));
    }

    #[test]
    fn limit_is_a_trigger_only_when_listed() {
        let mut r = feature("");
        at_execute(&mut r);
        assert_eq!(r.decide(101, Event::Limit { wait: None }), vec![]);
        let mut r = feature("fallback_on = [\"exit\", \"limit\"]");
        at_execute(&mut r);
        assert_eq!(r.decide(101, Event::Limit { wait: None }), vec![send(1, "codex")]);
    }

    /// FR-25 `on_limit = "wait"`: the stage is held for the agent's own reset, then the same pane gets the same message
    #[test]
    fn limit_wait_holds_the_stage_then_resends_to_the_same_agent() {
        let mut r = feature("on_limit = \"wait\"\nfallback_on = [\"exit\", \"limit\"]");
        at_execute(&mut r); // Execute started at t=100, 60s stage timeout
        assert_eq!(r.decide(110, Event::Limit { wait: Some(300) }), vec![]);
        assert_eq!(r.state, State::WaitingReset { step: 1, until: 410, known: true });
        // the wait is not stage time: the 60s stage timeout would have tripped at 160 without it
        assert_eq!(r.recipe.steps[1].timeout_secs, 60);
        assert_eq!(r.decide(409, Event::Tick), vec![]);
        assert_eq!(r.state, State::WaitingReset { step: 1, until: 410, known: true });
        assert_eq!(r.decide(410, Event::Tick), vec![Resend { step: 1, agent: "claude".into() }]);
        assert_eq!(r.state, State::Running);
        assert!(r.trace.iter().any(|e| e.code == "limit") && r.trace.iter().any(|e| e.code == "retry"));
        assert_eq!(turn(&mut r, 411), vec![Evaluate { step: 1 }]);
    }

    /// no reset time from the agent's hook: wait at most 30 minutes, then the chain takes over
    #[test]
    fn limit_wait_without_a_reset_time_falls_back_after_thirty_minutes() {
        let mut r = feature("on_limit = \"wait\"\nfallback_on = [\"exit\", \"limit\"]");
        at_execute(&mut r);
        assert_eq!(r.decide(110, Event::Limit { wait: None }), vec![]);
        assert_eq!(r.state, State::WaitingReset { step: 1, until: 110 + LIMIT_UNKNOWN_SECS, known: false });
        assert_eq!(r.decide(110 + LIMIT_UNKNOWN_SECS - 1, Event::Tick), vec![]);
        assert_eq!(r.decide(110 + LIMIT_UNKNOWN_SECS, Event::Tick), vec![send(1, "codex")]);
    }

    /// a reset that lands after the run's remaining time is not waited for at all
    #[test]
    fn limit_reset_after_the_remaining_time_goes_to_the_chain() {
        let mut r = feature("on_limit = \"wait\"\nfallback_on = [\"exit\", \"limit\"]");
        at_execute(&mut r);
        assert_eq!(r.decide(110, Event::Limit { wait: Some(7200) }), vec![send(1, "codex")]);
    }

    /// the wait counts to the total duration (SEC-30): the 2h cap stops it like any other stage
    #[test]
    fn a_limit_wait_that_runs_into_the_total_duration_halts() {
        let mut r = feature("on_limit = \"wait\"\nfallback_on = [\"exit\", \"limit\"]\ntotal = \"1m\"");
        at_execute(&mut r);
        assert_eq!(r.decide(105, Event::Limit { wait: Some(50) }), vec![]);
        assert_eq!(r.decide(160, Event::Tick), vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::Total));
    }

    #[test]
    fn stop_ends_a_limit_wait_too() {
        let mut r = feature("on_limit = \"wait\"\nfallback_on = [\"exit\", \"limit\"]");
        at_execute(&mut r);
        r.decide(110, Event::Limit { wait: Some(300) });
        assert_eq!(r.decide(200, Event::Stop), vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::Stopped));
    }

    #[test]
    fn cost_cap_stops_and_does_not_move_the_cost_to_another_agent() {
        let mut r = feature("");
        at_execute(&mut r);
        assert_eq!(r.decide(101, Event::CostLimit), vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::Cost));
    }

    /// a check that always fails stops after max_rounds fix rounds, never more
    #[test]
    fn failing_check_stops_at_round_n() {
        for (rounds, want) in [(0, 0), (1, 1), (2, 2), (3, 3), (9, 3)] {
            let mut r = feature(&format!("max_rounds = {rounds}"));
            at_execute(&mut r);
            turn(&mut r, 101);
            r.decide(103, Event::Verdict(true));
            let mut fixes = 0;
            let mut t = 110;
            // shell test fails every time
            let mut acts = r.decide(t, Event::Exit(1));
            while matches!(acts.first(), Some(SendFix { .. })) {
                fixes += 1;
                assert_eq!(acts, vec![SendFix { step: 1, agent: "claude".into(), failed: 2 }]);
                t += 10;
                // the fix turn ends, the checks restart from the first one after Execute
                assert_eq!(turn(&mut r, t), vec![RunShell { step: 2 }]);
                t += 10;
                acts = r.decide(t, Event::Exit(1));
            }
            assert_eq!(fixes, want, "max_rounds {rounds}");
            assert_eq!(r.state, State::Halted(Halt::MaxRounds));
            assert_eq!(acts, vec![Unlock, Notify(Notice::Halted)]);
        }
    }

    #[test]
    fn escalate_moves_execute_to_the_next_agent_and_resets_rounds() {
        let mut r = feature("max_rounds = 1\nafter_max = \"escalate\"");
        at_execute(&mut r);
        turn(&mut r, 101);
        r.decide(103, Event::Verdict(true));
        assert!(matches!(r.decide(110, Event::Exit(1)).first(), Some(SendFix { .. })));
        turn(&mut r, 120);
        assert_eq!(r.decide(130, Event::Exit(1)), vec![send(1, "codex")]);
        assert_eq!(r.round, 0);
        turn(&mut r, 140);
        r.decide(143, Event::Verdict(true));
        // checks now compare against the new worker (codex): scan picks claude
        assert_eq!(r.decide(150, Event::Exit(0)), vec![send(3, "claude")]);
    }

    #[test]
    fn a_check_stage_that_fails_goes_to_a_fix_and_the_checks_run_again() {
        let mut r = feature("");
        at_execute(&mut r);
        turn(&mut r, 101);
        r.decide(103, Event::Verdict(true));
        r.decide(110, Event::Exit(0));
        turn(&mut r, 111);
        assert_eq!(r.decide(113, Event::Verdict(false)), vec![SendFix { step: 1, agent: "claude".into(), failed: 3 }]);
        assert_eq!(turn(&mut r, 120), vec![RunShell { step: 2 }]);
        assert_eq!(r.round, 1);
    }

    #[test]
    fn checker_is_never_the_worker() {
        let only_worker = "[[step]]\nid = \"a\"\nagents = [\"claude\"]\n[[step]]\nid = \"c\"\nkind = \"check\"\nagents = [\"claude\"]\noutput = \"c.md\"\n";
        let mut r = Run::new(recipe("", only_worker), &all());
        r.decide(0, Event::Start);
        turn(&mut r, 1);
        let acts = r.decide(3, Event::Verdict(true));
        assert_eq!(acts, vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::NoChecker(1)));
    }

    #[test]
    fn work_stage_without_its_artifact_stops_for_the_user() {
        let mut r = feature("");
        r.decide(0, Event::Start);
        turn(&mut r, 1);
        r.decide(3, Event::Verdict(false));
        assert_eq!(r.state, State::Halted(Halt::StepFailed(0)));
    }

    #[test]
    fn stage_without_an_installed_agent_halts_at_start() {
        let mut r = Run::new(recipe("", FEATURE), &["codex".to_string()]); // plan wants claude only
        assert_eq!(r.decide(0, Event::Start), vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::NoAgent(0)));
    }

    #[test]
    fn total_duration_is_a_hard_stop() {
        let mut r = feature("total = \"1m\"");
        r.decide(0, Event::Start);
        r.decide(1, Event::Status(Status::Working));
        assert_eq!(r.decide(59, Event::Tick), vec![]);
        assert_eq!(r.decide(60, Event::Tick), vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::Total));
    }

    #[test]
    fn recipe_cannot_raise_sec30_limits_even_if_built_by_hand() {
        let mut rec = recipe("", FEATURE);
        rec.max_rounds = 99;
        rec.total_secs = 99 * 3600;
        rec.steps[1].agents = ["claude", "codex", "omp", "opencode"].map(String::from).to_vec();
        let r = Run::new(rec, &all());
        assert_eq!((r.recipe.max_rounds, r.recipe.total_secs, r.recipe.steps[1].agents.len()), (3, 7200, 3));
    }

    #[test]
    fn stop_halts_from_anywhere_and_ends_are_final() {
        for before in 0..3 {
            let mut r = feature("");
            if before > 0 {
                at_execute(&mut r);
            }
            if before > 1 {
                r.decide(101, Event::Status(Status::Blocked));
            }
            assert_eq!(r.decide(200, Event::Stop), vec![Unlock, Notify(Notice::Halted)]);
            assert_eq!(r.state, State::Halted(Halt::Stopped));
            for ev in [Event::Start, Event::GateOk, Event::Release, Event::Tick, Event::Verdict(true), Event::Exit(0)] {
                assert_eq!(r.decide(300, ev), vec![]);
            }
            assert_eq!(r.state, State::Halted(Halt::Stopped));
        }
    }

    #[test]
    fn takeover_holds_everything_and_release_judges_what_is_there() {
        let mut r = feature("");
        at_execute(&mut r);
        r.decide(101, Event::Status(Status::Working));
        assert_eq!(r.decide(110, Event::Takeover), vec![Unlock]);
        assert_eq!(r.state, State::TakenOver);
        for ev in [Event::Tick, Event::Exit(1), Event::Status(Status::Idle), Event::GateOk, Event::Verdict(true)] {
            assert_eq!(r.decide(99999, ev), vec![]);
        }
        assert_eq!(r.state, State::TakenOver);
        // no clock ran while the user drove the pane: the 60s stage timeout still has 50s
        assert_eq!(r.decide(100000, Event::Release), vec![Evaluate { step: 1 }]);
        assert_eq!(r.decide(100001, Event::Verdict(true)), vec![RunShell { step: 2 }]);
        // a shell stage cannot be taken over
        assert_eq!(r.decide(100002, Event::Takeover), vec![]);
        assert_eq!(r.state, State::Running);
    }

    #[test]
    fn stale_events_do_nothing() {
        let mut r = feature("");
        assert_eq!(r.decide(0, Event::Verdict(true)), vec![]); // before start
        r.decide(0, Event::Start);
        assert_eq!(r.decide(1, Event::Verdict(true)), vec![]); // not evaluating
        assert_eq!(r.decide(2, Event::Status(Status::Idle)), vec![]); // never seen working
        turn(&mut r, 3);
        assert_eq!(r.decide(5, Event::Status(Status::Idle)), vec![]); // already evaluating
    }

    #[test]
    fn shell_timeout_halts_and_shell_ignores_pane_status() {
        let text = "[[step]]\nid = \"a\"\nagents = [\"claude\"]\n[[step]]\nid = \"t\"\nkind = \"check\"\nshell = true\ntimeout = \"30s\"\n";
        let mut r = Run::new(recipe("", text), &all());
        r.decide(0, Event::Start);
        turn(&mut r, 1);
        assert_eq!(r.decide(3, Event::Verdict(true)), vec![RunShell { step: 1 }]);
        assert_eq!(r.decide(4, Event::Status(Status::Idle)), vec![]);
        assert_eq!(r.decide(40, Event::Tick), vec![Unlock, Notify(Notice::Halted)]);
        assert_eq!(r.state, State::Halted(Halt::Timeout(1)));
    }

    #[test]
    fn work_stage_after_ship_runs_after_the_gate() {
        let text = "[[step]]\nid = \"a\"\nagents = [\"claude\"]\n[[step]]\nid = \"s\"\nhuman = true\n[[step]]\nid = \"laporan\"\nagents = [\"codex\"]\noutput = \"laporan.md\"\n";
        let mut r = Run::new(recipe("", text), &all());
        r.decide(0, Event::Start);
        turn(&mut r, 1);
        assert_eq!(r.decide(3, Event::Verdict(true)), vec![Notify(Notice::Gate(1))]);
        assert_eq!(r.decide(9, Event::GateOk), vec![send(2, "codex")]);
        turn(&mut r, 10);
        assert_eq!(r.decide(12, Event::Verdict(true)), vec![Unlock, Notify(Notice::Done)]);
    }

    #[test]
    fn criteria_without_proof_are_never_proven() {
        let req = "# Tugas\nbuat login\n## Kriteria terima\n- login jalan [bukti: hasil.md]\n- error tampil\n- tes lulus [bukti: test.log, hasil.md]\n* tanpa nama bukti [bukti: ]\n## Lain\n- bukan kriteria\n";
        let has = |n: &str| n == "hasil.md" || n == "test.log";
        let none: &[String] = &[];
        let c = criteria(req, has, none);
        let got: Vec<(&str, &str)> = c.iter().map(|c| (c.text.as_str(), c.status)).collect();
        assert_eq!(got, [("login jalan", "proven"), ("error tampil", "untested"), ("tes lulus", "proven"), ("tanpa nama bukti", "untested")]);
        // the artifact is missing = not tested; the last test failed = failed, even though the log exists
        assert_eq!(criteria(req, |_| false, none)[0].status, "untested");
        let test_failed = ["test.log".to_string()];
        assert_eq!(criteria(req, has, &test_failed)[2].status, "failed");
        assert_eq!(criteria(req, has, &test_failed)[0].status, "proven");
        // TECH 68: any failed stage's artifact, not just test.log: security.md holding FAIL proves nothing
        assert_eq!(criteria(req, has, &["hasil.md".to_string()])[0].status, "failed");
        assert!(criteria("# Tugas\n- bukan di bagian kriteria", has, none).is_empty());
        // a path is not an artifact name
        assert_eq!(criteria("## Kriteria\n- x [bukti: ../a, .b]", |_| true, none)[0].status, "untested");
    }
}
