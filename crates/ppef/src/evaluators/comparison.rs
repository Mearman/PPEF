//! The inference of one comparison between two SUTs, shared by the claims and exploratory evaluators so that both call a difference significant by the same rule.

use indexmap::IndexMap;

use crate::aggregation::in_case_order;
use crate::claims::{Pairing, SignificanceTest};
use crate::statistical::{
    BootstrapOptions, ConfidenceInterval, StatisticalError, benjamini_hochberg,
    bootstrap_independent_difference_interval, bootstrap_mean_interval, cohens_d, cohens_dz,
    mann_whitney_u_test, mean, wilcoxon_signed_rank,
};

/// The statistics of one comparison, before correction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comparison {
    pub n: usize,
    pub test: SignificanceTest,
    pub primary_value: Option<f64>,
    pub baseline_value: Option<f64>,
    /// Interval of the mean difference.
    pub interval: Option<ConfidenceInterval>,
    pub p_value: Option<f64>,
    pub effect_size: Option<f64>,
}

impl Comparison {
    fn empty(test: SignificanceTest) -> Self {
        Self {
            n: 0,
            test,
            primary_value: None,
            baseline_value: None,
            interval: None,
            p_value: None,
            effect_size: None,
        }
    }
}

fn is_constant(values: &[f64]) -> bool {
    values.iter().all(|v| *v == values[0])
}

/// `Math.sign`: zeros and NaN are returned unchanged.
fn sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        value
    }
}

/// Compare two SUTs' per-case values. `Paired` uses the cases both ran; `Independent` uses each sample whole. The interval and p-value are absent with no observation.
///
/// # Errors
/// [`StatisticalError`] when the bootstrap level or iteration count is invalid.
pub fn compare_observations(
    primary: &IndexMap<String, f64>,
    baseline: &IndexMap<String, f64>,
    pairing: Pairing,
    options: BootstrapOptions,
) -> Result<Comparison, StatisticalError> {
    if pairing == Pairing::Independent {
        let a = in_case_order(primary, None);
        let b = in_case_order(baseline, None);
        let n = a.len().min(b.len());
        let test = SignificanceTest::MannWhitneyU;
        if n == 0 {
            return Ok(Comparison::empty(test));
        }
        return Ok(Comparison {
            n,
            test,
            primary_value: Some(mean(&a)),
            baseline_value: Some(mean(&b)),
            interval: Some(bootstrap_independent_difference_interval(&a, &b, options)?),
            p_value: Some(mann_whitney_u_test(&a, &b).p_value),
            // With no variation in either sample the standardised difference is undefined, not zero
            effect_size: (n > 1 && !(is_constant(&a) && is_constant(&b)))
                .then(|| cohens_d(&a, &b) * sign(mean(&a) - mean(&b))),
        });
    }

    let shared: Vec<&str> = primary
        .keys()
        .filter(|case_id| baseline.contains_key(*case_id))
        .map(String::as_str)
        .collect();
    let test = SignificanceTest::WilcoxonSignedRank;
    if shared.is_empty() {
        return Ok(Comparison::empty(test));
    }
    let a = in_case_order(primary, Some(&shared));
    let b = in_case_order(baseline, Some(&shared));
    let differences: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
    Ok(Comparison {
        n: shared.len(),
        test,
        primary_value: Some(mean(&a)),
        baseline_value: Some(mean(&b)),
        interval: Some(bootstrap_mean_interval(&differences, options)?),
        p_value: Some(wilcoxon_signed_rank(&differences).p_value),
        effect_size: cohens_dz(&differences),
    })
}

/// A p-value to be corrected within its family.
#[derive(Debug, Clone, PartialEq)]
pub struct Correctable {
    pub family: String,
    pub alpha: f64,
    pub p_value: f64,
    pub interval: ConfidenceInterval,
}

/// Apply Benjamini-Hochberg within each family. Returns, for each comparison in order, the adjusted p-value and whether it is significant: the correction rejects the test and the interval of the difference excludes zero.
pub fn correct_families(comparisons: &[Correctable]) -> Vec<(f64, bool)> {
    let mut families: IndexMap<&str, Vec<usize>> = IndexMap::new();
    for (index, comparison) in comparisons.iter().enumerate() {
        families.entry(&comparison.family).or_default().push(index);
    }
    let mut corrected = vec![(f64::NAN, false); comparisons.len()];
    for members in families.values() {
        let p_values: Vec<f64> = members.iter().map(|&i| comparisons[i].p_value).collect();
        // Only the adjusted values are used, so the rate passed here has no effect
        let adjusted = benjamini_hochberg(&p_values, 0.05).adjusted;
        for (&index, adjusted) in members.iter().zip(adjusted) {
            let member = &comparisons[index];
            let excludes_zero = member.interval.lower > 0.0 || member.interval.upper < 0.0;
            corrected[index] = (adjusted, adjusted <= member.alpha && excludes_zero);
        }
    }
    corrected
}
