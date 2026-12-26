//! Bounded text examples. Never alter the report, JSON output or assessment.
use gewyvern::evidence::{Assessment, TcpCounters};

pub(super) fn verdict<'a>(assessment: &Assessment, empty: &'a str, gaps: &'a str) -> &'a str {
    match assessment {
        Assessment::Observed => "observed",
        Assessment::Gaps => gaps,
        Assessment::NoObservations => empty,
    }
}

pub(super) fn tcp_counters(c: &TcpCounters) {
    println!(
        "  TCP: {} unanchored, {} missing cookie, {} admission failures, {} invalid packets",
        c.unanchored_payload_packets, c.missing_cookie, c.admission_failures, c.invalid_packets
    );
}

/// Keep only each priority's first examples, in input order. In particular
/// don't rebuild a nested stream of HTTP/2 points for every priority.
pub(super) fn ranked<T, const N: usize>(
    items: impl IntoIterator<Item = T>,
    limits: [usize; N],
    priority: impl Fn(&T) -> usize,
) -> impl Iterator<Item = T> {
    let mut buckets: [Vec<T>; N] = std::array::from_fn(|_| Vec::new());
    let mut remaining = limits.iter().sum::<usize>();
    if remaining == 0 {
        return buckets.into_iter().flatten();
    }
    for item in items {
        let level = priority(&item);
        if let Some(bucket) = buckets.get_mut(level)
            && bucket.len() < limits[level]
        {
            bucket.push(item);
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
    }
    buckets.into_iter().flatten()
}

pub(super) fn examples<'a, T, const N: usize>(
    items: &'a [T],
    limits: [usize; N],
    priority: impl Fn(&T) -> usize + 'a,
) -> impl Iterator<Item = (usize, &'a T)> {
    ranked(items.iter().enumerate(), limits, move |(_, item)| {
        priority(item)
    })
}

pub(super) fn gap_lines<'a>(indexes: &[usize], outcome: impl Fn(usize) -> &'a str) {
    for &i in indexes.iter().take(4) {
        println!("  connections[{i}]: {} (gap)", outcome(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_keep_input_indexes_and_stop_once_all_quotas_are_met() {
        let levels = [1, 1, 1, 0, 2, 0, 0, 1];
        let read = std::cell::Cell::new(0);
        let selected = examples(&levels, [2, 1, 1], |&level| {
            read.set(read.get() + 1);
            level
        })
        .collect::<Vec<_>>();
        assert_eq!(selected, [(3, &0), (5, &0), (0, &1), (4, &2)]);
        assert_eq!(read.get(), 6);
    }

    #[test]
    fn a_missing_or_disabled_group_does_not_donate_its_quota() {
        assert_eq!(
            ranked([1, 2, 2, 2, 0], [3, 0, 1], |n| *n).collect::<Vec<_>>(),
            [0, 2]
        );
        assert!(ranked(0..4, [0; 3], |_| unreachable!()).next().is_none());
    }
}
