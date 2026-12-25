//! Runs attempts. Everything that touches the machine goes through Desk, so the order of checks
//! and key presses can be tested without Windows.

use serde_json::Value;

use crate::clock::Stamp;
use crate::judge::{lost_focus, normalise, settled_text, starts_new_line};
use crate::model::{Call, FocusCheck, Path, Raw, ReadBack, Reading, Start, known, reading};
use crate::protocol::{Pair, Protocol, scan_code};

/// Where the next key would go.
#[derive(Clone, Debug, PartialEq)]
pub struct Focus {
    pub window: String,
    pub control: String,
    pub document: String,
    /// Why that is not our own test document.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub confirmed: bool,
    pub evidence: String,
}

/// Why the test document cannot be asked. Nothing turns into one of the two by itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Unread {
    /// Something else turned out to have the focus, even if only for that moment.
    Focus(String),
    Failed(String),
}

pub trait Desk {
    /// The time of day when the run began, plus a clock that is never set.
    fn now(&mut self) -> Stamp;
    fn sleep_us(&mut self, us: u64);
    /// Why a person wants the run to stop: a real key was pressed or the mouse moved.
    fn human(&mut self) -> Option<String>;
    /// Somebody could type here: the desktop is ours and not locked.
    fn interactive(&mut self) -> bool;
    /// Whether the target window has more rights than the tool, in the words of the model.
    fn permission(&mut self) -> String;
    fn focus(&mut self) -> Focus;
    /// Presses and releases one key in a single injection; returns the events inserted.
    fn press(&mut self, scan: u16) -> u32;
    /// The switch under test.
    fn switch(&mut self, path: Path, target: &str) -> Vec<Call>;
    /// Selects an input source as preparation, by whatever works.
    fn select(&mut self, source: &str) -> Result<(), String>;
    /// The state of the target thread, and the numbers behind its mode where there are any.
    fn state(&mut self) -> (Reading, Option<Value>);
    /// The whole test document.
    fn read(&mut self) -> Result<String, Unread>;
    /// None for an application that does not say.
    fn commit(&mut self) -> Result<Option<Commit>, Unread>;
    /// What the window noted since the last call: composition messages, and that it lost the focus. None for
    /// an application that does not report them.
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
    pub delay_ms: u32,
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

/// Makes a series of attempts. When the target is active from the start, it is selected once,
/// before the first of them, and then left alone.
pub fn series(desk: &mut dyn Desk, protocol: &Protocol, trial: &Trial, count: usize) -> Result<Vec<Raw>, Halt> {
    (0..count).map(|index| run(desk, protocol, trial, index > 0)).collect()
}

pub fn attempt(desk: &mut dyn Desk, protocol: &Protocol, trial: &Trial) -> Result<Raw, Halt> {
    run(desk, protocol, trial, false)
}

/// Makes one attempt. A preparation that failed is not an error: the baseline says so, nothing was
/// switched, and what was not reached is recorded as not reached.
fn run(desk: &mut dyn Desk, protocol: &Protocol, trial: &Trial, continues: bool) -> Result<Raw, Halt> {
    let nothing = || Some(reading(None, None, None));
    let raw = Raw {
        focus: Some(Vec::new()),
        baseline_text: Some(String::new()),
        baseline_state: nothing(),
        returns: Some(Vec::new()),
        pre: nothing(),
        post: nothing(),
        scancodes: Some(Vec::new()),
        expected_events: Some(2 * trial.pair.keys.len() as u32),
        injected_events: Some(0),
        reads: Some(Vec::new()),
        stable: Some(false),
        committed: Some(false),
        commit_evidence: Some("not reached".into()),
        ..Raw::default()
    };
    let mut run = Run { desk, protocol, trial, continues, raw };
    run.raw.permission = Some(run.desk.permission());
    run.raw.composition = run.desk.composition();
    run.whole()?;
    Ok(run.raw)
}

struct Run<'a> {
    desk: &'a mut dyn Desk,
    protocol: &'a Protocol,
    trial: &'a Trial<'a>,
    /// The attempt before this one left everything as it was.
    continues: bool,
    raw: Raw,
}

/// How often the focus is looked at while nothing else happens.
const WATCH_US: u64 = 10_000;
/// Time an input source gets to take effect during preparation.
const PREPARE_US: u64 = 500_000;

impl Run<'_> {
    fn whole(&mut self) -> Result<(), Halt> {
        self.check("start")?;
        let Some(before) = self.prepare()? else { return Ok(()) };
        let switched = self.switch()?;
        self.wait_until("delay", switched.after(u64::from(self.trial.delay_ms) * 1000))?;
        self.raw.pre = Some(self.state());
        self.type_probe()?;
        self.read_back(&before)?;
        self.raw.post = Some(self.state());
        self.check("end")?;
        self.clean_up()
    }

    /// The state for the record, with the numbers behind it.
    fn state(&mut self) -> Reading {
        let (state, numbers) = self.desk.state();
        if let Some(numbers) = numbers {
            self.raw.mode_numbers.get_or_insert_default().push(numbers);
        }
        state
    }

    /// Where the focus is, and, where the window can tell, whether it was away since the last check. Nothing
    /// is pressed without passing here.
    fn check(&mut self, step: &str) -> Result<(), Halt> {
        if let Some(noted) = self.desk.composition() {
            self.raw.composition.get_or_insert_default().extend(noted);
        }
        let away = self.raw.composition.as_deref().is_some_and(lost_focus);
        self.look(step, away.then(|| "the window lost the focus since the last check".into()))
    }

    /// Stops for a person first, then for a lost focus. One that was found elsewhere counts as lost, also when
    /// it is back by now.
    fn look(&mut self, step: &str, found: Option<String>) -> Result<(), Halt> {
        self.nobody()?;
        let Focus { window, control, document, problem } = self.desk.focus();
        let problem = found.or(problem);
        let time = Some(self.desk.now());
        // The other program may have taken its time to answer.
        self.nobody()?;
        let check = FocusCheck {
            step: Some(step.into()),
            ok: Some(problem.is_none()),
            window: Some(window),
            control: Some(control),
            document: Some(document),
            why: problem.clone(),
            time,
        };
        self.raw.focus.get_or_insert_default().push(check);
        match problem {
            None => Ok(()),
            Some(why) => Err(Halt::Focus(Box::new(self.raw.clone()), why)),
        }
    }

    fn nobody(&mut self) -> Result<(), Halt> {
        self.desk.human().map_or(Ok(()), |why| Err(Halt::Human(why)))
    }

    /// What the document answered; None when it could not be asked.
    fn answer<T>(&mut self, step: &str, answer: Result<T, Unread>) -> Result<Option<T>, Halt> {
        match answer {
            Ok(value) => Ok(Some(value)),
            Err(Unread::Failed(_)) => Ok(None),
            Err(Unread::Focus(why)) => self.look(step, Some(why)).map(|()| None),
        }
    }

    fn read(&mut self, step: &str) -> Result<Option<String>, Halt> {
        let answer = self.desk.read();
        self.answer(step, answer)
    }

    fn wait_until(&mut self, step: &str, until: Stamp) -> Result<(), Halt> {
        loop {
            if self.desk.now() >= until {
                return Ok(());
            }
            self.look(step, None)?;
            let left = until.since(self.desk.now());
            self.desk.sleep_us(left.min(WATCH_US));
        }
    }

    fn wait(&mut self, step: &str, us: u64) -> Result<(), Halt> {
        let until = self.desk.now().after(us);
        self.wait_until(step, until)
    }

    fn press(&mut self, key: &str, step: &str) -> Result<(u16, Stamp, u32), Halt> {
        let scan = scan_code(key).unwrap_or_else(|| unreachable!("the protocol was checked: {key}"));
        self.check(step)?;
        let time = self.desk.now();
        Ok((scan, time, self.desk.press(scan)))
    }

    /// Brings the source to the start state. Returns the document as it is before the switch, or
    /// None when the start state was not reached.
    fn prepare(&mut self) -> Result<Option<String>, Halt> {
        let pair = self.trial.pair;
        let preset = self.trial.path == Path::Preset;
        if self.trial.start == Start::Fresh && self.desk.renew().is_err() {
            return Ok(None);
        }
        if self.trial.start == Start::LatinMode && !self.enter_latin_mode()? {
            return Ok(None);
        }
        let source = if preset { &pair.target } else { &pair.source };
        let already_there = preset && (self.continues || self.trial.start == Start::LatinMode);
        if !already_there && self.desk.select(source).is_err() {
            return Ok(None);
        }
        self.wait("prepare", PREPARE_US)?;

        let Some(mut document) = self.read("prepare")? else { return Ok(None) };
        let mut good = true;
        if !preset && self.trial.start != Start::Fresh {
            let source = &self.protocol.sources[source];
            for key in &source.baseline_keys {
                self.press(key, "baseline")?;
                self.wait("baseline", self.gap())?;
            }
            let typed = self.watch_baseline(&document, &source.baseline_text)?.unwrap_or_default();
            document += &typed;
            good = normalise(&typed) == source.baseline_text;
            self.raw.baseline_text = Some(typed);
        }
        self.raw.baseline_state = Some(self.desk.state().0);
        if !good {
            // Whatever is still being composed must not run into the next attempt.
            self.press("esc", "clean up")?;
            return Ok(None);
        }
        Ok(Some(document))
    }

    /// What the baseline keys added, as soon as it is what they should add.
    fn watch_baseline(&mut self, before: &str, wanted: &str) -> Result<Option<String>, Halt> {
        let until = self.desk.now().after(u64::from(self.protocol.settle.timeout_ms) * 1000);
        loop {
            let added = self.added("baseline", before)?;
            let done = added.as_deref().map(normalise).as_deref() == Some(wanted);
            if done || self.desk.now() >= until {
                return Ok(added);
            }
            self.wait("baseline", u64::from(self.protocol.settle.poll_ms) * 1000)?;
        }
    }

    fn added(&mut self, step: &str, before: &str) -> Result<Option<String>, Halt> {
        Ok(self.read(step)?.and_then(|document| document.strip_prefix(before).map(str::to_string)))
    }

    fn gap(&self) -> u64 {
        u64::from(self.protocol.key_gap_ms) * 1000
    }

    fn switch(&mut self) -> Result<Stamp, Halt> {
        self.check("switch")?;
        // The baseline may have composed too.
        if let Some(noted) = &mut self.raw.composition {
            noted.clear();
        }
        let calls = match self.trial.path {
            Path::Preset => Vec::new(),
            Path::Pretended => {
                let now = self.desk.now();
                let (api, ret) = ("pretend".into(), "0x1".into());
                vec![Call { api, ret, last_error: None, args: None, time: now, done: now }]
            }
            path => self.desk.switch(path, &self.trial.pair.target),
        };
        let done = calls.last().map(|call| call.done);
        self.raw.returns = Some(calls.iter().map(|call| call.ret.clone()).collect());
        self.raw.calls = Some(calls);
        Ok(done.unwrap_or_else(|| self.desk.now()))
    }

    fn type_probe(&mut self) -> Result<(), Halt> {
        let keys = &self.trial.pair.keys;
        for (index, key) in keys.iter().enumerate() {
            let (scan, time, injected) = self.press(key, &format!("key {}", index + 1))?;
            self.raw.scancodes.get_or_insert_default().push(scan);
            self.raw.key_times.get_or_insert_default().push(time);
            *self.raw.injected_events.get_or_insert(0) += injected;
            if index + 1 == keys.len() {
                self.raw.submit_time = Some(time);
            } else {
                self.wait("probe", self.gap())?;
            }
        }
        Ok(())
    }

    /// Reads until the text stays the same and is committed, or until the time is up. That runs from the
    /// moment in the record, like in the judgement.
    fn read_back(&mut self, before: &str) -> Result<(), Halt> {
        let submitted = self.raw.submit_time.unwrap_or_default();
        let until = submitted.after(u64::from(self.protocol.settle.timeout_ms) * 1000);
        loop {
            let read = self.next_read("read", before)?;
            let late = read.time >= until;
            self.raw.reads.get_or_insert_default().push(read);
            let settled = settled_text(&self.raw, &self.protocol.settle);
            if settled.is_none() && !late {
                continue;
            }
            let not_yet = |why: &str| Commit { confirmed: false, evidence: why.into() };
            let (Commit { confirmed, evidence }, last) = match settled.as_deref() {
                None => (not_yet("the text did not settle"), late),
                // A host may hold back what is being composed, so its word does not count here.
                Some("") => (not_yet("there is no text"), late),
                Some(text) => {
                    let said = self.desk.commit();
                    match self.answer("read", said)? {
                        Some(Some(commit)) => (commit, late),
                        Some(None) => (self.press_enter(before, text)?, true),
                        None => (not_yet("the application did not answer"), late),
                    }
                }
            };
            if confirmed || last {
                self.raw.stable = Some(settled.is_some());
                self.raw.committed = Some(confirmed);
                self.raw.commit_evidence = Some(evidence);
                return Ok(());
            }
        }
    }

    fn next_read(&mut self, step: &str, before: &str) -> Result<ReadBack, Halt> {
        self.wait(step, u64::from(self.protocol.settle.poll_ms) * 1000)?;
        let text = self.added(step, before)?;
        Ok(ReadBack { time: self.desk.now(), ok: text.is_some(), text: text.unwrap_or_default() })
    }

    /// Asks an application that does not say whether it still composes: only committed text lets the
    /// Enter key through to it.
    fn press_enter(&mut self, before: &str, text: &str) -> Result<Commit, Halt> {
        let (_, pressed, injected) = self.press("enter", "confirm")?;
        self.raw.enter_time = Some(pressed);
        self.raw.enter_events = Some(injected);
        let until = pressed.after(u64::from(self.protocol.settle.timeout_ms) * 1000);
        loop {
            let read = self.next_read("confirm", before)?;
            let late = read.time >= until;
            self.raw.after_enter = Some(read);
            let confirmed = starts_new_line(&self.raw, text, &self.protocol.settle);
            if confirmed || late {
                let evidence = if confirmed { "started a new line" } else { "did not start a new line" };
                return Ok(Commit { confirmed, evidence: format!("an Enter key after the text {evidence}") });
            }
        }
    }

    fn clean_up(&mut self) -> Result<(), Halt> {
        if self.raw.committed != Some(true) {
            self.press("esc", "clean up")?;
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
        let is_wrong = |state: &Reading| known(state, "mode").map(|mode| wrong(mode, &native));
        match is_wrong(&self.desk.state().0) {
            None => return Ok(false),
            Some(false) => return Ok(true),
            Some(true) => {}
        }
        self.press(&key, "mode key")?;
        self.wait("mode key", PREPARE_US)?;
        Ok(is_wrong(&self.desk.state().0) == Some(false))
    }
}
