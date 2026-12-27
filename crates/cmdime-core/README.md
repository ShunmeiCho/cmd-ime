# cmdime-core

What CmdIME decides, without the parts that touch the system: which key press is a tap, a double tap or a
chord, which slot a source belongs to, which rule applies, and what is written to the settings file.

The crate reads no clock, no files and no system state. The caller passes in what happened and when, and
carries out what comes back. It never logs, and it keeps no typed text and no web address: at most the one
character before the caret, as a class (Han, letter, neither).

## Public interface

There are two ways in. A Rust program uses the modules; everything except the key presses is also there by
name, with JSON in and out, which is what the Mac app and the recorded cases go through.

| Module | What it decides |
|---|---|
| `gesture` | `Arbiter`: key events in, the bindings to carry out and what becomes of the event out |
| `auto_space` | whether a space belongs between Chinese and Latin text after a switch |
| `shortcut` | shortcut text to trigger and back, key names, which modifier a key is |
| `model`, `json` | the settings file as types; what this version does not know is kept and written back |
| `store` | opening, saving, reloading and importing the settings file, from bytes to bytes |
| `slots`, `matcher` | adding, removing, moving and naming slots; which installed source a slot stands for |
| `triggers` | what collides with what, what the system keeps for itself, toggle and peek |
| `rules` | rules for apps, web domains and terminal programs, launchers and the default slot |
| `memory` | `Tracker`: what to select when an app, a page or a terminal pane comes to the front |
| `website`, `herdr` | the domain a rule matches; the machine and program behind a terminal title |
| `recipe` | input methods that need a detour to be selected, built in and from a file |
| `catalog`, `language_names` | which apps are browsers, terminals and launchers; names of languages |
| `source_command` | what `keyboardctl source` was asked, and whether and how it selects |
| `lab` | what the reliability lab types in each source, how it judges what arrived, what a run adds up to |
| `attempt` | one attempt of the lab: the gesture it sends, where it starts, what its text says about the switch |
| `layout` | the bubble's lengths, cells, growth and place, and where the caret is when an app does not say |
| `api` | `call(name, input, file)`: the above by name |

`api::call` takes a JSON object and answers `{"ok": result}` or `{"error": name, "about": value}`. A key
that holds nothing is left out of the answer, never null. A length that is not finite, which an app can report for
its caret, crosses as `"nan"`, `"inf"` or `"-inf"` in both directions. The names are listed in `FUNCTIONS` in
`src/api.rs`; state is a value there too: `memory.new` returns App Memory as text, which `memory.step` takes
back unread and returns the next one. Both name `comparedSources`: the sources whose slot the next step may need in
`slotOfSource`, besides the one selected then. `recipe.readFile` takes the text, or the file's bytes.

Key presses do not go through JSON:

```text
let mut arbiter = Arbiter::new(config.bindings.clone());
let verdict = arbiter.handle(&event);     // for every key down, key up and modifier change
for fired in verdict.fired() { .. }       // carry these out first, by place in the list of bindings
match verdict.fate { .. }                 // then pass the event on, swallow it, or put a space before it
arbiter.deadline()                        // when to call wait_over, none when nothing waits
```

An `Arbiter` belongs to one caller at a time. `cmdime-ffi` puts a lock around each and names it by a number.

## What a platform must provide

For gestures:

- Every event with macOS key codes and flags. A platform with other codes translates before it calls;
  `gesture::flags` has the bits, one per modifier and one per physical key. The flags on every event have to
  say which modifiers are held at that moment, because the arbiter corrects itself by them after an event it
  never saw.
- Two times on every event, in seconds on one monotonic clock: when the key moved and when the event arrived.
  Give the time of arrival twice when the system has no stamp. Here and below, a time that is not a number or
  endless counts as not known.
- `is_own` on the keys it posts itself, from a mark on the event. Without it, a key remapped to a trigger sets
  that trigger off.
- One press for a modifier that is held. Windows repeats a held modifier like any other key, and there the
  platform leaves the repeats out: `is_repeat` is not looked at for a modifier, and a second press of one that is
  down is taken for a new one whose release went by unseen. The time it is held would start again with each, and
  letting go would count as a tap however long it was held.
- One timer. When it goes off, call `wait_over` with the time, then read `deadline` again: a timer that is
  late is given a little longer, so that the events queued behind it count.
- `interrupted` whenever events may have gone by unseen: the system turned the listener off, the machine woke
  up or the screen was unlocked. `pointer_used` for clicks and scrolling, until the time that
  `watches_pointer_until(now)` gives; when it gives none, they change nothing.
- When a verdict has `pressed_at`, a look right then at whether a launcher panel has the keyboard
  (`LauncherPresence::record_look`). A panel that closes calls `drop_waiting_tap` with the two times between
  which it was open.

For sources, apps and rules:

- The list of selectable input sources with id, name, languages and kind, in the system's order.
- The app that came to the front, by the id the settings use, and what was true then (`Moment`): whether one of
  its own switches is still on its way and whether a password field has the focus. For a switch a trigger asked
  for, `trigger_pressed_at` is the `pressed_at` that came with the binding.
- Which launcher panel has the keyboard, read every tenth of a second or so into `LauncherPresence`, because such
  a panel never becomes the app in front. Its `changed_after` goes with the panel opening and closing: it tells
  whether a trigger was pressed in the panel or in the app under it.
- For a browser the address of the page in front, split into scheme and host by the system's URL parser
  (`website::Address`); for a terminal the program in its focused pane. A read that failed because the focus is
  in the address bar says so (`is_focus_outside_page`), apart from one that failed for another reason.
- While `awaits_secure_input_end` holds, a look every so often at whether the password field is still in focus,
  and `secure_input_ended` when it is not. While `is_holding` is true, a limit on the wait for the first read,
  then `hold_expired`.
- Reading and writing the settings file, with the backup `store::save` asks for. On Windows through
  `store::read_for`, `save_for` and `reload_for`: see The settings file.

An accent counts the same whether it is part of the letter or a mark after it: in the names of slots, programs and
Herdr machines, in domains, in the part of a name a slot looks for, in the start of a source id in a recipe, and in
the ids of apps and sources. Three questions still compare ids as they come, because no recording says what the Swift
code answered: whether a source reported again is the one a password field put in, whether what a switch replaced is
back by the time that switch is called off, and what language a source has when two slots swap. Where case does not
count, ß is the same as ss.

## The settings file

What this version does not know in the file, a field or a kind of action a newer version wrote, is kept. The file
is the authority on it: `store::save` takes the settings in memory and the file as it is now, and writes the
settings with the file's own unknown parts. `with_unknown_of` is the one place that says which entry of the file an
entry in memory stands for. First come the entries that say the same, then those with the same key (the trigger, the
app, the domain, the name), each time in the order they stand, and no entry of the file serves twice. An entry that
finds none is new and carries nothing unknown; one that is gone from the file but not from memory comes back without
it. Without a file, or with one that cannot be read, the settings are written as they are in memory.

One file serves macOS and Windows. The keys are macOS key codes on both. The id of an input source means nothing to
the other system, so each has a field for the ones a slot prefers in the slot's entry of `inputSources`:
`preferredIDs` for macOS, `windowsPreferredIDs` for Windows. `store::read_for`, `save_for` and `reload_for` take
the `model::Platform`, and `read`, `save` and `reload` are the same for macOS, as `open` and `import` are. In
memory `preferred_ids` is the list of the platform named. A list that is not there, null or empty is an empty one,
and the other platform's never stands in for it. That one is not looked into: it is kept by the rule above like a
field this version does not know, whatever it holds, and a change of it alone is no change to `reload_for`. Nothing
in memory says which platform the settings were read for, so they go back with the same one. `languagePrefixes`,
`nameContains` and `fallbackLanguage` are shared.

So a program holds only what it knows, which is what the calls that open or reload the file give it with `knownOnly`,
and leaves the rest to the file.
Settings nested deeper than 128 levels are refused.

## Building on Windows

Nothing here is specific to a platform, and there is no C code to compile. With Rust 1.90 or later:

```text
cargo test -p cmdime-core --locked
cargo check -p cmdime-core --locked --target x86_64-pc-windows-msvc
```

The second line also runs on Linux and macOS after `rustup target add x86_64-pc-windows-msvc`. A Windows
program depends on the crate by path and uses the modules above directly; `cmdime-ffi` is for Swift and not
needed. A workspace of its own under `windows/` is left alone by the one at the root.
