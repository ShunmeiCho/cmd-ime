//! The calls into the core that are about to change there. Nothing is decided here.

use cmdime_core::model::Config;
use cmdime_core::store;

/// The settings a file holds, and how many of its bindings do not read; the reason when it does not read at all.
pub fn read(file: &[u8]) -> Result<(Config, usize), String> {
    store::read(file).map(|(config, unread)| (config.migrated(), unread)).map_err(|error| error.to_string())
}

/// The text to save. What was read and this program does not know is still in it.
pub fn text_of(config: &Config) -> String {
    store::save(config, None).0
}
