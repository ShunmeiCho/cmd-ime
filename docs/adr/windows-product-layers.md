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
| Hook | the keyboard hook, the mouse hook while a Ctrl key is down, a message loop | call the core, allocate, write a file, wait for another thread |
| Worker | the arbiter, the settings in force, the list of sources, the switch on its way and the timer for it | wait for anything but the queue, its messages and that timer |
| Interface | the tray icon, the indicator window, notices about the foreground, locking and sleep, a watch over the hook, the settings file and the listing of sources | decide what a key means or post a switch |

The commands are a second, small program, `winimectl`: one that has windows cannot answer on the console it was started from. It talks to the running program through a named pipe. A small thread takes the callers, and each one gets a thread that hands the request to the worker and waits for the answer; only `times` is answered at once, from numbers the hook thread left. The pipe is open to nobody but the user the program runs as, and a caller from another session is sent away. There is room for sixteen at a time, and one that says nothing or does not take its answer has to go after five seconds, so a program that hangs costs the others a wait and the keys nothing. The log has a thread too: a disk can take its time, and neither a key nor a switch may wait for it.

Between threads there are messages, the queue of the hook, and a few numbers that the hook thread leaves behind for the others to put into words: when it last saw a key, how long its callbacks took, and why a hook could not be installed. The worker is the only place where a decision is made, so a tap, a command and a changed file always come one after the other. Its logic is a plain state machine: events and times in, a list of things to do out. It reaches Windows through four calls alone (which window is in front, what layout it has, whether a layout is loaded, ask the window for one), and the tests on Linux put a pretended desktop in their place.

Rejected:

- Deciding in the hook callback. It is simpler and keeps a letter from passing the switch, but every key of the desktop would wait for whatever the decision needs, and the callback is only allowed to queue.
- One thread for everything. A notification icon or a listing that takes long would hold every key.
- A thread each for the settings file and the listing. Both are short and rare. If listing the sources turns out to take more than 50 ms on a real machine, it gets one.

## Hook thread

The callback turns the key into one of nine values (left or right Ctrl, Shift, Alt, Win, or "another key") by a fixed table, puts that with the time into a queue of fixed size, and passes the event on. With it goes which of the eight modifier keys Windows says are held, asked with `GetAsyncKeyState` in the callback: Windows changes that only when the callback is over, so it is what was held before this key. Beside that the callback only counts, notes the time and whether a Ctrl key is held, and leaves itself a message when that changes. So which other key it was never leaves the callback, and there is nothing to log by mistake. No event is ever swallowed. The first version posts no keys, so there are none of its own to leave out, and synthetic keys of other programs count like real ones.

**What was missed.** A full queue drops what comes, and says so. So does the hook thread whenever it has installed a hook, and the interface thread when the screen was locked and the like. The worker hears of it before it gets anything else out of the queue, and everything that was put there before the gap is thrown away: a tap that was begun before it must not end after it. That costs the taps that waited, and no more. What comes after the gap counts, however late the worker is.

**While the hook is late.** Windows waits 300 ms for a hook whose thread does not run, then leaves it out and tells nobody. C may have gone down like that together with a Ctrl key that is still held, and what the program sees looks like a tap. It cannot be told from the keys: C may come up before Ctrl or after it, or its release may go by unseen as well. So it is told from the clock. While a Ctrl key is down a timer makes the hook thread run every 50 ms, beside what the keys and the mouse make it do. Whenever it finds that it has not run for more than 200 ms with Ctrl down, or that one callback took that long, what was begun is dropped. No key can be left out without such a pause, because Windows has waited 300 ms before. On a machine that stalls for 200 ms during a tap, that tap is lost, and nothing else happens. Where somebody has set `LowLevelHooksTimeout` below 200 ms, Windows gives up before the program takes notice; as shipped there is no such value.

The time is that of the event itself: the arrival by the monotonic clock, less the age of the event by the tick count it carries. An age that cannot be right counts as zero, and no event is put before the one that came before it, because the tick count goes in steps of up to 16 ms. With the time of arrival alone, a key held through a stall would look like a tap.

**Clicks and scrolling.** The mouse hook sits on the same thread as the keyboard hook. Both are called by a message sent to that thread, so the order of a click and a key should survive; the tests check it. It is installed as soon as the callback for a Ctrl key that goes down is over, and removed when the key is up. When it cannot be installed, no tap counts, because it could be Ctrl and a click, and the tray says so. Kept in place all day it would put this program into the path of every mouse movement, which some mice report 8000 times a second. A click 2 ms after the press never slipped past it on the cloud desktop (90 of 90, on three machines). Should one do so on a real machine, the hook stays installed. Raw Input is the other way to see clicks. It costs the mouse nothing, but nothing says how its order relates to the keyboard hook.

**A letter right after a tap.** On the Mac the tap waits a moment for the switch before it lets the next letter through. Here the callback may not wait. What takes its place is documented: a thread takes posted messages out of its queue before input, so the request only has to be posted before the program in front gets to the next letter. The worker therefore runs at a raised priority and posts before it does anything else. Letters sent right after the message all came out in the new language, in five programs on three machines, but the script posted that message itself. With the hook and the worker in between it is the same: letters sent 0, 10, 30 and 80 ms after the release, by plan, and 0.1 to 0.6 ms after it in the first of these cases, came out in the new language every time, both ways, in all five programs (1200 of 1200, on three machines). On a real keyboard it is not measured. If letters do get ahead there, that goes back to whoever decides the scope; the program does not start to hold keys on its own.

## Worker thread

**Keys.** Windows keys are translated to the codes and flags the core works with (left Ctrl 59, right Ctrl 62, `gesture::flags`) by one table, tested in both directions. It holds every modifier the core knows, so that a refused key can be named; every other key becomes one code that is no modifier. The flags of every event are built from what Windows said was held before it, and from the key itself. The program keeps no list of its own: a release that nobody saw would stay in it, and then the next tap of that key would be lost, or every tap of the others.

Windows repeats a modifier that is held, the Mac does not. A repeated press must not reach the core: it takes one for a new press, and then a Ctrl key held for three seconds counts as a tap, and so does Ctrl+C with a repeat after the C. This was tried against the core. The worker drops a press of a key that Windows says is held already. Windows says so of no key that another program keeps for itself behind this one, so the press of the key that went down last, and was not let go since, is dropped as well: only that one is repeated.

The core gets `interrupted` whenever events may have gone by unseen: the queue was full, a hook was installed, also the first one, the screen was locked or unlocked, the machine woke up, the hook thread stood still while Ctrl was down, an elevated window was in front and no longer is, or the screen that asks for more rights came or went. Nothing has to be put right after that, because what is held comes with the next key.

A key that the hook of another program keeps for itself before this one gets it is not seen here at all. Ctrl held together with such a key looks like Ctrl alone, and switches when it is short enough. Hooks are called in the order from the newest to the oldest, so this takes a program that installed its hook later. It was tried with a hook in front that keeps the letter K: right Ctrl and K switched 90 times out of 90, on three machines. Raw Input, the other observer here, is not told of such a key either. Nothing is done about it so far. A program that lets a press of Ctrl through and keeps its release leaves the key held for Windows as well, so the next press counts as a repeat and that one tap is lost; this follows from the code and was not tried.

**A tap** is what the core says it is: up to 0.8 seconds, no other key pressed, no click, no scrolling in between. Letting go of a letter that was down before does not count as another key: a letter still held when Ctrl is tapped does not spoil the tap. The Mac does the same, and the acceptance list has a line for it.

**Switching.** For a tap or a command the worker looks up the window in front, posts the request, and starts to watch. A new request ends the watch of the one before. Two taps in a row are two requests; nothing is merged or held back.

**Watching.** The layout is read from the thread that has the focus in the window in front, every 10 ms for up to 2 seconds. The message being accepted says nothing: in one trial 128 of 150 readings right after it still gave the old layout, and in another all 150 readings 200 ms after it gave the new one. Then:

| What is seen | What is shown |
|---|---|
| the layout asked for | that layout, at once |
| still another layout after 2 seconds | the layout that was read |
| a change after that, same window still in front | the new layout; the indicator comes up once more if it is gone |
| another window came to the front meanwhile, even if the first is back | nothing for this request; the tray shows what the new window has |

Windows tells of a new window in front a moment late. When such a notice comes after something was shown, and is about another window than the one it was shown for, the indicator goes away at once, whichever window is in front by then. The worker says so, not the interface, so the tests on Linux see it.

A timer that is meant for 10 ms needs `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`; the plain ones may take 16.

## Input sources

A slot names one source by its full id: `0409:00000409` for the US keyboard, `0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}` for Microsoft Pinyin. Hexadecimal digits are written in upper case. The core compares ids as they are written, and so does this program; one that differs only in that gets no source, and the program says how it has to be written. The layout number alone would not do: Pinyin and Wubi share one.

The id of a slot is read and written in one place here, by a function for each direction. For now it stands in the field the Mac uses, `preferredIDs`; before the first release the core gets a field of its own for Windows, because choosing a source on the Mac replaces that whole list, and then only this place changes.

The message carries only a layout number, and several input methods of a language share one. With Pinyin and Wubi both enabled the request selected whichever of them was used last, in any window, whatever their order in the list. So a source can be bound only when it is enabled and no other enabled source has its number. Otherwise the slot is not bound, the program says which sources share the number, and neither the tray nor the command line calls that layout "Microsoft Pinyin". The other slot keeps working.

The core falls back to another source of the same language when the one a slot names is not there. On Windows that would silently turn Pinyin into Wubi, so slots written here carry no fallback language, and what the core finds is compared with the id that was asked for.

An input method can be registered with a layout of its own. Pinyin is not: Windows leaves that field empty for it. It runs on the layout that bears the number of its language twice, `0x08040804`, and so does Wubi. That is measured for these two and not documented, so it is only relied on when such a layout is loaded; without one the source cannot be bound. A keyboard layout that is enabled under the same number counts as a source that shares it. A listing that ends with an error proves nothing either: a source is then neither unique nor ambiguous, and nothing is bound until a listing succeeds. The sources are listed at the start, after unlocking and waking up, for the command line, after every switch, and when another window comes to the front, because whoever adds a method mostly does it in another window. No documented notice for such a change was found. So the program also watches the key of the registry below which Windows keeps the input methods of a user (`HKCU\Software\Microsoft\CTF`), and lists them again within a quarter of a second when anything there changes, and seven times more in the sixteen seconds after that: on the cloud desktop the registry had a change before the list did. That the methods are kept there is not documented either, and the other occasions stay.

What counts is the list that Windows gives, and the registry only says when to ask for it again. A list that has come is used before any key that waits. Until it comes, a tap goes by the list from before: 0.63 to 0.98 seconds with Pinyin removed, and 1.08 to 1.67 seconds with Wubi added, 33 times each on three machines. That is not made shorter by switching the keys off when the registry changes: other things change that key too, and nothing tells a list that has caught up without a difference from one that has not.

What is loaded follows at once. When the list of the person changes, Windows unloads every layout but the first within a tenth of a second, and then loads those that are still in the list again, one after the other; Pinyin was away for up to 64 ms like that. So before it posts a request the worker asks whether the layout is loaded (`GetKeyboardLayoutList`), and when it is not, it posts nothing, says so in the log and has the sources listed again. Without that, right Ctrl at the moment Pinyin was removed took the window to the Japanese keyboard, which nobody had asked for. A tap 0 to 160 ms after the first sign of the change was tried 30 times each way, on three machines. With Wubi added 20 selected Pinyin, 9 did nothing because the layout was away, and 1 did nothing because the program had switched the key off by then. With Pinyin removed 10 still selected it, which Windows then took away, 13 did nothing because the layout was gone, and 7 because the key was off. None went to another source, and none brought Pinyin back. Two things are left. A tap that comes just while Pinyin is away and coming back does nothing, and has to be made once more. And a window that takes its time may get to the request when the layout is gone.

Pinyin that was taken out of the list and put back typed letters in every window, on three machines of three, until its own process was ended. Neither the program nor a switch was there then, so this is Windows, and nothing is done about it here. In the trials of the program that did not always bring it back, and taking it out and putting it back once more did. When one input method takes the place of another in one step, letters typed about a fifth of a second later can be lost: twice in 36 tries without this program and without a switch.

## Settings file

`%APPDATA%\WinIME\config.json`, with the version, slots, actions and rules of the Mac. The program reads the whole file every two seconds and does something only when its bytes changed. That misses no way of replacing a file, and the file has a few thousand bytes.

- No file: one is written with the two slots and the two keys. The core's own default is for the Mac and is not used.
- A file that does not parse: the settings in force stay, the program says where and why, and the file is left alone. At the start there is nothing in force, so nothing is bound.
- A binding the first version cannot carry out: that one is off, the others work, and the program says which one, its key as far as that can be made out, and why. Win opens the start menu, Alt the menu bar, Pinyin takes a tap of Shift for its Chinese and English modes, and everything else is not offered yet. This is checked here after the core has read the file, since the core reads such bindings well. So is a key whose name and code do not belong together, which the core would never carry out and which therefore takes the key from no other binding. Of two bindings that want one tap of the same key the core would carry out the first and say nothing, so the second is off, also when the first is one that is off here for what it does. When any binding wants a double tap of a key, the core waits with every tap of that key for a second one. This version does not, so that key is off altogether, and each of its bindings names the one with the double tap. A binding that is switched off is not looked at.
- Bindings the core cannot read are counted by calling `store::read` at every change. `store::reload` answers "unchanged" when such a binding is all that was added.
- A file that cannot be opened, because an editor has it, is said to be so and tried again two seconds later. One that is gone changes nothing: some editors replace a file by removing it first.
- The first version writes only the file of a first run, and only where there is none, so what it does not know in a file is safe by not being touched. That it would survive a save is tested all the same.

The file names keys by the codes of the core on both systems, and says left and right Ctrl in the same words. How long a tap may be is the core's 0.8 seconds and no setting.

## Indicator and tray

The indicator is a plain Win32 window that takes no focus and lets clicks through (`WS_EX_NOACTIVATE`, `WS_EX_TRANSPARENT`, `WS_EX_TOPMOST`, `WS_EX_TOOLWINDOW`), at a fixed place on the monitor of the window in front. It shows the name of the source when one enabled source has the layout, the number and "several input methods" when more do, and the bare number when none does. While it is to be seen it follows what is so: another layout in the same window, or another name for it, is told within a quarter of a second, and another window in front, even for a moment, or a layout that cannot be read ends it.

The tray icon follows the window in front, also when the person switches with Win and Space. There is a shell notice for a change of language, but the documentation calls the function that subscribes to it not intended for general use, so the layout is read again when the foreground changes and four times a second. The menu says what each key selects and the reason for anything that is off, opens the settings file, and quits. It does not switch: while it is open, no other window is in front. The icon is put back when the taskbar restarts, and also when the taskbar only says that it has, which it does when the scale of the screen changes. Windows keeps old tips: its settings list an icon under the first one it had, and a screen reader hears the one from when the icon came into sight before the present one. So a new icon carries the name of the program for a moment before it names the source. Whoever moves the icon out of the hidden ones while the program runs gets the source of that moment read out first, until the program starts again; the icon and the text beside the pointer are right all the while.

## Command line

`winimectl list` gives the enabled sources with their layouts, the slot of each, and why one cannot be bound. `current` reads the layout of the window in front. Both only read, use the same functions as the running program and work without it. `switch <slot>` goes through the running program and the same path as a tap, and answers with what was read in the end; without the running program it fails and says so, because a second way to switch would be a second thing to test. `status` says what each key selects, what is off, whether the hook is in place, how often it was installed, and how long the last thousand callbacks took; `times` gives each of these. When one program is running in a session, a second one says so and ends.

## When the hook stops

Windows removes a hook that answers too late, and there is "no way for the application to know". The program looks from outside. Raw Input for keyboards also reaches a program in the background; the interface thread keeps the time of the last one and nothing else about them. Four times a second it looks at both. When that time is more than 200 ms later than the last key of the hook, and for a whole second the hook has seen no key at all, the hook is installed again, the worker is interrupted, and the log says so. Three things follow:

- From the first key that the hook misses, it takes a second and a half, and two seconds at most, until it is installed again. That key counts when it comes more than 200 ms after the last one that the hook saw; before that it cannot be told from the same key seen by both, and the next key is the first that counts. The longest of 36 on the cloud desktop was 1.69 seconds. As long as nobody types nothing is found out, and nothing is lost either.
- Nothing is switched in that time, since every switch comes from the hook. Nothing is left of what it missed: what is held comes from Windows with every key, and the first whole tap switches.
- A hook that goes on seeing keys is never installed again, however far apart the two get the same key. On the cloud desktop they did so up to 32 ms apart.

Times and not counts, because the two observers do not get a key at the same moment: a program that compared counts installed the hook again twice in twenty minutes for nothing. The hook thread also asks for a new hook itself after a callback that took longer than 200 ms. Failing to install is shown in the tray, and tried again at growing intervals.

On the cloud desktop Raw Input saw the keys that the hook saw, and no trial made the program take one for lost that was not. With an elevated window in front the hook sees nothing by design, so no key up to the moment it leaves counts, also when it was there for less than the quarter of a second between two looks. Over a remote desktop it is not measured. Installing the hook again on a timer instead would hide the fault and leave gaps of its own.

The removal itself has not been seen. How late and how often a hook may be is written only for Windows 7, in a blog post of Microsoft: 300 ms, and it goes the eleventh time. On the cloud desktop, where the registry sets no limit, a build made for this let its own callback sleep at every key. With a second and a half each and no pause, Windows waited 300 ms for each of about seventy presses and releases in a row, then left the hook out for as long as its thread was busy, and called it again by itself once the callbacks were quick. With 400 ms each and time to rest after it, Windows waited 300 ms for all 120 of them and still kept the hook. So two things had to stand in for a removal. In that same build the hook was taken away without the rest of the program being told: it was installed again a second and a half after the first key that was missed, nothing had switched meanwhile, and both keys switched. And with the thread of the hook held up from outside for more than two seconds and for 12 while letters were typed, the program noticed, installed the hook again as soon as the thread ran, and both keys switched. With the whole program held up for 12 seconds nothing was there to notice it. Windows had not taken the hook away: it saw the next keys by itself, and both switched.

## What it does not do

- With an elevated window in front nothing happens: neither the keys nor the message get through. The program itself does not ask for more rights.
- After a switch away and back, Pinyin is in the mode its own settings name as the default, whatever mode it was left in: Chinese as shipped, English for people who set that. Win and Space does the same.
- Rules for apps, memory, themes, start with Windows, a settings window, double taps and chords stay out of the first version.

## How it is tested

| Part | On Linux, every push | On the cloud desktop | On a real machine |
|---|---|---|---|
| State machine of the worker | scripted times against a pretended desktop: which request went to which window, what was shown and when. Late layouts at 0, 15, 1985, 2000 and 3300 ms and never; a window that leaves and comes back; two taps in a row; a tap during a command | — | — |
| Keys to gestures | with the real core: repeats while held, also of a Ctrl key that another program keeps for itself, a release that nobody saw, Ctrl+C, a click or a step of scrolling in between, a press that is never released, a full queue, a hook thread that stands still with Ctrl down, new settings during a tap; every case counts what fired | keys sent as scan codes through the real hook, with repeated presses added, because sent keys do not repeat by themselves | both Ctrl keys, long holds, fast typing over a tap, touchpad scrolling |
| Hook | the translation of every key it knows; the watch over it: how soon, and never while it sees keys | time spent in 1000 callbacks: below 50 ms at most, 99% below 5 ms. The thread of the hook held up from outside for far longer than a hook may take: noticed and installed again; then the whole program; a tap then switches, judged by what was typed. Ctrl and C while the hook is late, C let go first and Ctrl let go first: nothing switches, and the next whole tap does. In a build of its own the callback sleeps at every key, and the hook is taken away without the program being told, with one letter, many, a tap of Ctrl and a held Ctrl as the first thing it misses | the same, without that build |
| Letter right after a tap | — | the first letter 0, 10, 30 and 80 ms after the release, in the window of the tool and four programs, judged by what was typed | the same on a real keyboard |
| Switching | one request to one window, none after a failure | every slot at least 30 times in the window of the tool and in each program, starting in the other source, each start proved by typing; without the program running, 10 tries stay in the old language | the acceptance list |
| Input sources | lists with two sources on one layout, a disabled one, one without a layout, an error halfway | both named with their ids; Wubi added and taken away while the program runs and its window stays in front; right Ctrl tapped at the moment Wubi was added, Pinyin removed, or the one put in place of the other, judged by what was typed and by the sources before and after | the sources of that machine |
| Settings | swapped keys, every refused key with its reason, a half-written file, an added binding that does not read, unknown fields at every level compared as JSON after a save | the file of a first run; the two keys exchanged; three keys that are refused | the acceptance list; an editor that replaces the file, a file that is locked |
| Indicator, tray, command line | — | after a tap, a command and Win and Space in every program, held against the text that is typed then; a window that is slow and says itself that it was asked once, or is left meanwhile; the tray after the taskbar restarts; sixteen callers that say nothing | several monitors and scales; readable at a glance |
| Leaves nothing behind | — | enabled sources, default source, current source, start with Windows and processes, before and after | the same |

The Linux tests put a pretended desktop and a clock in place of Windows and use the real core. A test counts only if it fails when the line it guards is broken.

## Open

- **Before the first release:** the field for Windows source ids in the core.
- **On a real machine first:** the time the mouse hook needs, the threshold for the watch over the hook, how scrolling and pinching on a touchpad arrive (a pinch may come as Ctrl and the wheel).

## Sources

[LowLevelKeyboardProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc) and [LowLevelMouseProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelmouseproc) (the message loop, the timeout, the silent removal), [GetMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessagew) (posted messages before input), [WM_INPUTLANGCHANGEREQUEST](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-inputlangchangerequest) (a program may refuse), [PostMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-postmessagew) (not to a program with more rights), [RAWINPUTDEVICE](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawinputdevice) (input in the background), [CreateWaitableTimerEx](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw), [RegisterShellHookWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registershellhookwindow) (not for general use). The numbers: `windows/rehearsal`, sections `same`, `each`, `cut` and `english` for what is new here. Core: `crates/cmdime-core` as of c7fe30e.
