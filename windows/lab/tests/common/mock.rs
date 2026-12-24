#![allow(dead_code)]

use lab::engine::{Depth, Desk};
use lab::model::{Call, Commit, Path, Session, StateReading};
use serde_json::{Value, json};

use super::PINYIN;

/// A desk with a US layout and a pinyin input method that only knows the probe.
#[derive(Default)]
pub struct Mock {
    pub now: u64,
    pub document: String,
    pub composing: String,
    pub source: String,
    pub latin_mode: bool,
    /// The switch reports success and changes nothing.
    pub broken: bool,
    /// Keys do nothing while this source is active.
    pub deaf_to: Option<String>,
    pub checks: usize,
    pub lose_focus_at: Option<usize>,
    pub human_at: Option<usize>,
    pub asked_human: usize,
    pub log: Vec<Event>,
    pub messages: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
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

    pub fn presses_after(&self, index: usize) -> usize {
        self.log[index..].iter().filter(|event| matches!(event, Event::Press(_))).count()
    }
}

impl Desk for Mock {
    fn now_us(&mut self) -> u64 {
        self.now
    }
    fn sleep_us(&mut self, us: u64) {
        self.now += us;
    }
    fn human(&mut self) -> Option<String> {
        self.asked_human += 1;
        self.human_at.is_some_and(|at| self.asked_human > at).then(|| "the mouse moved".into())
    }
    fn session(&mut self) -> Session {
        Session { interactive: true, tool_elevated: false, target_elevated: false }
    }
    fn focus(&mut self, _: Depth) -> Result<(), String> {
        self.checks += 1;
        let ok = self.lose_focus_at.is_none_or(|at| self.checks <= at);
        self.log.push(Event::Check(ok));
        if ok { Ok(()) } else { Err("another window".into()) }
    }
    fn press(&mut self, scan: u16) -> u32 {
        self.now += 50;
        self.log.push(Event::Press(scan));
        if self.deaf_to.as_ref() == Some(&self.source) {
            return 2;
        }
        let letters = [(0x31, 'n'), (0x17, 'i'), (0x23, 'h'), (0x1e, 'a'), (0x18, 'o'), (0x30, 'b'), (0x2e, 'c')];
        let letter = letters.iter().find(|(code, _)| *code == scan).map(|(_, letter)| *letter);
        let chinese = self.source == "zh" && !self.latin_mode;
        match (scan, letter) {
            (_, Some(letter)) if chinese => self.composing.push(letter),
            (_, Some(letter)) => self.document.push(letter),
            (0x39, _) if chinese => self.commit_composition(),
            (0x39, _) => self.document.push(' '),
            (0x1c, _) => self.document.push('\n'),
            (0x2a, _) => self.latin_mode = !self.latin_mode,
            (0x01, _) => self.composing.clear(),
            other => panic!("unexpected key {other:?}"),
        }
        2
    }
    fn switch(&mut self, path: Path, target: &str) -> Vec<Call> {
        self.log.push(Event::Switch(path));
        if !self.broken {
            self.source = target.into();
        }
        self.now += 10;
        let call = |api: &str, ret: &str| Call {
            api: api.into(),
            ret: ret.into(),
            last_error: None,
            args: None,
            at_us: self.now - 10,
            done_us: self.now,
        };
        vec![call("ActivateProfile", "0x00000000"), call("PostMessageW", "0x1")]
    }
    fn select(&mut self, source: &str) -> Result<(), String> {
        self.log.push(Event::Select(source.into()));
        self.source = source.into();
        Ok(())
    }
    fn state(&mut self) -> StateReading {
        let text = |value: &str| Some(value.to_string());
        if self.source == "zh" {
            let mode = if self.latin_mode { "open,latin" } else { "open,native" };
            StateReading { hkl: text("0x08040804"), tsf: text(PINYIN), mode: text(mode), raw: None }
        } else {
            StateReading { hkl: text("0x04090409"), tsf: text("0409:00000409"), mode: text("closed"), raw: None }
        }
    }
    fn read(&mut self) -> Result<String, String> {
        Ok(format!("{}{}", self.document, self.composing))
    }
    fn commit(&mut self, _: &str) -> Commit {
        Commit { confirmed: self.composing.is_empty(), by: "mock".into() }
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
