//! A pretended desktop, a clock, and the worker with the real core between them.
#![allow(dead_code)]

use std::cell::RefCell;

use winime::keys::{CtrlKeys, Held, Key};
use winime::queue::Seen;
use winime::sources::{Layout, Listing, PINYIN, Source, US};
use winime::worker::{Desktop, Input, Output, Window, Worker};
use winime::{settings, shared};

pub const WUBI: &str = "0804:{6A498709-E00B-4C45-A018-8F9E4081AE40}{82590C13-F4DD-44F4-BA1D-8667246FDF8E}";
pub const ENGLISH: Layout = 0x0409_0409;
pub const CHINESE: Layout = 0x0804_0804;
pub const LEFT_CTRL: u16 = 0xa2;
pub const RIGHT_CTRL: u16 = 0xa3;
pub const LEFT_SHIFT: u16 = 0xa0;
pub const RIGHT_ALT: u16 = 0xa5;
pub const LEFT_WIN: u16 = 0x5b;
pub const LETTER: u16 = 0x43;
pub const ARROW: u16 = 0x28;
pub const NOTEPAD: Window = Window(1);
pub const EDITOR: Window = Window(2);

pub fn source(id: &str, name: &str, language: &str, layout: Layout) -> Source {
    let (id, name, language) = (id.into(), name.into(), language.into());
    Source { id, name, language, layout: Some(layout), is_enabled: true }
}

pub fn sources() -> Vec<Source> {
    vec![source(US, "US", "en-US", ENGLISH), source(PINYIN, "Microsoft Pinyin", "zh-Hans-CN", CHINESE)]
}

/// What the windows of a desktop do. None of it is a decision of the program.
#[derive(Default)]
struct Things {
    now: f64,
    front: Option<Window>,
    layouts: Vec<(Window, Layout)>,
    /// How long a window takes to follow a request; never when None.
    delay: Option<f64>,
    refusal: Option<String>,
    unloaded: Vec<Layout>,
    coming: Vec<(f64, Window, Layout)>,
    asked: Vec<(Window, Layout)>,
    held: Held,
    /// What the hook thread knows of the Ctrl keys.
    ctrl: CtrlKeys,
}

#[derive(Default)]
pub struct Pretended(RefCell<Things>);

impl Pretended {
    fn go_to(&self, now: f64) {
        let mut things = self.0.borrow_mut();
        things.now = now;
        let (due, later) = things.coming.drain(..).partition(|(at, _, _)| *at <= now);
        things.coming = later;
        for (_, window, layout) in due {
            things.layouts.retain(|(known, _)| *known != window);
            things.layouts.push((window, layout));
        }
    }
}

impl Desktop for Pretended {
    fn front(&self) -> Option<Window> {
        self.0.borrow().front
    }

    fn layout_in(&self, window: Window) -> Option<Layout> {
        self.0.borrow().layouts.iter().find(|(known, _)| *known == window).map(|(_, layout)| *layout)
    }

    fn has(&self, layout: Layout) -> bool {
        !self.0.borrow().unloaded.contains(&layout)
    }

    fn ask(&self, window: Window, layout: Layout) -> Result<(), String> {
        let mut things = self.0.borrow_mut();
        things.asked.push((window, layout));
        if let Some(refusal) = &things.refusal {
            return Err(refusal.clone());
        }
        let at = things.delay.map(|delay| things.now + delay);
        things.coming.extend(at.map(|at| (at, window, layout)));
        Ok(())
    }
}

/// The program without Windows. Times are seconds; the worker is called whenever it asked to be.
pub struct Program {
    worker: Worker,
    desktop: Pretended,
    now: f64,
    pub outputs: Vec<(f64, Output)>,
}

impl Program {
    /// Notepad in front with the US layout, both sources enabled, the settings of a first run.
    pub fn new() -> Program {
        Program::with(&settings_of(|_| {}), Ok(sources()))
    }

    pub fn with(file: &str, listing: Listing) -> Program {
        let desktop = Pretended::default();
        *desktop.0.borrow_mut() = Things {
            front: Some(NOTEPAD),
            layouts: vec![(NOTEPAD, ENGLISH), (EDITOR, ENGLISH)],
            delay: Some(0.0),
            ..Things::default()
        };
        let mut program = Program { worker: Worker::default(), desktop, now: 1.0, outputs: Vec::new() };
        program.send(Input::File(Ok(file.as_bytes().to_vec())));
        program.send(Input::Sources(listing));
        // The hook says so when it is installed.
        program.send(Input::Missed);
        program
    }

    pub fn windows_take(&mut self, delay: Option<f64>) -> &mut Self {
        self.desktop.0.borrow_mut().delay = delay;
        self
    }

    pub fn windows_refuse(&mut self, why: &str) {
        self.desktop.0.borrow_mut().refusal = Some(why.into());
    }

    pub fn windows_unload(&mut self, layouts: &[Layout]) {
        self.desktop.0.borrow_mut().unloaded = layouts.to_vec();
    }

    pub fn window_has(&mut self, window: Window, layout: Option<Layout>) {
        let mut things = self.desktop.0.borrow_mut();
        things.layouts.retain(|(known, _)| *known != window);
        things.layouts.extend(layout.map(|layout| (window, layout)));
    }

    /// Without a notice: the program has to see it by itself.
    pub fn bring_quietly(&mut self, window: Option<Window>) {
        self.desktop.0.borrow_mut().front = window;
    }

    pub fn bring(&mut self, window: Window) {
        self.bring_quietly(Some(window));
        self.send(Input::Front(Some(window)));
    }

    /// What Windows says is held, whatever the program has seen of it.
    pub fn hold(&mut self, keys: &[u16]) {
        self.desktop.0.borrow_mut().held = Held::ask(|key| keys.contains(&key));
    }

    pub fn send(&mut self, input: Input) -> &mut Self {
        if matches!(input, Input::Missed) {
            self.desktop.0.borrow_mut().ctrl.missed();
        }
        let mut out = Vec::new();
        self.desktop.go_to(self.now);
        self.worker.handle(self.now, input, &self.desktop, &mut out);
        self.outputs.extend(out.into_iter().map(|output| (self.now, output)));
        self
    }

    pub fn wait(&mut self, seconds: f64) -> &mut Self {
        let until = self.now + seconds;
        while let Some(at) = self.worker.next_tick().filter(|at| *at <= until) {
            let mut out = Vec::new();
            self.now = at.max(self.now);
            self.desktop.go_to(self.now);
            self.worker.tick(self.now, &self.desktop, &mut out);
            self.outputs.extend(out.into_iter().map(|output| (self.now, output)));
            assert_ne!(self.worker.next_tick(), Some(at), "a look has to move the next one on");
        }
        self.now = until;
        self.desktop.go_to(until);
        self
    }

    pub fn press(&mut self, virtual_key: u16) -> &mut Self {
        self.key(virtual_key, true)
    }

    pub fn release(&mut self, virtual_key: u16) -> &mut Self {
        self.key(virtual_key, false)
    }

    fn key(&mut self, virtual_key: u16, is_down: bool) -> &mut Self {
        let seen = self.happens(virtual_key, is_down);
        self.send(Input::Seen { seen, happened_at: self.now })
    }

    /// What the hook sees of a key. Windows changes what it says is held only after that.
    pub fn happens(&self, virtual_key: u16, is_down: bool) -> Seen {
        self.happens_at(self.micros(), virtual_key, is_down)
    }

    /// In microseconds, by the clock of the hook thread.
    pub fn happens_at(&self, at: u64, virtual_key: u16, is_down: bool) -> Seen {
        let things = &mut *self.desktop.0.borrow_mut();
        let (key, before) = (Key::of(virtual_key), things.held);
        things.held = before.after(key, is_down);
        let is_allowed = things.ctrl.allow(key, is_down, before, at);
        Seen::Key { key, is_down, before, is_allowed }
    }

    pub fn tap(&mut self, virtual_key: u16) -> &mut Self {
        self.press(virtual_key).wait(0.06).release(virtual_key)
    }

    pub fn asked(&self) -> Vec<(Window, Layout)> {
        self.desktop.0.borrow().asked.clone()
    }

    /// The same since this was last asked.
    pub fn asked_since(&mut self) -> Vec<(Window, Layout)> {
        std::mem::take(&mut self.desktop.0.borrow_mut().asked)
    }

    /// The time, by the clock of the hook thread.
    pub fn micros(&self) -> u64 {
        (self.now * 1e6).round() as u64
    }

    /// What was shown, and when, to the millisecond after the start.
    pub fn shown(&self) -> Vec<(i64, Layout)> {
        let shown = self.outputs.iter().filter_map(|(at, output)| match output {
            Output::Show { layout, .. } => Some((((at - 1.0) * 1000.0).round() as i64, *layout)),
            _ => None,
        });
        shown.collect()
    }

    /// Whether it is still to be seen, as far as the worker says.
    pub fn is_shown(&self) -> bool {
        let last = self.outputs.iter().rev().find(|(_, output)| matches!(output, Output::Show { .. } | Output::Hide));
        matches!(last, Some((_, Output::Show { .. })))
    }

    pub fn answers(&self) -> Vec<(u64, bool, String)> {
        let answers = self.outputs.iter().filter_map(|(_, output)| match output {
            Output::Answer { caller, is_done, text } => Some((*caller, *is_done, text.clone())),
            _ => None,
        });
        answers.collect()
    }

    pub fn problems(&self) -> Vec<String> {
        let plans = self.outputs.iter().rev();
        plans
            .filter_map(|(_, output)| if let Output::Plan(plan) = output { Some(plan) } else { None })
            .next()
            .map_or_else(Vec::new, |plan| plan.problems.clone())
    }

    pub fn logged(&self) -> Vec<&str> {
        let lines = self.outputs.iter();
        lines
            .filter_map(|(_, output)| if let Output::Log(line) = output { Some(line.as_str()) } else { None })
            .collect()
    }

    pub fn lists_sources(&self) -> usize {
        self.outputs.iter().filter(|(_, output)| *output == Output::ListSources).count()
    }
}

/// The file of a first run, changed as JSON.
pub fn settings_of(change: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut file = serde_json::from_str(&shared::text_of(&settings::first())).unwrap();
    change(&mut file);
    file.to_string()
}
