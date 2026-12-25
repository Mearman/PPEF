//! The ECMAScript behaviours the port has to reproduce and that Rust's standard library does differently.

use std::cmp::Ordering;

use crate::json::format_number;

/// `String(number)`, including the non-finite values that [`format_number`] writes as JSON `null`.
pub(crate) fn number_to_string(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else {
        format_number(value)
    }
}

/// `Math.min` of two numbers: NaN propagates and -0 is below 0.
pub(crate) fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

/// `Math.max` of two numbers: NaN propagates and 0 is above -0.
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b || (a == b && b.is_sign_negative()) {
        a
    } else {
        b
    }
}

/// `Math.round`: halves go towards positive infinity.
pub(crate) fn round(value: f64) -> f64 {
    let floor = value.floor();
    let rounded = if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    };
    rounded.copysign(value)
}

/// The `ToUint32` conversion behind `value >>> 0`.
pub(crate) fn to_uint32(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    // The remainder lies in [0, 2^32), so the cast is exact.
    value.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// `number.toFixed(digits)` for `digits` at most 100: the nearest decimal to the exact binary value, ties rounding away from zero.
pub(crate) fn to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return number_to_string(value);
    }
    // Rust prints the exact binary value, and no double has more than 1074 fraction digits.
    let exact = format!("{:.1100}", value.abs());
    let point = exact.find('.').unwrap_or(exact.len());
    let mut text: Vec<u8> = exact.as_bytes()[..point + 1 + digits].to_vec();
    if exact.as_bytes()[point + 1 + digits] >= b'5' {
        let mut carry = true;
        for byte in text.iter_mut().rev().filter(|byte| **byte != b'.') {
            if *byte == b'9' {
                *byte = b'0';
            } else {
                *byte += 1;
                carry = false;
                break;
            }
        }
        if carry {
            text.insert(0, b'1');
        }
    }
    if digits == 0 {
        text.pop();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    format!("{sign}{}", String::from_utf8_lossy(&text))
}

/// The order of the default `Array.prototype.sort` on strings: by UTF-16 code units.
pub(crate) fn compare_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The order of the comparator `(a, b) => a - b`, under which NaN and equal infinities compare as equal.
pub(crate) fn compare_numbers(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

fn array_index(key: &str) -> Option<u32> {
    let index: u32 = key.parse().ok()?;
    (index != u32::MAX && index.to_string() == key).then_some(index)
}

/// Reorder entries as ECMAScript enumerates the own properties of an object: integer keys first in ascending order, then the rest in insertion order.
pub(crate) fn property_order<T, K: AsRef<str>>(
    entries: impl IntoIterator<Item = (K, T)>,
) -> Vec<(K, T)> {
    let mut ordered: Vec<(K, T)> = entries.into_iter().collect();
    ordered.sort_by_key(|(key, _)| match array_index(key.as_ref()) {
        Some(index) => (false, index),
        None => (true, 0),
    });
    ordered
}

/// Longest array V8 sorts by binary insertion alone.
const INSERTION_LIMIT: usize = 64;

/// `Array.prototype.sort` with a comparator.
///
/// Stable for a consistent comparator, and never panics on an inconsistent one (NaN inputs). Below 64 elements it follows V8's algorithm step for step, so the result matches even then.
pub(crate) fn sort_by<T: Clone>(items: &mut [T], compare: impl Fn(&T, &T) -> Ordering) {
    if items.len() < INSERTION_LIMIT {
        insertion_sort(items, &compare);
    } else {
        merge_sort(items, &compare);
    }
}

fn insertion_sort<T>(items: &mut [T], compare: &impl Fn(&T, &T) -> Ordering) {
    if items.len() < 2 {
        return;
    }
    let descending = compare(&items[1], &items[0]).is_lt();
    let mut run = 2;
    while run < items.len() && compare(&items[run], &items[run - 1]).is_lt() == descending {
        run += 1;
    }
    if descending {
        items[..run].reverse();
    }
    for start in run..items.len() {
        let (mut left, mut right) = (0, start);
        while left < right {
            let middle = left + (right - left) / 2;
            if compare(&items[start], &items[middle]).is_lt() {
                right = middle;
            } else {
                left = middle + 1;
            }
        }
        items[left..=start].rotate_right(1);
    }
}

fn merge_sort<T: Clone>(items: &mut [T], compare: &impl Fn(&T, &T) -> Ordering) {
    if items.len() < INSERTION_LIMIT {
        insertion_sort(items, compare);
        return;
    }
    let middle = items.len() / 2;
    merge_sort(&mut items[..middle], compare);
    merge_sort(&mut items[middle..], compare);
    let left = items[..middle].to_vec();
    let (mut next_left, mut next_right) = (0, middle);
    for target in 0..items.len() {
        if next_left == left.len() {
            break;
        }
        if next_right < items.len() && compare(&items[next_right], &left[next_left]).is_lt() {
            items[target] = items[next_right].clone();
            next_right += 1;
        } else {
            items[target] = left[next_left].clone();
            next_left += 1;
        }
    }
}
