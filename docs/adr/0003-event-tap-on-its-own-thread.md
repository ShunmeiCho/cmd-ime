---
status: accepted
---

# Keys are handled on a thread of their own, and a letter waits at most briefly for the switch before it

The event tap used to sit on the main run loop. Whatever held the main thread, a window that lays itself out or an Accessibility call into an app that hangs, held every key typed in the meantime, in every app. The tap now has a thread and a run loop of its own (`TapLoop`). There the core's arbiter decides what a key means and the listener returns at once. Reading and selecting input sources stays on the main thread, because the system's input source calls belong there.

## A letter right after a trigger

On the main run loop the order came for free: the switch was queued before the letter was looked at. With two threads a letter could pass the switch and land in the old source. So before a key press is let through, the listener waits until the main thread has selected what was asked for so far:

- 15 ms at most while the main thread has not got to the switch, which means it is busy with something else;
- 50 ms at most in all once it is selecting, which is short of what anyone notices and longer than a selection takes;
- once for each switch: the first key after it waits, the ones behind it do not wait again.

When the main thread is held up for longer, the letter goes to the app in the source that is still selected, and the switch follows as soon as the main thread is free. Before, all typing stood still instead. Losing the order for one key in a stall is the smaller harm, and the old way lost it too once the system had turned the slow tap off.

The end of the wait is rung by a strict timer. The plain timeout of a wait is put off by the system in a process it takes for a background one: in measurements on a virtual machine it came more than 100 ms late, which is most of what the thread was to win.

Some input methods need a Kana key before they are selected. The key is posted within the wait; the delay after it is not waited for, as before.

## Clicks and scrolling

A click cancels a tap in progress and an automatic space, so clicks have to be seen, but only while there is something to cancel. A second tap that only listens is made together with the first and stays off until then. The two taps are two ports on one run loop. When both have events waiting, which one comes first is not promised, so a click made a moment before a key can be seen after it. The arbiter goes by the times on the key events, and a click has never decided anything but a cancellation.

## What else follows from the thread

- The arbiter is used under a lock, held until the switches of a verdict are on their way. New settings and a recording in the shortcut field therefore come before or after a key, never in the middle of one. Keys are posted after the lock is released.
- `InputSourceSwitcher` outlives the listener and is the one path for every switch: triggers, App Memory and the Switch button. What the two threads share is in one class, `SwitchQueue`.
- Times come from the events themselves. macOS documents the stamp in nanoseconds, and on Apple silicon it has also been seen in ticks of the machine's clock, so both readings are tried and the one that fits the time of arrival is used. When neither does, the time of arrival is.

## Rejected

- Staying on the main run loop and keeping it free: the app's own work can be kept short, calls into other apps cannot.
- A thread without a wait: in the normal case, with nothing held up, letters would now and then overtake the switch, which never happened before.
- Waiting for the switch however long it takes: a held-up main thread would hold typing again.
- Swallowing the letter and posting it again after the switch: a posted key is not the user's any more. It passes other programs' taps a second time, comes after keys typed since, and does not reach a password field.
- One tap for keys and clicks: which events a tap gets is fixed when it is made, so every click and every step of scrolling would pass through this app all day.
- Making the second tap only when it is needed: it can be refused at that moment, and it is needed between two taps of a key.
