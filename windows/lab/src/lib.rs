//! Pure logic of the measuring tool, and the Windows layer that feeds it.

pub mod batch;
pub mod calibration;
pub mod care;
pub mod cli;
pub mod clock;
pub mod engine;
pub mod files;
pub mod ingest;
pub mod judge;
pub mod model;
pub mod protocol;
pub mod report;
pub mod stats;

#[cfg(windows)]
pub mod win;
