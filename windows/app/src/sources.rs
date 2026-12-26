//! Input sources: which one a slot stands for, whether a switch can select it, and what a layout is called.

use cmdime_core::matcher;
use cmdime_core::model::{Config, InputSource, SlotId, SourcePreference};

pub const US: &str = "0409:00000409";
pub const PINYIN: &str = "0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}";

/// The number a program has for its keyboard layout. Several input methods can share one.
pub type Layout = u32;

pub fn layout_text(layout: Layout) -> String {
    format!("0x{layout:08x}")
}

/// A keyboard layout or an input method that Windows knows for this user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The language and the registry name of a layout, or the language, class and profile of an input method, as
    /// spelled writes them.
    pub id: String,
    pub name: String,
    /// Such as zh-Hans-CN.
    pub language: String,
    /// None when an input method does not say on which layout it runs.
    pub layout: Option<Layout>,
    pub is_enabled: bool,
}

/// The sources, or why they could not be listed: half a list says neither that a source is there nor that it is
/// the only one with its layout.
pub type Listing = Result<Vec<Source>, String>;

/// The layout an input method runs on: the one it was registered with, or else the one that bears the number of its
/// language twice, provided that one is loaded. That Windows does the latter is not documented. Pinyin says nothing of
/// a layout and was found on that one every time, and so was Wubi. No other language was looked at.
pub fn layout_of_method(registered: Option<Layout>, language: u16, loaded: &[Layout]) -> Option<Layout> {
    let of_language = u32::from(language) << 16 | u32::from(language);
    registered.or_else(|| loaded.contains(&of_language).then_some(of_language))
}

/// The core compares ids as they are written, so there is one way to write them.
pub fn spelled(id: &str) -> String {
    id.trim().to_ascii_uppercase()
}

/// The ids a slot names, the best one first, as they stand in the file. This and naming are the only place that knows in
/// which field of the settings they are; the core gets one for Windows alone before the first release.
pub fn ids_of(config: &Config, slot: &SlotId) -> Vec<String> {
    config.preference(slot).preferred_ids
}

/// The other direction of ids_of. No language to fall back to: with Pinyin turned off, Wubi would take its place.
pub fn naming(id: &str) -> SourcePreference {
    SourcePreference { preferred_ids: vec![spelled(id)], ..SourcePreference::default() }
}

/// What a switch to a slot asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub layout: Layout,
}

/// The source with one of these ids that a switch is sure to select, or why there is none.
pub fn target(ids: &[String], listing: &Listing) -> Result<Target, String> {
    let sources = listing.as_ref().map_err(|error| format!("the input sources could not be listed: {error}"))?;
    if ids.is_empty() {
        return Err("it names no input source".into());
    }
    let known: Vec<InputSource> = sources.iter().map(for_core).collect();
    let preference = SourcePreference { preferred_ids: ids.to_vec(), ..SourcePreference::default() };
    let found = matcher::find_preferred(&preference, &known).source;
    let Some(source) = found.and_then(|found| sources.iter().find(|source| source.id == found.id)) else {
        let meant = |source: &&Source| ids.iter().any(|id| spelled(id) == source.id);
        return Err(match sources.iter().find(meant) {
            Some(source) if source.is_enabled => format!("the id of {} has to be written {}", source.name, source.id),
            Some(source) => format!("{} is not enabled in Windows", source.name),
            None => format!("{} is not enabled in Windows", ids.join(", ")),
        });
    };
    let layout = selectable(source, sources)?;
    Ok(Target { name: source.name.clone(), layout })
}

/// The layout a switch asks for to select this source. A switch carries nothing but that number, and with two
/// sources on it Windows takes the one that was used last.
pub fn selectable(source: &Source, sources: &[Source]) -> Result<Layout, String> {
    let layout = source.layout.ok_or_else(|| format!("{} does not say on which layout it runs", source.name))?;
    let sharing = with_layout(layout, sources);
    if sharing.len() > 1 {
        let names: Vec<&str> = sharing.iter().map(|source| source.name.as_str()).collect();
        let layout = layout_text(layout);
        return Err(format!(
            "ambiguous: {} share the layout {layout}, and a switch could select any",
            names.join(" and ")
        ));
    }
    Ok(layout)
}

fn with_layout(layout: Layout, sources: &[Source]) -> Vec<&Source> {
    sources.iter().filter(|source| source.is_enabled && source.layout == Some(layout)).collect()
}

fn for_core(source: &Source) -> InputSource {
    InputSource {
        id: source.id.clone(),
        name: source.name.clone(),
        languages: vec![source.language.clone()],
        is_selectable: source.is_enabled,
    }
}

/// What to call the layout of a window. Only a source that is alone on it lends it its name.
pub fn name_of(layout: Layout, listing: &Listing) -> String {
    let sources = listing.as_deref().unwrap_or_default();
    match with_layout(layout, sources).as_slice() {
        [source] => source.name.clone(),
        [] => layout_text(layout),
        _ => format!("{}, several input methods", layout_text(layout)),
    }
}

/// One or two letters for the language, which is certain whatever source has the layout.
pub fn badge(language: &str) -> String {
    match language.split('-').next().unwrap_or_default() {
        "zh" => "中".into(),
        "ja" => "あ".into(),
        "ko" => "한".into(),
        "" => "?".into(),
        code => code.chars().take(2).collect::<String>().to_uppercase(),
    }
}
