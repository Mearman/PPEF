//! Effect sizes for paired data.

use super::descriptive::{mean, sample_std};

/// Cohen's d_z: the mean of the paired differences over their standard deviation. Descriptive only.
///
/// `None` when there are fewer than two pairs or the differences do not vary.
pub fn cohens_dz(differences: &[f64]) -> Option<f64> {
    if differences.len() < 2 || differences.iter().all(|d| *d == differences[0]) {
        return None;
    }
    Some(mean(differences) / sample_std(differences))
}
