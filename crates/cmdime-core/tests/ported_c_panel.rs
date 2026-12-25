//! What the app under a launcher panel gets back when the panel closes, ported from the Swift tests of
//! the same names: one module per Swift suite, one test per Swift test.

use cmdime_core::catalog::{LauncherPresence, LauncherRead, MAXIMUM_LOOK_DELAY};
use cmdime_core::memory::SurfaceKind::Browser;
use cmdime_core::memory::{Activation, Moment, PageContext, Reading, Restore, Seen, Surface, Tracker};
use cmdime_core::model::{Config, SlotId};
use cmdime_core::rules::{ActivationSettings, AppRule, RuleTarget, WebsiteRule};
use std::collections::BTreeSet;

const OWN: &str = "com.shunmei.cmd-ime";
const RAYCAST: &str = "com.raycast.macos";
const SPOTLIGHT: &str = "com.apple.campo";
const WECHAT: &str = "com.tencent.xinWeChat";
const NOTES: &str = "com.apple.Notes";
const CHROME: &str = "com.google.Chrome";
const CHROME_PID: i64 = 802;
const ABC: &str = "com.apple.keylayout.ABC";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";
const KANA: &str = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese";

const QUIET: Moment = Moment { is_own_switch_pending: false, is_restore_pending: false, is_secure_input: false, trigger_pressed_at: None };
const RESTORING: Moment = Moment { is_own_switch_pending: true, is_restore_pending: true, ..QUIET };

fn trigger_at(time: f64) -> Moment {
    Moment { is_own_switch_pending: true, trigger_pressed_at: Some(time), ..QUIET }
}

fn slot_of(source: &str) -> Option<SlotId> {
    match source {
        ABC => Some("english".into()),
        PINYIN => Some("chinese".into()),
        KANA => Some("japanese".into()),
        _ => None,
    }
}

fn slots() -> BTreeSet<SlotId> {
    ["english", "chinese", "japanese"].map(SlotId::from).into()
}

fn launcher_only() -> ActivationSettings {
    ActivationSettings { slots: slots(), launcher_slot: Some("english".into()), ..Default::default() }
}

fn with_rule(app: &str, target: RuleTarget) -> ActivationSettings {
    ActivationSettings { rules: [(app.to_owned(), AppRule::new(app, target))].into(), ..launcher_only() }
}

fn to_slot(slot: &str) -> RuleTarget {
    RuleTarget::Slot(slot.into())
}

fn select(source: &str) -> Restore {
    Restore::Select(source.into())
}

fn select_slot(slot: &str) -> Restore {
    Restore::SelectSlot(slot.into())
}

fn put_back(source: &str) -> Restore {
    Restore::PutBack(source.into())
}

mod launcher_panel_return_tests {
    use super::*;

    fn tracker(settings: ActivationSettings) -> Tracker {
        Tracker::new(Some(OWN.into()), Some(WECHAT.into()), None, 0, settings)
    }

    fn first_run() -> Tracker {
        tracker(ActivationSettings::of(&Config::default()))
    }

    fn chrome() -> Option<Surface> {
        Some(Surface { kind: Browser, pid: CHROME_PID })
    }

    /// Chrome in front, with a rule for one website.
    fn browsing(slots: BTreeSet<SlotId>) -> Tracker {
        let website_rules = vec![WebsiteRule::new("example.jp", to_slot("english"))];
        Tracker::new(Some(OWN.into()), Some(CHROME.into()), chrome(), 0, ActivationSettings { slots, website_rules, ..launcher_only() })
    }

    fn page(tracker: &Tracker, context: PageContext) -> Reading {
        Reading { pid: CHROME_PID, generation: tracker.generation(), sequence: 1, context, pane: None, is_focus_outside_page: false }
    }

    fn read(tracker: &mut Tracker, context: PageContext, current: &str, moment: Moment) -> Restore {
        let reading = page(tracker, context);
        tracker.page_read(Browser, &reading, &Seen::default(), Some(current), moment, &slot_of)
    }

    fn arrive(tracker: &mut Tracker, app: &str, from: &str, moment: Moment, changed_after: Option<f64>) -> Restore {
        let surface = chrome().filter(|_| app == CHROME);
        let activation = Activation { app: app.into(), is_regular: true, actual: None, surface, panel_changed_after: changed_after };
        tracker.app_activated(&activation, Some(from), moment, &slot_of)
    }

    /// A panel opens over the app in front and CmdIME's switch to the launcher's slot lands.
    fn open_panel(tracker: &mut Tracker, from: &str) {
        let expected = if from == ABC { Restore::None } else { select_slot("english") };
        assert_eq!(arrive(tracker, RAYCAST, from, QUIET, Some(1.0)), expected);
        tracker.switch_confirmed(ABC, RESTORING);
    }

    fn close(tracker: &mut Tracker, to: &str, from: &str) -> Restore {
        arrive(tracker, to, from, QUIET, None)
    }

    fn trigger(tracker: &mut Tracker, seen: &str, moment: Moment) {
        tracker.trigger_confirmed(KANA, Some(seen), true, None, moment, 0.0);
    }

    #[test]
    fn closing_the_panel_gives_the_app_back_the_source_it_had() {
        let mut tracker = first_run();
        open_panel(&mut tracker, PINYIN);
        assert_eq!(close(&mut tracker, WECHAT, ABC), select(PINYIN));
    }

    #[test]
    fn a_trigger_pressed_in_the_panel_stays_in_the_panel() {
        let mut tracker = first_run();
        open_panel(&mut tracker, PINYIN);
        trigger(&mut tracker, RAYCAST, Moment { is_own_switch_pending: true, ..QUIET });
        assert_eq!(close(&mut tracker, WECHAT, KANA), select(PINYIN));
    }

    /// The panel was so new that the trigger was confirmed while the app underneath still counted
    /// as the one in front.
    #[test]
    fn a_trigger_that_outruns_the_panels_notice_stays_in_the_panel() {
        let mut tracker = first_run();
        tracker.source_changed(PINYIN, QUIET, 0.0);
        trigger(&mut tracker, WECHAT, trigger_at(10.0));

        let opened = arrive(&mut tracker, RAYCAST, KANA, QUIET, Some(9.9));
        assert_eq!(opened, Restore::None, "the launcher's own slot does not undo the choice made in it");
        assert_eq!(close(&mut tracker, WECHAT, KANA), select(PINYIN));
    }

    #[test]
    fn a_trigger_that_outruns_the_panels_notice_is_not_remembered_for_the_app_underneath() {
        let mut tracker = tracker(ActivationSettings { remembers_per_app: true, ..launcher_only() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        trigger(&mut tracker, WECHAT, trigger_at(10.0));
        arrive(&mut tracker, RAYCAST, KANA, QUIET, Some(9.9));

        assert_eq!(tracker.remembered().get(WECHAT).map(String::as_str), Some(PINYIN));
        assert_eq!(close(&mut tracker, WECHAT, KANA), select(PINYIN));
    }

    #[test]
    fn a_trigger_still_on_its_way_when_the_panel_is_noticed_stays_in_the_panel() {
        let mut tracker = first_run();
        tracker.source_changed(PINYIN, QUIET, 0.0);

        assert_eq!(arrive(&mut tracker, RAYCAST, PINYIN, trigger_at(10.0), Some(9.9)), Restore::None);
        trigger(&mut tracker, RAYCAST, trigger_at(10.0));

        assert_eq!(arrive(&mut tracker, WECHAT, KANA, QUIET, Some(11.0)), select(PINYIN));
    }

    #[test]
    fn a_trigger_pressed_before_the_panel_opened_is_the_choice_for_the_app_underneath() {
        let mut tracker = first_run();
        tracker.source_changed(PINYIN, QUIET, 0.0);
        trigger(&mut tracker, WECHAT, trigger_at(9.8));

        assert_eq!(arrive(&mut tracker, RAYCAST, KANA, QUIET, Some(9.9)), select_slot("english"));
        tracker.switch_confirmed(ABC, RESTORING);

        assert_eq!(close(&mut tracker, WECHAT, ABC), select(KANA));
    }

    /// The panel is noticed gone a moment late too: a trigger pressed since is not undone.
    #[test]
    fn a_trigger_pressed_right_after_the_panel_closed_stands() {
        for (pressed_at, expected) in [(20.0, Restore::None), (19.8, select(PINYIN))] {
            let mut tracker = first_run();
            open_panel(&mut tracker, PINYIN);
            trigger(&mut tracker, RAYCAST, trigger_at(pressed_at));

            assert_eq!(arrive(&mut tracker, WECHAT, KANA, QUIET, Some(19.9)), expected, "pressed at {pressed_at}");
        }
    }

    /// Looks as the app makes them: every 0.1 s, and once more right after a trigger is pressed.
    fn changed_after(looks: [(f64, LauncherRead); 3]) -> Option<f64> {
        let mut presence = LauncherPresence::default();
        for (time, found) in looks {
            presence.record(found, time, None);
        }
        presence.changed_after
    }

    #[test]
    fn a_trigger_pressed_in_the_panel_just_before_it_closes_stays_in_the_panel() {
        let mut tracker = first_run();
        open_panel(&mut tracker, PINYIN);
        trigger(&mut tracker, RAYCAST, trigger_at(10.02));
        let seen = changed_after([(10.0, LauncherRead::Launcher(29)), (10.021, LauncherRead::Launcher(29)), (10.1, LauncherRead::Other)]);

        assert_eq!(arrive(&mut tracker, WECHAT, KANA, QUIET, seen), select(PINYIN));
    }

    #[test]
    fn a_trigger_pressed_just_before_the_panel_opens_is_for_the_app_underneath() {
        let mut tracker = first_run();
        tracker.source_changed(PINYIN, QUIET, 0.0);
        trigger(&mut tracker, WECHAT, trigger_at(20.015));
        let seen = changed_after([(20.0, LauncherRead::Other), (20.016, LauncherRead::Other), (20.1, LauncherRead::Launcher(29))]);

        assert_eq!(arrive(&mut tracker, RAYCAST, KANA, QUIET, seen), select_slot("english"));
        tracker.switch_confirmed(ABC, RESTORING);
        assert_eq!(close(&mut tracker, WECHAT, ABC), select(KANA));
    }

    /// The panel closes before the switch asked for in it has landed.
    #[test]
    fn a_trigger_still_on_its_way_when_the_panel_closes_is_retired() {
        let in_flight = trigger_at(10.02);
        let seen = Some(10.021);

        let mut changed = first_run();
        open_panel(&mut changed, PINYIN);
        assert_eq!(arrive(&mut changed, WECHAT, ABC, in_flight, seen), select(PINYIN));

        let mut unchanged = first_run();
        open_panel(&mut unchanged, ABC);
        let closed = arrive(&mut unchanged, WECHAT, ABC, in_flight, seen);
        assert_eq!(closed, put_back(ABC), "the source is right already, but the trigger must not land");

        let mut ruled = tracker(with_rule(WECHAT, to_slot("japanese")));
        open_panel(&mut ruled, PINYIN);
        assert_eq!(arrive(&mut ruled, WECHAT, ABC, in_flight, seen), select_slot("japanese"));
    }

    #[test]
    fn a_trigger_still_on_its_way_when_the_panel_closes_is_retired_before_the_page_is_read() {
        let mut tracker = browsing(slots());
        open_panel(&mut tracker, PINYIN);

        assert_eq!(arrive(&mut tracker, CHROME, ABC, trigger_at(10.02), Some(10.021)), put_back(ABC));
        assert_eq!(read(&mut tracker, PageContext::NoRule, ABC, RESTORING), select(PINYIN));
    }

    #[test]
    fn a_trigger_still_on_its_way_runs_on_where_nothing_may_switch() {
        let mut kept = tracker(with_rule(WECHAT, RuleTarget::KeepAsIs));
        open_panel(&mut kept, PINYIN);
        assert_eq!(arrive(&mut kept, WECHAT, ABC, trigger_at(10.02), Some(10.021)), Restore::None);

        let mut secure = first_run();
        open_panel(&mut secure, PINYIN);
        let password = Moment { is_secure_input: true, ..trigger_at(10.02) };
        assert_eq!(arrive(&mut secure, WECHAT, ABC, password, Some(10.021)), Restore::None);
    }

    /// A tap that waited to see whether a second one came is confirmed only after the panel opened.
    #[test]
    fn a_tap_made_before_the_panel_opened_is_for_the_app_underneath() {
        for (pressed_at, expected) in [(9.9, Restore::None), (10.5, select(PINYIN))] {
            let mut tracker = first_run();
            assert_eq!(arrive(&mut tracker, RAYCAST, PINYIN, QUIET, Some(10.0)), select_slot("english"));
            trigger(&mut tracker, RAYCAST, trigger_at(pressed_at));

            assert_eq!(arrive(&mut tracker, WECHAT, KANA, QUIET, Some(11.0)), expected, "pressed at {pressed_at}");
        }
    }

    #[test]
    fn a_trigger_pressed_right_after_the_panel_closed_stands_on_a_page_with_a_rule() {
        let mut tracker = browsing(slots());
        open_panel(&mut tracker, PINYIN);
        trigger(&mut tracker, RAYCAST, trigger_at(20.0));

        assert_eq!(arrive(&mut tracker, CHROME, KANA, QUIET, Some(19.9)), Restore::None);
        assert_eq!(read(&mut tracker, PageContext::Rule("example.jp".into()), KANA, QUIET), Restore::None);
    }

    #[test]
    fn a_panel_that_changed_nothing_causes_no_switch() {
        let mut tracker = first_run();
        open_panel(&mut tracker, ABC);
        assert_eq!(close(&mut tracker, WECHAT, ABC), Restore::None);
    }

    #[test]
    fn a_password_field_under_the_panel_is_left_alone() {
        let mut tracker = first_run();
        open_panel(&mut tracker, PINYIN);
        let secure = Moment { is_secure_input: true, ..QUIET };
        assert_eq!(arrive(&mut tracker, WECHAT, ABC, secure, None), Restore::None);
    }

    #[test]
    fn a_keep_as_is_app_under_the_panel_is_left_alone() {
        let mut tracker = tracker(with_rule(WECHAT, RuleTarget::KeepAsIs));
        open_panel(&mut tracker, PINYIN);
        assert_eq!(close(&mut tracker, WECHAT, ABC), Restore::None);
    }

    #[test]
    fn an_app_with_a_target_of_its_own_still_gets_that_target() {
        let mut ruled = tracker(with_rule(WECHAT, to_slot("japanese")));
        open_panel(&mut ruled, PINYIN);
        assert_eq!(close(&mut ruled, WECHAT, ABC), select_slot("japanese"));

        let mut defaulted = tracker(ActivationSettings { default_slot: Some("japanese".into()), ..launcher_only() });
        open_panel(&mut defaulted, PINYIN);
        assert_eq!(close(&mut defaulted, WECHAT, ABC), select_slot("japanese"));
    }

    #[test]
    fn another_app_opened_from_the_panel_does_not_get_the_source() {
        let mut tracker = first_run();
        open_panel(&mut tracker, PINYIN);
        assert_eq!(close(&mut tracker, NOTES, ABC), Restore::None);
        assert_eq!(close(&mut tracker, WECHAT, ABC), Restore::None, "coming back later is not the panel closing");
    }

    #[test]
    fn one_launcher_over_another_still_covers_the_same_app() {
        let mut tracker = first_run();
        open_panel(&mut tracker, PINYIN);
        arrive(&mut tracker, SPOTLIGHT, ABC, QUIET, None);
        assert_eq!(close(&mut tracker, WECHAT, ABC), select(PINYIN));
    }

    #[test]
    fn a_browser_page_without_a_rule_gets_the_source_back_once_it_is_read() {
        let mut tracker = browsing(["english", "chinese"].map(SlotId::from).into());
        open_panel(&mut tracker, PINYIN);
        assert_eq!(close(&mut tracker, CHROME, ABC), Restore::None, "the page decides first");
        assert_eq!(read(&mut tracker, PageContext::NoRule, ABC, QUIET), select(PINYIN));
    }

    // Whether apps are followed at all

    #[test]
    fn a_launcher_slot_alone_is_enough_to_follow_apps() {
        assert!(ActivationSettings { slots: ["english".into()].into(), ..launcher_only() }.is_anything_on());
    }

    #[test]
    fn without_a_usable_launcher_slot_nothing_is_followed() {
        let none = ActivationSettings { slots: ["english".into()].into(), launcher_slot: None, ..launcher_only() };
        assert!(!none.is_anything_on());
        let deleted = ActivationSettings { slots: ["chinese".into()].into(), ..launcher_only() };
        assert!(!deleted.is_anything_on(), "a deleted slot");
    }
}

/// One trigger pressed around one opening and closing of a launcher panel, in every order the
/// events can come in: the press, the look made for it, the timed looks, the panel opening and
/// closing, the end of the wait for a second tap, and the switch landing.
mod launcher_panel_order_tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Event {
        Opens,
        Closes,
        Press,
        Look,
        TapWaitEnds,
        Lands,
    }
    use Event::*;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum LookKind {
        Works,
        Fails,
        /// It comes back after the longest delay that still counts as the moment of the press.
        IsLate,
    }

    #[derive(Debug, Clone, Copy)]
    struct Variant {
        look: LookKind,
        /// The trigger's key has a double tap too, so its switch is asked for only once that is ruled out.
        tap_waits: bool,
        /// CmdIME's own switches land only once everything else has happened.
        restores_are_slow: bool,
        /// The app hears of a change of the panel one event later.
        notices_are_late: bool,
    }

    #[derive(Debug, Clone, Copy)]
    enum Pending {
        Trigger(f64),
        Restore(&'static str),
    }

    #[derive(Debug, Clone, Copy)]
    struct Notice {
        is_up: bool,
        changed_after: Option<f64>,
    }

    /// The app around the tracker: what the platform does with the panel, the triggers and the
    /// switches, in the order it does it.
    struct Stage {
        variant: Variant,
        tracker: Tracker,
        presence: LauncherPresence,
        clock: f64,
        is_panel_up: bool,
        is_panel_in_front: bool,
        source: &'static str,
        pending: Option<Pending>,
        pressed_at: Option<f64>,
        waiting_tap_at: Option<f64>,
        notices: Vec<Notice>,
    }

    /// The one source with this id, for as long as the test runs.
    fn known(source: &str) -> &'static str {
        [ABC, PINYIN, KANA].into_iter().find(|s| *s == source).unwrap()
    }

    impl Stage {
        fn new(variant: Variant, settings: &ActivationSettings) -> Self {
            let mut tracker = Tracker::new(Some(OWN.into()), Some(WECHAT.into()), None, 0, settings.clone());
            tracker.source_changed(PINYIN, QUIET, 0.0);
            let mut stage = Stage {
                variant,
                tracker,
                presence: LauncherPresence::default(),
                clock: 100.0,
                is_panel_up: false,
                is_panel_in_front: false,
                source: PINYIN,
                pending: None,
                pressed_at: None,
                waiting_tap_at: None,
                notices: Vec::new(),
            };
            stage.timed_look();
            stage
        }

        fn front(&self) -> &'static str {
            if self.is_panel_in_front { RAYCAST } else { WECHAT }
        }

        fn moment(&self) -> Moment {
            match self.pending {
                None => QUIET,
                Some(Pending::Restore(_)) => RESTORING,
                Some(Pending::Trigger(time)) => trigger_at(time),
            }
        }

        fn handle(&mut self, event: Event) {
            let earlier = std::mem::take(&mut self.notices);
            self.clock += 0.001;
            match event {
                Opens => self.is_panel_up = true,
                Closes => self.is_panel_up = false,
                Press => {
                    self.pressed_at = Some(self.clock);
                    if self.variant.tap_waits {
                        self.waiting_tap_at = Some(self.clock);
                    } else {
                        self.pending = Some(Pending::Trigger(self.clock));
                    }
                }
                Look => self.extra_look(),
                TapWaitEnds => {
                    if let Some(time) = self.waiting_tap_at.take() {
                        self.pending = Some(Pending::Trigger(time));
                    }
                }
                Lands => {
                    if let Some(Pending::Trigger(_)) = self.pending {
                        self.land();
                    }
                }
            }
            self.settle(earlier);
        }

        fn timed_look(&mut self) {
            let earlier = std::mem::take(&mut self.notices);
            self.clock += 0.001;
            let has_changed = self.presence.record(self.found(), self.clock, None);
            self.note(has_changed);
            self.settle(earlier);
        }

        fn finish(&mut self) {
            self.timed_look();
            self.timed_look();
            while self.pending.is_some() {
                self.land();
            }
        }

        fn found(&self) -> LauncherRead {
            if self.is_panel_up { LauncherRead::Launcher(29) } else { LauncherRead::Other }
        }

        fn extra_look(&mut self) {
            let pressed_at = self.pressed_at.unwrap_or(self.clock);
            let read = if self.variant.look == LookKind::Fails { LauncherRead::Failed } else { self.found() };
            let ended_at = if self.variant.look == LookKind::IsLate { pressed_at + MAXIMUM_LOOK_DELAY + 0.001 } else { self.clock };
            let has_changed = self.presence.record_look(read, pressed_at, self.clock, ended_at);
            self.note(has_changed);
        }

        fn note(&mut self, has_changed: bool) {
            if has_changed {
                self.notices.push(Notice { is_up: self.presence.launcher.is_some(), changed_after: self.presence.changed_after });
            }
        }

        fn settle(&mut self, earlier: Vec<Notice>) {
            for notice in earlier {
                self.deliver(notice);
            }
            if !self.variant.notices_are_late {
                for notice in std::mem::take(&mut self.notices) {
                    self.deliver(notice);
                }
            }
            if !self.variant.restores_are_slow
                && let Some(Pending::Restore(_)) = self.pending
            {
                self.land();
            }
        }

        fn deliver(&mut self, notice: Notice) {
            if !notice.is_up
                && let Some(changed_after) = notice.changed_after
                && let Some(opened_after) = self.tracker.panel_opened_after()
                && self.waiting_tap_at.is_some_and(|tap| (opened_after..changed_after).contains(&tap))
            {
                self.waiting_tap_at = None;
            }
            self.is_panel_in_front = notice.is_up;
            let activation = Activation {
                app: self.front().into(),
                is_regular: true,
                actual: None,
                surface: None,
                panel_changed_after: notice.changed_after,
            };
            let moment = self.moment();
            let selected = match self.tracker.app_activated(&activation, Some(self.source), moment, &slot_of) {
                Restore::None => return,
                Restore::Select(source) | Restore::PutBack(source) => known(&source),
                Restore::SelectSlot(slot) => [ABC, PINYIN, KANA].into_iter().find(|s| slot_of(s).as_ref() == Some(&slot)).unwrap(),
            };
            self.pending = Some(Pending::Restore(selected));
        }

        fn land(&mut self) {
            let moment = self.moment();
            match self.pending {
                None => return,
                Some(Pending::Trigger(_)) => {
                    self.source = KANA;
                    self.tracker.trigger_confirmed(self.source, Some(self.front()), true, None, moment, 0.0);
                }
                Some(Pending::Restore(source)) => {
                    self.source = source;
                    self.tracker.switch_confirmed(self.source, moment);
                }
            }
            self.pending = None;
        }
    }

    /// Every order of the events that can happen, with the panel opening before it closes and the
    /// look and the switch after the press.
    fn orders(tap_waits: bool) -> Vec<Vec<Event>> {
        fn extend(order: &[Event], rest: &[Event], tap_waits: bool) -> Vec<Vec<Event>> {
            if rest.is_empty() {
                return vec![order.to_vec()];
            }
            let mut all = Vec::new();
            for &next in rest {
                let needed = match next {
                    Closes => Some(Opens),
                    Look | TapWaitEnds => Some(Press),
                    Lands => Some(if tap_waits { TapWaitEnds } else { Press }),
                    Opens | Press => None,
                };
                if needed.is_none_or(|n| order.contains(&n)) {
                    let rest: Vec<Event> = rest.iter().copied().filter(|e| *e != next).collect();
                    all.extend(extend(&[order, &[next]].concat(), &rest, tap_waits));
                }
            }
            all
        }
        let events = [Opens, Closes, Press, Look, TapWaitEnds, Lands];
        let used: Vec<Event> = events.into_iter().filter(|e| tap_waits || *e != TapWaitEnds).collect();
        extend(&[], &used, tap_waits)
    }

    struct Run<'a> {
        order: &'a [Event],
        variant: Variant,
        /// After which events a timed look comes, by their place in the order.
        timed_looks: Vec<bool>,
        end: Stage,
    }

    impl Run<'_> {
        fn place(&self, event: Event) -> usize {
            self.order.iter().position(|e| *e == event).unwrap()
        }

        fn is_before(&self, first: Event, second: Event) -> bool {
            self.place(first) < self.place(second)
        }

        fn has_timed_look(&self, from: Event, to: Event) -> bool {
            self.timed_looks[self.place(from)..self.place(to)].contains(&true)
        }

        /// The panel opened or closed between the press and the look for it: nobody can tell.
        fn is_press_unclear(&self) -> bool {
            [Opens, Closes].into_iter().any(|e| self.is_before(Press, e) && self.is_before(e, Look))
        }

        fn is_pressed_in_panel(&self) -> bool {
            self.is_before(Opens, Press) && self.is_before(Press, Closes)
        }

        /// The order in words, a dot after an event for a timed look.
        fn name(&self) -> String {
            let events: Vec<String> =
                self.order.iter().zip(&self.timed_looks).map(|(e, look)| format!("{e:?}{}", if *look { "." } else { "" })).collect();
            format!("{} | {:?}", events.join(" "), self.variant)
        }
    }

    fn every_run(settings: &ActivationSettings, mut check: impl FnMut(&Run)) {
        for tap_waits in [false, true] {
            for order in orders(tap_waits) {
                for looks in 0..1 << order.len() {
                    let timed_looks: Vec<bool> = (0..order.len()).map(|k| looks & (1 << k) != 0).collect();
                    for look in [LookKind::Works, LookKind::Fails, LookKind::IsLate] {
                        for flags in 0..4 {
                            let variant = Variant { look, tap_waits, restores_are_slow: flags & 1 != 0, notices_are_late: flags & 2 != 0 };
                            let mut stage = Stage::new(variant, settings);
                            for (event, has_timed_look) in order.iter().zip(&timed_looks) {
                                stage.handle(*event);
                                if *has_timed_look {
                                    stage.timed_look();
                                }
                            }
                            stage.finish();
                            check(&Run { order: &order, variant, timed_looks: timed_looks.clone(), end: stage });
                        }
                    }
                }
            }
        }
    }

    /// Runs every order and variant; expected names the source a run should end with, or none when it
    /// says nothing about that run.
    fn check(settings: ActivationSettings, ending: impl Fn(&Stage) -> Option<String>, expected: impl Fn(&Run) -> Option<&'static str>) {
        let mut checked = 0;
        let mut wrong = Vec::new();
        every_run(&settings, |run| {
            let Some(source) = expected(run) else { return };
            checked += 1;
            let ended = ending(&run.end);
            if ended.as_deref() != Some(source) {
                wrong.push(format!("{}: {ended:?}", run.name()));
            }
        });
        assert!(checked > 1000, "only {checked} checked");
        assert!(wrong.is_empty(), "{} of {checked}, such as {}", wrong.len(), wrong[..wrong.len().min(3)].join("; "));
    }

    fn source(stage: &Stage) -> Option<String> {
        Some(stage.source.into())
    }

    /// An app without a target of its own keeps what was chosen in it, and gets back what it had
    /// after a choice made in the panel.
    #[test]
    fn every_order_leaves_the_app_underneath_with_its_own_source() {
        check(launcher_only(), source, |run| {
            if run.variant.look != LookKind::Works || run.is_press_unclear() {
                return None;
            }
            Some(if run.is_pressed_in_panel() { PINYIN } else { KANA })
        });
    }

    /// A look that failed or came late leaves the timed looks to tell. Where they cannot, a choice
    /// made in the app is still never undone; one made in the panel may stay.
    #[test]
    fn without_a_look_at_the_press_a_choice_made_in_the_app_is_never_undone() {
        check(launcher_only(), source, |run| {
            if run.variant.look == LookKind::Works || run.is_press_unclear() {
                return None;
            }
            if !run.is_pressed_in_panel() {
                return Some(KANA);
            }
            let is_dated = run.has_timed_look(Opens, Press) && run.has_timed_look(Look, Closes);
            is_dated.then_some(PINYIN)
        });
    }

    /// What was remembered for the app underneath is never replaced by what it had before a choice
    /// made in it. Only a panel that opens after the press, and is seen before or by the look for it,
    /// can do that.
    #[test]
    fn a_choice_made_in_the_app_underneath_stays_remembered() {
        let remembered = |stage: &Stage| stage.tracker.remembered().get(WECHAT).cloned();
        check(ActivationSettings { remembers_per_app: true, ..launcher_only() }, remembered, |run| {
            let is_mistakable = run.is_press_unclear() && (run.variant.look == LookKind::Works || run.has_timed_look(Opens, Look));
            (run.is_before(Lands, Opens) && !is_mistakable).then_some(KANA)
        });
    }

    /// A rule of the app underneath applies when the panel closes, unless a trigger was pressed since.
    #[test]
    fn a_rule_of_the_app_underneath_is_not_skipped_for_a_choice_made_in_the_panel() {
        check(with_rule(WECHAT, to_slot("chinese")), source, |run| {
            if run.variant.look != LookKind::Works || run.is_press_unclear() {
                return None;
            }
            if run.is_pressed_in_panel() {
                return Some(PINYIN);
            }
            run.is_before(Closes, Press).then_some(KANA)
        });
    }
}
