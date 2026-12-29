# Acceptance of the first Windows version

How this version is accepted was decided by the owner on 2026-12-28. Every line below is tried on the cloud desktop, by scripts and on three machines. On a real machine a person tries the fourteen lines of a short table by hand, on Windows 11 and with a real keyboard; no script sends a key there. That the program finds out when Windows has taken its keyboard hook away, and installs it again, is shown with stand-ins on the cloud desktop. Whether a real machine takes it away, and when, was not measured.

"Passed" says `cloud` when everything that should be seen was looked at there and was right every time, `in part` when something of it was not looked at, and `test` when a test of the program decides. A line that is empty or not right keeps the version from being accepted, and so does a line of the short table that is empty or not right. Three lines are `in part`, and it was decided that they are taken so. F6.3 and F8.6b, on 2026-12-28: what was not looked at would show a wrong name and switch nothing. F7.1, on 2026-12-29: Notepad was not in front, and that is looked at by hand, in H14. Two more features are waiting for a decision and get their lines when they are wanted.

What the program must do is taken from the decision about its scope, which stands word for word at the end.

## Before starting

- On a real machine everything is done by hand. The scripts in `windows/rehearsal` are for the cloud desktop and must not be run on a real machine. They send keys without looking for a person, some of them change the list of input sources, and after a trial that had to stop Pinyin can go on typing letters although the list is as before. That holds until there is a way to bring Pinyin back without ending its process, and until it has been agreed on. Each of these scripts stops before it does anything, also when it is loaded by itself, anywhere but on a machine that GitHub hosts.
- Note the edition and build of Windows, whether every window keeps its own input method, and the keyboard: it needs a right Ctrl key.
- The US keyboard and Microsoft Pinyin are enabled, Pinyin begins in Chinese (the default mode in its own settings, as shipped), and no other input source has the layout number of either. The settings file is the one the program writes by itself: left Ctrl for the US keyboard, right Ctrl for Pinyin.
- The program runs without elevated rights, and so does every program typed into. There is one exception on the cloud desktop: the taskbar there is elevated and takes no icon from a program that is not, so everything about the tray icon was seen with the program elevated too. By hand it is seen without.
- "Start in" means: select it, type `nihao` and a space, and go on only when the text is that of the source to start in (`nihao` and a space for the US keyboard, 你好 for Pinyin).
- A line with two taps or two commands stands for two tries. Each has its own start, proved by typing, and they were not always made in the order in which they are told.
- "Evidence" is the run whose readings were kept. What is told with "beside that" comes from a later run of the same program with changed scripts; no line rests on it. "Version" is that of the program typed into.
- Described for users, and no failures here:
  - With an elevated window in front nothing happens.
  - After a switch away and back, Pinyin is in the default mode of its own settings, whatever mode it was left in.
  - Unless every window keeps its own input method, the other windows follow when they come to the front, as they do after Win and Space.
  - A switch in the middle of a word drops the letters or leaves them, depending on the program, exactly as Win and Space does.
  - A letter held down before the tap and let go during it does not spoil the tap (F1.5).
  - In an Edge that was just opened, letters typed right after the first tap for Pinyin can come out late: on 6 of 53 machines of the cloud desktop after 3 to 16 seconds, and on one only after the input source had been changed again, and without the first letter. In VS Code and Notepad they were late three times, for 6 to 10 seconds, one of these with the program not there at all. The reason is not known, and whether it is the same in Edge without the program was not measured.
  - When Windows stops calling the keyboard hook, no key switches anything until the program has put the hook back. That takes no more than 2.5 seconds, counted from the first key that comes more than 200 ms after the last one the hook got, as long as Windows tells the program of that key within 1.75 seconds, takes the hook at the first try, and nothing holds the program up for half a second in all. On the cloud desktop it took 1.28 to 1.51 seconds, 36 times of 36. A tap within those 200 ms does nothing either, and when no key follows it, the loss is found out only when the next one comes; that key does nothing as well.
  - A tap of a Ctrl key that another program keeps for itself does nothing.
  - Ctrl pressed together with a key that another program keeps for itself does not switch. It still can when that key comes within about 25 ms of Ctrl going down or up, or was sent with the very time of the release of Ctrl, mostly does while the mouse moves, and can when the program that keeps the key takes 50 ms or longer over it.
  - A tap does nothing when Windows takes in other input meanwhile that the program is not told of. Touch and a pen may be such, and so is a click or a movement of the mouse that another program keeps, or input that another program sends with a time it made up. The tap has to be made again. With a real keyboard and mouse none of this was measured.
  - A tap that a hand begins and a program ends, or the other way round, does nothing. Programs that send other keys in the place of a combination with Ctrl leave such halves behind, and would switch without this. One that replaces only one half of a Ctrl key takes its taps away for good; `winimectl status` counts them, up to the 0.8 seconds that a tap can last, and can count one too many when the program itself stood still for more than 0.2 seconds while such a key was down. This comes from the documentation of such a program and from tests on Linux: none was installed and tried, and the cloud desktop cannot show it, because every key there is sent.
  - A program that sends Ctrl says itself when it was pressed and let go, and is believed. When those times make a tap out of a long hold, it switches. A keyboard cannot do that.
  - When a Ctrl key is let go where the program does not see it, a tap of either Ctrl key can do nothing when it comes no more than 1.1 seconds after that key last went down. Other keys do not make it longer.
  - When another program keeps a Ctrl key for itself and lets it through later in the same hold, nothing switches. Two cases cannot be told from a tap and switch once: keys were missed in between and with them every repeat, or a repeat came more than 1.1 seconds after the one before, which a long delay in the filter keys can do.

## F1. A tap of the left Ctrl key selects the US keyboard

On the lines "no switch" the text at the end tells: it is still that of Pinyin.

| No. | Program | Version | What to do | What should be seen | What was seen | Passed | Evidence | Commit |
|---|---|---|---|---|---|---|---|---|
| F1.1a | Notepad | 10.0.26100.32860 | Start in Pinyin, Chinese mode. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F1.1b | Notepad | 10.0.26100.32860 | Start in the US keyboard. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.1c | Notepad | 10.0.26100.32860 | Start in Pinyin, Chinese mode. Press left Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.1d | Notepad | 10.0.26100.32860 | Start in Pinyin, Chinese mode. Hold left Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.1e | Notepad | 10.0.26100.32860 | Start in Pinyin, Chinese mode. Hold left Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.1f | Notepad | 10.0.26100.32860 | Start in Pinyin, Chinese mode. Hold left Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.2a | Edge | 159.0.4402.55 | Start in Pinyin, Chinese mode. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F1.2b | Edge | 159.0.4402.55 | Start in the US keyboard. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.2c | Edge | 159.0.4402.55 | Start in Pinyin, Chinese mode. Press left Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.2d | Edge | 159.0.4402.55 | Start in Pinyin, Chinese mode. Hold left Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.2e | Edge | 159.0.4402.55 | Start in Pinyin, Chinese mode. Hold left Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.2f | Edge | 159.0.4402.55 | Start in Pinyin, Chinese mode. Hold left Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.3a | VS Code | 1.151.1 | Start in Pinyin, Chinese mode. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F1.3b | VS Code | 1.151.1 | Start in the US keyboard. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.3c | VS Code | 1.151.1 | Start in Pinyin, Chinese mode. Press left Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.3d | VS Code | 1.151.1 | Start in Pinyin, Chinese mode. Hold left Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.3e | VS Code | 1.151.1 | Start in Pinyin, Chinese mode. Hold left Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.3f | VS Code | 1.151.1 | Start in Pinyin, Chinese mode. Hold left Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.4a | Windows Terminal | 1.25.2612.21001 | Start in Pinyin, Chinese mode. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F1.4b | Windows Terminal | 1.25.2612.21001 | Start in the US keyboard. Tap left Ctrl once. Type `nihao` and a space. | `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.4c | Windows Terminal | 1.25.2612.21001 | Start in Pinyin, Chinese mode. Press left Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.4d | Windows Terminal | 1.25.2612.21001 | Start in Pinyin, Chinese mode. Hold left Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F1.4e | Windows Terminal | 1.25.2612.21001 | Start in Pinyin, Chinese mode. Hold left Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.4f | Windows Terminal | 1.25.2612.21001 | Start in Pinyin, Chinese mode. Hold left Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F1.5 | Notepad | 10.0.26100.32860 | Start in Pinyin, Chinese mode. Hold down J, tap left Ctrl while it is held, let go of J before letting go of Ctrl. Type `nihao` and a space. | it switches: the text ends in `nihao` and a space. The Mac version does the same | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |

## F2. A tap of the right Ctrl key selects Microsoft Pinyin

On the lines "no switch" the text at the end tells: it is still that of the US keyboard.

| No. | Program | Version | What to do | What should be seen | What was seen | Passed | Evidence | Commit |
|---|---|---|---|---|---|---|---|---|
| F2.1a | Notepad | 10.0.26100.32860 | Start in the US keyboard. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F2.1b | Notepad | 10.0.26100.32860 | Start in Pinyin, Chinese mode. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.1c | Notepad | 10.0.26100.32860 | Start in the US keyboard. Press right Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.1d | Notepad | 10.0.26100.32860 | Start in the US keyboard. Hold right Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.1e | Notepad | 10.0.26100.32860 | Start in the US keyboard. Hold right Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.1f | Notepad | 10.0.26100.32860 | Start in the US keyboard. Hold right Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.2a | Edge | 159.0.4402.55 | Start in the US keyboard. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F2.2b | Edge | 159.0.4402.55 | Start in Pinyin, Chinese mode. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.2c | Edge | 159.0.4402.55 | Start in the US keyboard. Press right Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.2d | Edge | 159.0.4402.55 | Start in the US keyboard. Hold right Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.2e | Edge | 159.0.4402.55 | Start in the US keyboard. Hold right Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.2f | Edge | 159.0.4402.55 | Start in the US keyboard. Hold right Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.3a | VS Code | 1.151.1 | Start in the US keyboard. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F2.3b | VS Code | 1.151.1 | Start in Pinyin, Chinese mode. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.3c | VS Code | 1.151.1 | Start in the US keyboard. Press right Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.3d | VS Code | 1.151.1 | Start in the US keyboard. Hold right Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.3e | VS Code | 1.151.1 | Start in the US keyboard. Hold right Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.3f | VS Code | 1.151.1 | Start in the US keyboard. Hold right Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.4a | Windows Terminal | 1.25.2612.21001 | Start in the US keyboard. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 120 of 120 | cloud | 52241487039 | `a1cea13` |
| F2.4b | Windows Terminal | 1.25.2612.21001 | Start in Pinyin, Chinese mode. Tap right Ctrl once. Type `nihao` and a space. | 你好 | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.4c | Windows Terminal | 1.25.2612.21001 | Start in the US keyboard. Press right Ctrl and C together, with nothing selected. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.4d | Windows Terminal | 1.25.2612.21001 | Start in the US keyboard. Hold right Ctrl, click into the text, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 18 of 18 | cloud | 52241487039 | `a1cea13` |
| F2.4e | Windows Terminal | 1.25.2612.21001 | Start in the US keyboard. Hold right Ctrl, turn the wheel one step, let go. Type `nihao` and a space at the end. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F2.4f | Windows Terminal | 1.25.2612.21001 | Start in the US keyboard. Hold right Ctrl for three seconds, let go. Type `nihao` and a space. | no switch: `nihao` and a space | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |

## F4. Other windows are left alone

Between the two looks at the window behind, only the program switches: the measuring tool neither prepares nor restores anything.

| No. | Program | Version | What to do | What should be seen | What was seen | Passed | Evidence | Commit |
|---|---|---|---|---|---|---|---|---|
| F4.1 | Notepad in front, a window of the measuring tool behind | 10.0.26100.32860 | Put the window behind into Pinyin and press Shift; type `nihao` and a space there, which gives `nihao` and a space. Bring Notepad to the front and tap left Ctrl and right Ctrl in turn, ten times each, once so that Pinyin is the last and once so that the US keyboard is. Bring the window behind to the front, tap nothing, and type `nihao` and a space. | `nihao` and a space in the window that was behind; with Pinyin the last it has Pinyin, and its English mode is as it was | as it should be, 3 of 3, with Pinyin the last: it has Pinyin and types `nihao` and a space. With the US keyboard the last it types the same, three times too, but it has the US keyboard then, as Windows gives every window the last one, so these three say nothing about the English mode | cloud | 52241487039 | `a1cea13` |

## F6. Settings file

No program in particular. Where text was needed, it was typed into a window of the measuring tool.

| No. | Program | Version | What to do | What should be seen | What was seen | Passed | Evidence | Commit |
|---|---|---|---|---|---|---|---|---|
| F6.1 | A window of the measuring tool | — | Exchange the two keys in the settings file and save it. Start in Pinyin, tap right Ctrl, type `nihao` and a space. Start in the US keyboard, tap left Ctrl, type it again. | `nihao` and a space, then 你好 | as it should be, 3 of 3, in this order. This line named Notepad before; it was not tried there, and the decision about the scope names no program for it. Beside that: in Notepad, left Ctrl first, 3 of 3 in run 52352415763 | cloud | 52241487039 | `a1cea13` |
| F6.2 | — | — | Write right Shift as the key of one slot and save the file. Then the same with the left Win key, and with Ctrl and Space together. | each time an error that names the binding, the key and the reason; the other slot still switches | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F6.3 | — | — | On a machine where a second input method has the layout number of Pinyin, also when it was added while the program runs: open the menu of the tray icon, run `winimectl list` and `winimectl current`, tap right Ctrl. | it says that the layout is ambiguous and which sources share it; the slot is not bound and the tap does nothing; nowhere is another source called Microsoft Pinyin | the program says that the layout is ambiguous and names both sources, the tap does nothing, and `winimectl current` says several input methods, 3 of 3, with the second one added while the program runs. The tests of the program show the text of `winimectl list` and the case that both are there from the beginning. Not looked at: the menu of the tray icon | in part | 52241487039 | `a1cea13` |
| F6.4 | — | — | Add a field the program does not know at the top, in a slot, in a trigger, in an action and in a source. Let the program read the file and write it. | every one of these fields is still there with its value. The first version writes the file only where there is none, so the evidence is the test that reads and writes it | the test passes; it runs with every build | test | 52241487039 | `a1cea13` |

## F7. Command line

On F7.2 and F7.3 Notepad is in front the whole time. The window of the command never is.

| No. | Program | Version | What to do | What should be seen | What was seen | Passed | Evidence | Commit |
|---|---|---|---|---|---|---|---|---|
| F7.1 | A window of the measuring tool | — | Run `winimectl list`. | the US keyboard and Microsoft Pinyin with their layouts and slots | as it should be, 3 of 3. Not looked at: the same with Notepad in front, which the decision about the scope asks for; H14 looks at it by hand. Beside that: with Notepad in front, 3 of 3 in run 52352415763 | in part | 52241487039 | `a1cea13` |
| F7.2 | Notepad | 10.0.26100.32860 | Start in the US keyboard. Run `winimectl switch chinese`, type `nihao` and a space. Run `winimectl switch english`, type it again. | 你好, then `nihao` and a space; the indicator and the tray icon do the same as after a tap | the text 6 of 6, the indicator 6 of 6, the tray icon 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F7.3 | Notepad | 10.0.26100.32860 | Start in each of the two in turn and run `winimectl current`. Select one with Win and Space and run it again. | each time the source that the text shows, also after Win and Space | as it should be, 12 of 12 | cloud | 52241487039 | `a1cea13` |

## F8. Indicator and tray icon

The place on the screen is fixed. After every tap and every `winimectl switch`, in all four programs:

- Nothing is shown before the window in front has the layout that was asked for. The program looks every 10 ms, for at most 2 seconds, and shows it as soon as it is there.
- After 2 seconds without it, the layout that was read is shown, and a later change is followed.
- When another window comes to the front before that, nothing is shown for this tap, also when the first window comes back.

| No. | Program | Version | What to do | What should be seen | What was seen | Passed | Evidence | Commit |
|---|---|---|---|---|---|---|---|---|
| F8.1a | Notepad | 10.0.26100.32860 | Start in Pinyin. Tap left Ctrl, look, type `nihao` and a space. Tap right Ctrl, look, type it again. | after each tap, as soon as the window has it and not before, the indicator and the tray icon name the source that the text then shows | the indicator 6 of 6, the tray icon 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.1b | Notepad | 10.0.26100.32860 | Select the other source with Win and Space. | the tray icon names it | as it should be, 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.2a | Edge | 159.0.4402.55 | Start in Pinyin. Tap left Ctrl, look, type `nihao` and a space. Tap right Ctrl, look, type it again. | after each tap, as soon as the window has it and not before, the indicator and the tray icon name the source that the text then shows | the indicator 6 of 6, the tray icon 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.2b | Edge | 159.0.4402.55 | Select the other source with Win and Space. | the tray icon names it | as it should be, 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.3a | VS Code | 1.151.1 | Start in Pinyin. Tap left Ctrl, look, type `nihao` and a space. Tap right Ctrl, look, type it again. | after each tap, as soon as the window has it and not before, the indicator and the tray icon name the source that the text then shows | the indicator 6 of 6, the tray icon 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.3b | VS Code | 1.151.1 | Select the other source with Win and Space. | the tray icon names it | as it should be, 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.4a | Windows Terminal | 1.25.2612.21001 | Start in Pinyin. Tap left Ctrl, look, type `nihao` and a space. Tap right Ctrl, look, type it again. | after each tap, as soon as the window has it and not before, the indicator and the tray icon name the source that the text then shows | the indicator 6 of 6, the tray icon 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.4b | Windows Terminal | 1.25.2612.21001 | Select the other source with Win and Space. | the tray icon names it | as it should be, 6 of 6 | cloud | 52241487039 | `a1cea13` |
| F8.5 | A window that is slow to change its layout | — | Tap the key of the other slot while the window answers after 1 second, after 3 seconds, and never. | after 1 second: nothing until then, then the new source. After 3 seconds: nothing until 2 seconds, then the old one, then the new one. Never: nothing until 2 seconds, then the old one | as it should be, 9 of 9 | cloud | 52241487039 | `a1cea13` |
| F8.6a | A window that is slow to change its layout, and one of the measuring tool | — | Tap the key of the other slot and bring the window of the tool to the front before the first one has changed. | no indicator for that tap; the tray icon names what the window of the tool has | no indicator, 3 of 3; the tray icon 3 of 3. This line named Notepad before; the window that came to the front was the one of the tool, which is none of the four programs. Beside that: with Notepad, no indicator and the right icon, 3 of 3 in run 52352415763 | cloud | 52241487039 | `a1cea13` |
| F8.6b | A window that is slow to change its layout, and one of the measuring tool | — | The same, and go back to the first window before it has changed. | no indicator for that tap; the tray icon names what the first window has, also when it changes | no indicator, 3 of 3. Not looked at: the tray icon. H9 looks at an icon that follows Win and Space, which is near it and does not stand for it | in part | 52241487039 | `a1cea13` |

When the indicator comes was held against the window only in F8.5, F8.6a and F8.6b. In the four programs it was looked at for what it says, not for when.

## By hand on a real machine

The build is the artifact `winime` of run 52272525734, commit `5e123a5`; its `winime.exe` has the SHA-256 `2e453fe33d2589c3a95c23ed66e0ee4fe8d3d853cd9caeed3e126563de11aefc`, and the source of the program is the same as in `a1cea13`. Nothing here has been seen yet.

| No. | Where | What to do | What should be seen | What was seen | Passed |
|---|---|---|---|---|---|
| H1 | Notepad | Tap left Ctrl, type; tap right Ctrl, type. | `nihao` and a space, then 你好; the indicator and the tray icon name the same source each time | | |
| H2 | Edge | The same. | The same | | |
| H3 | VS Code | The same. | The same | | |
| H4 | Windows Terminal | The same. | The same | | |
| H5 | Notepad | Tap right Ctrl twice, type. | 你好 | | |
| H6 | Notepad | Tap right Ctrl and type at once, five times. | 你好 five times, no letter lost | | |
| H7 | Notepad | From Pinyin: left Ctrl and C, left Ctrl and V, type. | it copies and pastes, and nothing switches: 你好 | | |
| H8 | Notepad | From Pinyin: hold left Ctrl for three seconds; hold it and click; hold it and turn the wheel; type. | nothing switches: 你好 | | |
| H9 | Notepad | Win and Space a few times. | the tray icon follows | | |
| H10 | Notepad | Lock the screen, unlock it, then as H1. | as H1 | | |
| H11 | Task Manager in front, then Notepad | Tap both keys in front of Task Manager, go back to Notepad, then as H1. | nothing in Task Manager, which is a limit; then as H1 | | |
| H12 | Notepad | From the US keyboard: keep the mouse moving, tap right Ctrl, type, five times. | 你好 five times | | |
| H13 | Edge, opened anew each time | From the US keyboard: tap right Ctrl and type at once in a page, three times. | 你好 at once, no letter lost, three times | | |
| H14 | Notepad in front, a terminal beside it | In the folder of the program, in the terminal, run `Start-Sleep 5; .\winimectl.exe list` and click into Notepad before the five seconds are over. | one line for the US keyboard that begins with `0x04090409` and ends in `slot english`, one for Microsoft Pinyin that begins with `0x08040804` and ends in `slot chinese`; no other line has a slot | | |

## Shown elsewhere

| What | Where |
|---|---|
| Every slot at least 30 times in the window of the measuring tool and in the four programs, all of them right, with the longest run of failures | the archive of that run |
| Time spent in the keyboard hook over 1000 keys, and what happens after the hook is gone, with stand-ins | the log of that run |
| Enabled sources, default source, current source, start with Windows and processes, before and after | the two snapshots |
| Unknown fields in the settings file | the tests of the program |

## Measured on the cloud desktop

By scripts, with keys and a mouse that are sent, on Windows Server 2025, on three machines, with the program of commit `a1cea13`: run 52241487039 for everything in ten rounds, run 52241490545 for the kept key and for the exchange in one step. The source of the program has not changed since. The table has these two; the first is the one that the lines above name. Two runs in every program did not pass and are not made up for by it:

- Run 52230304689, the same commit, two rounds on one machine, first attempt: 256 of 257 right. In an Edge that was just opened nothing came out for 15 seconds after the first tap for Pinyin, the limit told of above. The second attempt of that run, with nothing changed, had 257 of 257.
- Run 52193927516, commit `4c1e006`, ten rounds on three machines: one try of 2259 was not made, in Edge on the second machine, because the title of the window did not name the test page at that moment. No key was sent then, and what the title was is not known, because the script does not keep it. The other 2258 were right. Run 52203945894 of the same commit had 2259 of 2259.

How many of the taps at the moment of a change went which way depends on that moment and not on the program alone; what counts is that none did anything else.

| What | Limit | Measured |
|---|---|---|
| Every try of the program in its ten rounds, judged by what was typed | all of them | 2259 of 2259; without the program 60 of 60 stayed in the old language |
| The time a callback takes, a thousand of them on each machine | 50 ms, and 5 ms for 99% | 394, 246 and 287 us at most; 99, 64 and 65 us for 99% |
| Another program keeps a letter pressed with right Ctrl, the mouse still | none switches | none of 90 |
| A tap of right Ctrl held for 40 to 500 ms, another hook in front | each switches | 90 of 90 with the mouse still, 90 of 90 with the mouse moving; 15 of 15 held for 600 ms with Ctrl repeated |
| Another program keeps a letter pressed with right Ctrl while the mouse moves | none; a limit described above | 87 of 90 switched |
| The hook is gone: from the first key it misses until it is installed again | 2 s | 1.28 to 1.51 s in 36 tries; nothing switched meanwhile, and the first whole tap afterwards did |
| The input sources change: from the first change in the registry until the program has the new list | none | Wubi added beside Pinyin: 1.13 to 1.62 s; Pinyin removed: 0.70 to 0.97 s; 33 times each |
| How long Windows has a layout unloaded that is still wanted | none | 31 to 64 ms, beginning 47 to 112 ms after that first change; 108 exchanges of Pinyin for Wubi in one step |
| A tap of right Ctrl, planned for 0, 30, 60, 90, 120 and 150 ms after that first change and in fact 0.2 to 162 ms after it, Wubi added; 30 tries | it selects Pinyin or does nothing | 15 times Pinyin; 10 times nothing, because Windows had the layout unloaded for a moment; 5 times nothing, because the key was off already |
| The same, planned alike and in fact 0.2 to 158 ms after it, Pinyin removed; 30 tries | it selects Pinyin while that is still there, or does nothing; Pinyin does not come back | 13 times Pinyin, before Windows took it away; 13 times nothing, because its layout was unloaded; 4 times nothing, because the key was off already |
| The same, planned for 0, 60, 90, 120, 150 and 200 ms and in fact 0 to 222 ms after it, Wubi in the place of Pinyin in one step; 36 tries, twelve on each machine | as with Pinyin removed | 22 times Pinyin; 5 times nothing, because the layout was unloaded; 9 times nothing, because the key was off already; none that cannot be told; the program had the new list after 1.13 to 1.67 s |

Before that, with earlier versions and one machine each; not in place of the three. The rules for a kept Ctrl key and for the lost hook are in all of these, but what they are for was not made to happen here:

| What | Run and commit | Came to |
|---|---|---|
| The program in every window, two rounds | 52001023838, `c37a95c` | 257 of 257 right; without the program 6 of 6 stayed; the hook was installed again 1.28 to 1.61 s after the first missed key, 4 times; everything was as before at the end |
| Exchanged in one step, letters 80 ms after the release | 52001052134, `c37a95c` | **failed**: 9 of 15 tries can be told, and none of these went wrong; in 6, all planned for 150 or 200 ms, only the space was left |
| Exchanged in one step, letters 10 ms after the release of a tap planned for 150 or 200 ms, and 80 ms after the others | 52002912621, `da76b49` | 12 of 12 can be told: 6 times Pinyin, 4 times nothing because the key was off already, 2 times nothing because the layout was unloaded |
| The same | 52004377036, `c9171b8` | 12 of 12 can be told: 9 times Pinyin, once nothing because the key was off already, 2 times nothing because the layout was unloaded |

The two that passed ran on machines that loaded the layouts again more slowly than the one that failed, so they did not show that the shorter time keeps the letters on every machine. In the run on three machines none was lost in 36 tries, but none of these machines was as quick as the one that failed: with the program running the medians of their twelve exchanges were 95, 111 and 112 ms from the first change until the layout was back, and there it was about 63. One that quick was among the three of run 52193937963, commit `4c1e006`: about 63 ms too, and 127 and 128 on the other two. There too none was lost in 36 tries. That is one quick machine and twelve tries, no more.

How the exchange in one step is tried: on each machine until twelve tries can be told, two for each of the six planned moments, and fifteen tries at most. Every start is proved by typing. A try whose letters are not all there is listed by itself: it is no success, and by itself no proof of a wrong switch. One that went wrong is not made up for by another. A machine with fewer than twelve, or whose input sources were not put back, fails.

How a trial stops: but for the last try of part `restore`, told of below, the list of input sources is changed in one place of the scripts only, and there is one way back from it. However the try ended, also when somebody stopped the script, the list is put back and compared, and where it is as before Pinyin has to type Chinese. Stopped in the middle of that, all of it is done again from its beginning. In the trial of the program the program is asked only after it, so that no answer, a wrong one and none at all cannot be in the way; when it does not say that right Ctrl selects Microsoft Pinyin again, that is a failure as well. When any of that fails, no later try changes the list or presses a key, and the run fails. The functions that press the keys and those that change the list look at that themselves, whoever calls them, and what somebody stops after that is not done again. What is left is to put back: the list is compared again and, where it is seen not to be as before, put back again, without a key; then the source and the mode from the beginning. That is the only step in which a key still goes out. When every try had put the list back and it is not as before all the same when all is over, something else changed it, and that is a failure too. Where reading or comparing it ends in an error then, that is a failure as well, and nothing is written. Not every reading that goes wrong ends in one. When the languages cannot be listed, when a key or a value of the registry cannot be read and is taken for one that is not there, or when Windows does not say which layout a new window begins with, the list only looks like another one. It is then put back once more, as it was at the beginning, and the run fails all the same. After an earlier failure the line about this last look says `the same as before` also when the list was written; only the five seconds and more that it took longer show it. To find out the mode that last step types, and when Pinyin does not type what it typed at the start it presses Shift, twice at most. A try that was not measured ends the changes of the list too; in the trial of the program, what has nothing to do with the list is still tried after it, and the run fails all the same.

That was seen in run 52279248730, commit `f5e2f17`, on twelve machines where Pinyin was taken out of the list and nothing took its place, nine without the program and three with it. Windows then leaves Pinyin typing letters now and then, as the design text says, and it did so on ten of the twelve, seven without the program and three with it. Each of the ten stopped at that try and failed. The list was as before on all of them; Pinyin still typed letters when they ended, because the script no longer ends its process to look for the reason.

The exchange in one step was tried twice more with that commit, on three machines each, both started before either had ended. Run 52279245048 had 36 of 36 right. In run 52279248730 the second machine **failed**: in one try of 36 the script sent the first letter 40 ms after the release instead of 10. Pinyin typed Chinese in that try, the program asked for the layout once and showed the right name, but it was not the try that was planned, so it does not count as right, and it was not made again. The other 35 were right.

The scripts were changed once more after that, in `ebbb02f` and `414fb7b`; the program was not. With them:

- Run 52296054691, two rounds in every program on one machine: 257 of 257 right, 6 of 6 stayed as they were without the program, and after each of the seven changes of the list Pinyin typed Chinese again.
- Run 52296074089, the exchange in one step on one machine: 12 of 12 right.
- Run 52302223354, on three machines: none of 90 switched for a kept letter with the mouse still, 195 of 195 taps switched, and 36 of 36 exchanges were right.
- Run 52302227265, the twelve machines where Pinyin is taken out of the list once more: all twelve stopped and **failed** for the same reason as above, nine without the program and three with it, at the first to the sixth change. The list was as before on each of them, and nothing was changed or tried after the stop. The three machines with the exchange in one step had 36 of 36 right.

After these runs the scripts were changed again, in `aaef835`, `e03207a` and `47c50bd`; the program was not. Before that each of the two scripts had a way of its own to put the list back, and what is told above about one way holds since then. What the lines F6.1, F7.1, F8.6a and F8.6b name is tried with Notepad since then too. With them:

- Run 52345558250, two rounds in every program on one machine: 257 of 257 right, 6 of 6 stayed as they were without the program, and after each of the seven changes of the list Pinyin typed Chinese again.
- Run 52345602385, the exchange in one step on one machine: 12 of 12 right.
- Run 52352415763, ten rounds in every program on three machines: 2259 of 2259 right, 60 of 60 stayed as they were without the program. In 69 tries the list was changed. After each of them it was as before, Pinyin typed Chinese, and the program named it again. In 5 of the 69 Pinyin typed letters at first, twice until its process was ended and three times until it was taken out and put back once more. The tray icon named Pinyin when the slow window came back from behind Notepad, 3 of 3, and while Pinyin and Wubi shared a layout `winimectl list` called both of them ambiguous, 3 of 3.
- Run 52352460900, on three machines: none of 90 switched for a kept letter with the mouse still, 195 of 195 taps switched, and 36 of 36 exchanges were right.
- Run 52352437581, the twelve machines where Pinyin is taken out of the list, and three with the exchange in one step: nine of the twelve stopped and **failed** for the same reason as above, six without the program and three with it, at the first to the fourth change. The list was as before on each of them, and nothing was changed or tried after the stop. The other three, without the program, came through their twelve tries. The exchange had 36 of 36 right.

After these runs the scripts were changed again, in `74b24c8`, `eb92ddc` and `9cfab01`; the program was not. What is told above about the functions that look for themselves, about a list that cannot be read or compared at the end, and about how long `winimectl` is waited for holds since then. With them:

- Run 52378869224, two rounds in every program on one machine: 257 of 257 right, 6 of 6 stayed as they were without the program, and after each of the seven changes of the list Pinyin typed Chinese again.
- Run 52378911972, the exchange in one step on one machine: 12 of 12 right.
- Run 52385655433, ten rounds in every program on three machines: 2259 of 2259 right, 60 of 60 stayed as they were without the program. In 69 tries the list was changed. After each of them it was as before, Pinyin typed Chinese, and the program named it again. In 7 of the 69 Pinyin typed letters at first, five times until its process was ended and twice until it was taken out and put back once more. When the slow window was left and came back, Notepad was seen in front in between, 6 of 6.
- Run 52385699787, on three machines: none of 90 switched for a kept letter with the mouse still, 195 of 195 taps switched, and 36 of 36 exchanges were right.
- Run 52385677766, the twelve machines where Pinyin is taken out of the list, and three with the exchange in one step: nine of the twelve stopped and **failed** for the same reason as above, six without the program and three with it, at the first to the ninth change. The list was as before on each of them, and nothing was changed or tried after the stop. The step at the very end still pressed its keys on all nine. The other three, without the program, came through their twelve tries. The exchange had 36 of 36 right; one more try lost letters and was made again.

That Pinyin types letters although the list is as before is the only failure of the putting back that came up on Windows. The others were played on Linux only, with stand-ins for Windows: a list that does not come back, a program that gives no answer or an error when it is asked, a second removal of Pinyin that breaks off, a first change of the list that is not measured, and a list that cannot be read or compared at the end; and each step of the putting back that breaks by itself, that somebody stops, and that somebody stops again when it is done once more. Somebody who stops the script after the failure, while it is only looked at, or while the row about the putting back is written, was played too: the list was not changed again, no key went out but those at the very end, and the row was there.

`winimectl` is waited for no longer than 20 seconds. Then it is ended, and that counts as no answer. What it said is read without a limit; it starts no other program that could keep that open. Within a try it is asked while the list is another one; without an answer the try was not measured, and the list is put back as always. After the putting back it is asked only when Pinyin has typed Chinese, again and again, a hundred times at most and for no longer than 40 seconds and what the last question takes; when it has not named Pinyin until then, the putting back has failed. That too was played on Linux only.

These ways round it are known, and they are not closed:

- Somebody stops the script once more while all of it is done again, or stops it while the list is put back at the very end, or its process is ended by force. Then the list may stay changed. When it is stopped while the list is put back at the very end, the source from the beginning may not be selected again either. With the stand-ins a second stop did not break it off, in any of its steps; ended by force, nothing more was done, and when that came in the step that puts the list back, the list was not put back. A machine of the cloud desktop is thrown away afterwards, and on a real one the scripts do not load.
- The step that puts the list back breaks itself, or the list is another one afterwards. Then no key goes out and nothing more is tried. At the end it is compared once more, and put back once more where it is not as before.
- The last try of part `restore` of `modes.ps1` adds Wubi and does not take it away again. It runs on the cloud desktop only, and nothing comes after it.
- Somebody writes another function that changes the list by itself. The scripts do not refuse that. A check that is not part of this repository knows which functions may, and fails.
- What is asked of Windows about the list, or told to it, does not end. Nothing in the scripts waits for that with a limit. The cloud desktop ends the run then, and the list may stay changed.

## The decision about the scope, word for word

| 号 | 功能 | 在哪些宿主上验 | 应当看到什么 |
|---|---|---|---|
| F1 | 单击左 Ctrl，切到美式键盘 | 四个宿主；从微软拼音（中文模式）切过来、已经在美式键盘上再按，各一遍 | 打 nihao 加空格，得到 nihao 加空格。Ctrl 加别的键（例如 Ctrl+C）不触发；按住 Ctrl 点鼠标、滚滚轮不触发；按住很久再松开不触发 |
| F2 | 单击右 Ctrl，切到微软拼音 | 四个宿主；从美式键盘切过来、已经在拼音（中文模式）上再按，各一遍 | 打 nihao 加空格，得到「你好」。不触发的几种同 F1 |
| F4 | 别的窗口不受影响 | 后面放一个停在拼音英文模式的工具测试窗口，前台用记事本来回切 10 次 | 后面那个窗口回到前台，打出来仍是英文。观察期间只许产品自己切，不混进测量工具的准备和收尾 |
| F6 | 配置文件 | 不分宿主 | 对调两个触发键以后，按新的键生效；写了不认的触发键，报错并说原因；同一个布局号下启用了不止一个输入源时，明说有歧义，不让绑定，也不把别的显示成「微软拼音」；不认识的字段读入再写出不丢（P5） |
| F7 | 命令行：列出输入源、切到一个槽、看现在是哪个 | 记事本在前台时各跑一遍 | 切换和单击走同一套做法；「现在是哪个」报的是读到的实际布局 |
| F8 | 指示：切完在屏幕上显示现在是哪个输入源，托盘图标跟着变 | 四个宿主 | 显示的是读到的实际布局，不是想切到的。等前台窗口的布局变成目标再显示：每 10 毫秒看一次，上限 2 秒；到上限还没变，显示读到的那个；以后才变过来，跟着改。等的时候前台窗口换了，就不显示。位置先固定，不跟光标走 |

「四个宿主」指记事本、Edge、VS Code、Windows Terminal。
