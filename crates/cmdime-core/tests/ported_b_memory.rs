//! App Memory, ported from the Swift tests of the same names: one module per Swift suite, one test
//! per Swift test, with the same events in the same order.

use cmdime_core::catalog;
use cmdime_core::json::{self, Json};
use cmdime_core::memory::PageContext::{NoRule, Unknown};
use cmdime_core::memory::SurfaceKind::{Browser, Terminal};
use cmdime_core::memory::{Activation, Moment, PageContext, Reading, Restore, Seen, Surface, Tracker};
use cmdime_core::model::{Config, SlotId, SourcePreference};
use cmdime_core::rules::RuleTarget::KeepAsIs;
use cmdime_core::rules::{ActivationSettings, AppRule, ProgramRule, RuleTarget, WebsiteRule};
use std::collections::{BTreeMap, BTreeSet};

const OWN: &str = "com.shunmei.cmd-ime";
const TERMINAL: &str = "com.apple.Terminal";
const WECHAT: &str = "com.tencent.xinWeChat";
const SAFARI: &str = "com.apple.Safari";
const CHROME: &str = "com.google.Chrome";
const GHOSTTY: &str = "com.mitchellh.ghostty";
const GHOSTTY_PID: i64 = 701;
const ABC: &str = "com.apple.keylayout.ABC";
const PINYIN: &str = "com.apple.inputmethod.SCIM.ITABC";
const KOTOERI: &str = "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese";

const QUIET: Moment = Moment { is_own_switch_pending: false, is_restore_pending: false, is_secure_input: false, trigger_pressed_at: None };
const OWN_PENDING: Moment = Moment { is_own_switch_pending: true, ..QUIET };
const RESTORE_PENDING: Moment = Moment { is_own_switch_pending: true, is_restore_pending: true, ..QUIET };
const SECURE: Moment = Moment { is_secure_input: true, ..QUIET };

fn slots() -> BTreeSet<SlotId> {
    ["english", "chinese", "japanese"].map(SlotId::from).into()
}

fn slot_of(source: &str) -> Option<SlotId> {
    match source {
        ABC => Some("english".into()),
        PINYIN => Some("chinese".into()),
        KOTOERI => Some("japanese".into()),
        _ => None,
    }
}

/// A caller that does not say which slot a source belongs to.
fn no_slots(_: &str) -> Option<SlotId> {
    None
}

fn app_rules<const N: usize>(rules: [AppRule; N]) -> BTreeMap<String, AppRule> {
    rules.map(|r| (r.app.clone(), r)).into()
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

fn rule(key: &str) -> PageContext {
    PageContext::Rule(key.into())
}

fn browser_at(pid: i64) -> Option<Surface> {
    Some(Surface { kind: Browser, pid })
}

fn terminal_at(pid: i64) -> Option<Surface> {
    Some(Surface { kind: Terminal, pid })
}

fn to(app: &str) -> Activation {
    Activation { app: app.into(), is_regular: true, actual: None, surface: None, panel_changed_after: None }
}

fn to_browser(app: &str, pid: i64) -> Activation {
    Activation { surface: browser_at(pid), ..to(app) }
}

fn to_terminal(app: &str, pid: i64) -> Activation {
    Activation { surface: terminal_at(pid), ..to(app) }
}

fn seen(app: &str, pid: Option<i64>) -> Seen {
    Seen { app: Some(app.into()), pid }
}

fn tracker(front: &str, settings: ActivationSettings) -> Tracker {
    Tracker::new(Some(OWN.into()), Some(front.into()), None, 0, settings)
}

/// App Memory on and nothing else.
fn remembering(front: &str) -> Tracker {
    tracker(front, ActivationSettings { remembers_per_app: true, ..Default::default() })
}

fn remembered<'a>(tracker: &'a Tracker, app: &str) -> Option<&'a str> {
    tracker.remembered().get(app).map(String::as_str)
}

mod app_memory_tracker_tests {
    use super::*;

    #[test]
    fn restores_on_return() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots), Restore::None);
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(PINYIN));
    }

    #[test]
    fn first_visit_keeps_source() {
        let mut tracker = remembering(WECHAT);

        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots), Restore::None);
    }

    #[test]
    fn no_select_when_already_current() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(PINYIN), QUIET, &no_slots), Restore::None);
    }

    #[test]
    fn activation_snapshots_the_app_being_left() {
        let mut tracker = remembering(WECHAT);

        tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots);

        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn pending_own_switch_is_ignored() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.source_changed(KOTOERI, OWN_PENDING, 0.0);

        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn pending_own_switch_is_not_snapshotted() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.app_activated(&to(TERMINAL), Some(KOTOERI), OWN_PENDING, &no_slots);

        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn confirmed_switch_is_remembered() {
        let mut tracker = remembering(WECHAT);

        tracker.switch_confirmed(PINYIN, QUIET);

        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn secure_input_app_is_neither_recorded_nor_restored() {
        let mut tracker = remembering(SAFARI);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(SAFARI), Some(ABC), SECURE, &no_slots), Restore::None);
        tracker.source_changed(ABC, SECURE, 0.0);
        assert_eq!(remembered(&tracker, SAFARI), Some(PINYIN));
    }

    #[test]
    fn forced_source_is_not_snapshotted_after_secure_input_ends() {
        let mut tracker = remembering(SAFARI);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.source_changed(ABC, SECURE, 0.0);

        // The password field lost focus, secure input ended, macOS repeated the current source.
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &no_slots);

        assert_eq!(remembered(&tracker, SAFARI), Some(PINYIN));
    }

    #[test]
    fn change_after_forced_source_is_remembered() {
        let mut tracker = remembering(SAFARI);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.source_changed(ABC, SECURE, 0.0);

        tracker.source_changed(KOTOERI, QUIET, 0.0);

        assert_eq!(remembered(&tracker, SAFARI), Some(KOTOERI));
    }

    #[test]
    fn forced_arrival_is_not_snapshotted() {
        let passwords = "com.1password.1password";
        let mut tracker = remembering(SAFARI);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.source_changed(ABC, SECURE, 0.0);
        tracker.app_activated(&to(passwords), Some(ABC), QUIET, &no_slots);

        // Back in the browser with the password field still focused, then on to another app.
        tracker.app_activated(&to(SAFARI), Some(ABC), SECURE, &no_slots);
        tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &no_slots);

        assert_eq!(remembered(&tracker, SAFARI), Some(PINYIN));
    }

    #[test]
    fn forced_during_pending_restore_is_marked() {
        let mut tracker = remembering(SAFARI);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.source_changed(ABC, Moment { is_own_switch_pending: true, is_secure_input: true, ..QUIET }, 0.0);
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(ABC), QUIET, &no_slots);

        assert_eq!(remembered(&tracker, SAFARI), Some(PINYIN));
    }

    #[test]
    fn confirmed_switch_under_secure_input_is_not_remembered() {
        let mut tracker = remembering(SAFARI);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.switch_confirmed(ABC, SECURE);

        assert_eq!(remembered(&tracker, SAFARI), Some(PINYIN));
    }

    #[test]
    fn own_app_is_skipped() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(OWN), Some(PINYIN), QUIET, &no_slots), Restore::None);
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.switch_confirmed(ABC, QUIET);

        assert_eq!(remembered(&tracker, OWN), None);
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(PINYIN));
    }

    #[test]
    fn non_regular_app_is_ignored() {
        let notification_center = "com.apple.UserNotificationCenter";
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        assert_eq!(
            tracker.app_activated(&Activation { is_regular: false, ..to(notification_center) }, Some(PINYIN), QUIET, &no_slots),
            Restore::None
        );
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(tracker.front(), Some(WECHAT));
        assert_eq!(remembered(&tracker, notification_center), None);
        assert_eq!(remembered(&tracker, WECHAT), Some(ABC));
    }

    #[test]
    fn own_app_counts_whatever_its_policy() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.app_activated(&Activation { is_regular: false, ..to(OWN) }, Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(tracker.front(), Some(OWN));
        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn same_app_activation_is_ignored() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), Restore::None);
        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn pending_restore_is_put_back_for_an_app_without_memory() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(KOTOERI, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(KOTOERI), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(KOTOERI));

        assert_eq!(tracker.app_activated(&to(SAFARI), Some(ABC), RESTORE_PENDING, &no_slots), put_back(ABC));
    }

    #[test]
    fn pending_restore_gives_way_to_the_next_apps_memory() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(KOTOERI, QUIET, 0.0);
        tracker.app_activated(&to(SAFARI), Some(KOTOERI), QUIET, &no_slots);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(KOTOERI));

        assert_eq!(tracker.app_activated(&to(SAFARI), Some(ABC), RESTORE_PENDING, &no_slots), select(PINYIN));
    }

    #[test]
    fn pending_restore_compares_with_the_arrival_source() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(KOTOERI, QUIET, 0.0);
        tracker.app_activated(&to(SAFARI), Some(KOTOERI), QUIET, &no_slots);
        tracker.source_changed(KOTOERI, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(KOTOERI), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(KOTOERI));

        // The Kana key already brought in the restore's target before Safari came to the front.
        assert_eq!(tracker.app_activated(&to(SAFARI), Some(KOTOERI), RESTORE_PENDING, &no_slots), select(KOTOERI));
    }

    #[test]
    fn pending_restore_is_put_back_for_secure_and_own_apps() {
        let secure_and_pending = Moment { is_secure_input: true, ..RESTORE_PENDING };
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(KOTOERI, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(KOTOERI), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(KOTOERI));

        assert_eq!(tracker.app_activated(&to(SAFARI), Some(ABC), secure_and_pending, &no_slots), put_back(ABC));
        assert_eq!(tracker.app_activated(&to(OWN), Some(ABC), RESTORE_PENDING, &no_slots), put_back(ABC));
    }

    #[test]
    fn pending_trigger_is_not_put_back() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(KOTOERI, QUIET, 0.0);
        tracker.app_activated(&to(TERMINAL), Some(KOTOERI), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots);

        assert_eq!(tracker.app_activated(&to(SAFARI), Some(ABC), OWN_PENDING, &no_slots), Restore::None);
    }

    #[test]
    fn forget_all_clears() {
        let mut tracker = remembering(WECHAT);
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.forget_all();

        assert_eq!(remembered(&tracker, WECHAT), None);
    }
}

mod app_memory_tracker_website_tests {
    use super::*;

    const CHROME_PID: i64 = 501;
    const JA_SITE: &str = "example.jp";
    const QUIET_SITE: &str = "bank.example";

    /// Chrome has the slot rule chinese; example.jp is japanese; bank.example is Keep as is.
    fn make_tracker() -> Tracker {
        make_tracker_with(false, Some(AppRule::new(CHROME, to_slot("chinese"))))
    }

    fn make_tracker_with(remembers_per_app: bool, chrome_rule: Option<AppRule>) -> Tracker {
        let settings = ActivationSettings {
            remembers_per_app,
            rules: chrome_rule.into_iter().map(|r| (r.app.clone(), r)).collect(),
            restores_after_password: true,
            slots: slots(),
            website_rules: vec![WebsiteRule::new(JA_SITE, to_slot("japanese")), WebsiteRule::new(QUIET_SITE, KeepAsIs)],
            ..Default::default()
        };
        tracker(TERMINAL, settings)
    }

    /// Chrome comes to the front on ABC; its own target waits for the page.
    fn activate_chrome(tracker: &mut Tracker, moment: Moment) -> Restore {
        tracker.app_activated(&to_browser(CHROME, CHROME_PID), Some(ABC), moment, &slot_of)
    }

    fn reading(tracker: &Tracker, sequence: i64, context: PageContext) -> Reading {
        Reading { pid: CHROME_PID, generation: tracker.generation(), sequence, context, pane: None, is_focus_outside_page: false }
    }

    fn read_page(tracker: &mut Tracker, sequence: i64, context: PageContext, source: &str, moment: Moment) -> Restore {
        let reading = reading(tracker, sequence, context);
        tracker.page_read(Browser, &reading, &Seen::default(), Some(source), moment, &slot_of)
    }

    #[test]
    fn hold_decides_once() {
        let mut tracker = make_tracker();

        assert_eq!(activate_chrome(&mut tracker, QUIET), Restore::None);
        assert!(tracker.is_holding());
        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET), select_slot("japanese"));
        assert!(!tracker.is_holding());
        assert_eq!(read_page(&mut tracker, 2, rule(JA_SITE), KOTOERI, QUIET), Restore::None);
    }

    #[test]
    fn hold_falls_back_to_the_browser() {
        for page in [NoRule, Unknown] {
            let mut tracker = make_tracker();
            activate_chrome(&mut tracker, QUIET);
            assert_eq!(read_page(&mut tracker, 1, page.clone(), ABC, QUIET), select_slot("chinese"), "page={page:?}");
        }
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        assert_eq!(
            tracker.hold_expired(Browser, tracker.generation(), &Seen::default(), Some(ABC), QUIET, &slot_of),
            select_slot("chinese")
        );
        assert_eq!(tracker.hold_expired(Browser, tracker.generation(), &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
    }

    #[test]
    fn stale_results_are_dropped() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        let generation = tracker.generation();

        let other_pid = Reading { pid: 9, generation, sequence: 1, context: rule(JA_SITE), pane: None, is_focus_outside_page: false };
        assert_eq!(tracker.page_read(Browser, &other_pid, &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
        assert!(tracker.is_holding());

        read_page(&mut tracker, 5, NoRule, ABC, QUIET);
        assert_eq!(read_page(&mut tracker, 4, rule(JA_SITE), PINYIN, QUIET), Restore::None);

        tracker.app_activated(&to(TERMINAL), Some(PINYIN), QUIET, &no_slots);
        activate_chrome(&mut tracker, QUIET);
        let old = Reading { pid: CHROME_PID, generation, sequence: 6, context: rule(JA_SITE), pane: None, is_focus_outside_page: false };
        assert_eq!(tracker.page_read(Browser, &old, &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
        assert!(tracker.is_holding());
    }

    #[test]
    fn result_for_an_app_already_left_is_dropped() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        assert_eq!(
            tracker.page_read(Browser, &reading(&tracker, 1, rule(JA_SITE)), &seen(TERMINAL, None), Some(ABC), QUIET, &slot_of),
            Restore::None
        );
    }

    #[test]
    fn trigger_during_the_hold_wins() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        tracker.trigger_confirmed(PINYIN, Some(CHROME), true, browser_at(CHROME_PID), OWN_PENDING, 0.0);

        assert!(!tracker.is_holding());
        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), PINYIN, QUIET), Restore::None);
        // The page is known now, so moving to a page without a rule gives the browser's target again.
        assert_eq!(read_page(&mut tracker, 2, NoRule, ABC, QUIET), select_slot("chinese"));
    }

    #[test]
    fn manual_change_during_the_hold_stands() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        tracker.source_changed(PINYIN, QUIET, 0.0);

        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), PINYIN, QUIET), Restore::None);
    }

    #[test]
    fn trigger_pending_at_activation() {
        let mut tracker = make_tracker();

        assert_eq!(activate_chrome(&mut tracker, OWN_PENDING), Restore::None);
        assert!(!tracker.is_holding());
        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), ABC, OWN_PENDING), Restore::None);
        assert_eq!(read_page(&mut tracker, 2, rule(JA_SITE), ABC, QUIET), Restore::None);
    }

    #[test]
    fn later_reads() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, NoRule, ABC, QUIET);

        assert_eq!(read_page(&mut tracker, 2, rule(JA_SITE), PINYIN, QUIET), select_slot("japanese"));
        // The address bar keeps the page's context.
        assert_eq!(read_page(&mut tracker, 3, Unknown, KOTOERI, QUIET), Restore::None);
        assert_eq!(read_page(&mut tracker, 4, rule(JA_SITE), ABC, QUIET), Restore::None);
        assert_eq!(read_page(&mut tracker, 5, NoRule, KOTOERI, QUIET), select_slot("chinese"));
    }

    #[test]
    fn not_read_to_no_rule() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        tracker.hold_expired(Browser, tracker.generation(), &Seen::default(), Some(ABC), QUIET, &slot_of);

        assert_eq!(read_page(&mut tracker, 1, NoRule, ABC, QUIET), Restore::None);
    }

    #[test]
    fn website_switch_is_not_remembered() {
        let mut tracker = make_tracker_with(true, None);
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);
        read_page(&mut tracker, 2, NoRule, ABC, OWN_PENDING);

        tracker.switch_confirmed(KOTOERI, QUIET);

        assert_eq!(remembered(&tracker, CHROME), None);
    }

    #[test]
    fn remember_paths_follow_the_page() {
        let mut tracker = make_tracker_with(true, None);
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);
        tracker.switch_confirmed(KOTOERI, QUIET);

        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.trigger_confirmed(ABC, Some(CHROME), true, browser_at(CHROME_PID), OWN_PENDING, 0.0);
        assert_eq!(remembered(&tracker, CHROME), None);

        read_page(&mut tracker, 2, NoRule, ABC, QUIET);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        assert_eq!(remembered(&tracker, CHROME), Some(PINYIN));
    }

    #[test]
    fn leaving_from_a_ruled_page() {
        let mut tracker = make_tracker_with(true, None);
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, NoRule, ABC, QUIET);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        read_page(&mut tracker, 2, rule(JA_SITE), PINYIN, QUIET);
        tracker.switch_confirmed(KOTOERI, QUIET);

        tracker.app_activated(&to(TERMINAL), Some(KOTOERI), QUIET, &no_slots);

        assert_eq!(remembered(&tracker, CHROME), Some(PINYIN));
    }

    #[test]
    fn pending_website_switch_is_put_back() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);

        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(KOTOERI), RESTORE_PENDING, &no_slots), put_back(ABC));
    }

    #[test]
    fn keep_as_is_site() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        assert_eq!(read_page(&mut tracker, 1, rule(QUIET_SITE), ABC, QUIET), Restore::None);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.source_changed(ABC, SECURE, 0.0);
        assert!(!tracker.awaits_secure_input_end());
    }

    #[test]
    fn keep_as_is_browser_is_not_watched() {
        let mut tracker = make_tracker_with(false, Some(AppRule::new(CHROME, KeepAsIs)));

        assert_eq!(activate_chrome(&mut tracker, QUIET), Restore::None);
        assert_eq!(tracker.watch(Browser), None);
        assert!(!tracker.is_holding());
    }

    #[test]
    fn no_rules_no_hold() {
        let mut tracker = tracker(
            TERMINAL,
            ActivationSettings { rules: app_rules([AppRule::new(CHROME, to_slot("chinese"))]), slots: slots(), ..Default::default() },
        );

        assert_eq!(activate_chrome(&mut tracker, QUIET), select_slot("chinese"));
        assert_eq!(tracker.watch(Browser), None);
    }

    #[test]
    fn repeated_source_does_not_cancel_the_hold() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        tracker.source_changed(ABC, QUIET, 0.0);

        assert!(tracker.is_holding());
        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET), select_slot("japanese"));
    }

    #[test]
    fn expiry_for_an_app_already_left() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        assert_eq!(tracker.hold_expired(Browser, tracker.generation(), &seen(TERMINAL, None), Some(ABC), QUIET, &slot_of), Restore::None);
        assert!(!tracker.is_holding());
    }

    #[test]
    fn put_back_uses_the_latest_source() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);
        tracker.switch_confirmed(KOTOERI, QUIET);
        read_page(&mut tracker, 2, NoRule, KOTOERI, QUIET);
        tracker.switch_confirmed(PINYIN, QUIET);

        read_page(&mut tracker, 3, rule(JA_SITE), PINYIN, QUIET);

        assert_eq!(tracker.app_activated(&to(TERMINAL), Some(KOTOERI), RESTORE_PENDING, &no_slots), put_back(PINYIN));
    }

    #[test]
    fn browser_in_front_at_start() {
        let mut tracker = Tracker::new(
            Some(OWN.into()),
            Some(CHROME.into()),
            browser_at(CHROME_PID),
            0,
            ActivationSettings {
                slots: slots(),
                website_rules: vec![WebsiteRule::new(JA_SITE, to_slot("japanese"))],
                ..Default::default()
            },
        );

        assert_eq!(tracker.watch(Browser).map(|w| w.0), Some(CHROME_PID));
        assert!(!tracker.is_holding());
        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET), select_slot("japanese"));
    }

    #[test]
    fn trigger_confirmed_after_the_wait_ended() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        assert_eq!(tracker.hold_expired(Browser, tracker.generation(), &Seen::default(), Some(ABC), OWN_PENDING, &slot_of), Restore::None);

        tracker.trigger_confirmed(PINYIN, Some(CHROME), true, browser_at(CHROME_PID), OWN_PENDING, 0.0);

        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), PINYIN, QUIET), Restore::None);
    }

    #[test]
    fn pending_website_switch_is_retired_by_the_next_page() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);

        assert_eq!(read_page(&mut tracker, 2, rule(QUIET_SITE), KOTOERI, RESTORE_PENDING), put_back(ABC));
    }

    #[test]
    fn read_from_old_rules_is_dropped() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        let old = reading(&tracker, 1, rule(JA_SITE));

        let mut settings = tracker.settings().clone();
        settings.website_rules.push(WebsiteRule::new("sub.example.jp", KeepAsIs));
        tracker.update(settings, QUIET);

        assert_eq!(tracker.page_read(Browser, &old, &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
        assert_eq!(read_page(&mut tracker, 2, rule("sub.example.jp"), ABC, QUIET), Restore::None);
    }

    #[test]
    fn no_put_back_after_moving_to_a_keep_as_is_site() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, NoRule, ABC, QUIET);
        tracker.switch_confirmed(PINYIN, QUIET);
        tracker.source_changed(ABC, SECURE, 0.0);
        assert!(tracker.awaits_secure_input_end());

        read_page(&mut tracker, 2, rule(QUIET_SITE), ABC, SECURE);

        assert_eq!(tracker.secure_input_ended(Some(ABC), QUIET, &no_slots), Restore::None);
    }

    #[test]
    fn generation_base() {
        let mut tracker = Tracker::new(
            Some(OWN.into()),
            Some(TERMINAL.into()),
            None,
            7,
            ActivationSettings { remembers_per_app: true, ..Default::default() },
        );

        tracker.app_activated(&to(CHROME), Some(ABC), QUIET, &no_slots);

        assert_eq!(tracker.generation(), 8);
    }

    #[test]
    fn same_browser_other_process() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        let first = reading(&tracker, 1, rule(JA_SITE));
        let other_pid = 777;

        assert_eq!(tracker.app_activated(&to_browser(CHROME, other_pid), Some(ABC), QUIET, &slot_of), Restore::None);

        assert_eq!(tracker.watch(Browser).map(|w| w.0), Some(other_pid));
        assert!(tracker.is_holding());
        assert_eq!(tracker.page_read(Browser, &first, &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
    }

    #[test]
    fn pending_switch_is_retired_for_another_process() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);

        assert_eq!(tracker.app_activated(&to_browser(CHROME, 777), Some(KOTOERI), RESTORE_PENDING, &slot_of), put_back(ABC));
    }

    #[test]
    fn trigger_in_another_process() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, NoRule, ABC, QUIET);

        tracker.trigger_confirmed(ABC, Some(CHROME), true, browser_at(777), OWN_PENDING, 0.0);
        assert_eq!(tracker.app_activated(&to_browser(CHROME, 777), Some(ABC), QUIET, &slot_of), Restore::None);

        assert!(!tracker.is_holding());
        assert_eq!(
            tracker.page_read(
                Browser,
                &Reading {
                    pid: 777,
                    generation: tracker.generation(),
                    sequence: 2,
                    context: rule(JA_SITE),
                    pane: None,
                    is_focus_outside_page: false
                },
                &Seen::default(),
                Some(ABC),
                QUIET,
                &slot_of
            ),
            Restore::None
        );
    }

    #[test]
    fn expiry_for_another_process() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        assert_eq!(
            tracker.hold_expired(Browser, tracker.generation(), &seen(CHROME, Some(777)), Some(ABC), QUIET, &slot_of),
            Restore::None
        );
    }

    #[test]
    fn read_for_another_process_in_front() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);

        assert_eq!(
            tracker.page_read(Browser, &reading(&tracker, 1, rule(JA_SITE)), &seen(CHROME, Some(777)), Some(ABC), QUIET, &slot_of),
            Restore::None
        );
        assert!(tracker.is_holding());
    }

    #[test]
    fn read_in_flight_across_a_trigger() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, NoRule, ABC, QUIET);
        let in_flight = reading(&tracker, 2, rule(JA_SITE));

        tracker.trigger_confirmed(PINYIN, Some(CHROME), true, browser_at(CHROME_PID), OWN_PENDING, 0.0);

        assert_eq!(tracker.page_read(Browser, &in_flight, &Seen::default(), Some(PINYIN), QUIET, &slot_of), Restore::None);
        assert_eq!(read_page(&mut tracker, 3, rule(JA_SITE), PINYIN, QUIET), Restore::None);
    }

    #[test]
    fn manual_choice_after_the_wait_expired() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        tracker.hold_expired(Browser, tracker.generation(), &Seen::default(), Some(ABC), QUIET, &slot_of);
        tracker.switch_confirmed(PINYIN, QUIET);

        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET), Restore::None);
    }

    #[test]
    fn rules_change_keeps_the_memory_exclusion() {
        let mut tracker = make_tracker_with(true, None);
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, NoRule, ABC, QUIET);
        tracker.source_changed(PINYIN, QUIET, 0.0);
        read_page(&mut tracker, 2, rule(JA_SITE), PINYIN, QUIET);
        tracker.switch_confirmed(KOTOERI, QUIET);

        let mut settings = tracker.settings().clone();
        settings.website_rules.push(WebsiteRule::new("unrelated.example", KeepAsIs));
        tracker.update(settings, QUIET);
        tracker.app_activated(&to(TERMINAL), Some(KOTOERI), QUIET, &no_slots);

        assert_eq!(remembered(&tracker, CHROME), Some(PINYIN));
    }

    #[test]
    fn settings_change_retires_a_website_switch() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);

        let mut settings = tracker.settings().clone();
        settings.rules.insert(CHROME.into(), AppRule::new(CHROME, KeepAsIs));

        assert_eq!(tracker.update(settings, RESTORE_PENDING), put_back(ABC));
    }

    #[test]
    fn settings_change_leaves_a_trigger_alone() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        read_page(&mut tracker, 1, rule(JA_SITE), ABC, QUIET);

        let mut settings = tracker.settings().clone();
        settings.rules.insert(CHROME.into(), AppRule::new(CHROME, KeepAsIs));

        assert_eq!(tracker.update(settings, OWN_PENDING), Restore::None);
    }

    #[test]
    fn rules_change_keeps_the_choice_barrier() {
        let mut tracker = make_tracker();
        activate_chrome(&mut tracker, QUIET);
        tracker.trigger_confirmed(PINYIN, Some(CHROME), true, browser_at(CHROME_PID), OWN_PENDING, 0.0);

        let mut settings = tracker.settings().clone();
        settings.website_rules.push(WebsiteRule::new("unrelated.example", KeepAsIs));
        tracker.update(settings, QUIET);

        assert_eq!(read_page(&mut tracker, 1, rule(JA_SITE), PINYIN, QUIET), Restore::None);
    }
}

mod app_memory_tracker_program_tests {
    use super::*;

    fn ghostty_rule() -> AppRule {
        AppRule::new(GHOSTTY, to_slot("japanese"))
    }

    /// claude is chinese, zsh is english, vim is Keep as is; node has no rule.
    fn settings_with(ghostty_rule: Option<AppRule>, remembers_per_app: bool, program_rules_paused: bool) -> ActivationSettings {
        ActivationSettings {
            remembers_per_app,
            rules: ghostty_rule.into_iter().map(|r| (r.app.clone(), r)).collect(),
            restores_after_password: true,
            slots: slots(),
            program_rules: vec![
                ProgramRule::new("claude", to_slot("chinese")),
                ProgramRule::new("zsh", to_slot("english")),
                ProgramRule::new("vim", KeepAsIs),
            ],
            program_rules_paused,
            ..Default::default()
        }
    }

    /// Ghostty itself has the slot rule japanese.
    fn make_tracker() -> Tracker {
        make_tracker_with(settings_with(Some(ghostty_rule()), false, false))
    }

    fn make_tracker_with(settings: ActivationSettings) -> Tracker {
        tracker(WECHAT, settings)
    }

    /// Ghostty comes to the front on a source; its own target waits for the program.
    fn activate_ghostty(tracker: &mut Tracker, source: &str) -> Restore {
        tracker.app_activated(&to_terminal(GHOSTTY, GHOSTTY_PID), Some(source), QUIET, &slot_of)
    }

    fn read(tracker: &mut Tracker, sequence: i64, program: PageContext, pane: Option<&str>, source: &str, moment: Moment) -> Restore {
        let generation = tracker.generation();
        let reading = Reading {
            pid: GHOSTTY_PID,
            generation,
            sequence,
            context: program,
            pane: pane.map(str::to_owned),
            is_focus_outside_page: false,
        };
        tracker.page_read(Terminal, &reading, &Seen::default(), Some(source), moment, &slot_of)
    }

    /// A focus notice for a pane, received at a time.
    fn focus(tracker: &mut Tracker, pane: &str, at: f64) {
        tracker.pane_focused(GHOSTTY_PID, pane, at, &Seen::default());
    }

    #[test]
    fn activation_applies_the_rule() {
        let mut tracker = make_tracker();

        assert_eq!(activate_ghostty(&mut tracker, ABC), Restore::None);
        assert!(tracker.is_holding());
        assert_eq!(tracker.watch(Terminal).map(|w| w.0), Some(GHOSTTY_PID));
        assert_eq!(tracker.watch(Browser), None);

        assert_eq!(read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));
        assert!(!tracker.is_holding());
    }

    #[test]
    fn activation_falls_back_to_the_terminal() {
        for program in [NoRule, rule("node")] {
            let mut tracker = make_tracker();
            activate_ghostty(&mut tracker, ABC);

            assert_eq!(read(&mut tracker, 1, program.clone(), None, ABC, QUIET), select_slot("japanese"), "program={program:?}");
        }
    }

    #[test]
    fn expiry_falls_back_to_the_terminal() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);

        assert_eq!(
            tracker.hold_expired(Terminal, tracker.generation(), &Seen::default(), Some(ABC), QUIET, &slot_of),
            select_slot("japanese")
        );
        assert_eq!(read(&mut tracker, 1, rule("claude"), Some("A"), KOTOERI, QUIET), select_slot("chinese"));
    }

    #[test]
    fn website_expiry_is_not_for_a_terminal() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);

        assert_eq!(tracker.hold_expired(Browser, tracker.generation(), &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
        assert!(tracker.is_holding());
    }

    #[test]
    fn pane_focus_reapplies() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);

        focus(&mut tracker, "B", 1.0);
        assert_eq!(read(&mut tracker, 2, rule("zsh"), Some("B"), PINYIN, QUIET), select_slot("english"));
        tracker.switch_confirmed(ABC, RESTORE_PENDING);

        focus(&mut tracker, "A", 2.0);
        assert_eq!(read(&mut tracker, 3, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));
    }

    #[test]
    fn same_program_in_another_pane_reapplies() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);
        tracker.source_changed(ABC, QUIET, 0.0);
        // The switch by hand stands while the pane and its program stay the same.
        assert_eq!(read(&mut tracker, 2, rule("claude"), Some("A"), ABC, QUIET), Restore::None);

        focus(&mut tracker, "B", 1.0);

        assert_eq!(read(&mut tracker, 3, rule("claude"), Some("B"), ABC, QUIET), select_slot("chinese"));
    }

    #[test]
    fn focus_change_seen_by_a_read() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(read(&mut tracker, 2, rule("claude"), Some("B"), ABC, QUIET), select_slot("chinese"));
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);
        let generation = tracker.generation();
        tracker.source_changed(ABC, QUIET, 0.0);

        focus(&mut tracker, "B", 1.0);

        assert_eq!(tracker.generation(), generation);
        assert_eq!(read(&mut tracker, 3, rule("claude"), Some("B"), ABC, QUIET), Restore::None);
    }

    #[test]
    fn program_change_in_one_pane() {
        // Ghostty has its own rule (japanese): a fallback to it would show.
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        assert_eq!(read(&mut tracker, 1, rule("zsh"), Some("A"), ABC, QUIET), Restore::None);

        assert_eq!(read(&mut tracker, 2, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);

        assert_eq!(read(&mut tracker, 3, rule("node"), Some("A"), PINYIN, QUIET), Restore::None);
        assert_eq!(read(&mut tracker, 4, NoRule, Some("A"), PINYIN, QUIET), Restore::None);
        assert_eq!(read(&mut tracker, 5, rule("zsh"), Some("A"), PINYIN, QUIET), select_slot("english"));
    }

    #[test]
    fn pane_focus_without_a_rule() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);

        focus(&mut tracker, "B", 1.0);

        assert_eq!(read(&mut tracker, 2, NoRule, Some("B"), PINYIN, QUIET), Restore::None);
    }

    #[test]
    fn keep_as_is_program() {
        let mut tracker = make_tracker_with(settings_with(None, true, false));
        activate_ghostty(&mut tracker, ABC);

        assert_eq!(read(&mut tracker, 1, rule("vim"), Some("A"), ABC, QUIET), Restore::None);
        tracker.source_changed(KOTOERI, QUIET, 0.0);

        assert_eq!(remembered(&tracker, GHOSTTY), None);
    }

    #[test]
    fn prefix_key_around_focus() {
        for restore_arrives_late in [false, true] {
            let mut tracker = make_tracker();
            activate_ghostty(&mut tracker, ABC);
            read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
            tracker.switch_confirmed(PINYIN, RESTORE_PENDING);

            // The multiplexer selects ASCII for its prefix mode, then puts the source back.
            tracker.source_changed(ABC, QUIET, 0.0);
            assert_eq!(
                read(&mut tracker, 2, rule("claude"), Some("A"), ABC, QUIET),
                Restore::None,
                "restore_arrives_late={restore_arrives_late:?}"
            );
            if !restore_arrives_late {
                tracker.source_changed(PINYIN, QUIET, 0.0);
            }
            focus(&mut tracker, "B", 1.0);
            if restore_arrives_late {
                tracker.source_changed(PINYIN, QUIET, 0.0);
            }

            assert_eq!(
                read(&mut tracker, 3, rule("zsh"), Some("B"), PINYIN, QUIET),
                select_slot("english"),
                "restore_arrives_late={restore_arrives_late:?}"
            );
            assert_eq!(
                read(&mut tracker, 4, rule("zsh"), Some("B"), PINYIN, QUIET),
                Restore::None,
                "restore_arrives_late={restore_arrives_late:?}"
            );
        }
    }

    #[test]
    fn prefix_key_during_the_activation_wait() {
        let mut ruled = make_tracker();
        activate_ghostty(&mut ruled, KOTOERI);
        ruled.source_changed(ABC, QUIET, 0.0);
        assert_eq!(read(&mut ruled, 1, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));

        let mut unruled = make_tracker();
        activate_ghostty(&mut unruled, PINYIN);
        unruled.source_changed(ABC, QUIET, 0.0);
        unruled.source_changed(PINYIN, QUIET, 0.0);
        assert_eq!(read(&mut unruled, 1, NoRule, Some("A"), PINYIN, QUIET), select_slot("japanese"));
    }

    #[test]
    fn hand_switch_does_not_retire_a_read() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        let on_its_way = Reading {
            pid: GHOSTTY_PID,
            generation: tracker.generation(),
            sequence: 1,
            context: rule("claude"),
            pane: Some("A".into()),
            is_focus_outside_page: false,
        };

        tracker.source_changed(KOTOERI, QUIET, 0.0);

        assert_eq!(tracker.page_read(Terminal, &on_its_way, &Seen::default(), Some(KOTOERI), QUIET, &slot_of), select_slot("chinese"));
    }

    #[test]
    fn read_from_before_the_focus_notice_is_stale() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        let old = Reading {
            pid: GHOSTTY_PID,
            generation: tracker.generation(),
            sequence: 2,
            context: rule("zsh"),
            pane: Some("A".into()),
            is_focus_outside_page: false,
        };

        focus(&mut tracker, "B", 1.0);

        assert_eq!(tracker.page_read(Terminal, &old, &Seen::default(), Some(PINYIN), QUIET, &slot_of), Restore::None);
    }

    #[test]
    fn trigger_after_focus_wins() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);
        focus(&mut tracker, "B", 1.0);

        tracker.trigger_confirmed(KOTOERI, Some(GHOSTTY), true, terminal_at(GHOSTTY_PID), OWN_PENDING, 2.0);

        assert_eq!(read(&mut tracker, 2, rule("zsh"), Some("B"), KOTOERI, QUIET), Restore::None);
        assert_eq!(read(&mut tracker, 3, rule("zsh"), Some("B"), KOTOERI, QUIET), Restore::None);
    }

    #[test]
    fn trigger_retires_a_read_on_its_way() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        let old = Reading {
            pid: GHOSTTY_PID,
            generation: tracker.generation(),
            sequence: 1,
            context: rule("claude"),
            pane: Some("A".into()),
            is_focus_outside_page: false,
        };

        tracker.trigger_confirmed(KOTOERI, Some(GHOSTTY), true, terminal_at(GHOSTTY_PID), OWN_PENDING, 1.0);

        assert_eq!(tracker.page_read(Terminal, &old, &Seen::default(), Some(KOTOERI), QUIET, &slot_of), Restore::None);
        assert_eq!(read(&mut tracker, 2, rule("claude"), Some("A"), KOTOERI, QUIET), Restore::None);
    }

    #[test]
    fn password_field_in_a_ruled_pane() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);

        tracker.source_changed(ABC, SECURE, 0.0);

        assert_eq!(tracker.secure_input_ended(Some(ABC), QUIET, &slot_of), select_slot("chinese"));
    }

    #[test]
    fn memory_holds_only_what_was_used_without_a_rule() {
        let mut tracker = make_tracker_with(settings_with(None, true, false));
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);
        tracker.source_changed(KOTOERI, QUIET, 0.0);
        assert_eq!(remembered(&tracker, GHOSTTY), None);

        read(&mut tracker, 2, NoRule, Some("A"), KOTOERI, QUIET);
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(remembered(&tracker, GHOSTTY), Some(ABC));
    }

    #[test]
    fn pausing_retires_a_switch_in_flight() {
        for during_a_pane_wait in [false, true] {
            let mut tracker = make_tracker();
            activate_ghostty(&mut tracker, ABC);
            read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
            if during_a_pane_wait {
                focus(&mut tracker, "B", 1.0);
            }

            assert_eq!(
                tracker.update(settings_with(Some(ghostty_rule()), false, true), RESTORE_PENDING),
                put_back(ABC),
                "during_a_pane_wait={during_a_pane_wait:?}"
            );
            assert_eq!(tracker.watch(Terminal), None, "during_a_pane_wait={during_a_pane_wait:?}");
            assert!(!tracker.is_holding(), "during_a_pane_wait={during_a_pane_wait:?}");
        }
    }

    #[test]
    fn rules_change_starts_a_new_generation() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        read(&mut tracker, 1, rule("claude"), Some("A"), ABC, QUIET);
        tracker.switch_confirmed(PINYIN, RESTORE_PENDING);
        let old = Reading {
            pid: GHOSTTY_PID,
            generation: tracker.generation(),
            sequence: 2,
            context: rule("zsh"),
            pane: Some("A".into()),
            is_focus_outside_page: false,
        };
        let mut changed = settings_with(Some(ghostty_rule()), false, false);
        changed.program_rules = vec![ProgramRule::new("claude", to_slot("japanese"))];

        tracker.update(changed, QUIET);

        assert_eq!(tracker.page_read(Terminal, &old, &Seen::default(), Some(PINYIN), QUIET, &slot_of), Restore::None);
        assert_eq!(read(&mut tracker, 3, rule("claude"), Some("A"), PINYIN, QUIET), select_slot("japanese"));
    }

    #[test]
    fn rules_changed_elsewhere() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        let old = Reading {
            pid: GHOSTTY_PID,
            generation: tracker.generation(),
            sequence: 1,
            context: rule("claude"),
            pane: Some("A".into()),
            is_focus_outside_page: false,
        };
        tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots);
        let mut changed = settings_with(Some(ghostty_rule()), false, false);
        changed.program_rules = vec![ProgramRule::new("claude", to_slot("japanese"))];
        tracker.update(changed, QUIET);

        activate_ghostty(&mut tracker, ABC);

        assert_eq!(tracker.page_read(Terminal, &old, &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
        assert_eq!(read(&mut tracker, 2, rule("claude"), Some("A"), ABC, QUIET), select_slot("japanese"));
    }

    #[test]
    fn not_watched_when_kept_or_paused() {
        let mut kept = make_tracker_with(settings_with(Some(AppRule::new(GHOSTTY, KeepAsIs)), false, false));
        activate_ghostty(&mut kept, ABC);
        let mut paused = make_tracker_with(settings_with(Some(ghostty_rule()), false, true));

        assert_eq!(kept.watch(Terminal), None);
        assert!(!kept.is_holding());
        assert_eq!(activate_ghostty(&mut paused, ABC), select_slot("japanese"));
        assert_eq!(paused.watch(Terminal), None);
    }

    #[test]
    fn notices_for_another_terminal_are_dropped() {
        let mut tracker = make_tracker();
        activate_ghostty(&mut tracker, ABC);
        let generation = tracker.generation();

        tracker.pane_focused(9, "B", 1.0, &Seen::default());
        tracker.pane_focused(GHOSTTY_PID, "B", 1.0, &seen(WECHAT, None));

        assert_eq!(tracker.generation(), generation);
        let reading = Reading {
            pid: GHOSTTY_PID,
            generation,
            sequence: 1,
            context: rule("claude"),
            pane: Some("A".into()),
            is_focus_outside_page: false,
        };
        assert_eq!(tracker.page_read(Terminal, &reading, &seen(WECHAT, None), Some(ABC), QUIET, &slot_of), Restore::None);
    }
}

mod app_memory_tracker_program_ordering_tests {
    use super::*;

    fn tracker_with(settings: ActivationSettings) -> Tracker {
        Tracker::new(Some("cmdime".into()), Some("editor".into()), None, 0, settings)
    }

    /// claude is chinese, zsh is english; the terminal has no rule of its own and remembers.
    fn tracker() -> Tracker {
        tracker_with(ActivationSettings {
            remembers_per_app: true,
            restores_after_password: true,
            slots: slots(),
            program_rules: vec![ProgramRule::new("claude", to_slot("chinese")), ProgramRule::new("zsh", to_slot("english"))],
            ..Default::default()
        })
    }

    fn activate(state: &mut Tracker) {
        state.app_activated(&to_terminal(GHOSTTY, GHOSTTY_PID), Some(ABC), QUIET, &slot_of);
    }

    fn in_front() -> Seen {
        seen(GHOSTTY, Some(GHOSTTY_PID))
    }

    fn read(state: &mut Tracker, sequence: i64, program: PageContext, pane: Option<&str>, source: &str, moment: Moment) -> Restore {
        let generation = state.generation();
        let reading = Reading {
            pid: GHOSTTY_PID,
            generation,
            sequence,
            context: program,
            pane: pane.map(str::to_owned),
            is_focus_outside_page: false,
        };
        state.page_read(Terminal, &reading, &in_front(), Some(source), moment, &slot_of)
    }

    fn focus(state: &mut Tracker, pane: &str, at: f64) {
        state.pane_focused(GHOSTTY_PID, pane, at, &in_front());
    }

    fn trigger(state: &mut Tracker, source: &str, at: f64) {
        state.trigger_confirmed(source, Some(GHOSTTY), true, terminal_at(GHOSTTY_PID), OWN_PENDING, at);
    }

    /// Pane A runs claude and its rule's switch to chinese has landed.
    fn on_claude_in_a() -> Tracker {
        let mut state = tracker();
        activate(&mut state);
        read(&mut state, 1, rule("claude"), Some("A"), ABC, QUIET);
        state.switch_confirmed(PINYIN, RESTORE_PENDING);
        state
    }

    #[test]
    fn late_focus_notice_keeps_the_trigger() {
        let mut state = on_claude_in_a();
        trigger(&mut state, KOTOERI, 2.0);

        focus(&mut state, "B", 1.0);

        assert_eq!(read(&mut state, 2, rule("zsh"), Some("B"), KOTOERI, QUIET), Restore::None);
    }

    #[test]
    fn trigger_in_the_pane_left_ends_with_it() {
        let mut state = on_claude_in_a();
        trigger(&mut state, KOTOERI, 1.0);

        focus(&mut state, "B", 2.0);

        assert_eq!(read(&mut state, 2, rule("zsh"), Some("B"), KOTOERI, QUIET), select_slot("english"));
    }

    #[test]
    fn read_then_earlier_notice_for_the_same_pane() {
        let mut state = on_claude_in_a();
        trigger(&mut state, KOTOERI, 2.0);

        assert_eq!(read(&mut state, 2, rule("zsh"), Some("B"), KOTOERI, QUIET), Restore::None);
        focus(&mut state, "B", 1.0);

        assert_eq!(read(&mut state, 3, rule("zsh"), Some("B"), KOTOERI, QUIET), Restore::None);
    }

    #[test]
    fn read_then_later_notice_retires_the_old_trigger() {
        for first_read in [Unknown, rule("zsh")] {
            let mut state = on_claude_in_a();
            trigger(&mut state, KOTOERI, 1.0);

            assert_eq!(read(&mut state, 2, first_read.clone(), Some("C"), KOTOERI, QUIET), Restore::None, "first_read={first_read:?}");
            focus(&mut state, "C", 2.0);

            assert_eq!(read(&mut state, 3, rule("zsh"), Some("C"), KOTOERI, QUIET), select_slot("english"), "first_read={first_read:?}");
        }
    }

    #[test]
    fn trigger_between_two_notices() {
        let mut state = on_claude_in_a();
        trigger(&mut state, KOTOERI, 2.0);

        focus(&mut state, "B", 1.0);
        focus(&mut state, "C", 3.0);

        assert_eq!(read(&mut state, 2, rule("zsh"), Some("C"), KOTOERI, QUIET), select_slot("english"));
    }

    #[test]
    fn latest_choice_stands() {
        for notice_at in [2.0, 4.0] {
            let mut state = on_claude_in_a();
            state.source_changed(KOTOERI, QUIET, 2.0);
            state.source_changed(ABC, QUIET, 3.0);
            trigger(&mut state, KOTOERI, 4.0);

            focus(&mut state, "B", notice_at);

            assert_eq!(read(&mut state, 2, rule("zsh"), Some("B"), KOTOERI, QUIET), Restore::None, "notice_at={notice_at:?}");
        }
    }

    #[test]
    fn pending_switch_is_put_back() {
        let mut state = tracker();
        activate(&mut state);
        assert_eq!(read(&mut state, 1, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));

        focus(&mut state, "B", 1.0);

        assert_eq!(read(&mut state, 2, NoRule, Some("B"), ABC, RESTORE_PENDING), put_back(ABC));
    }

    #[test]
    fn landed_switch_is_put_back() {
        for first_read_cannot_tell in [false, true] {
            let mut state = tracker();
            activate(&mut state);
            assert_eq!(
                read(&mut state, 1, rule("claude"), Some("A"), ABC, QUIET),
                select_slot("chinese"),
                "first_read_cannot_tell={first_read_cannot_tell:?}"
            );
            focus(&mut state, "B", 1.0);
            state.switch_confirmed(PINYIN, RESTORE_PENDING);
            if first_read_cannot_tell {
                assert_eq!(
                    read(&mut state, 2, Unknown, None, PINYIN, QUIET),
                    Restore::None,
                    "first_read_cannot_tell={first_read_cannot_tell:?}"
                );
            }

            assert_eq!(
                read(&mut state, 3, NoRule, Some("B"), PINYIN, QUIET),
                put_back(ABC),
                "first_read_cannot_tell={first_read_cannot_tell:?}"
            );
            assert_eq!(
                read(&mut state, 4, NoRule, Some("B"), ABC, QUIET),
                Restore::None,
                "first_read_cannot_tell={first_read_cannot_tell:?}"
            );
        }
    }

    #[test]
    fn new_choice_ends_the_put_back() {
        for by_trigger in [false, true] {
            let mut state = tracker();
            activate(&mut state);
            read(&mut state, 1, rule("claude"), Some("A"), ABC, QUIET);
            focus(&mut state, "B", 1.0);
            state.switch_confirmed(PINYIN, RESTORE_PENDING);
            if by_trigger {
                trigger(&mut state, KOTOERI, 2.0);
            } else {
                state.source_changed(KOTOERI, QUIET, 2.0);
            }

            assert_eq!(read(&mut state, 2, NoRule, Some("B"), KOTOERI, QUIET), Restore::None, "by_trigger={by_trigger:?}");
        }
    }

    #[test]
    fn pane_wait_expiry() {
        for is_pending in [false, true] {
            let mut state = tracker();
            activate(&mut state);
            read(&mut state, 1, rule("claude"), Some("A"), ABC, QUIET);
            if !is_pending {
                state.switch_confirmed(PINYIN, RESTORE_PENDING);
            }
            focus(&mut state, "B", 1.0);

            let result = state.hold_expired(
                Terminal,
                state.generation(),
                &Seen::default(),
                Some(if is_pending { ABC } else { PINYIN }),
                if is_pending { RESTORE_PENDING } else { QUIET },
                &slot_of,
            );

            assert_eq!(result, if is_pending { put_back(ABC) } else { Restore::None }, "is_pending={is_pending:?}");
            assert!(!state.is_holding(), "is_pending={is_pending:?}");
        }
    }

    #[test]
    fn pane_wait_round_trip() {
        let mut state = on_claude_in_a();
        focus(&mut state, "B", 1.0);
        let old = Reading {
            pid: GHOSTTY_PID,
            generation: state.generation(),
            sequence: 2,
            context: rule("zsh"),
            pane: Some("B".into()),
            is_focus_outside_page: false,
        };
        state.app_activated(&to("editor"), Some(PINYIN), QUIET, &no_slots);

        activate(&mut state);

        assert_eq!(state.page_read(Terminal, &old, &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
        assert!(state.is_holding());
        assert_eq!(read(&mut state, 3, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));
    }

    #[test]
    fn unreadable_pane_keeps_rule_source_out_of_memory() {
        let mut state = on_claude_in_a();
        assert_eq!(remembered(&state, GHOSTTY), None);

        focus(&mut state, "B", 1.0);
        assert_eq!(read(&mut state, 2, Unknown, None, PINYIN, QUIET), Restore::None);
        state.app_activated(&to("editor"), Some(PINYIN), QUIET, &no_slots);

        assert_eq!(remembered(&state, GHOSTTY), None);
    }

    #[test]
    fn choice_before_the_first_read_is_not_remembered() {
        let mut state = tracker();
        activate(&mut state);

        state.source_changed(KOTOERI, QUIET, 1.0);
        read(&mut state, 1, rule("claude"), Some("A"), KOTOERI, QUIET);
        state.switch_confirmed(PINYIN, RESTORE_PENDING);
        assert_eq!(remembered(&state, GHOSTTY), None);
        state.app_activated(&to("editor"), Some(PINYIN), QUIET, &no_slots);
        activate(&mut state);

        assert_eq!(read(&mut state, 2, NoRule, Some("A"), ABC, QUIET), Restore::None);
    }

    #[test]
    fn hand_switch_and_memory() {
        let mut ruled = on_claude_in_a();
        ruled.source_changed(KOTOERI, QUIET, 0.0);
        assert_eq!(read(&mut ruled, 2, rule("claude"), Some("A"), KOTOERI, QUIET), Restore::None);
        assert_eq!(remembered(&ruled, GHOSTTY), None);

        let mut unruled = tracker();
        activate(&mut unruled);
        read(&mut unruled, 1, NoRule, Some("A"), ABC, QUIET);
        unruled.source_changed(KOTOERI, QUIET, 0.0);
        unruled.app_activated(&to("editor"), Some(KOTOERI), QUIET, &no_slots);
        assert_eq!(remembered(&unruled, GHOSTTY), Some(KOTOERI));
    }

    #[test]
    fn password_put_back_stays_with_its_pane() {
        let mut state = on_claude_in_a();
        state.source_changed(ABC, SECURE, 1.0);
        assert!(state.awaits_secure_input_end());

        focus(&mut state, "B", 2.0);
        assert_eq!(read(&mut state, 2, rule("zsh"), Some("B"), ABC, QUIET), Restore::None);

        assert_eq!(state.secure_input_ended(Some(ABC), QUIET, &slot_of), Restore::None);
    }

    #[test]
    fn new_pane_password_before_its_notice() {
        let mut state = tracker();
        activate(&mut state);
        read(&mut state, 1, NoRule, Some("A"), ABC, QUIET);
        state.source_changed(PINYIN, QUIET, 1.0);
        // Focus is in B already: its password field replaces chinese, and B's notice (received at 2) comes after.
        state.source_changed(ABC, SECURE, 3.0);

        focus(&mut state, "B", 2.0);
        read(&mut state, 2, NoRule, Some("B"), ABC, SECURE);

        assert_eq!(state.secure_input_ended(Some(ABC), QUIET, &slot_of), select(PINYIN));
    }

    #[test]
    fn repeated_notice_keeps_the_put_back() {
        let mut state = tracker();
        activate(&mut state);
        read(&mut state, 1, NoRule, Some("A"), ABC, QUIET);
        state.source_changed(PINYIN, QUIET, 1.0);
        state.source_changed(ABC, SECURE, 2.0);

        focus(&mut state, "A", 3.0);

        assert_eq!(state.secure_input_ended(Some(ABC), QUIET, &slot_of), select(PINYIN));
    }

    #[test]
    fn password_ends_before_the_new_pane_is_read() {
        let mut state = on_claude_in_a();
        // In B already: a switch by hand, then B's password field; B's notice was received at 1.
        state.source_changed(KOTOERI, QUIET, 2.0);
        state.source_changed(ABC, SECURE, 3.0);

        focus(&mut state, "B", 1.0);

        assert_eq!(state.secure_input_ended(Some(ABC), QUIET, &slot_of), select(KOTOERI));
    }

    #[test]
    fn undecided_program_remembers_nothing() {
        let mut by_trigger = tracker();
        activate(&mut by_trigger);
        trigger(&mut by_trigger, KOTOERI, 1.0);
        assert_eq!(remembered(&by_trigger, GHOSTTY), None);

        let mut by_leaving = tracker();
        activate(&mut by_leaving);
        by_leaving.source_changed(KOTOERI, QUIET, 1.0);
        by_leaving.app_activated(&to("editor"), Some(KOTOERI), QUIET, &no_slots);
        assert_eq!(remembered(&by_leaving, GHOSTTY), None);

        let mut stale = tracker();
        activate(&mut stale);
        read(&mut stale, 1, NoRule, Some("A"), ABC, QUIET);
        stale.source_changed(PINYIN, QUIET, 0.0);
        focus(&mut stale, "B", 1.0);
        stale.source_changed(KOTOERI, QUIET, 2.0);
        stale.app_activated(&to("editor"), Some(KOTOERI), QUIET, &no_slots);
        assert_eq!(remembered(&stale, GHOSTTY), Some(PINYIN));
    }

    #[test]
    fn read_under_a_password_field_defers() {
        let mut state = on_claude_in_a();
        state.source_changed(ABC, QUIET, 0.0);

        // Already ASCII: the password field of pane B replaces nothing.
        assert_eq!(read(&mut state, 2, rule("claude"), Some("B"), ABC, SECURE), Restore::None);
        assert!(!state.awaits_secure_input_end());
        assert_eq!(state.hold_expired(Terminal, state.generation(), &Seen::default(), Some(ABC), SECURE, &slot_of), Restore::None);

        assert_eq!(read(&mut state, 3, rule("claude"), Some("B"), ABC, QUIET), select_slot("chinese"));
    }

    #[test]
    fn rule_read_under_a_password_field_is_decided_later() {
        // A program that starts in the pane in focus while its password field is up: no wait exists.
        let mut started = tracker();
        activate(&mut started);
        read(&mut started, 1, NoRule, Some("A"), ABC, QUIET);
        assert_eq!(read(&mut started, 2, rule("claude"), Some("A"), ABC, SECURE), Restore::None);
        assert_eq!(read(&mut started, 3, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));
        assert_eq!(read(&mut started, 4, rule("claude"), Some("A"), ABC, QUIET), Restore::None);

        // A pane focus whose wait expires after the password field ended and before the next read.
        let mut focused = on_claude_in_a();
        focused.source_changed(ABC, QUIET, 0.0);
        assert_eq!(read(&mut focused, 2, rule("claude"), Some("B"), ABC, SECURE), Restore::None);
        assert_eq!(focused.hold_expired(Terminal, focused.generation(), &Seen::default(), Some(ABC), QUIET, &slot_of), Restore::None);
        assert_eq!(read(&mut focused, 3, rule("claude"), Some("B"), ABC, QUIET), select_slot("chinese"));
    }

    #[test]
    fn choice_ends_a_deferred_decision() {
        let mut state = tracker();
        activate(&mut state);
        read(&mut state, 1, NoRule, Some("A"), ABC, QUIET);
        assert_eq!(read(&mut state, 2, rule("claude"), Some("A"), ABC, SECURE), Restore::None);
        trigger(&mut state, KOTOERI, 1.0);
        assert_eq!(read(&mut state, 3, rule("claude"), Some("A"), KOTOERI, QUIET), Restore::None);
        assert_eq!(read(&mut state, 4, rule("claude"), Some("A"), KOTOERI, QUIET), Restore::None);

        let browser = "com.google.Chrome";
        let browser_pid = 900;
        let mut web = tracker_with(ActivationSettings {
            slots: slots(),
            website_rules: vec![WebsiteRule::new("example.cn", to_slot("chinese"))],
            ..Default::default()
        });
        web.app_activated(&to_browser(browser, browser_pid), Some(ABC), QUIET, &slot_of);
        fn page(web: &mut Tracker, sequence: i64, context: PageContext, source: &str, moment: Moment) -> Restore {
            web.page_read(
                Browser,
                &Reading { pid: 900, generation: web.generation(), sequence, context, pane: None, is_focus_outside_page: false },
                &Seen::default(),
                Some(source),
                moment,
                &slot_of,
            )
        }
        page(&mut web, 1, NoRule, ABC, QUIET);
        assert_eq!(page(&mut web, 2, rule("example.cn"), ABC, SECURE), Restore::None);
        web.source_changed(KOTOERI, QUIET, 0.0);
        assert_eq!(page(&mut web, 3, rule("example.cn"), KOTOERI, QUIET), Restore::None);
        assert_eq!(page(&mut web, 4, rule("example.cn"), KOTOERI, QUIET), Restore::None);
    }

    #[test]
    fn password_rule_ends_the_retired_switch() {
        let mut state = tracker_with(ActivationSettings {
            restores_after_password: true,
            slots: slots(),
            program_rules: vec![ProgramRule::new("claude", to_slot("chinese")), ProgramRule::new("vim", to_slot("japanese"))],
            ..Default::default()
        });
        activate(&mut state);
        assert_eq!(read(&mut state, 1, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));
        focus(&mut state, "B", 1.0);
        state.switch_confirmed(PINYIN, RESTORE_PENDING);
        state.source_changed(ABC, SECURE, 2.0);
        assert_eq!(read(&mut state, 2, rule("vim"), Some("B"), ABC, SECURE), Restore::None);

        assert_eq!(state.secure_input_ended(Some(ABC), QUIET, &slot_of), select_slot("japanese"));
        state.switch_confirmed(KOTOERI, RESTORE_PENDING);

        // vim exits in B: a program without a rule changes nothing, and pane A's switch is long over.
        assert_eq!(read(&mut state, 3, NoRule, Some("B"), KOTOERI, QUIET), Restore::None);
    }

    #[test]
    fn watchers_count_their_own_reads() {
        let browser = "com.google.Chrome";
        let browser_pid = 900;
        let mut state = tracker_with(ActivationSettings {
            slots: slots(),
            website_rules: vec![WebsiteRule::new("example.jp", to_slot("japanese"))],
            program_rules: vec![ProgramRule::new("claude", to_slot("chinese"))],
            ..Default::default()
        });
        state.app_activated(&to_browser(browser, browser_pid), Some(ABC), QUIET, &slot_of);
        state.page_read(
            Browser,
            &Reading {
                pid: browser_pid,
                generation: state.generation(),
                sequence: 50,
                context: NoRule,
                pane: None,
                is_focus_outside_page: false,
            },
            &Seen::default(),
            Some(ABC),
            QUIET,
            &slot_of,
        );

        activate(&mut state);
        assert_eq!(read(&mut state, 1, rule("claude"), Some("A"), ABC, QUIET), select_slot("chinese"));

        state.app_activated(&to_browser(browser, browser_pid), Some(PINYIN), QUIET, &slot_of);
        assert_eq!(
            state.page_read(
                Browser,
                &Reading {
                    pid: browser_pid,
                    generation: state.generation(),
                    sequence: 51,
                    context: rule("example.jp"),
                    pane: None,
                    is_focus_outside_page: false
                },
                &Seen::default(),
                Some(PINYIN),
                QUIET,
                &slot_of
            ),
            select_slot("japanese")
        );
    }

    #[test]
    fn program_settings_do_not_reapply_website_rules() {
        let browser = "com.google.Chrome";
        let browser_pid = 900;
        let mut settings = ActivationSettings {
            slots: slots(),
            website_rules: vec![WebsiteRule::new("example.jp", to_slot("japanese"))],
            program_rules: vec![ProgramRule::new("zsh", to_slot("english"))],
            ..Default::default()
        };
        let mut state = tracker_with(settings.clone());
        state.app_activated(&to_browser(browser, browser_pid), Some(ABC), QUIET, &slot_of);
        state.page_read(
            Browser,
            &Reading {
                pid: browser_pid,
                generation: state.generation(),
                sequence: 1,
                context: rule("example.jp"),
                pane: None,
                is_focus_outside_page: false,
            },
            &Seen::default(),
            Some(ABC),
            QUIET,
            &slot_of,
        );
        state.switch_confirmed(KOTOERI, RESTORE_PENDING);
        state.trigger_confirmed(ABC, Some(browser), true, browser_at(browser_pid), OWN_PENDING, 0.0);
        assert_eq!(
            state.page_read(
                Browser,
                &Reading {
                    pid: browser_pid,
                    generation: state.generation(),
                    sequence: 2,
                    context: rule("example.jp"),
                    pane: None,
                    is_focus_outside_page: false
                },
                &Seen::default(),
                Some(ABC),
                QUIET,
                &slot_of
            ),
            Restore::None
        );
        // Only Program Rules changed, for instance by an external config update.
        settings.program_rules_paused = true;
        state.update(settings, QUIET);
        assert_eq!(
            state.page_read(
                Browser,
                &Reading {
                    pid: browser_pid,
                    generation: state.generation(),
                    sequence: 3,
                    context: rule("example.jp"),
                    pane: None,
                    is_focus_outside_page: false
                },
                &Seen::default(),
                Some(ABC),
                QUIET,
                &slot_of
            ),
            Restore::None
        );
    }
}

mod app_memory_tracker_launcher_tests {
    use super::*;

    const RAYCAST: &str = "com.raycast.macos";
    const CHROME_PID: i64 = 802;

    fn slots() -> BTreeSet<SlotId> {
        ["english", "chinese"].map(SlotId::from).into()
    }

    fn slot_of(source: &str) -> Option<SlotId> {
        match source {
            ABC => Some("english".into()),
            PINYIN => Some("chinese".into()),
            _ => None,
        }
    }

    /// A launcher is an accessory app; the platform passes this as whether it is a regular one.
    fn launcher_counts() -> bool {
        catalog::counts_as_app(Some(RAYCAST), false)
    }

    #[test]
    fn show_applies_rule() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings { rules: app_rules([AppRule::new(RAYCAST, to_slot("english"))]), slots: slots(), ..Default::default() },
        );

        let restore = tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &slot_of);

        assert_eq!(restore, select_slot("english"));
        assert_eq!(tracker.front(), Some(RAYCAST));
    }

    #[test]
    fn launcher_defaults_to_english() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings {
                remembers_per_app: true,
                default_slot: Some("chinese".into()),
                slots: slots(),
                launcher_slot: Some("english".into()),
                ..Default::default()
            },
        );

        assert_eq!(
            tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &slot_of),
            select_slot("english")
        );
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &slot_of), select(PINYIN));
    }

    #[test]
    fn launcher_rule_and_memory_beat_english() {
        let mut ruled = tracker(
            WECHAT,
            ActivationSettings {
                rules: app_rules([AppRule::new(RAYCAST, to_slot("chinese"))]),
                slots: slots(),
                launcher_slot: Some("english".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            ruled.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(ABC), QUIET, &slot_of),
            select_slot("chinese")
        );

        let mut remembering = tracker(
            WECHAT,
            ActivationSettings { remembers_per_app: true, slots: slots(), launcher_slot: Some("english".into()), ..Default::default() },
        );
        remembering.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots);
        remembering.source_changed(PINYIN, QUIET, 0.0);
        remembering.app_activated(&to(WECHAT), Some(PINYIN), QUIET, &no_slots);
        assert_eq!(
            remembering.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &slot_of),
            Restore::None
        );
    }

    #[test]
    fn english_default_is_for_launchers_only() {
        let mut tracker =
            tracker(WECHAT, ActivationSettings { slots: slots(), launcher_slot: Some("english".into()), ..Default::default() });

        assert_eq!(tracker.app_activated(&to(GHOSTTY), Some(PINYIN), QUIET, &slot_of), Restore::None);
    }

    #[test]
    fn english_slot_from_config() {
        assert_eq!(ActivationSettings::of(&Config::default()).launcher_slot, Some("english".into()));
        let mut config = Config::default();
        config.input_sources.insert("english".into(), SourcePreference { fallback_language: Some("fr".into()), ..Default::default() });
        assert_eq!(ActivationSettings::of(&config).launcher_slot, None);
    }

    #[test]
    fn keep_as_is_launcher() {
        let mut tracker = tracker(
            WECHAT,
            ActivationSettings { remembers_per_app: true, rules: app_rules([AppRule::new(RAYCAST, KeepAsIs)]), ..Default::default() },
        );
        tracker.source_changed(PINYIN, QUIET, 0.0);

        assert_eq!(
            tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots),
            Restore::None
        );
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(PINYIN));
    }

    #[test]
    fn hide_restores_underneath() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(PINYIN));
        assert_eq!(remembered(&tracker, RAYCAST), Some(ABC));
        assert_eq!(
            tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots),
            select(ABC)
        );
    }

    #[test]
    fn trigger_in_panel_belongs_to_launcher() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);

        tracker.trigger_confirmed(ABC, Some(RAYCAST), launcher_counts(), None, OWN_PENDING, 0.0);

        assert_eq!(tracker.front(), Some(RAYCAST));
        assert_eq!(remembered(&tracker, RAYCAST), Some(ABC));
        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
    }

    #[test]
    fn storm_during_restore_is_ignored() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(PINYIN));
        for _ in 0..10 {
            tracker.source_changed(ABC, RESTORE_PENDING, 0.0);
        }

        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
        assert_eq!(remembered(&tracker, RAYCAST), Some(ABC));
    }

    #[test]
    fn storm_with_unchanged_source_is_harmless() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots);

        for _ in 0..10 {
            tracker.source_changed(PINYIN, QUIET, 0.0);
        }

        assert_eq!(remembered(&tracker, WECHAT), Some(PINYIN));
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(PINYIN), QUIET, &no_slots), Restore::None);
    }

    #[test]
    fn panel_over_browser() {
        let mut tracker = Tracker::new(
            Some(OWN.into()),
            Some(CHROME.into()),
            browser_at(CHROME_PID),
            0,
            ActivationSettings {
                rules: app_rules([AppRule::new(CHROME, to_slot("chinese"))]),
                slots: slots(),
                website_rules: vec![WebsiteRule::new("example.jp", to_slot("english"))],
                ..Default::default()
            },
        );
        let generation_before = tracker.watch(Browser).map(|w| w.1);

        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots);
        assert_eq!(tracker.watch(Browser), None);

        assert_eq!(tracker.app_activated(&to_browser(CHROME, CHROME_PID), Some(PINYIN), QUIET, &slot_of), Restore::None);
        assert!(tracker.is_holding());
        assert_eq!(tracker.watch(Browser).map(|w| w.0), Some(CHROME_PID));
        assert_ne!(tracker.watch(Browser).map(|w| w.1), generation_before);
    }

    #[test]
    fn panel_over_terminal() {
        let mut tracker = Tracker::new(
            Some(OWN.into()),
            Some(GHOSTTY.into()),
            terminal_at(GHOSTTY_PID),
            0,
            ActivationSettings {
                slots: slots(),
                program_rules: vec![ProgramRule::new("claude", to_slot("chinese"))],
                ..Default::default()
            },
        );

        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(ABC), QUIET, &no_slots);
        assert_eq!(tracker.watch(Terminal), None);

        tracker.app_activated(&to_terminal(GHOSTTY, GHOSTTY_PID), Some(ABC), QUIET, &slot_of);
        assert_eq!(tracker.watch(Terminal).map(|w| w.0), Some(GHOSTTY_PID));
        let reading = Reading {
            pid: GHOSTTY_PID,
            generation: tracker.generation(),
            sequence: 1,
            context: rule("claude"),
            pane: Some("A".into()),
            is_focus_outside_page: false,
        };
        assert_eq!(tracker.page_read(Terminal, &reading, &Seen::default(), Some(ABC), QUIET, &slot_of), select_slot("chinese"));
    }

    #[test]
    fn cmd_tab_notice_before_hide() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&to(GHOSTTY), Some(ABC), QUIET, &no_slots);
        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(ABC), QUIET, &no_slots);

        // The watcher has not seen the panel close: the app in front still reads as the launcher.
        assert_eq!(
            tracker.app_activated(
                &Activation { is_regular: launcher_counts(), actual: Some(RAYCAST.into()), ..to(WECHAT) },
                Some(ABC),
                QUIET,
                &no_slots
            ),
            Restore::None
        );
        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(PINYIN));
        assert_eq!(tracker.front(), Some(WECHAT));
    }

    #[test]
    fn cmd_tab_hide_before_notice() {
        let mut tracker = tracker(WECHAT, ActivationSettings { remembers_per_app: true, ..Default::default() });
        tracker.source_changed(PINYIN, QUIET, 0.0);
        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(PINYIN), QUIET, &no_slots);
        tracker.source_changed(ABC, QUIET, 0.0);
        tracker.app_activated(&to(GHOSTTY), Some(ABC), QUIET, &no_slots);
        tracker.app_activated(&Activation { is_regular: launcher_counts(), ..to(RAYCAST) }, Some(ABC), QUIET, &no_slots);

        assert_eq!(tracker.app_activated(&to(WECHAT), Some(ABC), QUIET, &no_slots), select(PINYIN));
        assert_eq!(
            tracker.app_activated(&Activation { actual: Some(WECHAT.into()), ..to(WECHAT) }, Some(ABC), QUIET, &no_slots),
            Restore::None
        );
        assert_eq!(tracker.front(), Some(WECHAT));
    }
}

mod app_memory_config_tests {
    use super::*;

    #[test]
    fn missing_key_decodes_off() {
        let file = json::parse(r#"{"version": 3, "bindings": [], "inputSources": {}}"#).unwrap();

        let config = Config::read(&file).unwrap();

        assert!(!config.remembers_per_app);
    }

    #[test]
    fn fresh_configs_are_off() {
        assert!(!Config::default().remembers_per_app);
        assert!(!Config::detected(&[]).remembers_per_app);
    }

    #[test]
    fn round_trip_keeps_the_setting() {
        let config = Config { remembers_per_app: true, ..Config::default() };

        let text = json::pretty(&config.write());
        let decoded = Config::read(&json::parse(&text).unwrap()).unwrap();

        assert!(decoded.remembers_per_app);
    }
}
