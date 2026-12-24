//! Points in time, as microseconds and as ISO 8601 text, without a date library.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

/// Two boot times less than this apart are the same boot: the value is computed from the uptime and
/// moves a little when the clock is corrected.
pub const SAME_BOOT_US: i64 = 120_000_000;

/// Microseconds since 1970, UTC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp(pub i64);

impl Stamp {
    pub fn now() -> Stamp {
        Stamp(match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(elapsed) => elapsed.as_micros() as i64,
            Err(before) => -(before.duration().as_micros() as i64),
        })
    }

    pub fn after(self, us: u64) -> Stamp {
        Stamp(self.0.saturating_add_unsigned(us))
    }

    /// Microseconds from an earlier moment to this one; 0 when that one is not earlier.
    pub fn since(self, earlier: Stamp) -> u64 {
        self.0.saturating_sub(earlier.0).max(0).unsigned_abs()
    }

    pub fn same_boot(self, other: Stamp) -> bool {
        (self.0 - other.0).abs() < SAME_BOOT_US
    }

    /// Accepts "Z" and numeric offsets, and up to six digits of a second.
    pub fn parse(text: &str) -> Option<Stamp> {
        let (date, rest) = text.split_at_checked(10)?;
        let rest = rest.strip_prefix('T')?;
        let zone = rest.find(['Z', '+', '-'])?;
        let (clock, zone) = rest.split_at(zone);
        let (clock, fraction) = clock.split_once('.').unwrap_or((clock, "0"));
        let [year, month, day] = numbers(date, '-', [4, 2, 2])?;
        let [hour, minute, second] = numbers(clock, ':', [2, 2, 2])?;
        let offset = match zone.split_at_checked(1)? {
            ("Z", "") => 0,
            (sign, offset) => {
                let [hours, minutes] = numbers(offset, ':', [2, 2])?;
                (hours * 60 + minutes) * if sign == "-" { -1 } else { 1 }
            }
        };
        if hour > 23 || minute > 59 || second > 59 || fraction.is_empty() || fraction.len() > 6 {
            return None;
        }
        let [micros] = numbers(&format!("{fraction:0<6}"), '.', [6])?;
        let days = days_from_civil(year, month, day)?;
        let seconds = days * 86_400 + hour * 3600 + (minute - offset) * 60 + second;
        Some(Stamp(seconds * 1_000_000 + micros))
    }
}

fn numbers<const N: usize>(text: &str, between: char, digits: [usize; N]) -> Option<[i64; N]> {
    let parts = text.split(between).collect::<Vec<_>>();
    let mut found = [0; N];
    if parts.len() != N {
        return None;
    }
    for (index, part) in parts.iter().enumerate() {
        if part.len() != digits[index] || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        found[index] = part.parse().ok()?;
    }
    Some(found)
}

// Civil dates from day counts and back, after Howard Hinnant's public-domain algorithms.

fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    // Rejects dates that do not exist, such as month 13 or 30 February.
    (civil_from_days(days) == (year, month, day)).then_some(days)
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

impl std::fmt::Display for Stamp {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (year, month, day) = civil_from_days(self.0.div_euclid(86_400_000_000));
        let rest = self.0.rem_euclid(86_400_000_000);
        let (hour, minute) = (rest / 3_600_000_000, rest / 60_000_000 % 60);
        let (second, micro) = (rest / 1_000_000 % 60, rest % 1_000_000);
        write!(out, "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{micro:06}Z")
    }
}

impl Serialize for Stamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Stamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Stamp, D::Error> {
        let text = String::deserialize(deserializer)?;
        Stamp::parse(&text).ok_or_else(|| D::Error::custom(format!("not a time with a zone: {text}")))
    }
}

#[cfg(test)]
mod tests {
    use super::Stamp;

    #[test]
    fn boots_two_minutes_apart_are_two() {
        let boot = Stamp(1_000_000_000);
        assert!(boot.same_boot(boot.after(119_999_999)) && boot.after(119_999_999).same_boot(boot));
        assert!(!boot.same_boot(boot.after(120_000_000)) && !boot.after(120_000_000).same_boot(boot));
    }

    #[test]
    fn times_survive_the_way_out_and_back() {
        for text in ["1970-01-01T00:00:00.000000Z", "2024-02-29T23:59:59.999999Z", "2027-01-01T01:02:03.000004Z"] {
            assert_eq!(Stamp::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn other_ways_to_write_a_time_mean_the_same() {
        let noon = Stamp::parse("2026-12-25T12:00:00Z").unwrap();
        for text in ["2026-12-25T21:00:00+09:00", "2026-12-25T06:30:00.0-05:30", "2026-12-25T12:00:00.000+00:00"] {
            assert_eq!(Stamp::parse(text), Some(noon), "{text}");
        }
        assert_eq!(Stamp::parse("2026-12-25T12:00:00.5Z").unwrap().0 - noon.0, 500_000);
    }

    #[test]
    fn what_is_not_a_time_is_refused() {
        for text in [
            "",
            "yesterday",
            "2026-12-25",
            "2026-12-25T12:00:00",
            "2026-02-30T12:00:00Z",
            "2026-13-01T12:00:00Z",
            "2026-12-25T24:00:00Z",
            "2026-12-25T12:00:00.1234567Z",
            "2026-12-25T12:00:00Zulu",
            "2026-12-25 12:00:00Z",
            "\u{5e74}026-12-25T12:00:00Z",
        ] {
            assert_eq!(Stamp::parse(text), None, "{text}");
        }
    }
}
