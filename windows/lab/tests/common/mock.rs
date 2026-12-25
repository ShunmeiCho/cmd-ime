#![allow(dead_code)]

use std::collections::BTreeMap;

use lab::batch::Blocked;
use lab::clock::Stamp;
use lab::engine::{Commit, Desk, Focus, Unread};
use lab::model::{Call, FOCUS_LOST, PERMISSION_NOT_ABOVE, Path, Reading, reading};
use serde_json::{Value, json};

use super::PINYIN;

/// What has the focus instead of the test document.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Thief {
    #[default]
    Window,
    Control,
    Document,
    /// Another field of the same control.
    Field,
}

impl Thief {
    pub const ALL: [Thief; 4] = [Thief::Window, Thief::Control, Thief::Document, Thief::Field];
}

/// A desk with a US layout and a pinyin input method that only knows the probe.
#[derive(Clone, Default)]
pub struct Mock {
    pub now: Stamp,
    pub document: String,
    pub composing: String,
    pub source: String,
    pub latin_mode: bool,
    /// The switch reports success and changes nothing.
    pub broken: bool,
    /// The switch is refused, though it works.
    pub refused: bool,
    /// Keys do nothing while this source is active.
    pub deaf_to: Option<String>,
    /// The baseline does nothing after a cell was entered for these times.
    pub deaf_in: Vec<usize>,
    /// The keys after this switch get lost.
    pub lost_probe: Option<usize>,
    pub checks: usize,
    /// The focus is gone after so many checks.
    pub lose_focus_at: Option<usize>,
    pub thief: Thief,
    /// The focus is gone for 50 ms from this time on, and then back.
    pub away_from: Option<Stamp>,
    /// Right after so many checks the window loses the focus and has it back at once. Only its notes tell.
    pub blip_after: Option<usize>,
    /// This question to the document gets no answer, and afterwards everything is as before.
    pub no_answer_at: Option<(usize, Unread)>,
    pub asked: usize,
    pub human_at: Option<usize>,
    pub asked_human: usize,
    pub log: Vec<Event>,
    pub messages: Vec<Value>,
    /// The application does not say whether something is being composed.
    pub silent: bool,
    /// The application hands over committed text only and shows nothing of a composition.
    pub holds_back: bool,
    /// Every key takes effect so much later; or only the one that commits.
    pub late_us: u64,
    pub late_submit_us: u64,
    /// The Enter key after the probe does.
    pub late_enter_us: u64,
    /// How long it takes to inject a key, and to read the document.
    pub press_us: u64,
    pub read_us: u64,
    /// The Enter key after the probe is not injected.
    pub swallows_enter: bool,
    /// Something else goes on writing into the document after the switch.
    pub restless: bool,
    pub waiting: Vec<(Stamp, u16)>,
    /// Applications that do not come to the front, once so many have been asked for.
    pub shut: BTreeMap<String, Blocked>,
    pub shut_after: usize,
    pub entered: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// From here on something else has the focus.
    Lost,
    Check(bool),
    Press(u16),
    Switch(Path),
    Select(String),
    Renew,
}

impl Mock {
    fn commit_composition(&mut self) {
        let typed = std::mem::take(&mut self.composing);
        self.messages.push(json!({"kind": "composition", "preedit": null, "result": typed}));
        self.document += match typed.as_str() {
            "nihao" => "你好",
            "ihao" => "爱好",
            "" => "",
            other => panic!("the mock does not know {other}"),
        };
    }

    /// Lets the keys take effect that are due.
    fn catch_up(&mut self) {
        while self.waiting.first().is_some_and(|(due, _)| *due <= self.now) {
            let (_, scan) = self.waiting.remove(0);
            self.take(scan);
        }
    }

    fn take(&mut self, scan: u16) {
        let switches = self.log.iter().filter(|event| matches!(event, Event::Switch(_))).count();
        let lost = self.source == "zh" && self.lost_probe == Some(switches);
        if lost || self.deaf_to.as_ref() == Some(&self.source) {
            return;
        }
        let letters = [(0x31, 'n'), (0x17, 'i'), (0x23, 'h'), (0x1e, 'a'), (0x18, 'o'), (0x30, 'b'), (0x2e, 'c')];
        let letter = letters.iter().find(|(code, _)| *code == scan).map(|(_, letter)| *letter);
        let chinese = self.source == "zh" && !self.latin_mode;
        match (scan, letter) {
            (_, Some(letter)) if chinese => self.composing.push(letter),
            (_, Some(letter)) => self.document.push(letter),
            (0x39, _) if chinese => self.commit_composition(),
            (0x39, _) => self.document.push(' '),
            // The input method takes the key and commits the letters as they are.
            (0x1c, _) if !self.composing.is_empty() => self.document += &std::mem::take(&mut self.composing),
            (0x1c, _) => self.document.push('\n'),
            (0x2a, _) => self.latin_mode = !self.latin_mode,
            (0x01, _) => self.composing.clear(),
            other => panic!("unexpected key {other:?}"),
        }
    }

    fn ask(&mut self) -> Result<(), Unread> {
        self.asked += 1;
        let Some((_, why)) = self.no_answer_at.clone().filter(|(at, _)| *at == self.asked) else {
            return Ok(());
        };
        if let Unread::Focus(_) = why {
            self.log.push(Event::Lost);
        }
        Err(why)
    }

    pub fn presses_after(&self, index: usize) -> usize {
        self.log[index..].iter().filter(|event| matches!(event, Event::Press(_))).count()
    }
}

impl Desk for Mock {
    fn now(&mut self) -> Stamp {
        self.now
    }
    fn sleep_us(&mut self, us: u64) {
        self.now = self.now.after(us);
        if self.away_from.is_some_and(|from| from <= self.now) && !self.log.contains(&Event::Lost) {
            self.log.push(Event::Lost);
        }
    }
    fn human(&mut self) -> Option<String> {
        self.asked_human += 1;
        self.human_at.is_some_and(|at| self.asked_human > at).then(|| "the mouse moved".into())
    }
    fn interactive(&mut self) -> bool {
        true
    }
    fn permission(&mut self) -> String {
        PERMISSION_NOT_ABOVE.into()
    }
    fn focus(&mut self) -> Focus {
        assert_eq!(self.asked_human, 2 * self.checks + 1, "a person is looked for before and after");
        self.checks += 1;
        let away = self.away_from.is_some_and(|from| from <= self.now && self.now < from.after(50_000));
        let lost = away || self.lose_focus_at.is_some_and(|at| self.checks > at);
        if lost && !self.log.contains(&Event::Lost) {
            self.log.push(Event::Lost);
        }
        self.log.push(Event::Check(!lost));
        if self.blip_after == Some(self.checks) {
            self.messages.extend([json!({"kind": FOCUS_LOST}), json!({"kind": "focus_gained"})]);
            self.log.push(Event::Lost);
        }
        let held_by =
            |thief: Thief, ours: &str| if lost && self.thief == thief { "another".into() } else { ours.into() };
        Focus {
            window: held_by(Thief::Window, "ours"),
            control: held_by(Thief::Control, "field"),
            document: held_by(Thief::Document, "document"),
            problem: lost.then(|| format!("another {:?}", self.thief)),
        }
    }
    fn press(&mut self, scan: u16) -> u32 {
        self.now = self.now.after(self.press_us.max(50));
        self.log.push(Event::Press(scan));
        // Only the probe is late; the baseline was typed before the switch.
        let probing = self.log.iter().any(|event| matches!(event, Event::Switch(_)));
        if probing && scan == 0x1c && self.swallows_enter {
            return 0;
        }
        let late = match scan {
            0x39 => self.late_us.max(self.late_submit_us),
            0x1c => self.late_us.max(self.late_enter_us),
            _ => self.late_us,
        };
        let due = if probing { self.now.after(late) } else { self.now };
        self.waiting.push((due, scan));
        self.catch_up();
        2
    }
    fn switch(&mut self, path: Path, target: &str) -> Vec<Call> {
        self.log.push(Event::Switch(path));
        if !self.broken {
            self.source = target.into();
        }
        let time = self.now;
        self.now = time.after(10);
        let call = |api: &str, ret: &str| {
            let (api, ret) = (api.into(), ret.into());
            Call { api, ret, last_error: None, args: None, time, done: self.now }
        };
        let (profile, message) =
            (call("ActivateProfile", "0x00000000"), call("PostMessageW", if self.refused { "0x0" } else { "0x1" }));
        match path {
            Path::Message => vec![message],
            Path::Profile => vec![profile],
            _ => vec![profile, message],
        }
    }
    fn select(&mut self, source: &str) -> Result<(), String> {
        self.log.push(Event::Select(source.into()));
        self.source = source.into();
        Ok(())
    }
    fn state(&mut self) -> (Reading, Option<Value>) {
        let text = |value: &str| Some(value.to_string());
        let state = if self.source == "zh" {
            let mode = if self.latin_mode { "open,latin" } else { "open,native" };
            reading(text("0x08040804"), text(PINYIN), text(mode))
        } else {
            reading(text("0x04090409"), text("0409:00000409"), text("closed"))
        };
        (state, Some(json!(1)))
    }
    fn read(&mut self) -> Result<String, Unread> {
        self.now = self.now.after(self.read_us);
        self.catch_up();
        self.ask()?;
        if self.restless && self.log.iter().any(|event| matches!(event, Event::Switch(_))) {
            self.document.push('.');
        }
        let shown = if self.holds_back { "" } else { &self.composing };
        Ok(format!("{}{shown}", self.document))
    }
    fn commit(&mut self) -> Result<Option<Commit>, Unread> {
        self.catch_up();
        self.ask()?;
        let confirmed = self.holds_back || self.composing.is_empty();
        Ok((!self.silent).then(|| Commit { confirmed, evidence: "mock".into() }))
    }
    fn composition(&mut self) -> Option<Vec<Value>> {
        Some(std::mem::take(&mut self.messages))
    }
    fn renew(&mut self) -> Result<(), String> {
        self.log.push(Event::Renew);
        self.document.clear();
        Ok(())
    }
}
