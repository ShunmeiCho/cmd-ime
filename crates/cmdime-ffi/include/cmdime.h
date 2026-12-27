// The C interface to CmdIME's core. The Rust side is crates/cmdime-ffi/src/lib.rs.
#ifndef CMDIME_H
#define CMDIME_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Bytes the caller lends for one call. A null pointer is no bytes.
typedef struct {
    const uint8_t *data;
    size_t count;
} CmdimeBytes;

// Bytes the caller owns and gives back with cmdime_free.
typedef struct {
    uint8_t *data;
    size_t count;
} CmdimeBuffer;

typedef struct {
    int64_t key_code;
    uint64_t flags;
    // Seconds on one monotonic clock: the event's own stamp, and when it reached the caller.
    double happened_at;
    double arrived_at;
    // The one character the key types as a Unicode scalar, 0 for none.
    uint32_t typed;
    // 0 key down, 1 key up, 2 modifiers changed.
    uint8_t kind;
    bool is_repeat;
    // Posted by CmdIME itself.
    bool is_own;
} CmdimeKeyEvent;

typedef struct {
    uint64_t epoch;
    // When the trigger was pressed. A tap that waited for a second one was made before this event.
    double pressed_at;
    // The binding's place in the list given to cmdime_arbiter_set_bindings.
    uint32_t binding;
    bool has_epoch;
} CmdimeFired;

typedef struct {
    CmdimeFired fired[2];
    // When to call cmdime_arbiter_wait_over; not a number when nothing waits.
    double deadline;
    // When a trigger was pressed just now that switches, or may once its wait is over; not a number when
    // none was.
    double pressed_at;
    uint8_t fired_count;
    // 0 pass, 1 swallow, 2 swallow and post a space and the key again.
    uint8_t fate;
    // -1 no change, 0 turned off, 1 turned on.
    int8_t caps_lock;
} CmdimeVerdict;

_Static_assert(sizeof(CmdimeKeyEvent) == 40, "CmdimeKeyEvent differs from the Rust side");
_Static_assert(sizeof(CmdimeFired) == 24, "CmdimeFired differs from the Rust side");
_Static_assert(sizeof(CmdimeVerdict) == 72, "CmdimeVerdict differs from the Rust side");

// Calls a core function by name with a JSON object, and with a file's bytes for the calls that read
// one. The answer is JSON: {"ok": result}, or {"error": name, "about": value}.
CmdimeBuffer cmdime_call(CmdimeBytes name, CmdimeBytes input, CmdimeBytes file);
void cmdime_free(CmdimeBuffer buffer);

// What the library was built from: "cmdime-core-build:", a digest and ";". The bytes are there for as long as
// the program runs.
CmdimeBytes cmdime_core_build(void);

// An arbiter is named by a number. A number that was freed is refused, never read. Any thread may call;
// calls on one arbiter take turns.
uint64_t cmdime_arbiter_new(void);
void cmdime_arbiter_free(uint64_t arbiter);
// Bindings as a JSON list. False when it does not read; the old ones stay then.
bool cmdime_arbiter_set_bindings(uint64_t arbiter, CmdimeBytes bindings, bool starts_epoch);
// The epoch a trigger pressed now belongs to. What fired under another one proves nothing about the
// bindings of today.
uint64_t cmdime_arbiter_epoch(uint64_t arbiter);
// Carry out what fired first, then let the event go its way.
CmdimeVerdict cmdime_arbiter_handle(uint64_t arbiter, CmdimeKeyEvent event);
// The timer for the last verdict's deadline went off at this time. The answer has a deadline again when
// the wait goes on.
CmdimeVerdict cmdime_arbiter_wait_over(uint64_t arbiter, double now);
// Whether the next key's character matters. Read it from the event only then.
bool cmdime_arbiter_wants_text(uint64_t arbiter);
// Until when a click or a scroll would cancel something, as things stand at this time: 0 when there is nothing
// to cancel, and INFINITY when that has no end of its own.
double cmdime_arbiter_watches_pointer_until(uint64_t arbiter, double now);
// A mouse button went down, or with is_click false the user scrolled.
CmdimeVerdict cmdime_arbiter_pointer_used(uint64_t arbiter, bool is_click);
// Drops a tap that waits for a second one when it was made in a launcher panel that has closed since: seen
// last without the panel at opened_after, and last with it at closed_after.
CmdimeVerdict cmdime_arbiter_drop_waiting_tap(uint64_t arbiter, double opened_after, double closed_after);
// The settings window records a shortcut, or stopped.
void cmdime_arbiter_set_capturing(uint64_t arbiter, bool is_capturing);
// Events may have gone by unseen: the listener was stopped, the tap was off, the machine slept or the screen
// was locked.
void cmdime_arbiter_interrupted(uint64_t arbiter);
void cmdime_arbiter_seed_caps_lock(uint64_t arbiter, bool is_on);
// A trigger switch crossed into Latin (0) or into Chinese (1). Gives the number to report what is
// before the caret with.
int64_t cmdime_arbiter_arm_space(uint64_t arbiter, uint8_t direction);
// 0 Han, 1 a letter or digit, 2 something that needs no space, 3 unknown.
void cmdime_arbiter_read_before_caret(uint64_t arbiter, uint8_t before, int64_t generation);
void cmdime_arbiter_cancel_space(uint64_t arbiter);

#endif
