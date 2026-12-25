//! The numbers reported beside a verdict.

use serde::Serialize;

/// Whether failures come in blocks: the exact runs test on the order of failures and passes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Clustering {
    pub result: ClusterResult,
    /// Blocks of equal results in a row.
    pub runs: u32,
    /// How often a random order of the same results has this few runs, to four decimals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chance: Option<String>,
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
    let blocks = failed.chunk_by(|a, b| a == b).filter(|block| block[0]);
    blocks.map(<[bool]>::len).max().unwrap_or_default() as u32
}

/// Failures count as clustered when a random order looks like that at most this often.
const CLUSTERED: f64 = 0.05;

pub fn clustering(failed: &[bool]) -> Clustering {
    let failures = failed.iter().filter(|failed| **failed).count() as u32;
    let passes = failed.len() as u32 - failures;
    let runs = runs_in(failed);
    let result = match (failures, passes) {
        (1.., 0) => ClusterResult::EveryAttemptFailed,
        (0 | 1, _) => ClusterResult::TooFewFailures,
        _ => {
            let chance = chance_of_so_few_runs(failures, passes, runs);
            let result = if chance <= CLUSTERED { ClusterResult::Clustered } else { ClusterResult::NoPattern };
            return Clustering { result, runs, chance: Some(format!("{chance:.4}")) };
        }
    };
    Clustering { result, runs, chance: None }
}

fn runs_in(order: &[bool]) -> u32 {
    order.chunk_by(|a, b| a == b).count() as u32
}

/// The share of all orders of a failures and b passes that have at most this many runs. Neither may
/// be zero.
fn chance_of_so_few_runs(a: u32, b: u32, runs: u32) -> f64 {
    let all = ln_choose(a + b, a);
    // a results fall into k blocks in choose(a - 1, k - 1) ways.
    let ways = |blocks_a: u32, blocks_b: u32| {
        let possible = blocks_a <= a && blocks_b <= b;
        if possible { (ln_choose(a - 1, blocks_a - 1) + ln_choose(b - 1, blocks_b - 1) - all).exp() } else { 0.0 }
    };
    let exactly = |runs: u32| {
        let half = runs / 2;
        if runs.is_multiple_of(2) { 2.0 * ways(half, half) } else { ways(half + 1, half) + ways(half, half + 1) }
    };
    (2..=runs).map(exactly).sum::<f64>().min(1.0)
}

/// Logarithms, because the numbers themselves do not fit for a long series.
fn ln_choose(n: u32, k: u32) -> f64 {
    (1..=k).map(|i| (f64::from(n - k + i) / f64::from(i)).ln()).sum()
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
        // Three in a row among thirty happen by accident in 0.7% of all orders, two in 6.7%.
        assert_eq!(clustering(&order("PPPPPPPPPPFFFPPPPPPPPPPPPPPPPP")).result, ClusterResult::Clustered);
        assert_eq!(clustering(&order("PPPPPPPPPPFFPPPPPPPPPPPPPPPPPP")).result, ClusterResult::NoPattern);
        // 4.85% and 5.04%.
        let two_blocks = "P".repeat(8) + "FF" + &"P".repeat(8) + "FF" + &"P".repeat(8);
        let three_blocks = "P".repeat(6) + "FF" + &"P".repeat(6) + "FF" + &"P".repeat(6) + "FF" + &"P".repeat(5);
        let chance = |text: &str| (clustering(&order(text)).result, clustering(&order(text)).chance);
        assert_eq!(chance(&two_blocks), (ClusterResult::Clustered, Some("0.0485".into())));
        assert_eq!(chance(&three_blocks), (ClusterResult::NoPattern, Some("0.0504".into())));
    }

    #[test]
    fn a_single_pass_or_failure_says_nothing_about_clustering() {
        assert_eq!(clustering(&order("PPPPPPPPPPPPPPFPPPPPPPPPPPPPPP")).result, ClusterResult::TooFewFailures);
        assert_eq!(clustering(&order("FFFFFFFFFF")).result, ClusterResult::EveryAttemptFailed);
        assert_eq!(clustering(&[]).result, ClusterResult::TooFewFailures);
        let one_pass_at_the_end = clustering(&order("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFP"));
        assert_eq!(one_pass_at_the_end.result, ClusterResult::NoPattern);
        assert_eq!(one_pass_at_the_end.chance.as_deref(), Some("0.0667"));
    }

    #[test]
    fn the_chance_is_the_share_of_all_orders_with_as_few_runs() {
        for (failures, length) in [(2, 7), (3, 8), (4, 9), (6, 9), (8, 9)] {
            let orders = (0..1u32 << length).filter(|bits| bits.count_ones() == failures);
            let orders = orders.map(|bits| (0..length).map(|place| bits >> place & 1 == 1).collect::<Vec<_>>());
            let runs = orders.map(|order| runs_in(&order)).collect::<Vec<_>>();
            for wanted in 2..=length {
                let share = runs.iter().filter(|runs| **runs <= wanted).count() as f64 / runs.len() as f64;
                let chance = chance_of_so_few_runs(failures, length - failures, wanted);
                assert!((chance - share).abs() < 1e-9, "{failures} of {length}, {wanted} runs: {chance} not {share}");
            }
        }
    }

    #[test]
    fn upper_bounds_match_the_closed_form() {
        // 1 - 0.05^(1/n), rounded up: 0.09503, 0.02952, 0.00995.
        assert_eq!(upper_bound_zero_failures(30), "9.51");
        assert_eq!(upper_bound_zero_failures(100), "2.96");
        assert_eq!(upper_bound_zero_failures(300), "1.00");
    }
}
