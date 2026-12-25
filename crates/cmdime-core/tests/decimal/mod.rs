//! Numbers compared as they are written. In a double 1.0000000000000001 is 1.

use serde_json::Number;

/// 38 is 38.0 and 3.8e1, and nothing else is.
pub fn same(a: &Number, b: &Number) -> bool {
    decimal(&a.to_string()) == decimal(&b.to_string())
}

/// The sign, the digits without the zeros around them, and where the point stands among them.
fn decimal(number: &str) -> (bool, String, i64) {
    let (mantissa, exponent) = number.split_once(['e', 'E']).unwrap_or((number, "0"));
    let unsigned = mantissa.trim_start_matches('-');
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = format!("{whole}{fraction}");
    let without_leading = digits.trim_start_matches('0');
    if without_leading.is_empty() {
        return (false, String::new(), 0);
    }
    let leading = (digits.len() - without_leading.len()) as i64;
    let point = whole.len() as i64 - leading + exponent.parse::<i64>().expect("an exponent");
    (number.starts_with('-'), without_leading.trim_end_matches('0').to_owned(), point)
}
