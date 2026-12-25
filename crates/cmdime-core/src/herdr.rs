//! Which machine a terminal window drawn by Herdr shows, and what its program means for the rules.

use crate::json::{Fields, Json, ReadResult};
use crate::rules::ProgramRule;
use crate::text;
use serde_json::Value;

/// A saved SSH machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub label: String,
    /// The ssh target as saved: a host, user@host.domain, host:port.
    pub target: String,
    pub is_enabled: bool,
    pub is_selected: bool,
}

impl Json for Machine {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Machine {
            id: f.need("id")?,
            label: f.need("label")?,
            target: f.need("target")?,
            is_enabled: f.need("isEnabled")?,
            is_selected: f.need("isSelected")?,
        })
    }
    fn write(&self) -> Value {
        crate::json::Writer::default()
            .put("id", &self.id)
            .put("label", &self.label)
            .put("target", &self.target)
            .put("isEnabled", &self.is_enabled)
            .put("isSelected", &self.is_selected)
            .done()
    }
}

/// The machine a window title drawn by Herdr starts with: the text before the first colon and space
/// when it is one word. None for a title of another shape, which is how a plain tab reads. Herdr
/// writes a host name, so user@host is a shell's own title, over ssh or not.
pub fn machine_in_title(title: &str) -> Option<&str> {
    let machine = text::before(title, ": ")?;
    let is_host = !machine.is_empty() && !machine.contains(|c: char| c == '@' || c.is_whitespace());
    is_host.then_some(machine)
}

/// The machine a title names, when it is not this one. The label or the host of the ssh target is
/// matched first; when neither fits, the one machine the client has selected.
pub fn machine_for<'a>(title_machine: &str, local: Option<&str>, machines: &'a [Machine]) -> Option<&'a Machine> {
    if local.is_some_and(|l| text::same(l, title_machine)) {
        return None;
    }
    let one = |fits: &dyn Fn(&Machine) -> bool| {
        let mut found = machines.iter().filter(|m| m.is_enabled && fits(m));
        (found.next(), found.next().is_some())
    };
    match one(&|m| text::same(&m.label, title_machine) || text::same(short_host(&m.target), title_machine)) {
        (Some(machine), false) => Some(machine),
        (Some(_), true) => None,
        (None, _) => match one(&|m| m.is_selected) {
            (Some(machine), false) => Some(machine),
            _ => None,
        },
    }
}

/// The host of an ssh target up to its first dot, without user or port.
pub fn short_host(target: &str) -> &str {
    let host = text::after_last(target, "@");
    let host = host.split(':').next().unwrap_or("");
    host.split('.').next().unwrap_or("")
}

/// What the program in a pane is, as far as Program Rules care. The name is matched exactly.
pub fn program_context(program: Option<&str>, rules: &[ProgramRule]) -> crate::memory::PageContext {
    use crate::memory::PageContext;
    match program {
        None => PageContext::Unknown,
        Some(name) if rules.iter().any(|r| text::same(&r.name, name)) => PageContext::Rule(name.to_owned()),
        Some(_) => PageContext::NoRule,
    }
}
