//! The host a website rule is compared with, taken from a page address or from what the user typed.
//!
//! Splitting an address into scheme and host is the platform's job (it owns the rules for
//! international names); everything after that is decided here.

use crate::json::{Fields, Json, ReadResult, Writer};
use crate::text;
use serde_json::Value;
use std::net::Ipv6Addr;

const WILDCARD: &str = "*.";
const ASSUMED_SCHEME: &str = "https://";
/// The longest host name DNS allows.
const MAX_DOMAIN: usize = 253;

/// An address as the platform's parser splits it. The host is unbracketed, with an international
/// name already in its ASCII form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub scheme: String,
    pub host: Option<String>,
}

impl Json for Address {
    fn read(value: &Value) -> ReadResult<Self> {
        let f = Fields::of(value)?;
        Ok(Address { scheme: f.or("scheme", String::new())?, host: f.maybe("host")? })
    }
    fn write(&self) -> Value {
        Writer::default().put("scheme", &self.scheme).put_some("host", &self.host).done()
    }
}

/// The host of an http or https address: lowercase, without a trailing dot. None for every other
/// scheme and for an address with no host.
pub fn host_of(address: &Address) -> Option<String> {
    if !matches!(text::lower(&address.scheme).as_str(), "http" | "https") {
        return None;
    }
    let mut host = text::lower(address.host.as_deref()?);
    if host.ends_with('.') {
        host.pop();
    }
    // One spelling per IPv6 address, so a rule and a page that write it differently still match.
    if host.contains(':') {
        return canonical_ipv6(&host);
    }
    (!host.is_empty()).then_some(host)
}

/// The shortest standard spelling of an IPv6 address, none when it is not one.
pub fn canonical_ipv6(host: &str) -> Option<String> {
    // inet_pton reads a zone (%en0) and leaves it out; only a link-local address with the name of an
    // interface the machine has gets that interface's number in its second word, which no core can know.
    let address: Ipv6Addr = host.split('%').next()?.parse().ok()?;
    let words = address.segments();
    let [.., a, b] = words;
    // The C library writes an address in the old IPv4-compatible range with dots only when its zero
    // run is exactly the first six words: ::1.2.3.4 and ::0.1.0.0, but ::2 and ::ffff.
    if words[..6] == [0; 6] && a != 0 {
        return Some(format!("::{}.{}.{}.{}", a >> 8, a & 0xFF, b >> 8, b & 0xFF));
    }
    Some(address.to_string())
}

/// The addresses to parse for what the user typed, in the order normalized tries them.
pub fn addresses_to_parse(input: &str) -> Vec<String> {
    let trimmed = text::trim(input);
    if trimmed.is_empty() {
        return Vec::new();
    }
    let whole = if has_scheme(trimmed) { trimmed.to_owned() } else { format!("{ASSUMED_SCHEME}{trimmed}") };
    let bracketed = bracketed(&whole);
    std::iter::once(whole).chain(bracketed).collect()
}

/// A bare IPv6 address has to be in brackets before a parser reads it as a host.
fn bracketed(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    (rest.matches(':').count() > 1 && !rest.contains('[')).then(|| format!("{scheme}://[{rest}]"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domain {
    pub domain: String,
    /// True unless the host is an IP address, which has no subdomains.
    pub includes_subdomains: bool,
}

/// What a rule stores for a domain the user typed: a name, one with a leading *., or a pasted
/// address, reduced to its host. Anything that is not a host name or an IP address is refused.
pub fn normalized(input: &str, parse: &dyn Fn(&str) -> Option<Address>) -> Option<Domain> {
    let mut host = addresses_to_parse(input).iter().find_map(|a| parse(a).as_ref().and_then(host_of))?;
    if let Some(rest) = host.strip_prefix(WILDCARD) {
        host = rest.to_owned();
    }
    if is_ip_literal(&host) {
        return is_address(&host).then_some(Domain { domain: host, includes_subdomains: false });
    }
    is_domain_name(&host).then_some(Domain { domain: host, includes_subdomains: true })
}

/// Whether a host is an IP address as a browser reads it: an IPv6 literal, or a name whose last label
/// is a number.
pub fn is_ip_literal(host: &str) -> bool {
    if host.contains(':') {
        return true;
    }
    let last = host.rsplit('.').next().unwrap_or("");
    !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit())
}

fn has_scheme(input: &str) -> bool {
    input
        .split_once("://")
        .is_some_and(|(scheme, _)| !scheme.is_empty() && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)))
}

fn is_address(host: &str) -> bool {
    if host.contains(':') {
        return canonical_ipv6(host).is_some();
    }
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u8>().is_ok())
}

fn is_domain_name(host: &str) -> bool {
    host.chars().count() <= MAX_DOMAIN
        && host.split('.').all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}
