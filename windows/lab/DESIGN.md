# Design of the measuring tool

`lab` switches the input source, types into a document of its own, reads the text back and judges by the
text. [PROTOCOL.md](PROTOCOL.md) holds the rules of the measurement and the format of the files. This
file says how each switch and each reading is made, and what each of them rests on.

This version runs only on machines in the cloud that nobody uses; [What is not repaired](#what-is-not-repaired) says
why. It was rehearsed there, and the measurement is made there. On the machine it was written for it has never run. The
last section says what the rehearsals showed and what is still open.

## Parts

| Part | Files | Runs on |
|---|---|---|
| Rules: judge, report, protocol, self-test record, files; what may be deleted, put back and looked at, and how a window comes to the front (`care.rs`) | `src/*.rs` | any system |
| Order of checks, keys and reads; order of cells | `src/engine.rs`, `src/batch.rs` | any system |
| Everything that touches Windows | `src/win/*.rs` | Windows |

The middle part reaches the machine only through the traits `Desk`, `Bench` and `Journal`, so the tests
drive it with a simulated machine (`tests/common/mock.rs`). `lab report` runs anywhere and judges every
attempt again from its raw fields; a stored verdict that differs is an error.

Up to three processes take part:

- the **controller**, which switches, types and reads;
- the **test window** (`lab window`), a plain EDIT control. It is a process of its own because a switch
  made by the process that owns the window would say nothing about a program in the background;
- the **sink** (`lab sink`), a console program that runs inside the terminal under test.

## Switching

| Path | Call | Success as documented | Code |
|---|---|---|---|
| 甲 message | `PostMessageW(top, WM_INPUTLANGCHANGEREQUEST, 0, hkl)` to the top-level window in front | not 0: the message was put in the queue. [The window may refuse the change, and the sender never learns it][langreq] | `sources.rs` `post_request` |
| 乙 profile | `ITfInputProcessorProfileMgr::ActivateProfile` with `TF_IPPMF_FORSESSION` and `TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE` | `S_OK`. `S_FALSE` means [the profile is not enabled][activate] | `sources.rs` `activate` |
| 丙 combined | 乙, then 甲 | both | `bench.rs` `switch` |

**What `S_OK` can mean on path 乙.** When the current input language is not the profile's,
`TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE` only [marks the profile to be activated once that language is
switched to][activate]. Without the flag, the documentation says, the call fails. So between two languages 乙 may
report success and change nothing, and that is what its documentation says. A report that counts such failures has to
quote this sentence beside them. Path 丙 supplies the missing half, the change of language.

In the cloud that held only where the target was a keyboard layout (see "Still open"). Where it was an input method,
every window switched at once, although the languages differed. And without the flag the call succeeded just the same.

The binding's own method turns `S_FALSE` into success, so the call goes through the vtable and the
HRESULT is stored as it came. The flags that enable or disable a profile write to the registry and are
never passed. The `hkl` of an input method is its substitute layout, or the loaded layout of its
language when it names none.

Preparing an attempt uses the same two calls, up to three times, until the state reads as wanted
(`bench.rs` `select_profile`). This proves nothing by itself; the baseline text does.

## Readings

| Reading | How | Rests on | Code |
|---|---|---|---|
| `hkl` | `GetKeyboardLayout` of the thread that owns the focused control | [takes any thread's id][layout] | `sources.rs` `layout_of` |
| `tsf` | `GetActiveProfile(GUID_TFCAT_TIP_KEYBOARD)`, called on the test window's own thread; `S_FALSE` reads as 读不到 | [returns the active profile][active], and takes no thread, so it cannot be asked about another program | `sources.rs` `active` |
| `mode` | `ImmGetOpenStatus` and `ImmGetConversionStatus` on the test window's own thread: `closed`, `open,latin`, `open,native` or `open,native,katakana` | [conversion status][conv], [its bits][cmode] | `own.rs` `state` |
| `mode_numbers` | the numbers behind `mode`, and two compartments of the text services framework, for comparison | [compartments][comp] | `own.rs` `state` |
| text | see "Reading the text" | | `apps.rs` `read` |
| `committed` | the host says so (`lab`, `chromium`, `terminal`), or one more Enter key shows it (`notepad`, `vscode`); see "Reading the text" | [start][imestart], [update][imecomp] and [end][imeend] of a composition; [composition events of a page][uievents]; for the Enter key, the self test | `apps.rs` `commit`, `engine.rs` `press_enter` |
| `composition` | every composition message, key, character and focus change the EDIT control received | the same | `own.rs` `edit_procedure` |
| `scancodes`, `injected_events` | what was passed to `SendInput` with `KEYEVENTF_SCANCODE`, and what it returned | [the scan code names the key][scan]; [events of one call are not interleaved][sendinput] | `input.rs` `press` |
| `submit_time`, `calls`, `key_times` | the time of day when the run began plus a clock that is never set | | `bench.rs` `now` |
| `permission` | integrity level of the target's process against the tool's; a process that cannot be asked counts as above | [injection only reaches an equal or lower level][sendinput] | `session.rs` `runs_above_tool` |
| `interactive` | the desktop that receives input is called `Default`, not the lock or consent screen | [`OpenInputDesktop`][desktop] | `session.rs` `interactive` |
| `boot` | now minus `GetTickCount64` | [milliseconds since the start][tick] | `env.rs` `boot` |
| `focus` | see "Where the keys go" | | `apps.rs` `focus` |

IMM is asked about `mode` although Microsoft's input methods are text services. Whether the answer follows
their internal English mode is itself measured: the self test puts the input method into that mode,
and when the reading does not move, `mode` counts as unreadable (`calibration.rs` `mode_reading_works`).
In the rehearsal Microsoft Pinyin did follow, and its English mode read `closed`.

The state is read after the delay and before the first key. In the test window that is a request to
another process and back. At a delay of 0 ms it is most of the true gap, which `calls` and `key_times`
show.

## Where the keys go

Before every key the controller compares what has the focus with the one document it opened
(`engine.rs` `check`, `apps.rs` `focus`):

1. the [window in front][front] is the one it opened, by handle;
2. the [focused control][gui] of its thread is the one it remembers, by handle;
3. the window's title still shows the name of the test document. Every document has a name that nothing
   else on the machine has, so another tab of the same window does not pass. A window of Notepad may hold a
   document of the user as well, so there the system compares the title and answers yes or no; the other
   windows hold only documents of the tool, and their titles are read;
4. the [focused element][uiafocus] has the [runtime id][uiaid] it had at the start. This tells two fields
   inside one control apart, which steps 1 to 3 cannot do in a browser or an editor. A program that
   builds its accessibility tree only when asked replaces its first answers, so the id is taken once it has
   stayed the same for two seconds (`apps.rs` `lasting_field`). The test window has a single field with a
   handle of its own, so step 2 already answers this there and step 4 is left out.

Every key goes through all of them, the first one of the probe included, and so does every look while
waiting. Between two of those the tool sleeps for 10 ms at most, and a look takes its own time besides.
Step 4 and the title of Notepad ask another program and take milliseconds, so steps 1 and 2 come after them.
Whether somebody is at the machine is asked before all this and once more after it. One difference ends the
batch before another key is sent, and so does an application that does not come to the front between two
attempts (`batch.rs` `Blocked`). While a program is being opened its new window has to stay in front all the
time (`apps.rs` `Guard::wait_for`), and from then on the tool never fetches it back between two attempts: it
looks first whether it is still there (`bench.rs` `in_front`). A read asks for the focused field too. When that
is another one, or the browser's window shows another page, the batch ends there and then, although the next
check might find everything in its place again (`engine.rs` `Unread`). Everything else that keeps a document
from being read, a file that cannot be opened or a window that gives no answer, says nothing about the focus;
that read has failed, and the next key has a check of its own. The down and up of a key are one injection, so no key stays down.

The test window also notes by itself when its field loses the focus (`own.rs` `edit_procedure`). The tool
reads these notes before every key, before the switch, at the end and between two attempts, and one of them
ends the batch even when everything is in its place again (`engine.rs` `check`, `bench.rs` `in_front`); an
attempt that holds one is invalid (`judge.rs` `lost_focus`). What the tool does to that field itself is taken
out: a new field where it happens, and a window it had left where it asks for that window again. There all that
was noted before the first request is dropped (`care.rs` `bring_to_front`), also what the tool did not cause.
Everything noted after it counts, so a focus that is lost as soon as the window has it ends the batch too, and the
window is not fetched back. The four other programs tell nobody. A focus that leaves one of them between two looks, or during the call that switches,
and is back for the next one is not seen.

**What is left between the look and the key** cannot be taken away from outside, because Windows has no call
that types only if a certain window is in front. So the tool promises a bound and not that no key ever goes
astray. Every whole look, at the focus and for a person, lets one injection through at most, one key or the one
shortcut below; the next injection has a look of its own. The one mouse event below has a look for a person of its
own as well. After a look that found something wrong, or after a note of the test window that such a look has read,
that process injects nothing any more. But what happens only after a look has begun, a window that comes to the
front or a person who does, may still send that one injection elsewhere. The bound does not hold everywhere yet;
"What is not repaired" lists the ways past it.

It can be a letter, Space, Enter, Esc, Shift, or Ctrl and End. Enter and Esc may answer a message there and
Shift may switch the mode of an input method; the others type or move the cursor. The next look ends the batch
if the window is still there. If the key itself has closed it, everything is in its place again, and outside the
test window no look will say that anything happened.

This would be accepted on three conditions: nobody uses the machine during a run, no batch types for longer than an
hour, and the first run with keys on a machine is watched by its owner. For this version they are not enough. It
types only on machines in the cloud that nobody uses.

How long the moment is can only be measured in part. In two rehearsals of version 8, the first of which lacks
the 90 attempts in the terminal, half of the looks at the focus had ended 2 µs or less before the injection was
called in the test window and 40 µs or less in the other programs, and the longest 1.2 ms. For the 3690 keys of
the probes in the first that was 94 ms altogether, and 42 ms for the 4230 keys in the other. Most of it is the
question about a person, which comes in between since version 7 and notices whoever came during a slow look.
Neither the rest of a look after it has asked for the window in front nor the time inside the injection is in
these numbers. The answer of step 4 is older, about 4 ms as a rule and some tenths of a second when
the other program is busy, but in that time only the field inside the same window can go unnoticed.

**Whose window it is** is settled before anything in it is read (`windows_on_screen.rs`). Every document has
a name that nothing else on the machine has. The tool looks at the windows that were not there before and
have the expected class, and asks UI Automation of each whether its name, which is its title, [contains that
of the document][substring] (`uia.rs` `is_named`). The system compares and answers yes or no, which takes
Windows 10 1809 or later; the title of a window that is not ours is never handed to the tool, and which
program a window belongs to plays no part. The second test window of a self test is [found by its whole
title][findwindow] in the same way. An element of UI Automation is read only when the [window it is
in][uiahandle] is the one that was found (`uia.rs` `window_of`). Of any other window the record holds
handles and nothing else.

**A person** is noticed by [raw input][rawinput] that names a device, by the pointer having moved, or by a
modifier key that is held or Caps Lock (`watch.rs`, `input.rs` `blocked`). Whoever was noticed once stays
noticed until the process ends (`care.rs` `Vigil`), and where the pointer cannot be read nothing begins. A run
starts with a countdown of five seconds, and a banner at the top of the screen says how to stop it. The run
that a self test interrupts is a process of its own with a watch of its own. It says when that watch has
begun and then waits; the first process looks once more and only then lets it go on (`selftest.rs`
`sentinel`). So there is no moment that neither of them watches.

**The only shortcut** is Ctrl and End. It puts the cursor behind the first text of a document in Notepad and
the editor, once, after the document was opened, and goes the same way as every key: nobody at the machine,
then all four steps, then nobody at the machine still (`apps.rs` `go_to_the_end`). In another window it would
move the cursor or scroll. No shortcut saves or closes anything, because it could do that to a document of
somebody else.

**The only mouse event** moves nothing. Windows lets [the process that received the last input][setfront] choose
the window in front, and a tool that was started in a console is not that process. So a test window that is not in
front may take such an event first (`care.rs` `bring_to_front`). It has a look for a person right before it, every
time, and whoever is found ends the run. In `lab restore` that look can miss somebody. It has no look at the focus: the window that will be typed in is not in
front yet, and the event types nothing and moves no cursor. There are eight tries at most. The ways without an
injection are worse. [Sharing the input state of the window in front][attach] would reach into the program of
somebody else, and to change the time after which Windows gives the front to any program would change a setting of
the user.

**After a stop** for a lost focus, a person or a fault of the tool, the process that stops injects nothing any more,
this event included (`care.rs` `Purpose`). What is left to do then, putting back the input state, needs a window of
the tool in front; it only asks for that, and Windows may refuse. Work that ends with an exit code of its own may use
the event for it, with the same look before it, and once somebody is found it only asks as well. That takes in work
that did not get to its end; "What is not repaired" lists it.

## Reading the text

| Host | Document | Text comes from |
|---|---|---|
| `lab` | EDIT control of the test window | `WM_GETTEXT` inside its process |
| `notepad` | a new file in a folder of the run | [value][uiavalue] or [text][uiatext] of the focused element through UI Automation, whichever gives back the text the file was written with |
| `chromium` | a local page with one text area, in a new profile, with extensions and sync off | the same |
| `vscode` | a new file, with a new profile, no extensions and no suggestions | the file itself; [saved 50 ms after every change][autosave] |
| `terminal` | a new window of its own, with a fixed title | the file the sink writes: every [character of a key event][keyevent] it is given |

Notepad brings back old tabs, so it is not used while it is already running. An
attempt never empties the document; it reads what was added. Every program is one of the five hosts,
at its installed place; the entry only an administrator can change is asked first. The tool starts
none of them while it runs elevated, because they would then be elevated too.

An editor may show letters that are still being composed as part of its text, and even the finished words
for a moment before they are committed. Reading alone cannot tell the difference, and neither `notepad`
nor `vscode` says it. So after the text has settled the tool presses Enter once more (`engine.rs`
`press_enter`). An input method that is still composing takes that key for itself, and no line end
appears. The record holds when the key was sent, how many of its events were injected, and when the document
was read after it. Unless the whole key went in, after the text had settled, and the read after it succeeded,
it proves nothing. One function decides that for both uses (`judge.rs` `after_enter`): a line that began
within the time for reading means committed text, and none after all of that time means an open composition.

No document says that every input method keeps that key. The self test leaves the commit key out (the
group `unsubmitted`) and accepts either of two outcomes, which prove different things
(`calibration.rs` `check_unsubmitted`):

- the host shows the letters, the whole key is pressed, and no line end comes in all of its time: the input
  method keeps the key. The attempt has to be complete otherwise, so that nothing but the missing commitment
  leaves it undecided (`judge.rs` `waits_for_commit`);
- the host shows no text at all before it is committed: then text that can be read is committed already,
  and the key was never pressed. This proves nothing about the key and needs no proof either.

**What this shows in Notepad, and what it does not.** In all 57 attempts of the 19 self tests that were kept before
version 12, and in every one since, letters that Microsoft Pinyin was still composing were not in the text that the
tool read back. That was tested. That the input method keeps an Enter key there was not: the tool presses it only
after text, and there was none, so no Enter key was ever sent to Notepad during a composition. What is known about the
key comes from Visual Studio Code alone. So a verdict in `notepad` rests on this, that whatever can be read there is
committed, and not on the key. The key is pressed all the same, in every attempt whose text has come and settled.
Without a new line after it the attempt stays 判不了, but a new line proves little. All of these attempts typed the
letters of 你好 without the Space that chooses the word. Other input methods, and words that are already converted, were
not tried in this host.

In every self test that was kept Visual Studio Code was the first kind and the older Notepad the second. The Notepad
of Windows 11 may be either. The second outcome is also what a host of the first kind shows when its text is late, and
the self test lets that pass. So the protocol fixes the kind of each host, and one that turns out otherwise in a run
loses its conclusions there (`conclude/main.rs`; "What the archive may take away" in PROTOCOL.md).

## What a run leaves behind

Before anything is switched, the active input source is read in the test window, which knows its identity,
and looked up among the installed ones. When it has none or cannot be found again, nothing begins (`care.rs`
`before`): a layout and the text services on it share one HKL, so the HKL would only allow a guess. Putting
it back is checked by the same identity (`bench.rs` `is_active`).

Which source is active holds for the whole session, but an internal mode belongs to [the thread of one
window][comp]. In the rehearsal a window that is in front when Microsoft Pinyin is left has forgotten its
English mode when Pinyin comes back, with this tool or without it. A window that is behind keeps it as long as
this tool does not run; the next paragraph says what a run does to it. A run that began while Pinyin was active
took the mode from the window that had been in front, and the tool does not put it back there. So nothing begins
while an input method is active (`record_source`).

A run reaches the windows behind as well, because `ActivateProfile` with the flag for the session activates a
profile [for all threads in the current desktop][activate]. The tool neither reads nor changes the mode in a window
of another program. So this is a limit: it does not put back the mode of a window behind. That is not only so on the paths 乙 and
丙: the same call prepares every attempt and puts the source back at the end. The tool says before the countdown
and once more when it ends which windows this can be, what happens to them and that one press of Shift changes it
back (`run.rs` `say_what_stays`). In the rehearsals such a window had been left in the English mode, and when
Pinyin had been selected in another window after the run, it came back in the Chinese mode; without a run it keeps
the English one. For whoever goes straight back to a window from the layout that a run begins with, a run makes no
difference. The job `trial` types whole runs to compare that, in front and behind, tries the refusal, and fails
when one of them comes out otherwise or lacks an attempt.

In the tool's own window every input method of the protocol is selected for a moment and its mode read
(`record_modes`), and put back at the end, for the sake of one that remembers its mode. An input method
reports its mode late after it is selected, so a mode is read, and put back, only once it has not moved for a
second. One that cannot be read, or still moves after five seconds, ends the run before the first key
(`settled_mode`).

All this is written to one file, `cmdime-before-run.json` in the folder for temporary files, before the
first switch, and the file is deleted once all of it is back (`care.rs` `Kept`). While it is there, no run
begins: what a run that was killed left behind must not be taken for the state of the user. `lab restore`
puts that back and deletes the file. It watches for a person only from one second after its start, so that the key
that started it is not taken for one. The log of the batch keeps a copy.

Windows can keep [an input source for every window][perwindow]. Nobody could then put back what the other
windows had, so with that setting nothing begins either (`bench.rs` `open`).

When a run ends, for whatever reason, a fault of the tool included, it puts back the modes in its own window and
then the source, reads them again and says so when that failed (exit code 5; `run.rs` `session`). A test window that
does not answer can keep it from all of this; see "What is not repaired". It types nothing for it, but it keeps a window of its own in front for some seconds, also after a person took
over. If that window cannot come to the front, as Windows may decide after a stop, only the source is put back, and
the exit code is 5.

Test documents and profiles lie in one new temporary folder. Only the process that made it deletes it; the
one that is interrupted in the self test is a guest there (`care.rs` `RunFolder`). A window is asked to
close only while it shows its test document (`apps.rs` `close`); otherwise it stays, and the tool says so.
It counts as closed once it cannot be seen any more. In the terminal and the editor the decoy of a focus test is
a tab in the window of the run it interrupts, so both are asked to close before the tool looks (`selftest.rs`
`sentinel`).
When Notepad asks whether to save such a document, the tool presses "Don't save" through UI Automation. The
Notepad of Windows 11 may close without asking and show the document again as a tab the next time. The tool
closes no tab. At its end it says how many test documents Notepad was given and what they are called
(`care.rs` `tabs`), and a person closes the tabs that are there, without saving them. A test window or a
folder that could not be got rid of makes the exit code 1 where it would have been 0 (`run.rs` `leave`). The
user's windows, files and profiles are not touched. Nothing is injected into another process, no registry
value is written, and no right is asked for. `registry.rs` can only read.

What stays is what the input methods learn by themselves: they may rank the words of the probes higher
afterwards.

## Files on disk

The start line is on disk before anything is done for the attempt, so an attempt that ends in a crash is
still counted. An end line torn by one is moved to `bad` and replaced by a line that says so
(`files.rs` `quarantine`). A torn start line names no attempt; the run refuses to go on, and a person
decides. Every attempt and every self test names its machine, as given on the command line. A self test of
another machine does not count, so the one of a rehearsal cannot let anything be measured elsewhere.

A command that was asked for something it cannot find, a host, a pair or a cell, refuses to begin, and so
does one that is given an option of another command (`cli.rs` `options`). One that ends with cells still
short says so with exit code 1, unless only the time was up. A cell that was skipped or given up counts as
short in any case (`batch.rs` `left_behind`), and so does one that waits for another boot (`waits_for`).

Two boot times less than two minutes apart are one boot, because the value moves when the clock is
corrected. With Fast Startup, "Shut down" does not start the count again; "Restart" does.

## What is not repaired

A review of the last change to the tool found ways past the rules above. They are written down here and not
repaired. All come from reading the code and from running parts of it against replaced calls to Windows; no
rehearsal showed one. `lab run`, `lab selftest` and `lab restore` can all inject something. None of them may be
started on a machine that somebody uses before every point below is repaired. `lab env` and `lab report` neither
type nor switch.

**A focus that was lost and is not seen.** Keys are typed although the run should have stopped.

1. The test window is in front, has noted that it lost the focus and got it back, and the tool counts it as not in
   front. That is so after a focus test (`selftest.rs` `sentinel` sets `in_front` to false). `bring_to_front` drops
   the notes before it looks at anything, finds the window in front, and the self test types on.
2. One of the four other programs was opened, came to the front and passed its checks (`apps.rs` `settle`). Then
   another window takes the front and keeps it. `bench.rs` `bring` asks for the front once more after that, mouse
   event included, so the test window is fetched back and typed in.

**A mouse event after work that broke off.** Whether the event may be used to put the input state back depends on
whether the work gave an exit code (`care.rs` `Purpose::after`), and not on whether it was done. Every event still has
its look for a person, and there are eight at most.

3. An application does not start or cannot be used, and the batch ends with cells short (exit code 1).
4. The time of a batch is up (exit code 0).
5. A self test in which something was not tested or did not pass (exit code 1).
6. `lab restore`, whenever there is something to put back (`run.rs` `restore`).

**A run in another process that types on.**

7. The run that a focus test interrupts is a process of its own. When the first process stops, it says so, but the
   other one listens only after its attempt is over (`selftest.rs` `finish`, `interrupted`). Until then it types on,
   with looks of its own before every key. If it is not done after 40 seconds it is ended, and closes nothing.

**A person who is not noticed.**

8. `lab restore` waits for a second, and then `watch.rs` `arm` forgets all real input so far and takes the pointer
   from where it is now. Whoever came during that second is not noticed, and the mouse event follows. Nothing
   checks either that the key that started the command is up by then.

**Putting back that hangs.**

9. Every request to the test window waits for its answer without a limit (`own.rs` `ask`), and the first one of
   `bring_to_front` comes before the front is asked for. A test window that is alive and does not answer holds the
   tool there. Then nothing is put back, not even from behind, and exit code 5 is never given. In the cloud such a
   run ends with the time limit of its step or job. The file with the state from before is still there.

**A run that is ended from outside.**

10. The tool has nothing that handles Ctrl+C. When Windows ends the process for it, nothing is put back and no test
    window is closed by the tool. The file with the state from before is still there.

**A key that is seen too late in another tab.**

11. A focus test reads the decoy half a second after the run has stopped (`selftest.rs` `sentinel`). In Visual Studio
    Code and in the terminal a decoy of the same program is a tab whose text comes from a file, and text has come into
    such files seconds later. So a key that went there can go unnoticed, and the test passes; by the bound above it is
    one at most. Nothing outside the tool can look again later, because the same command closes the windows and deletes the
    folder with the file. That the run stopped by itself is checked without that file.

**A self test that does not pass in Visual Studio Code.** Unlike the points above, this one was seen: in five of the
last ten rehearsals that waited three seconds for the text, and once before them. The tool noticed it every time and measured nothing there.

- Four times the file was late. The tool reads what was typed from the file that the editor saves, and waited three
  seconds for it then (`settle.timeout_ms`). What was typed was right every time, but it was in the file only after
  3.2 to about 9.5 seconds; the longest of these is reckoned from the order of the attempts. That is not the delay of
  the autosave, which the tool sets to 50 ms (`apps.rs`). Version 12 of the protocol waits fifteen seconds for that
  reason. A later attempt could find it there together with its own. The group that begins with the target selected
  types no baseline and would not tell the two apart. It cannot pass by that: the first of its attempts that lacks its
  own text finds nothing else either and reads 没出字.
- The last of these four shows one part of it. [To save, the editor first empties the file and then writes it][vssave].
  An Enter key was in the file only after more than four seconds, and for at least one of them the file was empty. The
  next attempt began just then, took the whole document for its own text, and read as other text. Why the editor
  needed so long is not known.
- Once the run that a focus test interrupts stopped before anything had taken the focus from it, because another
  element than the text of the test document had it. The tool does not write down which one, and why is not known. The
  test window did not come to the front afterwards, so the internal modes were not put back, the file with the state
  from before stayed, and every later run of that rehearsal refused to begin.
- The time before those ten, one of ten attempts of the group that begins with the target selected did not read as
  right. That the file was late then too is only likely; the attempts of that rehearsal were not kept.

**A self test that does not pass in Edge.** Seen once, in the same ten rehearsals: a focus test ended because another
field than the one of the test document had the focus. Which one was not written down, and why is not known. The
internal modes were not put back then. The next step of the rehearsal did that first, in about six seconds, and the
cells that were left had their numbers.

**A self test that does not pass in the tool's own window.** Seen once, from the US layout to Russian, in the group that
does not switch. The group before it ends in the Japanese input method with text that was not submitted. The window
needed 3.3 s from the request for the US layout until it had it, and only then the text went into the field and into
what was typed before the switch. So the first of ten attempts was not valid, and nothing was measured there. In the four
rehearsals before it, the whole way from the start of such an attempt to its first key took 0.8 s. Why it took so long
is not known.

What the review proposes, as the least that is needed: drop notes only where the tool itself has moved the focus, and
hand a program that has just been opened straight to the check (1, 2); keep "the work is done" apart from the exit
code, and allow the event only after work that is done (3 to 5); never inject in `lab restore` (6, 8); let the other
process see a stop before its next key (7); ask for no notes while putting back (9); read the decoy once more after
all of the time that text may take (11).

## What the rehearsal showed, and what is open

Two jobs in `windows.yml` measure cells, both on a machine of the build service, with Windows Server and the older
Notepad. The job `measure` is the measurement. It is started by hand; "Which runs count" in PROTOCOL.md says when, and
what becomes of its numbers. The job `trial` runs with every push and tries out all that a run can meet. It is no
measurement and its numbers are not used. The job `recount` takes what `trial` has kept to another machine, judges
every attempt again from its raw fields, and compares the counts and the way every run ended with what they have to
be. It does not look at how a step ended. A rehearsal has passed when `trial` and `recount` both have; the colour of
the whole run says nothing about it. Before every step of `trial` that starts runs, `lab restore` puts back what an
earlier one left behind. That lets the cells that are left have their numbers and makes `trial` fail. It is noted in
`rescued.jsonl`, and `recount` marks every run that came after it. The job `modes`, which looks at internal modes from
outside, runs only when it is asked for.

Fifteen seconds instead of three cost little as long as text comes, because a read ends once the text has settled.
Only the group without the commit key always waits for all of it. In the first rehearsals with the new limit all self
tests took 9 minutes in `trial`, where one command does them, and 13 in `measure`, which has a command for each host.
All 24 cells took 21 minutes in both, as their text came. An attempt without text takes about 17 seconds. By that, a
cell that shows none at all is given up after about 11 minutes at the latest, and three such cells in one host after
about half an hour; that was not seen. So one batch of 55 minutes can do all of it, and `measure` has two more for what
is left.

`trial` answered these questions for its machine, and the self test asks them again on
every other:

- raw input leaves the device empty for injected keys. If it did not, every run would stop at its first
  key. [A precision touchpad may name no device either][rawheader], which is why the pointer's position is
  compared as well;
- setting the mode through IMM reaches Microsoft Pinyin and the Japanese input method. If it did not, the
  baseline or the preset group would fail;
- the focused element of Notepad and of Visual Studio Code keeps its runtime id, the latter once its
  accessibility support is switched on from the start;
- the test window comes to the front although the tool runs in a console. Windows lets [the process that
  received the last input][setfront] do it, so the tool first injects a mouse event that moves nothing,
  and then checks which window is in front;
- the whole check before the first key costs 3 to 4 ms in the four other programs. In the rehearsal of
  version 4, of 200 ms asked for, half of the attempts kept less than 204 ms; the slowest took 280 ms, in the
  browser. In the test window it costs nothing;
- in some rehearsals, in one to three of about 90 attempts, Windows Terminal gives nothing to its program
  for three seconds or longer, and hands the text over while a later attempt types its baseline. An attempt
  that waits for its text then reads 没出字, and one whose baseline came late or holds the text of another
  reads 无效. Neither passes for a result of the switch.

The tests drive no line of `src/win`. What is known about that part comes from the rehearsal and from
reading it. The rehearsal machine is a server, so nothing is known yet about the machine the tool was
written for.

Still open:

- how long the look before a key takes there, and how long the moment after it is; the records of the first
  run will say;
- whether other input methods treat their internal mode as Microsoft Pinyin does. One that remembers it in the
  window in front, even after a layout was selected there, might lose it to a run;
- the Notepad of Windows 11, which has tabs and another text control: whether it keeps the test documents
  as tabs, and whether its button to give up a text has the name for programs that the tool looks for;
- path 乙 from an input method to a layout. The protocol had it only from the layout to Pinyin before version 12,
  which adds the cell `B-lab-zh-latin`. Before that the call alone was tried in the cloud in eight directions, six
  times each on the first four machines, always from a new program. The tool calls from one that stays; what the cell
  gave in rehearsals is said in PROTOCOL.md, under "What was known before". To Pinyin and to Japanese it switched every time, whatever was active before. To the US and to the
  Russian layout it never did: it reported `S_OK`, and only the thread that called had switched. What was typed after
  such a call from Pinyin to the US layout was Chinese. Between two input methods of one language, Pinyin and Wubi, it
  switched 18 times of 18 on the first three machines; there nothing was typed. All that was in two windows of the tool, and it is no result of
  the protocol;
- whether the mode of another program can be put back from outside as fast as a product has to. In the cloud, in test
  windows of the tool, every path and the keys of the system lose the mode of the window that is switched away and back.
  乙 and 丙 take the windows behind along to an input method, and one that was taken to Japanese and back had lost its
  mode; the message alone left it as it was. The mode can be read from outside, and written when both of its numbers are.
  In Notepad, Edge, Visual Studio Code and the terminal the English mode was read, lost by switching away and back with
  the message alone, and written again: 80 attempts on two machines, and all 80 typed English. In half of them another
  window covered this one, but only after it had switched back in front and come to rest. The 24 in which nothing was
  written all typed Chinese. All this writing waited more than two seconds, and an elevated process did it.
  How early it can be was tried since, first on one machine, five times in each program after each wait. In front, 19 of 20
  that were written at once were undone: the window first answers with the mode that it had, and within 35 ms after
  it has the layout it changes to Chinese by itself. After 50, 200 and 1000 ms all 60 stayed and typed English. A window that was
  asked and written to while it was behind changed only when it came to the front, so there all 80 were undone, however
  long the wait. Read back at once, all of them looked right, the 99 that were undone as well. So reading once right
  after writing proves nothing. A process that is not elevated wrote as well; its 24 all typed English. Notepad, while
  Chinese was typed in it, answered with other numbers for 20 to 30 ms in 17 of 30 attempts, mostly with those of the
  English mode. The job `modes` now also writes as soon as the mode is seen to change, or after a second, and looks at it
  again 200 ms later; and it does the same in a window that was covered by another one before anything was written.
  `windows/rehearsal/modes.ps1` opens the test documents for all this itself, on the cloud machine only; the tool does
  nothing of the kind;
- why the Chinese mode, written back in a test window in front, once in eight times left the text unsubmitted, with only
  its first letter to be seen;
- whether injected scan codes are treated like those of a real keyboard by every input method. Only a
  person who types the same probe can show that.

[langreq]: https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-inputlangchangerequest
[activate]: https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfinputprocessorprofilemgr-activateprofile
[active]: https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfinputprocessorprofilemgr-getactiveprofile
[layout]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getkeyboardlayout
[conv]: https://learn.microsoft.com/en-us/windows/win32/api/imm/nf-imm-immgetconversionstatus
[cmode]: https://learn.microsoft.com/en-us/windows/win32/intl/ime-conversion-mode-values
[comp]: https://learn.microsoft.com/en-us/windows/win32/tsf/predefined-compartments
[imestart]: https://learn.microsoft.com/en-us/windows/win32/intl/wm-ime-startcomposition
[imecomp]: https://learn.microsoft.com/en-us/windows/win32/intl/wm-ime-composition
[imeend]: https://learn.microsoft.com/en-us/windows/win32/intl/wm-ime-endcomposition
[uievents]: https://www.w3.org/TR/uievents/
[scan]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput
[sendinput]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput
[desktop]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openinputdesktop
[tick]: https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-gettickcount64
[front]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getforegroundwindow
[gui]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getguithreadinfo
[findwindow]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-findwindowexw
[substring]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/ne-uiautomationclient-propertyconditionflags
[uiahandle]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-get_currentnativewindowhandle
[perwindow]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow
[setfront]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow
[attach]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-attachthreadinput
[uiafocus]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomation-getfocusedelement
[uiaid]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-getruntimeid
[uiavalue]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationvaluepattern-get_currentvalue
[uiatext]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-gettext
[rawinput]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerrawinputdevices
[rawheader]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawinputheader
[autosave]: https://code.visualstudio.com/docs/editing/codebasics
[vssave]: https://github.com/microsoft/vscode/blob/1.151.1/src/vs/platform/files/node/diskFileSystemProvider.ts#L475-L488
[keyevent]: https://learn.microsoft.com/en-us/windows/console/key-event-record-str
