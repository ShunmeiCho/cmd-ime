//! The machine as the engine sees it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::Value;
use windows::Win32::Foundation::WIN32_ERROR;

use super::apps::{Document, Guard, Place};
use super::env::per_window;
use super::own::Own;
use super::session::{interactive, runs_above_tool};
use super::sources::{ACTIVATE_FLAGS, Profile, Sources, hkl_text, layout_of, post_request};
use super::uia::Uia;
use super::watch::Watch;
use super::windows_on_screen::{Before, foreground, owner, wait, wait_for};
use super::{apps, input, pump_messages, say};
use crate::batch::{Bench, Blocked};
use crate::care::{Purpose, Snapshot};
use crate::clock::Stamp;
use crate::engine::{Commit, Desk, Focus, Unread};
use crate::judge::lost_focus;
use crate::model::{Call, PERMISSION_NOT_ABOVE, PERMISSION_TARGET_ABOVE, Path, Reading, SourceKind, known, reading};
use crate::protocol::{OWN, Protocol};

pub struct Machine {
    protocol: Protocol,
    sources: Sources,
    profiles: Vec<Profile>,
    uia: Uia,
    pub watch: Watch,
    place: Place,
    documents: BTreeMap<String, Document>,
    host: String,
    /// The document shown last should still have the focus: the tool has not given it away itself.
    pub in_front: bool,
    /// The time of day when the machine was opened. It goes on by the clock that is never set.
    began: (Stamp, Instant),
    /// Called with the number of keys pressed so far.
    pub on_press: Option<fn(u32)>,
    pressed: u32,
    /// Title of a second window the own test window process should open.
    pub second_title: Option<String>,
    /// Test documents of runs that are over, which Notepad may have kept as tabs.
    pub tabs: Vec<String>,
}

impl Machine {
    /// With the folder of the run that started this process, or with one of its own.
    pub fn open(protocol: Protocol, folder: Option<PathBuf>) -> Result<Machine, String> {
        if per_window() != Some(false) {
            return Err("every window may have an input source of its own here (Settings, Typing, Advanced keyboard \
                        settings); what the others had could not be put back"
                .into());
        }
        let sources = Sources::open()?;
        let profiles = sources.list()?.into_iter().filter(|profile| profile.enabled).collect();
        Ok(Machine {
            protocol,
            sources,
            profiles,
            uia: Uia::open()?,
            watch: Watch::start()?,
            place: folder.map_or_else(Place::new, Place::borrow)?,
            documents: BTreeMap::new(),
            host: String::new(),
            in_front: false,
            began: (Stamp::now(), Instant::now()),
            tabs: Vec::new(),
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

    pub fn guard(&mut self) -> Guard<'_> {
        Guard { uia: &self.uia, watch: &mut self.watch }
    }

    fn document(&mut self) -> Result<&mut Document, String> {
        self.documents.get_mut(&self.host).ok_or_else(|| "no test document is open".into())
    }

    fn open_document(&mut self, host: &str) -> Result<(), Blocked> {
        if self.documents.get(host).is_some_and(Document::is_open) {
            return Ok(());
        }
        self.documents.remove(host);
        let document = if host == OWN {
            let second = self.second_title.as_deref().map(|title| (title, apps::DECOY_TEXT));
            Document::own(&apps::unique(apps::MAIN), "", second)?
        } else {
            let mut guard = Guard { uia: &self.uia, watch: &mut self.watch };
            Document::open(host, apps::Role::Main, &self.place, &Before::now(), &mut guard)?
        };
        self.documents.insert(host.into(), document);
        Ok(())
    }

    fn bring(&mut self, host: &str, purpose: Purpose) -> Result<(), Blocked> {
        self.in_front = false;
        self.open_document(host)?;
        self.host = host.into();
        let document = self.documents.get_mut(host).ok_or_else(|| "no test document is open".to_string())?;
        let mut guard = Guard { uia: &self.uia, watch: &mut self.watch };
        guard.bring_to_front(document.top, document.own_window(), purpose)
    }

    fn focused(&mut self) -> Result<(), Blocked> {
        self.focus().problem.map_or(Ok(()), |why| Err(Blocked::Focus(why)))
    }

    /// The test document has the focus, and where its window can tell, it had it all the time since the tool
    /// asked last.
    fn undisturbed(&mut self) -> Result<(), Blocked> {
        self.focused()?;
        let away = self.composition().is_some_and(|noted| lost_focus(&noted));
        if away { Err(Blocked::Focus("the window lost the focus between two attempts".into())) } else { Ok(()) }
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
        // A layout and the text services on it look the same from outside; the own window knows.
        let same_source = self.host != OWN || known(&state, "tsf") == Some(&profile.id);
        same_layout && same_source
    }

    /// Reads which input source is active and makes sure that it could be put back. Switches nothing. Every
    /// window has an internal mode of its own, and the one that was in front would lose it when the input
    /// method is left. Nobody could put that back.
    pub fn record_source(&mut self) -> Result<Snapshot, Blocked> {
        self.enter(OWN, None)?;
        wait(Duration::from_millis(500));
        let (now, _) = self.state();
        let snapshot = Snapshot { source: known(&now, "tsf").map(str::to_string), modes: BTreeMap::new() };
        if self.source_before(&snapshot)?.is_tip {
            return Err(Blocked::Unavailable(
                "an input method is active, and the window that was in front would lose its internal mode; switch \
                 to a keyboard layout first"
                    .into(),
            ));
        }
        Ok(snapshot)
    }

    /// Adds the internal mode of every text service that will be used. Selects each of them for a moment.
    /// One whose mode cannot be read could not be put back, and ends it.
    pub fn record_modes(&mut self, snapshot: &mut Snapshot) -> Result<(), Blocked> {
        for profile in self.services_in_use() {
            self.guard().alone()?;
            self.select_profile(&profile)?;
            let mode = self.settled_mode()?;
            self.focused()?;
            snapshot.modes.insert(profile.id, mode);
        }
        Ok(self.back_to(snapshot)?)
    }

    fn services_in_use(&self) -> Vec<Profile> {
        let services = self.protocol.sources.values().filter(|source| source.kind == SourceKind::Tip);
        services.filter_map(|source| self.profile_by_id(&source.id)).collect()
    }

    fn source_before(&self, snapshot: &Snapshot) -> Result<Profile, String> {
        snapshot.before(&self.profiles, |profile| &profile.id).cloned()
    }

    fn back_to(&mut self, snapshot: &Snapshot) -> Result<(), String> {
        let profile = self.source_before(snapshot)?;
        self.select_profile(&profile)
    }

    /// Puts modes and input source back, whoever is at the machine. Nothing is typed for it, but the
    /// own window is in front for as long as it takes.
    pub fn restore(&mut self, snapshot: &Snapshot, purpose: Purpose) -> Result<(), String> {
        let shown = self.bring(OWN, purpose).and_then(|()| {
            wait(Duration::from_millis(300));
            self.focused()
        });
        if let Err(why) = shown {
            self.back_from_behind(snapshot)?;
            return Err(format!("the internal modes were not looked at: {why}"));
        }
        let modes = snapshot.modes.iter().map(|(id, mode)| self.put_mode_back(id, mode)).collect::<Vec<_>>();
        // Last, and even when a mode was not put back.
        let source = self.back_to(snapshot);
        let errors = modes.into_iter().chain([source]).filter_map(Result::err).collect::<Vec<_>>();
        if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
    }

    /// Without a window in front the source can still be set for the whole session.
    fn back_from_behind(&mut self, snapshot: &Snapshot) -> Result<(), String> {
        let profile = self.source_before(snapshot)?;
        let _ = self.sources.activate(&profile);
        let is_back = || (layout_of(owner(foreground()).0) == profile.hkl).then_some(());
        wait_for(Duration::from_secs(2), is_back)
            .ok_or_else(|| "the input source of the front window is not the one from before".into())
    }

    fn put_mode_back(&mut self, id: &str, mode: &Value) -> Result<(), String> {
        let profile = self.profile_by_id(id).ok_or_else(|| format!("the input method {id} is gone"))?;
        self.select_profile(&profile)?;
        self.settled_mode()?;
        self.document()?.own_window().ok_or("no own window")?.set_mode(mode)?;
        let now = self.settled_mode()?;
        if ["open", "conversion"].iter().any(|key| now[key] != mode[key]) {
            return Err(format!("the internal mode of {id} is {now} instead of {mode}"));
        }
        Ok(())
    }

    /// The numbers of the internal mode once they stay the same: an input method that just became
    /// active may still open or close itself.
    fn settled_mode(&mut self) -> Result<Value, String> {
        let (mut last, mut since) = (Value::Null, Instant::now());
        let settled = wait_for(Duration::from_secs(5), || {
            let now = self.state().1.unwrap_or_default();
            if now != last {
                (last, since) = (now, Instant::now());
            }
            let whole = last["open"].is_boolean() && last["conversion"].is_u64();
            (whole && since.elapsed() >= Duration::from_secs(1)).then(|| last.clone())
        });
        settled.ok_or_else(|| "the internal mode of an input method cannot be read or keeps changing".into())
    }

    /// Closes the test applications, removes their files and says what is left of them. Returns whether no
    /// window and no folder is.
    pub fn close(mut self) -> bool {
        let closing = std::mem::take(&mut self.documents).into_values().map(|document| document.close(&self.uia));
        let mut left = closing.filter_map(Result::err).collect::<Vec<_>>();
        self.tabs.extend(self.place.tabs());
        left.extend(self.place.remove().err());
        left.iter().for_each(say);
        if !self.tabs.is_empty() {
            let (count, names) = (self.tabs.len(), self.tabs.join(", "));
            say(format!("Notepad may have kept test documents as tabs, {count} of them: {names}"));
            say("open Notepad once more, close these tabs there and do not save them");
        }
        left.is_empty()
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
        self.guard().alone().err().map(|blocked| blocked.to_string())
    }

    fn interactive(&mut self) -> bool {
        interactive()
    }

    fn permission(&mut self) -> String {
        let target = self.document().map(|document| owner(document.top).1);
        let above = target.map_or(true, runs_above_tool);
        if above { PERMISSION_TARGET_ABOVE } else { PERMISSION_NOT_ABOVE }.into()
    }

    fn focus(&mut self) -> Focus {
        let none = || Focus {
            window: "none".into(),
            control: "none".into(),
            document: "none".into(),
            problem: Some("no test document is open".into()),
        };
        self.documents.get(&self.host).map_or_else(none, |document| document.focus(&self.uia))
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

    fn read(&mut self) -> Result<String, Unread> {
        // Nothing was asked. The check before the next key finds the same and stops the run.
        let none = || Unread::Failed("no test document is open".into());
        self.documents.get_mut(&self.host).ok_or_else(none)?.read(&self.uia)
    }

    fn commit(&mut self) -> Result<Option<Commit>, Unread> {
        let said = self.document().map_err(Unread::Failed)?.commit()?;
        Ok(said.map(|(confirmed, evidence)| Commit { confirmed, evidence: evidence.into() }))
    }

    fn composition(&mut self) -> Option<Vec<Value>> {
        self.document().ok()?.own_window().map(Own::events)
    }

    fn renew(&mut self) -> Result<(), String> {
        self.document()?.renew()
    }
}

impl Bench for Machine {
    fn enter(&mut self, host: &str, pair: Option<(&str, &str)>) -> Result<(), Blocked> {
        self.guard().alone()?;
        for source in pair.iter().flat_map(|(source, target)| [source, target]) {
            self.profile(source)?;
        }
        // Whatever took the focus since the last attempt is not pushed aside.
        if self.in_front {
            self.undisturbed()?;
        }
        if !self.in_front || self.host != host {
            self.bring(host, Purpose::Typing)?;
        }
        let top = self.document()?.top;
        self.guard().stay(top, Duration::from_millis(300))?;
        self.undisturbed()?;
        self.in_front = true;
        Ok(())
    }
}
