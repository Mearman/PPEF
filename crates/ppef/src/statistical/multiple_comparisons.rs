//! Multiple comparison correction.

use serde::{Deserialize, Serialize};

use super::ecmascript;

/// Adjusted p-values and rejection decisions, in the order of the input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct BenjaminiHochberg {
    pub adjusted: Vec<f64>,
    pub rejected: Vec<bool>,
}

/// Benjamini-Hochberg false discovery rate correction (Benjamini and Hochberg, 1995) of the p-values of one family, at false discovery rate `alpha` (conventionally 0.05).
pub fn benjamini_hochberg(p_values: &[f64], alpha: f64) -> BenjaminiHochberg {
    let count = p_values.len();
    let mut order: Vec<(usize, f64)> = p_values.iter().copied().enumerate().collect();
    ecmascript::sort_by(&mut order, |a, b| ecmascript::compare_numbers(a.1, b.1));
    let mut adjusted = vec![0.0; count];
    let mut running = 1.0;
    for (position, &(index, p)) in order.iter().enumerate().rev() {
        running = ecmascript::min(running, (p * count as f64) / (position as f64 + 1.0));
        adjusted[index] = running;
    }
    let rejected = adjusted.iter().map(|p| *p <= alpha).collect();
    BenjaminiHochberg { adjusted, rejected }
}
