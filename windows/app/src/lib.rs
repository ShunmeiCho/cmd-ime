//! Selects an input source of Windows with one tap of a Ctrl key. The core decides what a key press means and reads the
//! settings; everything here that calls no Windows function is tested on any machine.

pub mod keys;
pub mod plan;
pub mod queue;
pub mod settings;
pub mod shared;
pub mod sources;
pub mod unseen;
pub mod watchdog;
#[cfg(windows)]
pub mod win;
pub mod worker;
