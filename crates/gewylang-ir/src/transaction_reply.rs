//! Bounded reply dispatch. The host supplies a vocabulary of compatible pairs.
use crate::{EventTime, ReplyTerminal, TimingCollector, Transactions};
use alloc::{string::String, vec::Vec};
use gewylang_contract::{FollowRule, ReplyAction, ReplyRule, TransactionPlan};

mod rounds;
pub use rounds::{RoundMarker, TransactionRounds};

pub struct ReplyPair<'a, M> {
    pub request: (&'a str, M),
    pub reply: (&'a str, M),
    /// The host has evidence for this outcome in the current view.
    pub selectable: bool,
}

struct Row<M> {
    pair: (M, M),
    request: String,
    reply: String,
    rule: ReplyRule,
}

pub struct TransactionReplies<M> {
    rows: Vec<Row<M>>,
    follow: Option<FollowRule>,
}

impl<M: Copy + Eq> TransactionReplies<M> {
    /// An explicit table must cover every compatible pair, including results
    /// outside the selected view. Otherwise a stale request could match twice.
    pub fn bind<'a>(
        plan: Option<&TransactionPlan>,
        pairs: impl IntoIterator<Item = ReplyPair<'a, M>>,
    ) -> Result<Self, &'static str> {
        let declared = plan.map_or(0, |p| p.replies().len());
        let mut rows: Vec<Row<M>> = Vec::new();
        for pair in pairs {
            if rows.len() == TransactionPlan::MAX_REPLY_RULES {
                return Err("too many compatible reply pairs");
            }
            let (request, sent) = pair.request;
            let (reply, received) = pair.reply;
            if !gewylang_contract::valid_component_name(request)
                || !gewylang_contract::valid_component_name(reply)
            {
                return Err("invalid host reply pair name");
            }
            if rows.iter().any(|row| {
                row.pair == (sent, received) || (row.request == request && row.reply == reply)
            }) {
                return Err("duplicate host reply pair");
            }
            let rule = match plan {
                Some(plan) if declared != 0 => {
                    plan.replies()
                        .find(|&(a, b, _)| (a, b) == (request, reply))
                        .ok_or("reply rules must cover all compatible transaction pairs")?
                        .2
                }
                _ => ReplyRule {
                    action: if pair.selectable {
                        ReplyAction::Complete
                    } else {
                        ReplyAction::Consume
                    },
                    timeout_ms: None,
                },
            };
            if !pair.selectable && rule.action == ReplyAction::Complete {
                return Err("reply cannot complete an outcome outside this operation");
            }
            rows.push(Row {
                pair: (sent, received),
                request: request.into(),
                reply: reply.into(),
                rule,
            });
        }
        if declared != 0 && rows.len() != declared {
            return Err("unsupported transaction reply pair");
        }
        rows.sort_unstable_by(|a, b| (&a.request, &a.reply).cmp(&(&b.request, &b.reply)));
        Ok(Self {
            rows,
            follow: plan.and_then(TransactionPlan::follow).cloned(),
        })
    }

    pub fn timing<T: EventTime>(
        &self,
        timeout_ms: u64,
        end: Option<T>,
    ) -> Option<TimingCollector<T>> {
        let terminals = self
            .rows
            .iter()
            .map(|row| ReplyTerminal {
                request: row.request.clone(),
                reply: row.reply.clone(),
                action: row.rule.action.label().into(),
                timeout_ms: row.rule.timeout_ms.unwrap_or(timeout_ms),
                observed: 0,
                late: 0,
                total: None,
            })
            .collect();
        TimingCollector::for_replies(timeout_ms, end, terminals, self.follow.as_ref())
    }

    /// Incompatible replies leave the request pending. Both declared actions
    /// consume it exactly once, but only a complete pair returns its metadata.
    pub fn resolve<K: Ord, T: Ord, R>(
        &self,
        pending: &mut Transactions<K, T, (M, R)>,
        key: &K,
        at: T,
        reply: M,
    ) -> Option<R> {
        self.resolve_with(pending, key, at, reply, |_, _, _, _, _| {})
    }

    /// Use `rounds` instead for a follow rule: this interface has no markers.
    pub fn resolve_timed<K: Ord, T: EventTime, R>(
        &self,
        pending: &mut Transactions<K, T, (M, R)>,
        key: &K,
        at: T,
        reply: M,
        timer: &mut TimingCollector<T>,
    ) -> Option<R> {
        self.resolve_with(pending, key, at, reply, |index, row, sent, repeated, _| {
            if let Some(follow) = timer.follow_report() {
                follow.truncated = true;
            }
            if repeated {
                timer.coalesced();
            } else {
                timer.record_reply(index, (&row.request, &row.reply), row.rule, sent, at);
            }
        })
    }

    fn resolve_with<K: Ord, T: Ord, R>(
        &self,
        pending: &mut Transactions<K, T, (M, R)>,
        key: &K,
        at: T,
        reply: M,
        record: impl FnOnce(usize, &Row<M>, T, bool, &R),
    ) -> Option<R> {
        let mut index = None;
        let matched = pending.take_reply(key, at, |&(request, _)| {
            index = self
                .rows
                .iter()
                .position(|row| row.pair == (request, reply));
            index.is_some()
        })?;
        let index = index?;
        let row = &self.rows[index];
        record(index, row, matched.sent, matched.repeated, &matched.value.1);
        (row.rule.action == ReplyAction::Complete).then_some(matched.value.1)
    }

    pub fn finish_timing<K: Ord, T: EventTime, R>(
        &self,
        pending: Transactions<K, T, (M, R)>,
        timer: &mut TimingCollector<T>,
    ) {
        self.finish_with(pending, timer, |_, _| {});
    }

    fn finish_with<K: Ord, T: EventTime, R>(
        &self,
        pending: Transactions<K, T, (M, R)>,
        timer: &mut TimingCollector<T>,
        mut unanswered: impl FnMut(T, R),
    ) {
        pending.finish_with(timer, |timer, sent, (request, value)| {
            if let Some(row) = self.rows.iter().find(|row| row.pair.0 == request) {
                timer.wait_for_reply(&row.request, sent);
                unanswered(sent, value);
            } else {
                timer.truncate();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DefaultEventTime, Progress};
    use core::time::Duration;
    use gewylang_contract::{Completion, RetryPolicy};

    fn ms(n: u64) -> DefaultEventTime {
        DefaultEventTime::ORIGIN + Duration::from_millis(n)
    }

    fn transaction() -> TransactionPlan {
        let Completion::Transaction(plan) =
            Completion::parse("transaction", &["ambiguous"]).unwrap()
        else {
            panic!("expected transaction")
        };
        plan
    }

    fn bind(plan: Option<&TransactionPlan>) -> Result<TransactionReplies<u8>, &'static str> {
        TransactionReplies::bind(
            plan,
            [
                ReplyPair {
                    request: ("ask", 1),
                    reply: ("ok", 2),
                    selectable: true,
                },
                ReplyPair {
                    request: ("ask", 1),
                    reply: ("other", 3),
                    selectable: false,
                },
                ReplyPair {
                    request: ("read", 4),
                    reply: ("other", 3),
                    selectable: true,
                },
            ],
        )
    }

    #[test]
    fn only_compatible_replies_consume_and_only_selected_pairs_return_metadata() {
        let mut plan = transaction();
        plan.add_reply("read", "other", "complete").unwrap();
        plan.add_reply("ask", "other", "consume").unwrap();
        plan.add_reply("ask", "ok", "complete").unwrap();
        for rules in [bind(None).unwrap(), bind(Some(&plan)).unwrap()] {
            let mut tx = Transactions::new(RetryPolicy::Ambiguous);
            assert_eq!(tx.request(1, 2, (1, "first")), Progress::Pending);
            assert_eq!(tx.request(2, 2, (4, "second")), Progress::Pending);
            assert_eq!(rules.resolve(&mut tx, &1, 1, 3), None);
            assert_eq!(rules.resolve(&mut tx, &1, 3, 2), Some("first"));
            assert_eq!(rules.resolve(&mut tx, &1, 4, 2), None);
            assert_eq!(rules.resolve(&mut tx, &2, 5, 2), None);
            assert_eq!(rules.resolve(&mut tx, &2, 6, 3), Some("second"));
            assert_eq!(tx.request(1, 7, (1, "next")), Progress::Pending);
            assert_eq!(rules.resolve(&mut tx, &1, 8, 3), None);
            assert_eq!(rules.resolve(&mut tx, &1, 9, 2), None);
            assert_eq!(tx.request(1, 10, (4, "reuse")), Progress::Pending);
            assert_eq!(rules.resolve(&mut tx, &1, 11, 3), Some("reuse"));
        }
    }

    #[test]
    fn reply_matching_and_timing_share_one_consumption_and_distinct_deadlines() {
        let mut plan = transaction();
        plan.add_reply_with_timeout("ask", "ok", "complete", Some(10))
            .unwrap();
        plan.add_reply_with_timeout("ask", "other", "consume", Some(5))
            .unwrap();
        plan.add_reply("read", "other", "complete").unwrap();
        let rules = bind(Some(&plan)).unwrap();
        assert!(rules.timing(9, Some(ms(100))).is_none());
        let mut timer = rules.timing(50, Some(ms(100))).unwrap();
        let mut tx = Transactions::new(RetryPolicy::Ambiguous);
        for (key, request, time) in [
            (1, 1, 0),
            (2, 1, 0),
            (3, 4, 0),
            (4, 4, 49),
            (5, 1, 50),
            (6, 1, 60),
            (6, 1, 61),
            (7, 1, 80),
        ] {
            assert_eq!(tx.request(key, ms(time), (request, key)), Progress::Pending);
        }
        for (key, time, reply, selected) in [
            (3, 2, 2, None),
            (1, 10, 2, Some(1)),
            (2, 10, 3, None),
            (2, 11, 2, None),
            (3, 51, 3, Some(3)),
            (6, 62, 2, None),
            (7, 79, 2, None),
        ] {
            assert_eq!(
                rules.resolve_timed(&mut tx, &key, ms(time), reply, &mut timer),
                selected
            );
        }
        rules.finish_timing(tx, &mut timer);
        let mut report = timer.finish();
        assert!(report.valid());
        assert_eq!(
            (
                report.completed,
                report.late,
                report.pending,
                report.timed_out
            ),
            (2, 1, 1, 1)
        );
        assert_eq!((report.ambiguous, report.invalid_clock), (1, 1));
        let replies = report.replies.as_ref().unwrap();
        assert_eq!((replies.consumed, replies.consumed_late), (1, 1));
        assert_eq!(replies.waits["read"].timed_out, 1);
        assert_eq!(replies.waits["ask"].pending, 1);
        assert_eq!(
            replies
                .terminals
                .iter()
                .map(|t| (t.observed, t.late, t.timeout_ms))
                .collect::<Vec<_>>(),
            [(1, 0, 10), (1, 1, 5), (1, 1, 50)]
        );
        report.replies.as_mut().unwrap().terminals.swap(0, 1);
        assert!(!report.valid());
    }

    #[test]
    fn follow_is_portable_and_requires_two_resolved_transactions_in_one_scope() {
        let mut plan = transaction();
        plan.add_reply("ask", "ok", "complete").unwrap();
        plan.add_reply("ask", "other", "consume").unwrap();
        plan.add_reply("read", "other", "complete").unwrap();
        plan.set_follow("ask", "other", "read", "ref").unwrap();
        let replies = bind(Some(&plan)).unwrap();
        let marker = |scope, round_id| {
            Some(RoundMarker {
                scope,
                round_id,
                value: &[0, 255],
            })
        };
        for (scope, id, start, resolve, linked, ambiguous) in [
            (1, 2, 20, true, 1, 0),
            (2, 2, 20, true, 0, 0),
            (1, 1, 20, true, 0, 1),
            (1, 2, 9, true, 0, 1),
            (1, 2, 20, false, 0, 0),
        ] {
            let mut timer = replies.timing(100, Some(ms(200))).unwrap();
            let mut rounds = replies.rounds(plan.policy);
            assert_eq!(rounds.request(1, ms(0), 1, (), None), Progress::Pending);
            assert_eq!(
                rounds.resolve(&1, ms(10), 3, marker(1, 1), Some(&mut timer)),
                None
            );
            assert_eq!(
                rounds.request(2, ms(start), 4, (), marker(scope, id)),
                Progress::Pending
            );
            if resolve {
                assert_eq!(
                    rounds.resolve(&2, ms(30), 3, None, Some(&mut timer)),
                    Some(())
                );
            }
            rounds.finish_timing(&mut timer);
            let timing = timer.finish();
            assert!(timing.valid());
            assert_eq!(timing.timed_out, usize::from(!resolve));
            let f = timing.replies.unwrap().follow.unwrap();
            assert_eq!(
                (f.linked, f.ambiguous, f.max_rounds),
                (linked, ambiguous, 2 * linked)
            );
            let chains = f.chains.unwrap();
            assert_eq!(chains.completed, linked);
            // The successor reply has the same name but a different request kind.
            if linked != 0 {
                let terminal = &chains.terminals["other"];
                assert_eq!(terminal.total.as_ref().unwrap().p50_ns, 30_000_000);
                assert_eq!(terminal.wait_total.as_ref().unwrap().p50_ns, 10_000_000);
            }
        }
    }

    #[test]
    fn follow_budget_is_per_flow_and_does_not_truncate_single_round_samples() {
        let mut plan = transaction();
        plan.add_reply("ask", "ok", "complete").unwrap();
        plan.add_reply("ask", "other", "consume").unwrap();
        plan.add_reply("read", "other", "complete").unwrap();
        plan.set_follow("ask", "other", "ask", "ref").unwrap();
        let replies = bind(Some(&plan)).unwrap();
        let mut timer = replies.timing(10, None).unwrap();
        for count in [65u8, 2] {
            let mut rounds = replies.rounds(plan.policy);
            for i in 0..count {
                let id = u64::from(i);
                let before = [i];
                let after = [i + 1];
                let marker = |value| {
                    Some(RoundMarker {
                        scope: (),
                        round_id: id,
                        value,
                    })
                };
                assert_eq!(
                    rounds.request(i, ms(2 * id), 1, (), marker(&before)),
                    Progress::Pending
                );
                let _ = rounds.resolve(&i, ms(2 * id + 1), 3, marker(&after), Some(&mut timer));
            }
            rounds.finish_timing(&mut timer);
        }
        let t = timer.finish();
        assert!(t.valid() && !t.truncated);
        let replies = t.replies.unwrap();
        assert_eq!(replies.consumed, 67);
        assert_eq!(replies.terminals[1].total.as_ref().unwrap().samples, 67);
        let f = replies.follow.unwrap();
        assert!(f.truncated);
        assert_eq!((f.linked, f.max_rounds), (1, 2));
        assert!(f.chains.unwrap().wait.is_none());
    }

    #[test]
    fn reply_budget_is_shared_and_coalesced_retries_have_no_unique_clock() {
        let rules = bind(None).unwrap();
        let mut timer = rules.timing(50, None).unwrap();
        let mut tx = Transactions::new(RetryPolicy::Coalesce);
        assert_eq!(tx.request(1, ms(0), (1, ())), Progress::Pending);
        assert_eq!(tx.request(1, ms(1), (1, ())), Progress::Pending);
        assert_eq!(
            rules.resolve_timed(&mut tx, &1, ms(2), 2, &mut timer),
            Some(())
        );
        let half = crate::timing::SAMPLE_BUDGET / 2;
        for i in 0..=2 * half {
            assert_eq!(tx.request(1, ms(1), (1, ())), Progress::Pending);
            let _ = rules.resolve_timed(&mut tx, &1, ms(2), 2 + (i % 2) as u8, &mut timer);
        }
        rules.finish_timing(tx, &mut timer);
        let report = timer.finish();
        assert!(report.truncated && report.valid());
        assert_eq!((report.completed, report.coalesced), (half + 1, 1));
        let replies = report.replies.unwrap();
        assert_eq!(replies.consumed, half);
        assert!(replies.terminals.iter().all(|t| t.total.is_none()));
    }

    #[test]
    fn explicit_tables_are_bounded_and_cannot_omit_or_upgrade_other_replies() {
        let mut plan = transaction();
        plan.add_reply("ask", "ok", "complete").unwrap();
        assert!(plan.add_reply("ask", "ok", "consume").is_err());
        plan.add_reply("read", "other", "complete").unwrap();
        assert!(bind(Some(&plan)).is_err());
        let mut unsafe_selection = plan.clone();
        unsafe_selection
            .add_reply("ask", "other", "complete")
            .unwrap();
        assert!(bind(Some(&unsafe_selection)).is_err());
        plan.add_reply("ask", "other", "consume").unwrap();
        assert!(bind(Some(&plan)).is_ok());
        plan.add_reply("read", "ok", "consume").unwrap();
        assert!(bind(Some(&plan)).is_err());
        for i in 4..TransactionPlan::MAX_REPLY_RULES {
            plan.add_reply("ask", &alloc::format!("r{i}"), "consume")
                .unwrap();
        }
        assert!(plan.add_reply("ask", "extra", "consume").is_err());
    }
}
