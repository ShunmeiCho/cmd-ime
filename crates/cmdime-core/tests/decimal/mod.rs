//! Numbers compared as they are written. In a double 1.0000000000000001 is 1.

use serde_json::Number;

/// 38 is 38.0 and 3.8e1, and nothing else is. Panics on an exponent it cannot hold.
pub fn same(a: &Number, b: &Number) -> bool {
    decimal(&a.to_string()) == decimal(&b.to_string())
}

/// The sign, the digits without the zeros around them, and where the point stands among them.
fn decimal(number: &str) -> (bool, String, i128) {
    let (mantissa, exponent) = number.split_once(['e', 'E']).unwrap_or((number, "0"));
    let unsigned = mantissa.trim_start_matches('-');
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = format!("{whole}{fraction}");
    let without_leading = digits.trim_start_matches('0');
    if without_leading.is_empty() {
        return (false, String::new(), 0);
    }
    let leading = digits.len() - without_leading.len();
    let moved = whole.len() as i128 - leading as i128;
    let point = exponent.parse::<i128>().ok().and_then(|exponent| exponent.checked_add(moved));
    let point = point.unwrap_or_else(|| panic!("the exponent of {number} is out of reach"));
    (number.starts_with('-'), without_leading.trim_end_matches('0').to_owned(), point)
}
