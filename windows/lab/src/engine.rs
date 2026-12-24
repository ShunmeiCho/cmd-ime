//! Runs attempts. Everything that touches the machine goes through Desk, so the order of checks
//! and key presses can be tested without Windows.

use serde_json::Value;

use crate::judge::{normalise, settled_text};
use crate::model::{Baseline, Call, Commit, FocusCheck, KeyEvent, Path, Raw, ReadBack, Session, StateReading};
use crate::protocol::{Pair, Protocol, Start, scan_code, scan_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// Window, focused control and document name; cheap enough between the switch and the first key.
    Quick,
    /// Also the focused element inside the window.
    Full,
}

pub trait Desk {
    fn now_us(&mut self) -> u64;
    fn sleep_us(&mut self, us: u64);
    /// Why a person wants the run to stop: a real key was pressed or the mouse moved.
    fn human(&mut self) -> Option<String>;
    fn session(&mut self) -> Session;
    /// The focus is still in our own test document.
    fn focus(&mut self, depth: Depth) -> Result<(), String>;
    /// Presses and releases one key in a single injection; returns the events inserted.
    fn press(&mut self, scan: u16) -> u32;
    /// The switch under test.
    fn switch(&mut self, path: Path, target: &str) -> Vec<Call>;
    /// Selects an input source as preparation, by whatever works.
    fn select(&mut self, source: &str) -> Result<(), String>;
    fn state(&mut self) -> StateReading;
    /// The whole test document.
    fn read(&mut self) -> Result<String, String>;
    fn commit(&mut self, text: &str) -> Commit;
    /// Composition messages since the last call, where the application reports them.
    fn composition(&mut self) -> Option<Vec<Value>>;
    /// Replaces the text field by one that was never typed into.
    fn renew(&mut self) -> Result<(), String>;
}

/// One attempt to make.
#[derive(Clone, Debug)]
pub struct Trial<'a> {
    pub path: Path,
    pub pair: &'a Pair,
    pub start: Start,
    pub interval_ms: u32,
    /// The mode reading of the target while it types its own language, once known.
    pub native_mode: Option<String>,
}

/// The run has to end here.
#[derive(Clone, Debug, PartialEq)]
pub enum Halt {
    /// The focus left the test document. The attempt is recorded, as invalid.
    Focus(Box<Raw>, String),
    /// Somebody intervened. The attempt stays without an end line.
    Human(String),
}

/// Makes one attempt. The raw record is complete unless the preparation failed; then the baseline
/// says so and nothing was switched.
pub fn attempt(desk: &mut dyn Desk, protocol: &Protocol, trial: &Trial) -> Result<Raw, Halt> {
    let mut run = Run { desk, protocol, trial, raw: Raw { focus: Some(Vec::new()), ..Raw::default() } };
    run.whole()?;
    Ok(run.raw)
}

struct Run<'a> {
    desk: &'a mut dyn Desk,
    protocol: &'a Protocol,
    trial: &'a Trial<'a>,
    raw: Raw,
}

/// How often the focus is looked at while nothing else happens.
const WATCH_US: u64 = 10_000;
/// Time an input source gets to take effect during preparation.
const PREPARE_US: u64 = 500_000;

impl Run<'_> {
    fn whole(&mut self) -> Result<(), Halt> {
        self.check("start", Depth::Full)?;
        self.raw.session = Some(self.desk.session());
        let Some(before) = self.prepare()? else { return Ok(()) };
        // The baseline may have composed too.
        self.desk.composition();

        let switched = self.switch()?;
        self.wait_until("interval", switched + u64::from(self.trial.interval_ms) * 1000)?;
        self.raw.state_before = Some(self.desk.state());
        self.type_probe()?;
        self.read_back(&before)?;
        self.raw.state_after = Some(self.desk.state());
        self.check("end", Depth::Full)?;
        self.clean_up()
    }

    /// Stops for a person first, then for a lost focus. Nothing is pressed without passing here.
    fn check(&mut self, step: &str, depth: Depth) -> Result<(), Halt> {
        if let Some(why) = self.desk.human() {
            return Err(Halt::Human(why));
        }
        let result = self.desk.focus(depth);
        let at_us = self.desk.now_us();
        let checks = self.raw.focus.get_or_insert_default();
        checks.push(FocusCheck {
            step: step.into(),
            ok: result.is_ok(),
            why: result.as_ref().err().cloned(),
            at_us: Some(at_us),
        });
        result.map_err(|why| Halt::Focus(Box::new(self.raw.clone()), why))
    }

    fn wait_until(&mut self, step: &str, until: u64) -> Result<(), Halt> {
        loop {
            let left = until.saturating_sub(self.desk.now_us());
            if left == 0 {
                return Ok(());
            }
            self.desk.sleep_us(left.min(WATCH_US));
            self.check(step, Depth::Quick)?;
        }
    }

    fn wait(&mut self, step: &str, us: u64) -> Result<(), Halt> {
        let until = self.desk.now_us() + us;
        self.wait_until(step, until)
    }

    fn press(&mut self, key: &str, step: &str, depth: Depth) -> Result<(u16, u64, u32), Halt> {
        let scan = scan_code(key).unwrap_or_else(|| unreachable!("the protocol was checked: {key}"));
        self.check(step, depth)?;
        let at_us = self.desk.now_us();
        Ok((scan, at_us, self.desk.press(scan)))
    }

    /// Brings the source to the start state. Returns the document as it is before the switch, or
    /// None when the start state was not reached.
    fn prepare(&mut self) -> Result<Option<String>, Halt> {
        let pair = self.trial.pair;
        let held = self.trial.path == Path::Held;
        self.raw.baseline = Some(Baseline { text: None, state: None });
        if self.trial.start == Start::Fresh && self.desk.renew().is_err() {
            return Ok(None);
        }
        if self.trial.start == Start::LatinMode && !self.enter_latin_mode()? {
            return Ok(None);
        }
        let source = if held { &pair.target } else { &pair.source };
        let already_there = held && self.trial.start == Start::LatinMode;
        if !already_there && self.desk.select(source).is_err() {
            return Ok(None);
        }
        self.wait("prepare", PREPARE_US)?;

        let Ok(mut document) = self.desk.read() else { return Ok(None) };
        let mut text = None;
        if !held && self.trial.start != Start::Fresh {
            let source = &self.protocol.sources[source];
            for key in &source.baseline_keys {
                self.press(key, "baseline", Depth::Full)?;
                self.wait("baseline", self.gap())?;
            }
            let typed = self.watch_baseline(&document, &source.baseline_text)?;
            document += typed.as_deref().unwrap_or_default();
            text = typed;
        }
        let good = held
            || self.trial.start == Start::Fresh
            || text.as_deref().map(normalise).as_ref() == Some(&self.protocol.sources[source].baseline_text);
        self.raw.baseline = Some(Baseline { text, state: Some(self.desk.state()) });
        if !good {
            // Whatever is still being composed must not run into the next attempt.
            self.press("esc", "clean up", Depth::Full)?;
            return Ok(None);
        }
        Ok(Some(document))
    }

    /// What the baseline keys added, as soon as it is what they should add.
    fn watch_baseline(&mut self, before: &str, wanted: &str) -> Result<Option<String>, Halt> {
        let until = self.desk.now_us() + u64::from(self.protocol.settle.timeout_ms) * 1000;
        loop {
            let added = self.added(before);
            let done = added.as_deref().map(normalise).as_deref() == Some(wanted);
            if done || self.desk.now_us() >= until {
                return Ok(added);
            }
            self.wait("baseline", u64::from(self.protocol.settle.poll_ms) * 1000)?;
        }
    }

    fn added(&mut self, before: &str) -> Option<String> {
        self.desk.read().ok()?.strip_prefix(before).map(str::to_string)
    }

    fn gap(&self) -> u64 {
        u64::from(self.protocol.key_gap_ms) * 1000
    }

    fn switch(&mut self) -> Result<u64, Halt> {
        self.check("switch", Depth::Full)?;
        let calls = match self.trial.path {
            Path::Held => Vec::new(),
            Path::NotSwitched => {
                let now = self.desk.now_us();
                vec![Call {
                    api: "pretend".into(),
                    ret: "0x1".into(),
                    last_error: None,
                    args: None,
                    at_us: now,
                    done_us: now,
                }]
            }
            path => self.desk.switch(path, &self.trial.pair.target),
        };
        let done = calls.last().map(|call| call.done_us);
        self.raw.calls = Some(calls);
        Ok(done.unwrap_or_else(|| self.desk.now_us()))
    }

    fn type_probe(&mut self) -> Result<(), Halt> {
        let keys = &self.trial.pair.keys;
        self.raw.keys = Some(Vec::new());
        self.raw.events_expected = Some(2 * keys.len() as u32);
        self.raw.events_injected = Some(0);
        for (index, key) in keys.iter().enumerate() {
            // The full check takes milliseconds, which would stretch a short interval.
            let depth = if index == 0 { Depth::Quick } else { Depth::Full };
            let (scan, at_us, injected) = self.press(key, &format!("key {}", index + 1), depth)?;
            let events = self.raw.keys.get_or_insert_default();
            events.extend([false, true].map(|up| KeyEvent { scan: scan_name(scan), up, at_us }));
            *self.raw.events_injected.get_or_insert(0) += injected;
            if index + 1 == keys.len() {
                self.raw.commit_at_us = Some(at_us);
            } else {
                self.wait("probe", self.gap())?;
            }
        }
        Ok(())
    }

    fn read_back(&mut self, before: &str) -> Result<(), Halt> {
        let settle = &self.protocol.settle;
        let until = self.desk.now_us() + u64::from(settle.timeout_ms) * 1000;
        self.raw.reads = Some(Vec::new());
        loop {
            self.wait("read", u64::from(settle.poll_ms) * 1000)?;
            let text = self.added(before);
            let at_us = self.desk.now_us();
            let reads = self.raw.reads.get_or_insert_default();
            reads.push(ReadBack { at_us, ok: text.is_some(), text });
            let settled = settled_text(&self.raw, settle);
            if settled.is_some() || at_us >= until {
                self.raw.commit = Some(self.desk.commit(settled.as_deref().unwrap_or_default()));
                self.raw.composition = self.desk.composition();
                return Ok(());
            }
        }
    }

    fn clean_up(&mut self) -> Result<(), Halt> {
        if !self.raw.commit.as_ref().is_some_and(|commit| commit.confirmed) {
            self.press("esc", "clean up", Depth::Full)?;
            self.wait("clean up", self.gap())?;
        }
        if self.trial.start == Start::LatinMode {
            self.leave_latin_mode()?;
        }
        Ok(())
    }

    fn mode_key(&self) -> Option<&str> {
        self.protocol.sources[&self.trial.pair.target].mode_key.as_deref()
    }

    /// Selects the target and presses its mode key until its mode is no longer the native one.
    fn enter_latin_mode(&mut self) -> Result<bool, Halt> {
        if self.trial.native_mode.is_none() || self.mode_key().is_none() {
            return Ok(false);
        }
        if self.desk.select(&self.trial.pair.target).is_err() {
            return Ok(false);
        }
        self.wait("prepare", PREPARE_US)?;
        self.toggle_mode_while(|mode, native| mode == native)
    }

    fn leave_latin_mode(&mut self) -> Result<(), Halt> {
        if self.desk.select(&self.trial.pair.target).is_ok() {
            self.wait("clean up", PREPARE_US)?;
            self.toggle_mode_while(|mode, native| mode != native)?;
        }
        Ok(())
    }

    /// One press at most; returns whether the mode is where it should be afterwards.
    fn toggle_mode_while(&mut self, wrong: fn(&str, &str) -> bool) -> Result<bool, Halt> {
        let (Some(native), Some(key)) = (self.trial.native_mode.clone(), self.mode_key()) else {
            return Ok(false);
        };
        let key = key.to_string();
        let is_wrong = |mode: Option<String>| mode.map(|mode| wrong(&mode, &native));
        match is_wrong(self.desk.state().mode) {
            None => return Ok(false),
            Some(false) => return Ok(true),
            Some(true) => {}
        }
        self.press(&key, "mode key", Depth::Full)?;
        self.wait("mode key", PREPARE_US)?;
        Ok(is_wrong(self.desk.state().mode) == Some(false))
    }
}
