# Design of the measuring tool

`lab` switches the input source, types into a document of its own, reads the text back and judges by the
text. [PROTOCOL.md](PROTOCOL.md) holds the rules of the measurement and the format of the files. This
file says how each switch and each reading is made, and what each of them rests on.

None of this has been checked on a real desktop yet. The last section lists what has to be.

## Parts

| Part | Files | Runs on |
|---|---|---|
| Rules: judge, report, protocol, self-test record, files | `src/*.rs` | any system |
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
switched to][activate]. Without the flag the call fails. So between two languages 乙 may report success and
change nothing, and that is what its documentation says. A report that counts such failures has to
quote this sentence beside them. Path 丙 supplies the missing half, the change of language.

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
| `committed` | see the table in PROTOCOL.md | [start][imestart], [update][imecomp] and [end][imeend] of a composition; [composition events of a page][uievents] | `apps.rs` `commit` |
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

The state is read after the delay and before the first key. In the test window that is a request to
another process and back. At a delay of 0 ms it is most of the true gap, which `calls` and `key_times`
show.

## Where the keys go

Before every key the controller compares what has the focus with the one document it opened
(`engine.rs` `check`, `apps.rs` `focus`):

1. the [window in front][front] is the one it opened, by handle;
2. the [focused control][gui] of its thread is the one it remembers, by handle;
3. the window's title still shows the name of the test document. Every document has a name that nothing
   else on the machine has, so another tab of the same window does not pass;
4. at the full depth, the [focused element][uiafocus] has the [runtime id][uiaid] it had at the start.

Steps 1 to 3 need no answer from another program. They alone are used while waiting and before the first
key; step 4 can take milliseconds. One difference ends the batch before another key is sent. The down
and up of a key are one injection, so no key stays down. Of a window that is not ours the record holds
the handles and nothing else; its title and content are not read.

A person is noticed by [raw input][rawinput] that names a device, by the pointer having moved, or by a
modifier key that is held or Caps Lock (`watch.rs`, `input.rs` `blocked`). A run starts with a countdown of
five seconds, and a banner at the top of the screen says how to stop it.

## Reading the text

| Host | Document | Text comes from |
|---|---|---|
| `lab` | EDIT control of the test window | `WM_GETTEXT` inside its process |
| `notepad` | a new file in a folder of the run | [value][uiavalue] or [text][uiatext] of the focused element through UI Automation, whichever gives back the text the file was written with |
| `chromium` | a local page with one text area, in a new profile, with extensions and sync off | the same |
| `vscode` | a new file, with a new profile, no extensions and no suggestions | the file itself; [saved 50 ms after every change][autosave] |
| `terminal` | a new window of its own, with a fixed title | the file the sink writes: every [character of a key event][keyevent] it is given |

Only a window that was not there before and whose title holds the document's name is taken
(`apps.rs` `open`). Notepad brings back old tabs, so it is not used while it is already running. An
attempt never empties the document; it reads what was added. Every program is one of the five hosts,
at its installed place; the entry only an administrator can change is asked first. The tool starts
none of them while it runs elevated, because they would then be elevated too.

An editor may show letters that are still being composed as part of its text. That is why `notepad` and
`vscode` need the other proof of commitment that PROTOCOL.md describes.

## What a run leaves behind

Before the first key the active input source and the internal modes are recorded in
`before-run.json` (`bench.rs` `snapshot`). When a run ends, for whatever reason, it puts them back, reads
them again and says so when that failed (exit code 5). After a person took over it brings no window to the
front; it only selects the old source. `lab restore` does the same for a run that was killed.

Test documents and profiles lie in one temporary folder, which is removed. The user's windows, files and
profiles are not touched. Nothing is injected into another process, no registry value is written, and no
right is asked for. `registry.rs` can only read.

What stays is what the input methods learn by themselves: they may rank the words of the probes higher
afterwards.

## Files on disk

The start line is on disk before anything is done for the attempt, so an attempt that ends in a crash is
still counted. An end line torn by one is moved to `bad` and replaced by a line that says so
(`files.rs` `quarantine`). A torn start line names no attempt; the run refuses to go on, and a person
decides. A self test made with `--trial` is marked and never lets anything be measured.

Two boot times less than two minutes apart are one boot, because the value moves when the clock is
corrected. With Fast Startup, "Shut down" does not start the count again; "Restart" does.

## Not verified yet

These rest on documentation or on nothing, until the self test has run on the machine:

- whether raw input leaves the device empty for injected keys. If it does not, every run stops at its
  first key. [A precision touchpad may name no device either][rawheader], which is why the pointer's
  position is compared as well;
- whether setting the mode through IMM reaches a text service. If it does not, the baseline fails or
  the preset group does;
- which element Notepad and Visual Studio Code give the focus to, and whether its runtime id stays;
- whether bringing the test window to the front succeeds from a console. Windows lets [the process that
  received the last input][setfront] do it, so the tool first injects a mouse event that moves nothing,
  and then checks which window is in front;
- whether scan codes that are injected are treated like those of a real keyboard by every input
  method. Only a person who types the same probe can show that.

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
[setfront]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow
[uiafocus]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomation-getfocusedelement
[uiaid]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-getruntimeid
[uiavalue]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationvaluepattern-get_currentvalue
[uiatext]: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextrange-gettext
[rawinput]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerrawinputdevices
[rawheader]: https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawinputheader
[autosave]: https://code.visualstudio.com/docs/editing/codebasics
[keyevent]: https://learn.microsoft.com/en-us/windows/console/key-event-record-str
