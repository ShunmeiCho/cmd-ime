//! The calls into the core that are about to change there. Nothing is decided here.

use cmdime_core::model::Config;
use cmdime_core::store;

/// The settings a file holds, and how many of its bindings do not read; the reason when it does not read at all.
pub fn read(file: &[u8]) -> Result<(Config, usize), String> {
    store::read(file).map(|(config, unread)| (config.migrated(), unread)).map_err(|error| error.to_string())
}

/// The text to save. What the file on disk holds and this program does not know stays in it.
pub fn text_of(config: &Config, on_disk: Option<&[u8]>) -> String {
    store::save(config, on_disk).0
}
