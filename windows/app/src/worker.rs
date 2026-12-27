//! The worker: every decision of the program, as a plain state machine. Things that happened go in with the time in
//! seconds, things to do come out, and Windows is reached through Desktop alone.

use cmdime_core::gesture::{Arbiter, KeyEvent};
use cmdime_core::model::{Config, SlotId};

use crate::keys::{self, CtrlKeys};
use crate::plan::{self, Plan};
use crate::queue::{Next, Queue, Seen};
use crate::shared;
use crate::sources::{self, Layout, Listing, Target};

/// The layout of the window in front is read this often after a request, for this long.
const LOOK_EVERY: f64 = 0.010;
const GIVE_UP_AFTER: f64 = 2.0;
/// And this often when it has not come by then: it may still come.
const LOOK_LATER: f64 = 0.100;

/// A top-level window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window(pub isize);

/// What the worker reads and asks of Windows itself. None of it waits.
pub trait Desktop {
    fn front(&self) -> Option<Window>;
    /// The layout of the thread that has the focus in this window.
    fn layout_in(&self, window: Window) -> Option<Layout>;
    /// Whether Windows has this layout loaded. It unloads one with the last input source that runs on it.
    fn has(&self, layout: Layout) -> bool;
    /// Asks a window to change its layout. Success only means that the request is on its way.
    fn ask(&self, window: Window, layout: Layout) -> Result<(), String>;
}

/// Whoever waits for the answer to a command.
pub type Caller = u64;

#[derive(Clone, Debug)]
pub enum Input {
    Seen {
        seen: Seen,
        happened_at: f64,
    },
    /// Keys may have gone by unseen: the queue was full, the hook was installed again, the screen was locked, the
    /// machine slept, or a window with more rights was in front.
    Missed,
    /// The settings file has new contents, or can no longer be read.
    File(Result<Vec<u8>, String>),
    Sources(Listing),
    /// A window has come to the front. It may have left again by now.
    Front(Option<Window>),
    Switch {
        slot: String,
        caller: Caller,
    },
    Status {
        caller: Caller,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    /// Say on the screen that this window has this layout.
    Show {
        window: Window,
        layout: Layout,
    },
    /// Another window came to the front since.
    Hide,
    /// What is in force changed.
    Plan(Plan),
    /// List the input sources again: one may have been added meanwhile.
    ListSources,
    Answer {
        caller: Caller,
        is_done: bool,
        text: String,
    },
    Log(String),
}

/// Gives the worker what waits for it, and before every key all that the other threads have found out by then: a list of
/// the sources that waits there is newer than the one in force.
pub fn hand_over(mut others: impl FnMut() -> Option<Input>, keys: &Queue, mut to: impl FnMut(Input)) {
    loop {
        // In this order. The other way round, a list that came just before the key would count after it.
        let next = keys.take();
        while let Some(input) = others() {
            to(input);
        }
        match next {
            Some(Next::Seen(seen, happened_at)) => to(Input::Seen { seen, happened_at: happened_at as f64 / 1e6 }),
            Some(Next::Missed) => to(Input::Missed),
            None => return,
        }
    }
}

/// A request on its way.
#[derive(Debug)]
struct Request {
    window: Window,
    target: Target,
    gives_up_at: f64,
    looks_at: f64,
    /// Whether the outcome was told, on the screen and to the caller, and the layout that was told.
    is_told: bool,
    told: Option<Layout>,
    caller: Option<Caller>,
}

#[derive(Debug)]
pub struct Worker {
    arbiter: Arbiter,
    ctrl_keys: CtrlKeys,
    config: Option<Config>,
    /// Why the file that is there now is not in force.
    file_problem: Option<String>,
    listing: Listing,
    plan: Plan,
    request: Option<Request>,
    /// The window for which something was last shown.
    shown: Option<Window>,
    /// How often a window was asked for a layout.
    asked: u64,
}

impl Default for Worker {
    fn default() -> Self {
        Worker {
            arbiter: Arbiter::default(),
            ctrl_keys: CtrlKeys::default(),
            config: None,
            file_problem: None,
            listing: Err("not asked yet".into()),
            plan: Plan::default(),
            request: None,
            shown: None,
            asked: 0,
        }
    }
}

impl Worker {
    pub fn handle(&mut self, now: f64, input: Input, desktop: &impl Desktop, out: &mut Vec<Output>) {
        match input {
            Input::Seen { seen: Seen::Key { key, is_down, before }, happened_at } => {
                if !self.ctrl_keys.allow(key, is_down, before, happened_at) {
                    self.arbiter.interrupted();
                    if is_down {
                        return;
                    }
                }
                if let Some(event) = keys::event(key, is_down, before, happened_at, now) {
                    self.key(now, &event, desktop, out);
                }
            }
            Input::Seen { seen, .. } => self.arbiter.pointer_used(seen == Seen::Click),
            Input::Missed => {
                self.arbiter.interrupted();
                self.ctrl_keys.missed();
            }
            Input::File(file) => {
                self.read(file, out);
                self.plan_again(out);
            }
            Input::Sources(listing) => {
                self.listing = listing;
                self.plan_again(out);
            }
            Input::Front(front) => {
                // The notice of the window that is in front already may be late, and says nothing new.
                if self.request.as_ref().is_some_and(|request| front != Some(request.window)) {
                    self.end("another window came to the front", out);
                }
                // This one was there already when it was shown, and has left since, whichever window is in front by now.
                if self.shown.is_some() && front != self.shown {
                    self.shown = None;
                    out.push(Output::Hide);
                }
            }
            Input::Switch { slot, caller } => self.command(now, &slot, caller, desktop, out),
            Input::Status { caller } => {
                let text = self.status();
                out.push(Output::Answer { caller, is_done: self.plan.problems.is_empty(), text });
            }
        }
    }

    fn key(&mut self, now: f64, event: &KeyEvent, desktop: &impl Desktop, out: &mut Vec<Output>) {
        let verdict = self.arbiter.handle(event);
        for fired in verdict.fired() {
            let slot = self.arbiter.bindings()[fired.binding].action.role.clone();
            if let Some(target) = slot.and_then(|slot| self.target_of(&slot)) {
                self.switch(now, target, None, desktop, out);
            }
        }
    }

    fn target_of(&self, slot: &SlotId) -> Option<Target> {
        self.plan.slots.iter().find(|known| known.id == *slot)?.target.clone().ok()
    }

    fn command(&mut self, now: f64, slot: &str, caller: Caller, desktop: &impl Desktop, out: &mut Vec<Output>) {
        let known = self.config.as_ref().and_then(|config| config.slot_matching(slot)).map(|slot| slot.id.clone());
        let slot = known.and_then(|id| self.plan.slots.iter().find(|known| known.id == id));
        let problem = match slot.map(|slot| slot.target.clone()) {
            Some(Ok(target)) => return self.switch(now, target, Some(caller), desktop, out),
            Some(Err(why)) => why,
            None => {
                let known: Vec<&str> = self.plan.slots.iter().map(|slot| slot.id.0.as_str()).collect();
                format!("there is no such slot. Slots: {}", known.join(", "))
            }
        };
        out.push(Output::Answer { caller, is_done: false, text: problem });
    }

    /// Asks the window in front for a layout, once, and begins to watch it. A request that is still on its way is
    /// not waited for any more; both are asked for, in this order.
    fn switch(
        &mut self,
        now: f64,
        target: Target,
        caller: Option<Caller>,
        desktop: &impl Desktop,
        out: &mut Vec<Output>,
    ) {
        // Before anything else: the next letter may be on its way to the same window. The list can be a second older than
        // what Windows has, and right after a layout is gone a request for it takes the window to some other language.
        let is_there = desktop.has(target.layout);
        let front = desktop.front().filter(|_| is_there);
        let asked = front.map(|window| desktop.ask(window, target.layout).map(|()| window));
        self.asked += u64::from(asked.is_some());
        self.end("another switch came after it", out);
        let problem = match asked {
            Some(Ok(window)) => {
                self.request = Some(Request {
                    window,
                    target,
                    gives_up_at: now + GIVE_UP_AFTER,
                    looks_at: now,
                    is_told: false,
                    told: None,
                    caller,
                });
                return self.tick(now, desktop, out);
            }
            Some(Err(why)) => format!("the window in front does not take the request: {why}"),
            None if !is_there => {
                out.push(Output::ListSources);
                "Windows has taken its layout away".into()
            }
            None => "no window is in front".into(),
        };
        out.push(Output::Log(format!("switch to {}: {problem}", target.name)));
        out.extend(caller.map(|caller| Output::Answer { caller, is_done: false, text: problem }));
    }

    /// When tick wants to be called.
    pub fn next_tick(&self) -> Option<f64> {
        self.request.as_ref().map(|request| request.looks_at)
    }

    /// Looks at the window that was asked, when it is time.
    pub fn tick(&mut self, now: f64, desktop: &impl Desktop, out: &mut Vec<Output>) {
        let Some(request) = self.request.as_mut().filter(|request| now >= request.looks_at) else { return };
        if desktop.front() != Some(request.window) {
            return self.end("another window came to the front", out);
        }
        let layout = desktop.layout_in(request.window);
        let has_arrived = layout == Some(request.target.layout);
        let is_late = now >= request.gives_up_at;
        request.looks_at = if is_late { now + LOOK_LATER } else { (now + LOOK_EVERY).min(request.gives_up_at) };
        if !has_arrived && (!is_late || request.is_told && request.told == layout) {
            return;
        }
        let (window, target) = (request.window, request.target.name.clone());
        let is_first = !std::mem::replace(&mut request.is_told, true);
        request.told = layout;
        let caller = request.caller.take();
        if has_arrived {
            self.request = None;
        }
        let name = layout.map_or("an unknown layout".into(), |layout| sources::name_of(layout, &self.listing));
        let is_shown = self.config.as_ref().is_some_and(|config| config.shows_indicator);
        if let Some(layout) = layout.filter(|_| is_shown) {
            self.shown = Some(window);
            out.push(Output::Show { window, layout });
        }
        out.extend(caller.map(|caller| Output::Answer { caller, is_done: has_arrived, text: name.clone() }));
        if !has_arrived {
            out.push(Output::Log(format!("switch to {target}: the window has {name}")));
        }
        if is_first {
            out.push(Output::ListSources);
        }
    }

    /// Nothing more is shown for the request on its way.
    fn end(&mut self, why: &str, out: &mut Vec<Output>) {
        let Some(request) = self.request.take() else { return };
        if !request.is_told {
            out.push(Output::ListSources);
        }
        out.extend(request.caller.map(|caller| Output::Answer { caller, is_done: false, text: why.into() }));
    }

    fn read(&mut self, file: Result<Vec<u8>, String>, out: &mut Vec<Output>) {
        match file.and_then(|file| shared::read(&file)) {
            Ok((config, _)) => {
                self.config = Some(config);
                self.file_problem = None;
            }
            Err(reason) => {
                let instead =
                    if self.config.is_some() { "the settings from before stay" } else { "no key does anything" };
                self.file_problem = Some(format!("settings file: {reason}; {instead}"));
            }
        }
        out.push(Output::Log(self.file_problem.clone().unwrap_or("settings read".into())));
    }

    fn plan_again(&mut self, out: &mut Vec<Output>) {
        let mut plan = self.config.as_ref().map(|config| plan::plan(config, &self.listing)).unwrap_or_default();
        plan.problems.splice(0..0, self.file_problem.clone());
        if plan == self.plan {
            return;
        }
        if plan.bindings != self.plan.bindings {
            self.arbiter.set_bindings(plan.bindings.clone(), true);
        }
        for problem in plan.problems.iter().filter(|problem| !self.plan.problems.contains(problem)) {
            out.push(Output::Log(format!("off: {problem}")));
        }
        self.plan = plan.clone();
        out.push(Output::Plan(plan));
    }

    fn status(&self) -> String {
        let mut text = String::new();
        for slot in &self.plan.slots {
            let what = slot.target.as_ref().map_or("off", |target| target.name.as_str());
            text += &format!("{}: {} ({what})\n", slot.key_text(), slot.name);
        }
        for problem in &self.plan.problems {
            text += &format!("off: {problem}\n");
        }
        text + &format!("windows were asked for a layout {} times\n", self.asked)
    }
}
