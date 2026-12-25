//! What a save does with content this build does not know, over every small case: which entries share a
//! trigger or an app, which of them carry something unknown, what somebody else did to the file since it was
//! read, and what the app changed. The cases are made, not chosen, and each is held against who is who.

use cmdime_core::json::Json;
use cmdime_core::model::Config;
use cmdime_core::store;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// An entry of a list with the number it keeps through every change, so that a case knows what became of it.
#[derive(Clone, PartialEq)]
struct Entry {
    number: usize,
    key: usize,
    says: usize,
    unknown: Option<String>,
}

/// One list of the settings, and how an entry of it is written.
struct List {
    name: &'static str,
    can_repeat_a_key: bool,
    is_a_map: bool,
    write: fn(key: usize, says: usize) -> Value,
    /// Where an entry may carry what is not known, as paths within it.
    places: &'static [&'static str],
}

const LISTS: [List; 6] = [
    List {
        name: "bindings",
        can_repeat_a_key: true,
        is_a_map: false,
        write: |key, says| {
            let press =
                |code: usize| json!({ "kind": "keyPress", "gesture": "tap", "keyCode": code, "keyName": "k", "modifiers": ["option"] });
            json!({ "enabled": says % 2 == 0, "trigger": press(key), "action": { "type": "sendKey", "output": press(100 + says / 2) } })
        },
        places: &["", "/trigger", "/action"],
    },
    List {
        name: "appRules",
        can_repeat_a_key: true,
        is_a_map: false,
        write: |key, says| json!({ "app": format!("app{key}"), "kind": "slot", "slot": format!("s{says}"), "rememberInstead": false }),
        places: &[""],
    },
    List {
        name: "websiteRules",
        can_repeat_a_key: false,
        is_a_map: false,
        write: |key, says| json!({ "match": "domain", "domain": format!("d{key}.example"), "subdomains": true, "kind": "slot", "slot": format!("s{says}") }),
        places: &[""],
    },
    List {
        name: "programRules",
        can_repeat_a_key: false,
        is_a_map: false,
        write: |key, says| json!({ "name": format!("p{key}"), "kind": "slot", "slot": format!("s{says}") }),
        places: &[""],
    },
    List {
        name: "slots",
        can_repeat_a_key: false,
        is_a_map: false,
        write: |key, says| json!({ "id": format!("slot{key}"), "displayName": format!("Name {says}"), "tintHex": "#4D8CFF" }),
        places: &[""],
    },
    List {
        name: "inputSources",
        can_repeat_a_key: false,
        is_a_map: true,
        write: |_, says| json!({ "preferredIDs": [format!("source{says}")], "languagePrefixes": [], "nameContains": [] }),
        places: &[""],
    },
];

impl List {
    fn entry(&self, entry: &Entry) -> Value {
        let mut value = (self.write)(entry.key, entry.says);
        if let Some(unknown) = &entry.unknown {
            for place in self.places {
                value.pointer_mut(place).unwrap()["future"] = json!(unknown);
            }
        }
        value
    }

    fn file(&self, entries: &[Entry]) -> Value {
        let mut file = json!({ "version": 4, "slots": [{ "id": "slot0", "displayName": "Name 0", "tintHex": "#4D8CFF" }], "bindings": [], "inputSources": {} });
        file[self.name] = if self.is_a_map {
            entries.iter().map(|e| (format!("slot{}", e.key), self.entry(e))).collect()
        } else {
            entries.iter().map(|e| self.entry(e)).collect()
        };
        file
    }

    /// The unknown content of the entry at each place of the list as saved, the same wherever it may be.
    fn unknown_in(&self, saved: &Value, mine: &[Entry], case: &str) -> Vec<Option<String>> {
        let list = &saved[self.name];
        mine.iter()
            .enumerate()
            .map(|(at, entry)| {
                let written = if self.is_a_map { &list[format!("slot{}", entry.key)] } else { &list[at] };
                let found: BTreeSet<_> = self.places.iter().map(|p| written.pointer(p).unwrap()["future"].as_str()).collect();
                assert_eq!(found.len(), 1, "{case}: an entry in pieces: {written}");
                found.first().unwrap().map(str::to_owned)
            })
            .collect()
    }
}

/// Every way one list becomes another in one go: the same, one entry gone, one that says something else,
/// one more, and, for the file, another order and unknown content gone from one entry or from all.
fn changes(entries: &[Entry], is_the_file: bool, is_a_map: bool) -> Vec<(String, Vec<Entry>)> {
    let mut all = vec![("nothing".to_owned(), entries.to_vec())];
    let mut add = |what: String, change: &dyn Fn(&mut Vec<Entry>)| {
        let mut changed = entries.to_vec();
        change(&mut changed);
        if changed != entries {
            all.push((what, changed));
        }
    };
    for at in 0..entries.len() {
        add(format!("{at} gone"), &|e| drop(e.remove(at)));
        add(format!("{at} changed"), &|e| e[at].says = if is_the_file { 10 + at } else { 20 + at });
        for other in 0..entries.len() {
            add(format!("{at} says what {other} does"), &|e| e[at].says = e[other].says);
        }
        if is_the_file {
            add(format!("{at} without the unknown"), &|e| e[at].unknown = None);
        }
    }
    let new = |key| Entry { number: if is_the_file { 100 } else { 200 }, key, says: 30, unknown: is_the_file.then(|| "new".to_owned()) };
    add("a new one for a new key".into(), &|e| e.push(new(9)));
    if !is_a_map && is_the_file {
        add("all without the unknown".into(), &|e| e.iter_mut().for_each(|e| e.unknown = None));
        add("turned round".into(), &|e| e.reverse());
        add("the first one last".into(), &|e| e.rotate_left(1));
        add("the first two the other way".into(), &|e| e.swap(0, 1));
    }
    all
}

fn bytes(file: &Value) -> Vec<u8> {
    serde_json::to_vec(file).unwrap()
}

fn save(memory: &Config, file: &[u8]) -> Value {
    serde_json::from_str(&store::save(memory, Some(file)).0).unwrap()
}

fn read(file: &Value) -> Config {
    store::read(&bytes(file)).unwrap().0
}

/// Whether the case leaves no doubt which entry of the file is this one. Those with its key that say the
/// same are the same ones in the same order on both sides, and when it says something new, so are those
/// that say something the other side does not have.
fn is_known_by(entry: &Entry, theirs: &Entry, mine: &[Entry], file: &[Entry]) -> bool {
    let numbers = |list: &[Entry], fits: &dyn Fn(&Entry) -> bool| -> Vec<usize> {
        list.iter().filter(|e| e.key == entry.key && fits(e)).map(|e| e.number).collect()
    };
    let same = |fits: &dyn Fn(&Entry) -> bool| numbers(mine, fits) == numbers(file, fits);
    if entry.says == theirs.says {
        return same(&|e| e.says == entry.says);
    }
    let says = |list: &[Entry]| -> BTreeSet<usize> { list.iter().filter(|e| e.key == entry.key).map(|e| e.says).collect() };
    let shared: BTreeSet<_> = says(mine).intersection(&says(file)).copied().collect();
    shared.iter().all(|says| same(&|e| e.says == *says)) && same(&|e| !shared.contains(&e.says))
}

/// Which entry of the file each of the app's continues, by rank: the second of the app's that says a thing for
/// a key goes with the second of the file's that does, and what is then left over for a key pairs up by rank
/// as well. So it is settled for the entries in doubt too, and for lists of different length.
fn partners(mine: &[Entry], file: &[Entry]) -> Vec<Option<usize>> {
    let says_the_same = |a: &Entry, b: &Entry| a.key == b.key && a.says == b.says;
    let same: Vec<_> = (0..mine.len())
        .map(|at| {
            let rank = mine[..at].iter().filter(|e| says_the_same(e, &mine[at])).count();
            (0..file.len()).filter(|&other| says_the_same(&file[other], &mine[at])).nth(rank)
        })
        .collect();
    let left_over: Vec<_> = (0..file.len()).filter(|at| !same.contains(&Some(*at))).collect();
    (0..mine.len())
        .map(|at| {
            let rank = (0..at).filter(|&before| same[before].is_none() && mine[before].key == mine[at].key).count();
            same[at].or_else(|| left_over.iter().copied().filter(|&other| file[other].key == mine[at].key).nth(rank))
        })
        .collect()
}

/// Holds one save against what is in the file and what the app has. Says for how many entries it is open
/// which of the file's they are.
fn check(list: &List, on_disk: &[Entry], mine: &[Entry], memory: &Config, saved: &Value, case: &str) -> usize {
    assert_eq!(read(saved), *memory, "{case}: the settings the app has");
    let found = list.unknown_in(saved, mine, case);

    for ((entry, found), partner) in mine.iter().zip(&found).zip(partners(mine, on_disk)) {
        let expected = partner.and_then(|at| on_disk[at].unknown.as_ref());
        assert_eq!(found.as_ref(), expected, "{case}: by rank, on entry {}", entry.number);
    }

    // Nothing that is not in the file, and nothing twice.
    let in_file: BTreeSet<_> = on_disk.iter().filter_map(|e| e.unknown.as_ref()).collect();
    let kept: Vec<_> = found.iter().flatten().collect();
    assert!(kept.iter().all(|u| in_file.contains(u)), "{case}: came back: {found:?}");
    assert_eq!(kept.iter().collect::<BTreeSet<_>>().len(), kept.len(), "{case}: twice: {found:?}");

    // An entry that is in both keeps what the file has on it.
    let mut in_doubt = 0;
    for (entry, found) in mine.iter().zip(&found) {
        let Some(theirs) = on_disk.iter().find(|t| t.number == entry.number) else { continue };
        if is_known_by(entry, theirs, mine, on_disk) {
            assert_eq!(*found, theirs.unknown, "{case}: on entry {}", entry.number);
        } else {
            in_doubt += 1;
        }
    }
    // In doubt about who is who, nothing is lost as long as there is an entry for it.
    for key in on_disk.iter().map(|e| e.key).collect::<BTreeSet<_>>() {
        let of_key = |list: &[Entry]| list.iter().filter(|e| e.key == key).count();
        if of_key(mine) >= of_key(on_disk) {
            let theirs: BTreeSet<_> = on_disk.iter().filter(|e| e.key == key).filter_map(|e| e.unknown.as_ref()).collect();
            let ours: BTreeSet<_> = mine.iter().zip(&found).filter(|(e, _)| e.key == key).filter_map(|(_, u)| u.as_ref()).collect();
            assert_eq!(ours, theirs, "{case}: key {key}");
        }
    }
    in_doubt
}

/// Every case of one list with these keys: how many there were, and for how many entries it was open which
/// of the file's they are.
fn check_all(list: &List, keys: [usize; 3]) -> (usize, usize) {
    let (mut cases, mut in_doubt) = (0, 0);
    let sayings = [[0, 1, 2], [0, 0, 0], [0, 0, 1], [0, 1, 0], [1, 0, 0]];
    for (says, carrying) in sayings.into_iter().flat_map(|says| (0..8).map(move |carrying| (says, carrying))) {
        let unknown = |at: usize| (carrying >> at & 1 == 1).then(|| format!("u{at}"));
        let first: Vec<_> = (0..3).map(|at| Entry { number: at, key: keys[at], says: says[at], unknown: unknown(at) }).collect();
        let files: Vec<_> = changes(&first, true, list.is_a_map).into_iter().map(|(what, e)| (what, bytes(&list.file(&e)), e)).collect();
        for (ours, mine) in changes(&first, false, list.is_a_map) {
            // The app as it carries the unknown content along, and as the Mac app does, without it.
            for carries in [true, false] {
                let as_read: Vec<_> = mine.iter().map(|e| Entry { unknown: e.unknown.clone().filter(|_| carries), ..e.clone() }).collect();
                let memory = read(&list.file(&as_read));
                for (theirs, file, on_disk) in &files {
                    let name = list.name;
                    let case =
                        format!("{name} {keys:?} say {says:?}, unknown on {carrying:03b}; file: {theirs}; app: {ours}; carries: {carries}");
                    in_doubt += check(list, on_disk, &mine, &memory, &save(&memory, file), &case);
                    cases += 1;
                }
            }
        }
    }
    (cases, in_doubt)
}

#[test]
fn a_save_keeps_what_is_unknown_on_the_entry_it_is_on_and_brings_nothing_back() {
    let answers: Vec<_> = std::thread::scope(|scope| {
        let of = |list: &'static List| if list.can_repeat_a_key { &[[0, 1, 2], [0, 0, 1], [0, 1, 0], [0, 0, 0]][..] } else { &[[0, 1, 2]] };
        let running: Vec<_> =
            LISTS.iter().flat_map(|list| of(list).iter().map(move |keys| scope.spawn(move || check_all(list, *keys)))).collect();
        running.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    let cases: usize = answers.iter().map(|(cases, _)| cases).sum();
    assert!(cases > 40_000, "{cases}");
    assert!(answers.iter().any(|(_, in_doubt)| *in_doubt > 0), "no case leaves it open who is who");
}

/// What is unknown beside the entries: a field of the settings or of the indicator's behaviour, and an
/// entry that does not read. The file's word counts, whatever the app read before.
#[test]
fn what_is_unknown_beside_the_entries_is_what_the_file_has() {
    let whole = |value: &Value| {
        let mut file = LISTS[0].file(&[]);
        for place in ["future", "bindings", "appRules", "websiteRules", "programRules"] {
            match (place, value) {
                (_, Value::Null) => {}
                ("future", value) => file[place] = value.clone(),
                (_, value) => file[place] = json!([{ "later": value }]),
            }
        }
        file["switchIndicatorBehavior"] = json!({ "trigger": "manualSwitch" });
        if !value.is_null() {
            file["switchIndicatorBehavior"]["future"] = value.clone();
        }
        file
    };
    let values = [Value::Null, json!(1), json!({ "a": [2.50] })];
    for before in &values {
        for now in &values {
            for carries in [true, false] {
                let opened = read(&whole(before));
                let mut memory = if carries { opened } else { opened.known_only() };
                memory.auto_space = !memory.auto_space;
                let saved = save(&memory, &bytes(&whole(now)));
                let case = format!("{before} before, {now} now, carries: {carries}");
                for place in [
                    "/future",
                    "/switchIndicatorBehavior/future",
                    "/bindings/0/later",
                    "/appRules/0/later",
                    "/websiteRules/0/later",
                    "/programRules/0/later",
                ] {
                    assert_eq!(saved.pointer(place).unwrap_or(&Value::Null), now, "{case}: {place}");
                }
                assert_eq!(saved["autoSpaceBetweenChineseAndEnglish"], true, "{case}");
            }
        }
    }
}

/// The launcher's setting is one value, so the app's own change of it is a new one.
#[test]
fn a_launcher_setting_not_known_stays_until_the_app_sets_another() {
    let written = [
        Value::Null,
        json!({ "kind": "later", "far": 1 }),
        json!({ "kind": "slot", "slot": "slot0", "future": 1 }),
        json!({ "kind": "slot", "slot": "slot0" }),
        json!({ "kind": "english", "future": 7 }),
        // What is not known may have any name, that of the setting itself too.
        json!({ "kind": "english", "future": 7, "launcherDefault": { "kind": "apps" } }),
        json!({ "kind": "slot", "slot": "slot0", "launcherDefault": 1 }),
        json!({ "launcherDefault": { "kind": "slot", "slot": "slot0" } }),
        json!("later"),
    ];
    let file = |launcher: &Value| {
        let mut file = LISTS[0].file(&[]);
        if !launcher.is_null() {
            file["launcherDefault"] = launcher.clone();
        }
        file
    };
    for before in &written {
        for now in &written {
            for changed in [None, Some(json!({ "kind": "slot", "slot": "other" }))] {
                let memory = read(&file(changed.as_ref().unwrap_or(before)));
                let (ours, theirs) = (&memory.launcher_default, read(&file(now)).launcher_default);
                let saved = save(&memory, &bytes(&file(now)));
                let known = memory.clone().known_only().write();
                let expected = if *ours == theirs { now } else { known.get("launcherDefault").unwrap_or(&Value::Null) };
                assert_eq!(
                    saved.get("launcherDefault").unwrap_or(&Value::Null),
                    expected,
                    "{before} before, {now} now, set to {changed:?}"
                );
            }
        }
    }
}
