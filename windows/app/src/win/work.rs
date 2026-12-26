//! The thread of the worker: takes what the hook and the others left for it, and carries out what the worker says.

use std::sync::mpsc::Receiver;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentThread, INFINITE, SetThreadPriority,
    SetWaitableTimer, THREAD_PRIORITY_HIGHEST, TIMER_ALL_ACCESS, WaitForMultipleObjects,
};

use super::desktop::Screen;
use super::interface::{News, ToInterface};
use super::{Wake, files, hook, pipe, seconds};
use crate::queue::Next;
use crate::worker::{Input, Output, Worker};

pub fn start(inputs: Receiver<Input>, wake: Wake, to_interface: ToInterface) -> windows::core::Result<()> {
    // The usual timers may come 16 ms late. SAFETY: a timer without a name and without a security descriptor.
    let timer =
        unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) }?;
    let timer = Wake(timer);
    std::thread::spawn(move || run(&inputs, wake, timer, &to_interface));
    Ok(())
}

fn run(inputs: &Receiver<Input>, wake: Wake, timer: Wake, to_interface: &ToInterface) {
    // A letter typed right after a tap must not get to the program in front before the request does.
    // SAFETY: changes only this thread.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut worker = Worker::default();
    let mut out = Vec::new();
    loop {
        // First what the others have found out: a list of the sources that waits here is newer than the one in force.
        while let Ok(input) = inputs.try_recv() {
            worker.handle(seconds(), input, &Screen, &mut out);
        }
        while let Some(next) = hook::QUEUE.take() {
            let input = match next {
                Next::Seen(seen, happened_at) => Input::Seen { seen, happened_at: happened_at as f64 / 1e6 },
                Next::Missed => Input::Missed,
            };
            worker.handle(seconds(), input, &Screen, &mut out);
        }
        worker.tick(seconds(), &Screen, &mut out);
        out.drain(..).for_each(|output| carry_out(output, to_interface));
        // Whatever came meanwhile has woken it again.
        wait(wake.0, timer.0, worker.next_tick());
    }
}

fn carry_out(output: Output, to_interface: &ToInterface) {
    match output {
        Output::Show { window, layout } => to_interface.send(News::Show { window, layout }),
        Output::Hide => to_interface.send(News::Hide),
        Output::Plan(plan) => to_interface.send(News::Plan(plan)),
        Output::ListSources => to_interface.send(News::ListSources),
        Output::Answer { caller, is_done, text } => pipe::answer(caller, is_done, text),
        Output::Log(line) => files::log(&line),
    }
}

/// Until somebody wakes the worker, or until the time it asked for.
fn wait(wake: HANDLE, timer: HANDLE, until: Option<f64>) {
    let handles = [wake, timer];
    let count = if let Some(until) = until {
        // In steps of 100 ns, and below zero because it counts from now.
        let steps = -((until - seconds()).max(0.0) * 1e7) as i64;
        // SAFETY: the timer is open and steps is valid during the call.
        let is_set = unsafe { SetWaitableTimer(timer, &steps.min(-1), 0, None, None, false) };
        if is_set.is_ok() { 2 } else { 1 }
    } else {
        1
    };
    // SAFETY: both handles stay open.
    unsafe { WaitForMultipleObjects(&handles[..count], false, INFINITE) };
}
