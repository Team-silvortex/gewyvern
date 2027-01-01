//! Bounded text examples. Never alter the report, JSON output or assessment.
use gewyvern::evidence::{Assessment, CompletionCheck, CompletionRelation, TcpCounters};
use gewyvern_evidence::framed;

pub(super) fn comparison(check: &CompletionCheck, basis: &str) {
    let detail = count_detail(&check.relation, check.absolute_difference);
    println!(
        "  Client comparison: {} client vs {} observed completions ({basis}); {detail}.",
        check.client_completed, check.observed_completed
    );
}

pub(super) fn count_detail(relation: &CompletionRelation, difference: u64) -> String {
    match relation {
        CompletionRelation::Equal => "equal counts do not establish a one-to-one match".into(),
        CompletionRelation::ClientHigher => {
            format!("client higher by {difference} (not a loss count)")
        }
        CompletionRelation::ObservedHigher => {
            format!("observer higher by {difference} (not a loss count)")
        }
    }
}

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

/// Use only collector-declared gaps. A pending protocol boundary or an
/// unlinked application receipt cannot identify an affected capture row.
pub(super) fn capture_incomplete(counters: &TcpCounters, localized: bool) {
    if localized {
        println!(
            "  Capture incomplete: affected connections below. Counters are not request counts."
        );
    } else if counters != &TcpCounters::default() {
        println!("  Capture incomplete: counters only; no affected connection can be identified.");
    } else {
        println!("  Capture incomplete: no specific affected connection confirmed.");
    }
    tcp_counters(counters);
}

pub(super) fn capture_gaps<'a>(
    counters: &TcpCounters,
    indexes: &[usize],
    reason: impl Fn(usize) -> Option<&'a str>,
) {
    let affected = indexes
        .iter()
        .filter_map(|&i| reason(i).map(|why| (i, why)));
    let mut rows = varied(affected, [4], |&(_, why)| (0, why)).peekable();
    capture_incomplete(counters, rows.peek().is_some());
    for (i, why) in rows {
        println!("  connections[{i}]: {why} (gap)");
    }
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

/// Keep the existing limit per priority, but don't let the first repeated
/// outcome hide a different one later in the same group.
/// Works on nested rows without materializing every command in the report.
pub(super) fn varied<T, K: PartialEq, const N: usize>(
    items: impl IntoIterator<Item = T>,
    limits: [usize; N],
    classify: impl Fn(&T) -> (usize, K),
) -> impl Iterator<Item = T> {
    let mut groups: [(_, _, _); N] = std::array::from_fn(|_| (Vec::new(), Vec::new(), Vec::new()));
    for (i, item) in items.into_iter().enumerate() {
        let (level, key) = classify(&item);
        let Some((seen, first, rest)) = groups.get_mut(level) else {
            continue;
        };
        if first.len() == limits[level] {
            continue;
        }
        if !seen.contains(&key) {
            seen.push(key);
            first.push((i, item));
        } else if rest.len() < limits[level] {
            rest.push((i, item));
        }
    }
    groups
        .into_iter()
        .zip(limits)
        .flat_map(|((_, mut first, rest), limit)| {
            first.extend(rest.into_iter().take(limit - first.len()));
            first.sort_unstable_by_key(|(i, _)| *i);
            first
        })
        .map(|(_, item)| item)
}

pub(super) fn framed_gaps<C, R: framed::Connection, S>(report: &framed::Report<C, R, S>) {
    if let Some(c) = &report.counters
        && report.incomplete == Some(true)
    {
        capture_gaps(c, &report.gap_connection_indexes, |i| {
            let outcome = report.observations[i].outcome();
            (outcome != "framed").then_some(outcome)
        });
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

    #[test]
    fn variety_reserves_late_evidence_and_backfills_in_original_order() {
        let rows = [
            (1, 4),
            (0, 7),
            (0, 7),
            (1, 4),
            (0, 7),
            (0, 8),
            (0, 8),
            (2, 1),
        ];
        let picked: Vec<_> = varied(rows.into_iter().enumerate(), [3, 2], |&(_, row)| row)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(picked, [1, 2, 5, 0, 3]);
    }
}
