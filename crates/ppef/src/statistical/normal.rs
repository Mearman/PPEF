//! Standard normal distribution functions accurate to near double precision, including the far tails that p-values come from.
//!
//! [`super::normal_cdf`] is the Abramowitz and Stegun approximation the conformance vectors pin; its absolute error makes small tail probabilities meaningless, so the inference procedures use these instead.

use super::StatisticalError;

const SERIES_LIMIT: f64 = 2.5;
const FRACTION_DEPTH: u32 = 80;

fn erfc(x: f64) -> f64 {
    if x < 0.0 {
        return 2.0 - erfc(-x);
    }
    if x < SERIES_LIMIT {
        // Maclaurin series of erf
        let mut term = x;
        let mut total = x;
        let mut index = 1.0;
        while term.abs() > 1e-17 * total.abs() {
            term *= -(x * x) / index;
            total += term / (2.0 * index + 1.0);
            index += 1.0;
        }
        return 1.0 - (2.0 / std::f64::consts::PI.sqrt()) * total;
    }
    // Laplace continued fraction, evaluated from the tail
    let mut fraction = x;
    for index in (1..=FRACTION_DEPTH).rev() {
        fraction = x + f64::from(index) / 2.0 / fraction;
    }
    libm::exp(-x * x) / (fraction * std::f64::consts::PI.sqrt())
}

/// Standard normal cumulative distribution function, P(Z <= z).
pub fn standard_normal_cdf(z: f64) -> f64 {
    0.5 * erfc(-z / std::f64::consts::SQRT_2)
}

/// Inverse of the standard normal CDF (Acklam's rational approximation refined by one Halley step).
///
/// # Errors
/// [`StatisticalError::Probability`] when `p` is not strictly between 0 and 1.
pub fn standard_normal_quantile(p: f64) -> Result<f64, StatisticalError> {
    const A: [f64; 6] = [
        -39.69683028665376,
        220.9460984245205,
        -275.9285104469687,
        138.357751867269,
        -30.66479806614716,
        2.506628277459239,
    ];
    const B: [f64; 5] = [
        -54.47609879822406,
        161.5858368580409,
        -155.6989798598866,
        66.80131188771972,
        -13.28068155288572,
    ];
    const C: [f64; 6] = [
        -0.007784894002430293,
        -0.3223964580411365,
        -2.400758277161838,
        -2.549732539343734,
        4.374664141464968,
        2.938163982698783,
    ];
    const D: [f64; 4] = [
        0.007784695709041462,
        0.3224671290700398,
        2.445134137142996,
        3.754408661907416,
    ];
    const LOW: f64 = 0.02425;

    if !(p > 0.0 && p < 1.0) {
        return Err(StatisticalError::Probability(p));
    }
    let tail = |q: f64| {
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    let x = if p < LOW {
        tail((-2.0 * libm::log(p)).sqrt())
    } else if p > 1.0 - LOW {
        -tail((-2.0 * libm::log(1.0 - p)).sqrt())
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    };

    let error = standard_normal_cdf(x) - p;
    let u = error * (2.0 * std::f64::consts::PI).sqrt() * libm::exp((x * x) / 2.0);
    Ok(x - u / (1.0 + (x * u) / 2.0))
}
