---
status: accepted
---

# The Windows program: three threads around the core, and switching by asking the window in front

The first version selects the US keyboard or Microsoft Pinyin with one tap of the left or right Ctrl key, says on the screen what is selected, and has a settings file and a command line. What a key press means, which source a slot stands for and how the settings file is read are decided by the Rust core, as on the Mac. This says how the Windows part around it, `windows/app`, is divided, what each part may do, and how each is tested. It was written before the program; where the program turns out otherwise, this text follows it.

Numbers below come from the measuring tool, its scripts and the trials of the program under `windows/`, all of them from a cloud desktop with Windows Server 2025 (build 26100), where keys are sent and not pressed. None is from Windows 11 or from a real keyboard. "Not measured" says so.

## How a switch is made

The program posts `WM_INPUTLANGCHANGEREQUEST` with the layout to the window in front, once, and to no other window. In five programs with 30 tries each, no text came out in the old language on the way to Pinyin; on the way back to the US keyboard it was 0 of 449 on three machines. `ActivateProfile` is not used: on the way back from Pinyin it reported success 30 times out of 30 without switching, and going through a third language it takes the English mode away from windows behind. There is no second try, because no measured case needs one, and no check that raises an alarm, because that is still being decided.

What the request leaves alone depends on a setting of Windows. With one input method for all windows, as shipped, the others follow when they come to the front, just as after Win and Space. With "a different input method for each app window" they keep their own. In both cases the window in front changed at once, on three machines each. Posted to a window behind, the request did nothing lasting as long as all windows share one.

**Text still being composed.** A switch in the middle of a word goes through every time. What becomes of the letters is up to the program they are in: Notepad and a plain edit window drop them, Edge keeps `ni'hao`, and in VS Code and Windows Terminal more is left than was typed. Win and Space leaves exactly the same in each of them, so nothing is done about it here. Asking for Pinyin while it is already on does not disturb the word.

The message is documented as posted "to the window with the focus". The program posts to the top-level window in front, because that is what was measured.

## Threads

| Thread | Owns | May not |
|---|---|---|
| Hook | the keyboard hook, the mouse hook while a Ctrl key is down, a message loop | call the core, read the state of the desktop, wait, write a file; in the callback, allocate |
| Worker | the arbiter, the settings in force, the list of sources, the switch on its way, all timers | block on anything but its own queue |
| Interface | the tray icon, the indicator, notices about the foreground, locking and sleep, a watch over the hook, the settings file and the listing of sources | decide what a key means or post a switch |

The commands are a second, small program, `winimectl`: one that has windows cannot answer on the console it was started from. It talks to the running program through a named pipe, which has a small thread of its own that hands each request to the worker and waits for the answer. The log has one too: a disk can take its time, and neither a key nor a switch may wait for it.

Everything between threads is a message. The worker is the only place where a decision is made, so a tap, a command and a changed file always come one after the other. Its logic is a plain state machine: events and times in, a list of things to do out. It reaches Windows through four calls alone (which window is in front, what layout it has, ask it for another, which modifiers are down), and the tests on Linux put a pretended desktop in their place.

Rejected:

- Deciding in the hook callback. It is simpler and keeps a letter from passing the switch, but every key of the desktop would wait for whatever the decision needs, and the callback is only allowed to queue.
- One thread for everything. A notification icon or a listing that takes long would hold every key.
- A thread each for the settings file and the listing. Both are short and rare. If listing the sources turns out to take more than 50 ms on a real machine, it gets one.

## Hook thread

The callback does three things: it turns the key into one of nine values (left or right Ctrl, Shift, Alt, Win, or "another key"), puts that with the time into a queue of fixed size, and passes the event on. So what is typed never leaves the callback, and there is nothing to log by mistake. No event is ever swallowed. The first version posts no keys, so there are none of its own to leave out, and synthetic keys of other programs count like real ones.

A full queue sets a flag. The worker then calls `interrupted` instead of trusting what is left of the gesture.

The time is that of the event itself: the arrival by the monotonic clock, less the age of the event by the tick count it carries. An age that cannot be right counts as zero, and no event is put before the one that came before it, because the tick count goes in steps of up to 16 ms. With the time of arrival alone, a key held through a stall would look like a tap.

**Clicks and scrolling.** The mouse hook sits on the same thread as the keyboard hook. Both are called by a message sent to that thread, so the order of a click and a key should survive; the tests check it. It is installed when a Ctrl key goes down and removed when it is up. Kept in place all day it would put this program into the path of every mouse movement, which some mice report 8000 times a second. A click 2 ms after the press never slipped past it on the cloud desktop (90 of 90, on three machines). Should one do so on a real machine, the hook stays installed. Raw Input is the other way to see clicks. It costs the mouse nothing, but nothing says how its order relates to the keyboard hook.

**A letter right after a tap.** On the Mac the tap waits a moment for the switch before it lets the next letter through. Here the callback may not wait. What takes its place is documented: a thread takes posted messages out of its queue before input, so the request only has to be posted before the program in front gets to the next letter. The worker therefore runs at a raised priority and posts before it does anything else. Letters sent right after the message all came out in the new language, in five programs on three machines, but the script posted that message itself. With the hook and the worker in between it is the same: letters sent 0, 10, 30 and 80 ms after the release came out in the new language every time, both ways, in all five programs (1200 of 1200, on three machines). On a real keyboard it is not measured. If letters do get ahead there, that goes back to whoever decides the scope; the program does not start to hold keys on its own.

## Worker thread

**Keys.** Windows keys are translated to the codes and flags the core works with (left Ctrl 59, right Ctrl 62, `gesture::flags`) by one table, tested in both directions. It holds every modifier the core knows, so that a refused key can be named; every other key becomes one code that is no modifier. The worker keeps which modifier keys are down and builds the flags of every event from that.

Windows repeats a modifier that is held, the Mac does not. A repeated press must not reach the core: it takes one for a new press, and then a Ctrl key held for three seconds counts as a tap, and so does Ctrl+C with a repeat after the C. This was tried against the core. The worker drops a press of a key it knows to be down.

The core gets `interrupted`, and the keys held are read afresh with `GetAsyncKeyState`, whenever events may have gone by unseen: the queue was full, the hook was installed again, the screen was locked or unlocked, the machine woke up, an elevated window was in front and no longer is, or the screen that asks for more rights came or went. Should a release go by unseen all the same, that key would count as held for good, and no tap of another one would be a tap again. So whenever a modifier is let go and others still count as held, Windows is asked whether they are. One tap is lost that way, and not all that follow.

**A tap** is what the core says it is: up to 0.8 seconds, no other key pressed, no click, no scrolling in between. Letting go of a letter that was down before does not count as another key: a letter still held when Ctrl is tapped does not spoil the tap. The Mac does the same, and the acceptance list has a line for it.

**Switching.** For a tap or a command the worker looks up the window in front, posts the request, and starts to watch. A new request ends the watch of the one before. Two taps in a row are two requests; nothing is merged or held back.

**Watching.** The layout is read from the thread that has the focus in the window in front, every 10 ms for up to 2 seconds. The message being accepted says nothing: right after it, 128 of 150 readings still gave the old layout, and all 150 gave the new one 200 ms later. Then:

| What is seen | What is shown |
|---|---|
| the layout asked for | that layout, at once |
| still another layout after 2 seconds | the layout that was read |
| a change after that, same window still in front | the new layout; the indicator comes up once more if it is gone |
| another window came to the front meanwhile, even if the first is back | nothing for this request; the tray shows what the new window has |

A timer that is meant for 10 ms needs `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`; the plain ones may take 16.

## Input sources

A slot names one source by its full id: `0409:00000409` for the US keyboard, `0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}` for Microsoft Pinyin. Hexadecimal digits are written in upper case. The core compares ids as they are, so both sides are put into that spelling first. The layout number alone would not do: Pinyin and Wubi share one.

The id of a slot is read and written by one function here. For now it stands in the field the Mac uses, `preferredIDs`; before the first release the core gets a field of its own for Windows, because choosing a source on the Mac replaces that whole list, and then only this function changes.

The message carries only a layout number, and several input methods of a language share one. With Pinyin and Wubi both enabled the request selected whichever of them was used last, in any window, whatever their order in the list. So a source can be bound only when it is enabled and no other enabled source has its number. Otherwise the slot is not bound, the program says which sources share the number, and neither the tray nor the command line calls that layout "Microsoft Pinyin". The other slot keeps working.

The core falls back to another source of the same language when the one a slot names is not there. On Windows that would silently turn Pinyin into Wubi, so slots written here carry no fallback language, and what the core finds is compared with the id that was asked for.

An input method can be registered with a layout of its own. Pinyin is not: Windows leaves that field empty for it. It runs on the layout that bears the number of its language twice, `0x08040804`, and so does Wubi. That is measured for these two and not documented, so it is only relied on when such a layout is loaded; without one the source cannot be bound. A keyboard layout that is enabled under the same number counts as a source that shares it. A listing that ends with an error proves nothing either: a source is then neither unique nor ambiguous, and nothing is bound until a listing succeeds. The sources are listed at the start, after unlocking and waking up, for the command line, after every switch, and when another window comes to the front, because whoever adds a method does it in another window. No documented notice for such a change was found.

## Settings file

`%APPDATA%\WinIME\config.json`, with the version, slots, actions and rules of the Mac. The program reads the whole file every two seconds and does something only when its bytes changed. That misses no way of replacing a file, and the file has a few thousand bytes.

- No file: one is written with the two slots and the two keys. The core's own default is for the Mac and is not used.
- A file that does not parse: the settings in force stay, the program says where and why, and the file is left alone. At the start there is nothing in force, so nothing is bound.
- A binding the first version cannot carry out: that one is off, the others work, and the program says which one, what is in it and why. Win opens the start menu, Alt the menu bar, Pinyin takes a tap of Shift for its Chinese and English modes, and everything else is not offered yet. This is checked here after the core has read the file, since the core reads such bindings well. So are two bindings on one key, of which the core would carry out the first and say nothing, and a key whose name and code do not belong together, which the core would never carry out. A binding that is switched off is not looked at.
- Bindings the core cannot read are counted by calling `store::read` at every change. `store::reload` answers "unchanged" when such a binding is all that was added.
- A file that cannot be opened, because an editor has it, is said to be so and tried again two seconds later. One that is gone changes nothing: some editors replace a file by removing it first.
- The first version writes only the file of a first run, and only where there is none, so what it does not know in a file is safe by not being touched. That it would survive a save is tested all the same.

The file names keys by the codes of the core on both systems, and says left and right Ctrl in the same words. How long a tap may be is the core's 0.8 seconds and no setting.

## Indicator and tray

The indicator is a plain Win32 window that takes no focus and lets clicks through (`WS_EX_NOACTIVATE`, `WS_EX_TRANSPARENT`, `WS_EX_TOPMOST`, `WS_EX_TOOLWINDOW`), at a fixed place on the monitor of the window in front. It shows the name of the source when one enabled source has the layout, the number and "several input methods" when more do, and the bare number when none does. While it is to be seen it follows what is so: another layout in the same window is named within a quarter of a second, and another window in front ends it.

The tray icon follows the window in front, also when the person switches with Win and Space. There is a shell notice for a change of language, but the documentation calls the function that subscribes to it not intended for general use, so the layout is read again when the foreground changes and four times a second. The menu says what each key selects and the reason for anything that is off, opens the settings file, and quits. It does not switch: while it is open, no other window is in front. The icon is put back when the taskbar restarts, and also when the taskbar only says that it has, which it does when the scale of the screen changes. Windows keeps the first tip of an icon: its settings list the icon under it, and a screen reader hears it before the present one. So a new icon carries the name of the program for a moment before it names the source.

## Command line

`winimectl list` gives the enabled sources with their layouts, the slot of each, and why one cannot be bound. `current` reads the layout of the window in front. Both only read, use the same functions as the running program and work without it. `switch <slot>` goes through the running program and the same path as a tap, and answers with what was read in the end; without the running program it fails and says so, because a second way to switch would be a second thing to test. `status` says what each key selects, what is off, whether the hook is in place, how often it was installed, and how long the last thousand callbacks took; `times` gives each of these. When one program is running in a session, a second one says so and ends.

## When the hook stops

Windows removes a hook that answers too late, and there is "no way for the application to know". The program looks from outside. Raw Input for keyboards also reaches a program in the background; the interface thread keeps the time of the last one and nothing else about them. When that is later than the last key of the hook, and stays so for a second, the hook is installed again, the worker is interrupted, and the log says so. Times and not counts, because the two observers do not get a key at the same moment: a program that compared counts installed the hook again twice in twenty minutes for nothing. The hook thread also asks for that itself after a callback that took longer than 200 ms. Failing to install is shown in the tray, and tried again at growing intervals.

On the cloud desktop Raw Input saw the keys that the hook saw, and no trial made the program take one for lost that was not. With an elevated window in front the hook sees nothing by design, so keys that come then do not count. Over a remote desktop it is not measured. Installing the hook again on a timer instead would hide the fault and leave gaps of its own.

The removal itself has not been seen. How late and how often a hook may be is written only for Windows 7, in a blog post of Microsoft: 300 ms, and it goes the eleventh time. On the cloud desktop, where the registry sets no limit, a build made for this let its own callback sleep for a second and a half at every key. Windows waited 300 ms for each of about seventy presses and releases in a row, then left the hook out for as long as its thread was busy, and called it again by itself once the callbacks were quick. So something else had to stand in for it. With the thread of the hook held up from outside for 1.5 and for 12 seconds while letters were typed, the program noticed, installed the hook again as soon as the thread ran, and both keys switched. With the whole program held up for 12 seconds and 78 letters typed, Windows had not taken the hook away: it saw the next keys by itself.

## What it does not do

- With an elevated window in front nothing happens: neither the keys nor the message get through. The program itself does not ask for more rights.
- After a switch away and back, Pinyin is in the mode its own settings name as the default, whatever mode it was left in: Chinese as shipped, English for people who set that. Win and Space does the same.
- Rules for apps, memory, themes, start with Windows, a settings window, double taps and chords stay out of the first version.

## How it is tested

| Part | On Linux, every push | On the cloud desktop | On a real machine |
|---|---|---|---|
| State machine of the worker | scripted times against a pretended desktop: which request went to which window, what was shown and when. Late layouts at 0, 10, 1990, 2000 and 3300 ms; a window that leaves and comes back; two taps in a row; the first request finishing after the second | — | — |
| Keys to gestures | with the real core: repeats while held, Ctrl+C, a click or a step of scrolling in between, a press that is never released, a full queue, new settings during a tap; every case counts what fired | keys sent as scan codes through the real hook, with repeated presses added, because sent keys do not repeat by themselves | both Ctrl keys, long holds, fast typing over a tap, touchpad scrolling |
| Hook | the translation of every key it knows | time spent in 1000 callbacks: below 50 ms at most, 99% below 5 ms. A worker that is held up must not slow it. The thread of the hook, and then the whole program, held up from outside for far longer than a hook may take: noticed, installed again, and a tap then switches, judged by what was typed. In a build of its own the callback sleeps at every key | the same |
| Letter right after a tap | — | the first letter 0, 10, 30 and 80 ms after the release, in the window of the tool and four programs, judged by what was typed | the same on a real keyboard |
| Switching | one request to one window, none after a failure | every slot at least 30 times in the window of the tool and in each program, starting in the other source, each start proved by typing; without the program running, 10 tries stay in the old language | the acceptance list |
| Input sources | lists with two sources on one layout, a disabled one, one without a layout, an error halfway | compared with what Windows says is enabled; with Wubi added | the sources of that machine |
| Settings | swapped keys, every refused key with its reason, a half-written file, an added binding that does not read, unknown fields at every level compared as JSON after a save | an editor that replaces the file, a file that is locked | the acceptance list |
| Indicator, tray, command line | what is shown for each reading | focus and foreground before and after; the tray after the taskbar restarts; commands with Notepad in front | several monitors and scales; readable at a glance |
| Leaves nothing behind | — | enabled sources, default source, current source, start with Windows and processes, before and after | the same |

The Linux tests put a pretended desktop and a clock in place of Windows and use the real core. A test counts only if it fails when the line it guards is broken.

## Open

- **Before the first release:** the field for Windows source ids in the core.
- **On a real machine first:** the time the mouse hook needs, the threshold for the watch over the hook, how scrolling and pinching on a touchpad arrive (a pinch may come as Ctrl and the wheel).

## Sources

[LowLevelKeyboardProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) and [LowLevelMouseProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelmouseproc) (the message loop, the timeout, the silent removal), [GetMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessagew) (posted messages before input), [WM_INPUTLANGCHANGEREQUEST](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-inputlangchangerequest) (a program may refuse), [PostMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-postmessagew) (not to a program with more rights), [RAWINPUTDEVICE](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawinputdevice) (input in the background), [CreateWaitableTimerEx](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw), [RegisterShellHookWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registershellhookwindow) (not for general use). The numbers: `windows/rehearsal`, sections `same`, `each`, `cut` and `english` for what is new here. Core: `crates/cmdime-core` as of c7fe30e.
