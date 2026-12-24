//! The machine as the engine sees it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::Win32::Foundation::WIN32_ERROR;

use super::apps::{Document, Place};
use super::own::Own;
use super::session::{interactive, runs_above_tool};
use super::sources::{ACTIVATE_FLAGS, Profile, Sources, hkl_text, layout_of, post_request};
use super::uia::Uia;
use super::watch::Watch;
use super::windows_on_screen::{bring_to_front, foreground, owner, visible_windows, wait, wait_for};
use super::{apps, input, pump_messages};
use crate::batch::Bench;
use crate::calibration::{Calibration, Committed};
use crate::clock::Stamp;
use crate::engine::{Commit, Depth, Desk, Focus};
use crate::model::{Call, PERMISSION_NOT_ABOVE, PERMISSION_TARGET_ABOVE, Path, Reading, SourceKind, known, reading};
use crate::protocol::{OWN, Protocol};

/// Source and target.
pub type Ends = (String, String);

pub struct Machine {
    protocol: Protocol,
    sources: Sources,
    profiles: Vec<Profile>,
    uia: Uia,
    pub watch: Watch,
    place: Place,
    documents: BTreeMap<String, Document>,
    host: String,
    /// Source and target of the attempts that are typed now.
    pair: Option<Ends>,
    /// What the own window saw committed, by pair.
    committed: BTreeMap<Ends, Committed>,
    /// The time of day when the machine was opened. It goes on by the clock that is never set.
    began: (Stamp, Instant),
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
            pair: None,
            committed: BTreeMap::new(),
            began: (Stamp::now(), Instant::now()),
            on_press: None,
            pressed: 0,
            second_title: None,
        })
    }

    /// Takes in what the own window saw in a self test that passed.
    pub fn learn(&mut self, calibration: &Calibration) {
        let ends = (calibration.source.clone(), calibration.target.clone());
        self.committed.entry(ends).or_default().learn(calibration, &self.protocol);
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
        let document = if host == OWN {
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
            if wait_for(Duration::from_secs(1), || self.is_active(profile).then_some(())).is_some() {
                return Ok(());
            }
        }
        Err(format!("the input source {} did not become active", profile.id))
    }

    fn is_active(&mut self, profile: &Profile) -> bool {
        let (state, _) = self.state();
        let same_layout = profile.hkl.map(hkl_text).as_deref() == known(&state, "hkl");
        // Only the own window can tell two text services of one language apart.
        let same_service = !profile.is_tip || self.host != OWN || known(&state, "tsf") == Some(&profile.id);
        same_layout && same_service
    }

    /// Reads what is active now, and the internal mode of every text service that will be used.
    /// Selects each of them for a moment.
    pub fn snapshot(&mut self) -> Result<Snapshot, String> {
        self.enter(OWN, None)?;
        wait(Duration::from_millis(500));
        let (now, _) = self.state();
        let value = |key: &str| known(&now, key).map(str::to_string);
        let mut snapshot = Snapshot { source: value("tsf"), hkl: value("hkl"), modes: BTreeMap::new() };
        for profile in self.services_in_use() {
            self.select_profile(&profile)?;
            if let Some(numbers) = self.settled_mode() {
                snapshot.modes.insert(profile.id.clone(), numbers);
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
        self.enter(OWN, None)?;
        let modes = snapshot.modes.iter().map(|(id, mode)| self.put_mode_back(id, mode)).collect::<Vec<_>>();
        // The source is put back even when a mode was not.
        let source = self.back_to(snapshot);
        let errors = modes.into_iter().chain([source]).filter_map(Result::err).collect::<Vec<_>>();
        if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
    }

    fn put_mode_back(&mut self, id: &str, mode: &Value) -> Result<(), String> {
        let Some(profile) = self.profile_by_id(id) else { return Ok(()) };
        self.select_profile(&profile)?;
        self.settled_mode();
        self.document()?.own_window().ok_or("no own window")?.set_mode(mode)?;
        let now = self.settled_mode().unwrap_or_default();
        if ["open", "conversion"].iter().any(|key| now[key] != mode[key]) {
            return Err(format!("the internal mode of {id} is {now} instead of {mode}"));
        }
        Ok(())
    }

    /// The numbers of the internal mode once they stay the same: an input method that just became
    /// active may still open or close itself.
    fn settled_mode(&mut self) -> Option<Value> {
        let until = Instant::now() + Duration::from_secs(5);
        let (mut last, mut since) = (self.state().1, Instant::now());
        while since.elapsed() < Duration::from_secs(1) && Instant::now() < until {
            wait(Duration::from_millis(50));
            let now = self.state().1;
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
        last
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
        let time = self.now();
        let result = self.sources.activate(profile);
        Call {
            api: "ActivateProfile".into(),
            ret: format!("0x{:08x}", result.0),
            last_error: None,
            args: Some(format!("{} flags 0x{ACTIVATE_FLAGS:08x}", profile.id)),
            time,
            done: self.now(),
        }
    }

    fn post_call(&mut self, profile: &Profile) -> Call {
        let time = self.now();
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
            time,
            done: self.now(),
        }
    }
}

impl Desk for Machine {
    fn now(&mut self) -> Stamp {
        let (time, clock) = self.began;
        time.after(clock.elapsed().as_micros() as u64)
    }

    fn sleep_us(&mut self, us: u64) {
        pump_messages();
        std::thread::sleep(Duration::from_micros(us));
    }

    fn human(&mut self) -> Option<String> {
        self.watch.interruption().or_else(|| input::blocked().map(str::to_string))
    }

    fn interactive(&mut self) -> bool {
        interactive()
    }

    fn permission(&mut self) -> String {
        let target = self.document().map(|document| owner(document.top).1);
        let above = target.map_or(true, runs_above_tool);
        if above { PERMISSION_TARGET_ABOVE } else { PERMISSION_NOT_ABOVE }.into()
    }

    fn focus(&mut self, depth: Depth) -> Focus {
        let none = || Focus {
            window: "none".into(),
            control: "none".into(),
            document: "none".into(),
            problem: Some("no test document is open".into()),
        };
        self.documents.get(&self.host).map_or_else(none, |document| document.focus(&self.uia, depth))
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
            Path::Message => vec![self.post_call(&profile)],
            Path::Profile => vec![self.activate_call(&profile)],
            Path::Both => vec![self.activate_call(&profile), self.post_call(&profile)],
            Path::Control | Path::Product | Path::Pretended | Path::Preset => Vec::new(),
        }
    }

    fn select(&mut self, source: &str) -> Result<(), String> {
        let profile = self.profile(source)?;
        self.select_profile(&profile)?;
        if profile.is_tip
            && let Some(own) = self.document()?.own_window()
        {
            // Whether it worked shows in what the baseline or the probe types.
            let _ = own.native_mode();
        }
        Ok(())
    }

    fn state(&mut self) -> (Reading, Option<Value>) {
        let unread = || (reading(None, None, None), None);
        let Ok(document) = self.document() else { return unread() };
        if let Some(own) = document.own_window() {
            return own.state().map_or_else(|_| unread(), |(state, numbers)| (state, Some(numbers)));
        }
        // Another program's text service and mode cannot be read from outside.
        let thread = owner(document.thread_control()).0;
        (reading(layout_of(thread).map(hkl_text), None, None), None)
    }

    fn read(&mut self) -> Result<String, String> {
        let document = self.documents.get_mut(&self.host).ok_or("no test document is open")?;
        document.read(&self.uia)
    }

    fn commit(&mut self, text: &str) -> Commit {
        let composes = |source: &String| self.protocol.sources[source].kind == SourceKind::Tip;
        let pair = self.pair.as_ref();
        let can_compose = pair.is_none_or(|(source, target)| composes(source) || composes(target));
        let seen = pair.and_then(|pair| self.committed.get(pair)).is_some_and(|committed| committed.covers(text));
        let document = self.document();
        let (confirmed, evidence) =
            document.map_or((false, "no document"), |document| document.commit(can_compose, seen));
        Commit { confirmed, evidence: evidence.into() }
    }

    fn composition(&mut self) -> Option<Vec<Value>> {
        self.document().ok()?.own_window().map(Own::events)
    }

    fn renew(&mut self) -> Result<(), String> {
        self.document()?.renew()
    }
}

impl Bench for Machine {
    fn enter(&mut self, host: &str, pair: Option<(&str, &str)>) -> Result<(), String> {
        for source in pair.iter().flat_map(|(source, target)| [source, target]) {
            self.profile(source)?;
        }
        if let Some(why) = self.human() {
            return Err(why);
        }
        self.open_document(host)?;
        self.host = host.into();
        self.pair = pair.map(|(source, target)| (source.into(), target.into()));
        let top = self.document()?.top;
        bring_to_front(top)?;
        wait(Duration::from_millis(300));
        self.focus(Depth::Full).problem.map_or(Ok(()), Err)
    }
}
