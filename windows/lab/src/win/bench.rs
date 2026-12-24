//! The machine as the engine sees it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use windows::Win32::Foundation::WIN32_ERROR;

use super::apps::{Document, Place};
use super::session::{interactive, runs_above_tool, tool_elevated};
use super::sources::{ACTIVATE_FLAGS, Profile, Sources, hkl_text, layout_of, post_request};
use super::uia::Uia;
use super::watch::Watch;
use super::windows_on_screen::{bring_to_front, foreground, owner, visible_windows, wait, wait_for};
use super::{apps, input, pump_messages};
use crate::batch::Bench;
use crate::calibration::Committed;
use crate::engine::{Depth, Desk};
use crate::model::{Call, Commit, Path, Session, StateReading};
use crate::protocol::{Protocol, SourceKind};

pub struct Machine {
    protocol: Protocol,
    sources: Sources,
    profiles: Vec<Profile>,
    uia: Uia,
    pub watch: Watch,
    place: Place,
    documents: BTreeMap<String, Document>,
    host: String,
    pair: String,
    /// What the own window saw committed, by pair.
    pub committed: BTreeMap<String, Committed>,
    began: Instant,
    /// Called with the number of keys pressed so far.
    pub on_press: Option<fn(u32)>,
    pressed: u32,
    /// Title of a second window the own test window process should open.
    pub second_title: Option<String>,
}

/// The user's input source and the internal modes, as they were before the run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub source: Option<String>,
    pub hkl: Option<String>,
    /// Raw mode readings of the text services the protocol uses, by profile id.
    pub modes: BTreeMap<String, Value>,
}

impl Machine {
    pub fn open(protocol: Protocol, place: Place) -> Result<Machine, String> {
        let sources = Sources::open()?;
        let profiles = sources.list()?.into_iter().filter(|profile| profile.enabled).collect();
        Ok(Machine {
            protocol,
            sources,
            profiles,
            uia: Uia::open()?,
            watch: Watch::start()?,
            place,
            documents: BTreeMap::new(),
            host: String::new(),
            pair: String::new(),
            committed: BTreeMap::new(),
            began: Instant::now(),
            on_press: None,
            pressed: 0,
            second_title: None,
        })
    }

    fn profile(&self, source: &str) -> Result<Profile, String> {
        let wanted = &self.protocol.sources.get(source).ok_or_else(|| format!("no source {source}"))?.id;
        self.profile_by_id(wanted).ok_or_else(|| format!("the input source {source} is not installed or not enabled"))
    }

    fn profile_by_id(&self, id: &str) -> Option<Profile> {
        self.profiles.iter().find(|profile| profile.id.eq_ignore_ascii_case(id)).cloned()
    }

    fn document(&mut self) -> Result<&mut Document, String> {
        self.documents.get_mut(&self.host).ok_or_else(|| "no test document is open".into())
    }

    fn open_document(&mut self, host: &str) -> Result<(), String> {
        if self.documents.get(host).is_some_and(Document::is_open) {
            return Ok(());
        }
        self.documents.remove(host);
        let document = if host == "own" {
            let second = self.second_title.as_deref().map(|title| (title, apps::DECOY_TEXT));
            Document::own(&apps::unique("a"), "", second)?
        } else {
            let before = visible_windows();
            Document::open(host, apps::Role::Main, &self.place, &before, &self.uia)?
        };
        self.documents.insert(host.into(), document);
        Ok(())
    }

    fn select_profile(&mut self, profile: &Profile) -> Result<(), String> {
        for _ in 0..3 {
            // The state read below says whether it worked.
            let _ = self.sources.activate(profile);
            let top = self.document()?.top;
            if let Some(hkl) = profile.hkl {
                let _ = post_request(top, hkl);
            }
            let until = Instant::now() + Duration::from_secs(1);
            while Instant::now() < until {
                if self.is_active(profile) {
                    return Ok(());
                }
                wait(Duration::from_millis(50));
            }
        }
        Err(format!("the input source {} did not become active", profile.id))
    }

    fn is_active(&mut self, profile: &Profile) -> bool {
        let state = self.state();
        let same_layout = profile.hkl.map(hkl_text) == state.hkl;
        // Only the own window can tell two text services of one language apart.
        let same_service = !profile.is_tip || self.host != "own" || state.tsf.as_deref() == Some(&profile.id);
        same_layout && same_service
    }

    /// Reads what is active now, and the internal mode of every text service that will be used.
    /// Selects each of them for a moment.
    pub fn snapshot(&mut self) -> Result<Snapshot, String> {
        self.enter("own", "")?;
        wait(Duration::from_millis(500));
        let now = self.state();
        let mut snapshot = Snapshot { source: now.tsf, hkl: now.hkl, modes: BTreeMap::new() };
        for profile in self.services_in_use() {
            self.select_profile(&profile)?;
            wait(Duration::from_millis(300));
            if let Some(raw) = self.state().raw {
                snapshot.modes.insert(profile.id.clone(), raw);
            }
        }
        self.back_to(&snapshot)?;
        Ok(snapshot)
    }

    fn services_in_use(&self) -> Vec<Profile> {
        let services = self.protocol.sources.values().filter(|source| source.kind == SourceKind::Tip);
        services.filter_map(|source| self.profile_by_id(&source.id)).collect()
    }

    fn back_to(&mut self, snapshot: &Snapshot) -> Result<(), String> {
        let by_id = snapshot.source.as_deref().and_then(|id| self.profile_by_id(id));
        let by_layout = || {
            let same = |profile: &&Profile| profile.hkl.map(hkl_text) == snapshot.hkl;
            self.profiles.iter().find(same).cloned()
        };
        let profile = by_id.or_else(by_layout).ok_or("the input source from before the run is not known")?;
        self.select_profile(&profile)
    }

    /// Puts modes and input source back. When somebody took over, no window is brought forward: the
    /// modes belonged to our own windows, and the source is set for the whole session.
    pub fn restore(&mut self, snapshot: &Snapshot, undisturbed: bool) -> Result<(), String> {
        if !undisturbed {
            let id = snapshot.source.as_deref().ok_or("the input source from before the run is not known")?;
            let profile = self.profile_by_id(id).ok_or("the input source from before the run is gone")?;
            let _ = self.sources.activate(&profile);
            let is_back = || (layout_of(owner(foreground()).0) == profile.hkl).then_some(());
            return wait_for(Duration::from_secs(2), is_back)
                .ok_or_else(|| "the input source of the front window is not the one from before".into());
        }
        self.enter("own", "")?;
        for (id, mode) in &snapshot.modes {
            let Some(profile) = self.profile_by_id(id) else { continue };
            self.select_profile(&profile)?;
            let own = self.document()?.own_window().ok_or("no own window")?;
            own.ask(json!({"ask": "set_mode", "mode": mode}))?;
            wait(Duration::from_millis(200));
            let now = self.state().raw.unwrap_or_default();
            if ["open", "conversion"].iter().any(|key| now[key] != mode[key]) {
                return Err(format!("the internal mode of {id} was not put back"));
            }
        }
        self.back_to(snapshot)
    }

    /// Closes the test applications and removes their files. Returns what could not be closed.
    pub fn close(mut self, undisturbed: bool) -> Vec<String> {
        let mut left = Vec::new();
        for (_, document) in std::mem::take(&mut self.documents) {
            let typing = undisturbed && self.watch.interruption().is_none();
            left.extend(document.close(&self.uia, typing).err());
        }
        self.place.remove();
        left
    }

    fn activate_call(&mut self, profile: &Profile) -> Call {
        let at_us = self.now_us();
        let result = self.sources.activate(profile);
        Call {
            api: "ActivateProfile".into(),
            ret: format!("0x{:08x}", result.0),
            last_error: None,
            args: Some(format!("{} flags 0x{ACTIVATE_FLAGS:08x}", profile.id)),
            at_us,
            done_us: self.now_us(),
        }
    }

    fn post_call(&mut self, profile: &Profile) -> Call {
        let at_us = self.now_us();
        let posted = match (profile.hkl, self.document().map(|document| document.top)) {
            (Some(hkl), Ok(top)) => post_request(top, hkl),
            _ => Err(WIN32_ERROR(0)),
        };
        Call {
            api: "PostMessageW".into(),
            ret: if posted.is_ok() { "0x1" } else { "0x0" }.into(),
            last_error: posted.err().map(|error| format!("0x{:08x}", error.0)),
            args: Some(format!(
                "WM_INPUTLANGCHANGEREQUEST {}",
                profile.hkl.map_or_else(|| "no layout of this language is loaded".into(), hkl_text)
            )),
            at_us,
            done_us: self.now_us(),
        }
    }
}

impl Desk for Machine {
    fn now_us(&mut self) -> u64 {
        self.began.elapsed().as_micros() as u64
    }

    fn sleep_us(&mut self, us: u64) {
        pump_messages();
        std::thread::sleep(Duration::from_micros(us));
    }

    fn human(&mut self) -> Option<String> {
        self.watch.interruption().or_else(|| input::blocked().map(str::to_string))
    }

    fn session(&mut self) -> Session {
        let target = self.document().map(|document| owner(document.top).1);
        Session {
            interactive: interactive(),
            tool_elevated: tool_elevated(),
            target_elevated: target.map_or(true, runs_above_tool),
        }
    }

    fn focus(&mut self, depth: Depth) -> Result<(), String> {
        let document = self.documents.get(&self.host).ok_or("no test document is open")?;
        document.focused(&self.uia, depth)
    }

    fn press(&mut self, scan: u16) -> u32 {
        let inserted = input::press(scan);
        self.pressed += 1;
        if let Some(tell) = self.on_press {
            tell(self.pressed);
        }
        inserted
    }

    fn switch(&mut self, path: Path, target: &str) -> Vec<Call> {
        let Ok(profile) = self.profile(target) else { return Vec::new() };
        match path {
            Path::A => vec![self.post_call(&profile)],
            Path::B => vec![self.activate_call(&profile)],
            Path::C => vec![self.activate_call(&profile), self.post_call(&profile)],
            Path::Control | Path::Product | Path::NotSwitched | Path::Held => Vec::new(),
        }
    }

    fn select(&mut self, source: &str) -> Result<(), String> {
        let profile = self.profile(source)?;
        self.select_profile(&profile)
    }

    fn state(&mut self) -> StateReading {
        let Ok(document) = self.document() else { return StateReading::default() };
        if let Some(own) = document.own_window() {
            return own.state().unwrap_or_default();
        }
        // Another program's text service and mode cannot be read from outside.
        let thread = owner(document.thread_control()).0;
        StateReading { hkl: layout_of(thread).map(hkl_text), ..StateReading::default() }
    }

    fn read(&mut self) -> Result<String, String> {
        let document = self.documents.get_mut(&self.host).ok_or("no test document is open")?;
        document.read(&self.uia)
    }

    fn commit(&mut self, text: &str) -> Commit {
        let kind = |source: &String| self.protocol.sources[source].kind;
        let can_compose = self
            .protocol
            .pairs
            .get(&self.pair)
            .is_none_or(|pair| [&pair.source, &pair.target].into_iter().any(|end| kind(end) == SourceKind::Tip));
        let covered = self.committed.get(&self.pair).is_some_and(|committed| committed.covers(text));
        let host = self.host.clone();
        let (confirmed, by) = match (host.as_str(), self.document()) {
            ("terminal", Ok(_)) => (true, "the terminal delivered it to the program"),
            ("chromium", Ok(document)) => (document.page_composes() == Some(false), "composition events of the page"),
            ("own", Ok(document)) => {
                let answer = document.own_window().and_then(|own| own.ask(json!({"ask": "composing"})).ok());
                let done = answer.is_some_and(|answer| answer["composing"] == false && answer["preedit"] == "");
                (done, "composition messages of the own window")
            }
            (_, Ok(_)) if !can_compose => (true, "neither input source composes"),
            (_, Ok(_)) => (covered, "the own window saw this text committed and never composing"),
            (_, Err(_)) => (false, "no document"),
        };
        Commit { confirmed, by: by.into() }
    }

    fn composition(&mut self) -> Option<Vec<Value>> {
        let own = self.document().ok()?.own_window()?;
        own.ask(json!({"ask": "events"})).ok()?["events"].as_array().cloned()
    }

    fn renew(&mut self) -> Result<(), String> {
        self.document()?.renew()
    }
}

impl Bench for Machine {
    fn enter(&mut self, host: &str, pair: &str) -> Result<(), String> {
        if let Some(pair) = self.protocol.pairs.get(pair) {
            self.profile(&pair.source)?;
            self.profile(&pair.target)?;
        }
        if let Some(why) = self.human() {
            return Err(why);
        }
        self.open_document(host)?;
        (self.host, self.pair) = (host.into(), pair.into());
        let top = self.document()?.top;
        bring_to_front(top)?;
        wait(Duration::from_millis(300));
        self.focus(Depth::Full)
    }
}
