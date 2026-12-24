//! The numbers reported beside a verdict.

use serde::Serialize;

/// Whether failures come in blocks: a runs test on the order of failures and passes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Clustering {
    pub result: ClusterResult,
    pub runs: u32,
    /// Runs expected if every attempt stood alone, to one decimal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClusterResult {
    TooFewFailures,
    EveryAttemptFailed,
    Clustered,
    NoPattern,
}

pub fn longest_run(failed: &[bool]) -> u32 {
    let (mut longest, mut current) = (0, 0);
    for failed in failed {
        current = if *failed { current + 1 } else { 0 };
        longest = longest.max(current);
    }
    longest
}

/// Below this many failures the normal approximation behind the test is not trustworthy.
const MIN_FAILURES: usize = 5;
/// Two standard deviations below the expected number of runs.
const SIGNIFICANT_Z: f64 = -1.96;

pub fn clustering(failed: &[bool]) -> Clustering {
    let failures = failed.iter().filter(|failed| **failed).count();
    let passes = failed.len() - failures;
    let changes = failed.windows(2).filter(|pair| pair[0] != pair[1]).count();
    let runs = if failed.is_empty() { 0 } else { changes as u32 + 1 };
    let unread = |result| Clustering { result, runs, expected: None };
    if passes == 0 && failures > 0 {
        return unread(ClusterResult::EveryAttemptFailed);
    }
    if failures < MIN_FAILURES {
        return unread(ClusterResult::TooFewFailures);
    }
    let total = failed.len() as f64;
    let product = 2.0 * passes as f64 * failures as f64;
    let expected = product / total + 1.0;
    let variance = product * (product - total) / (total * total * (total - 1.0));
    let clustered = (f64::from(runs) - expected) / variance.sqrt() <= SIGNIFICANT_Z;
    let result = if clustered { ClusterResult::Clustered } else { ClusterResult::NoPattern };
    Clustering { result, runs, expected: Some(format!("{expected:.1}")) }
}

/// One-sided 95% upper bound on the failure rate after n attempts without a failure, in percent
/// with two decimals, rounded up.
pub fn upper_bound_zero_failures(n: u32) -> String {
    // The largest p with (1 - p)^n >= 0.05, by bisection: multiplication alone gives the same
    // digits on every machine.
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for _ in 0..60 {
        let middle = (low + high) / 2.0;
        if power(1.0 - middle, n) >= 0.05 { low = middle } else { high = middle }
    }
    format!("{:.2}", (high * 10_000.0).ceil() / 100.0)
}

fn power(base: f64, exponent: u32) -> f64 {
    let (mut result, mut square, mut rest) = (1.0, base, exponent);
    while rest > 0 {
        if rest & 1 == 1 {
            result *= square;
        }
        square *= square;
        rest >>= 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(text: &str) -> Vec<bool> {
        text.chars().map(|letter| letter == 'F').collect()
    }

    #[test]
    fn a_block_of_failures_is_clustered_and_alternation_is_not() {
        assert_eq!(clustering(&order("FFFFFFFFFPPPPPPPPPPPPPPPP")).result, ClusterResult::Clustered);
        assert_eq!(clustering(&order("FPFPPFPFPPFPFPPFPPFP")).result, ClusterResult::NoPattern);
    }

    #[test]
    fn too_few_or_only_failures_say_nothing_about_clustering() {
        assert_eq!(clustering(&order("FFFFPPPPPPPP")).result, ClusterResult::TooFewFailures);
        assert_eq!(clustering(&order("FFFFFFFFFF")).result, ClusterResult::EveryAttemptFailed);
        assert_eq!(clustering(&[]).result, ClusterResult::TooFewFailures);
    }

    #[test]
    fn upper_bounds_match_the_closed_form() {
        // 1 - 0.05^(1/n), rounded up: 0.09503, 0.02952, 0.00995.
        assert_eq!(upper_bound_zero_failures(30), "9.51");
        assert_eq!(upper_bound_zero_failures(100), "2.96");
        assert_eq!(upper_bound_zero_failures(300), "1.00");
    }
}
