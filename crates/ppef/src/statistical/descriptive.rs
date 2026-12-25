//! Descriptive statistics shared by the inference procedures.

use super::ecmascript;

/// Sum with Neumaier compensation, the algorithm CPython's `sum` uses for floats. Returns 0 for no values.
pub fn compensated_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut high, mut low) = (0.0_f64, 0.0_f64);
    for value in values {
        let total = high + value;
        low += if high.abs() >= value.abs() {
            high - total + value
        } else {
            value - total + high
        };
        high = total;
    }
    if low.is_finite() { high + low } else { high }
}

/// Arithmetic mean; NaN for no values.
pub fn mean(values: &[f64]) -> f64 {
    compensated_sum(values.iter().copied()) / values.len() as f64
}

/// Sample standard deviation (denominator n - 1) of at least two values.
pub fn sample_std(values: &[f64]) -> f64 {
    let centre = mean(values);
    let squares = values.iter().map(|value| {
        let difference = value - centre;
        difference * difference
    });
    (compensated_sum(squares) / (values.len() as f64 - 1.0)).sqrt()
}

/// Quantile of values in ascending order by linear interpolation between order statistics.
///
/// NaN when `sorted` is empty or `probability` lies outside [0, 1] far enough to index past either end.
pub fn sorted_quantile(sorted: &[f64], probability: f64) -> f64 {
    let last = sorted.len() as f64 - 1.0;
    let position = probability * last;
    let lower = position.floor();
    let upper = ecmascript::min(lower + 1.0, last);
    let at = |index: f64| {
        if index >= 0.0 && index <= last {
            sorted[index as usize]
        } else {
            f64::NAN
        }
    };
    at(lower) + (at(upper) - at(lower)) * (position - lower)
}
