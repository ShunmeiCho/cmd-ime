//! The settings file, read and written by the core. Whose input sources a slot names is said here and nowhere else.

use cmdime_core::model::{Config, Platform};
use cmdime_core::store;

/// The settings a file holds, and how many of its bindings do not read; the reason when it does not read at all.
pub fn read(file: &[u8]) -> Result<(Config, usize), String> {
    let (config, unread) = store::read_for(Platform::Windows, file).map_err(|error| error.to_string())?;
    Ok((config.migrated(), unread))
}

/// The text to save where there is no file yet. What was read and this program does not know is still in it. To write over a
/// file, the core would have to be given what that holds by then: the list for the Mac may have changed since it was read.
pub fn text_of(config: &Config) -> String {
    store::save_for(Platform::Windows, config, None).0
}
