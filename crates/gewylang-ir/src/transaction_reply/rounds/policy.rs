//! Classify a settled path, not the last stage visible at export time.
use super::{Claim, Offer, Origin, TransactionReplies};
use crate::{ChainPolicyReport, ChainWait, EventTime};
use core::time::Duration;

pub(super) fn classify<M, T: EventTime, S>(
    report: &mut ChainPolicyReport,
    replies: &TransactionReplies<M>,
    offers: &[Offer<S, T>],
    successors: &[Option<usize>],
    horizon: Option<T>,
) {
    let Some(rule) = &replies.follow else { return };
    let limit = report.timeout_ms.map(Duration::from_millis);
    // Only roots own a deadline. Each offer has at most one child and
    // child indices increase, so all root walks together are linear.
    for (root, first) in offers.iter().enumerate() {
        if !matches!(first.origin, Origin::First) {
            continue;
        }
        let expired = |at: T| limit.is_some_and(|d| at.saturating_elapsed(first.sent) > d);
        let mut breach = expired(first.at).then_some((1, ChainWait::AwaitReply));
        let mut round = 1;
        let mut current = root;
        loop {
            let next = round + 1;
            let (sent, received) = match offers[current].claim {
                Claim::Resolved {
                    index,
                    sent,
                    received,
                } => (sent, Some((index, received))),
                Claim::Waiting(sent) => (sent, None),
                Claim::Open => {
                    let timeout = horizon
                        .filter(|&end| expired(end))
                        .map(|_| breach.unwrap_or((next, ChainWait::AwaitRequest)));
                    report.observe(false, timeout);
                    break;
                }
                // Pending without a unique surviving request is not evidence of a wait.
                Claim::Ambiguous | Claim::Pending => break,
            };
            round = next;
            // The first excess request is sufficient, even if its response
            // cannot provide a marker for a subsequent wait.
            if report.max_rounds == Some((round - 1) as u64) {
                report.over_limit += 1;
            }
            if expired(sent) {
                breach.get_or_insert((round, ChainWait::AwaitRequest));
            }
            let Some((index, at)) = received else {
                let timeout = horizon
                    .filter(|&end| expired(end))
                    .map(|_| breach.unwrap_or((round, ChainWait::AwaitReply)));
                report.observe(false, timeout);
                break;
            };
            if expired(at) {
                breach.get_or_insert((round, ChainWait::AwaitReply));
            }
            let row = &replies.rows[index];
            if row.request != rule.request || row.reply != rule.reply {
                report.observe(true, breach);
                break;
            }
            // A continuation without a usable marker cannot identify its next wait.
            let Some(child) = successors[current] else {
                break;
            };
            current = child;
        }
    }
}
