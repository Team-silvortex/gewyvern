use super::input::{Reply, Start};
use super::{
    Delivery, ExchangeSummary, InputError, Issue, Items, Link, Outcome, Position, Projection,
    Signal, Trace, policy::compiled,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize)]
pub struct Export {
    pub request_marker_index: usize,
    pub signal: Signal,
    pub link: Link,
    pub outcome: Outcome,
    pub sent_items: Option<Items>,
    pub accepted_items: Option<Items>,
    pub rejected_items: Option<Items>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<Response>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<Issue>,
}

#[derive(Debug, Serialize)]
pub struct Response {
    pub response_marker_index: usize,
    pub at: Position,
    pub partial_success_present: bool,
    pub message_present: bool,
    pub warning_only: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Marker {
    Request,
    Response,
}

#[derive(Debug, Serialize)]
pub struct Unlinked {
    pub marker: Marker,
    pub index: usize,
    pub at: Position,
    pub signal: Signal,
    pub issue: Issue,
}

#[derive(Debug, Default, Serialize)]
pub struct SignalTotals {
    pub requests: usize,
    pub known_sent_items: Items,
    pub known_accepted_items: Items,
    pub known_rejected_items: Items,
    pub unknown_sent_counts: usize,
    pub unknown_accepted_counts: usize,
    pub unknown_rejected_counts: usize,
}

impl Export {
    fn attach(&mut self, i: usize, reply: &Reply, rejected: Items) -> Result<(), InputError> {
        let message_present = reply
            .partial_success
            .as_ref()
            .is_some_and(|p| p.message_present);
        if self.sent_items.is_some_and(|sent| sent < rejected) {
            return Err(InputError::InvalidResponse(i));
        }
        self.response = Some(Response {
            response_marker_index: i,
            at: reply.at,
            partial_success_present: reply.partial_success.is_some(),
            message_present,
            warning_only: message_present && rejected.0 == 0,
        });
        self.issue = None;
        self.rejected_items = Some(rejected);
        self.accepted_items = self.sent_items.map(|sent| Items(sent.0 - rejected.0));
        compiled()
            .finish(rejected, self.accepted_items)
            .project(&mut self.outcome);
        Ok(())
    }
}

impl ExchangeSummary {
    fn count(&mut self, gaps: &mut Vec<usize>) {
        for index in 0..self.requests.len() {
            let action = self.apply(compiled().summary(self.requests[index].outcome, None));
            let export = &self.requests[index];
            let link = &export.link;
            let http_200 = link.http_status == Some(200);
            self.http_200 += usize::from(http_200);
            // Keep the raw code on the link, but don't credit an ambiguous
            // RPC to this export, just as for http_200_grpc_error_indexes.
            self.grpc_ok +=
                usize::from(link.grpc_status == Some(0) && link.delivery != Delivery::Ambiguous);
            self.transport_success += usize::from(link.delivery == Delivery::Success);
            if http_200 && link.delivery == Delivery::GrpcError {
                self.http_200_grpc_error_indexes.push(index);
            }
            if export.rejected_items.is_some_and(|n| n.0 > 0) {
                self.transport_success_with_rejections.push(index);
            }
            self.warning_only +=
                usize::from(export.response.as_ref().is_some_and(|r| r.warning_only));
            if export.issue.is_some() || action.mark.is_some() {
                gaps.push(link.request_at.connection());
            }
            let totals = self.by_signal.entry(export.signal).or_default();
            totals.requests += 1;
            totals.known_sent_items.0 += export.sent_items.unwrap_or_default().0;
            totals.known_accepted_items.0 += export.accepted_items.unwrap_or_default().0;
            totals.known_rejected_items.0 += export.rejected_items.unwrap_or_default().0;
            totals.unknown_sent_counts += usize::from(export.sent_items.is_none());
            totals.unknown_accepted_counts += usize::from(export.accepted_items.is_none());
            totals.unknown_rejected_counts += usize::from(export.rejected_items.is_none());
        }
        gaps.extend(self.unlinked.iter().map(|u| u.at.connection()));
    }
}

pub fn read(
    links: &impl Projection,
    trace: Trace<'_>,
    gaps: &mut Vec<usize>,
) -> Result<ExchangeSummary, InputError> {
    let mut summary = ExchangeSummary::default();
    let Trace {
        requests: starts,
        responses: replies,
        ..
    } = trace;
    let mut requests = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (i, start) in starts.into_iter().enumerate() {
        let Start {
            at,
            signal,
            sent_items,
        } = start;
        if !links.valid_position(at) || !seen.insert(at) {
            return Err(InputError::InvalidRequest(i));
        }
        let resolved = match links.resolve(at, false) {
            Ok(r) => r,
            Err(issue) => {
                summary.unlinked.push(Unlinked {
                    marker: Marker::Request,
                    index: i,
                    at,
                    signal,
                    issue,
                });
                continue;
            }
        };
        if resolved.empty_request && sent_items.is_some_and(|n| n.0 > 0) {
            return Err(InputError::InvalidRequest(i));
        }
        let link = resolved.link;
        // A failed call gives no evidence of an exact dropped-item count.
        let outcome = compiled()
            .begin(link.delivery)
            .next
            .unwrap_or(Outcome::Unknown);
        requests.insert(
            at,
            Export {
                request_marker_index: i,
                signal,
                sent_items,
                link,
                outcome,
                accepted_items: None,
                rejected_items: None,
                response: None,
                issue: resolved.issue.or_else(|| {
                    (link.delivery == Delivery::Success).then_some(Issue::MissingResponse)
                }),
            },
        );
    }
    seen.clear();
    for (i, reply) in replies.into_iter().enumerate() {
        let at = reply.at;
        if !links.valid_position(at) || !seen.insert(at) {
            return Err(InputError::InvalidResponse(i));
        }
        let rejected = reply.rejected(i)?;
        let issue = match links.resolve(at, true) {
            Err(issue) => issue,
            Ok(r) => match requests.get_mut(&r.link.request_at) {
                None => Issue::NoRequest,
                Some(req) if req.signal != reply.signal => Issue::SignalMismatch,
                Some(_) if r.link.delivery != Delivery::Success => Issue::UnexpectedResponse,
                Some(req) => {
                    if let Some(issue) = r.issue {
                        issue
                    } else {
                        if (r.empty_response && reply.partial_success.is_some())
                            || (r.empty_request && rejected.0 > 0)
                        {
                            return Err(InputError::InvalidResponse(i));
                        }
                        req.attach(i, &reply, rejected)?;
                        continue;
                    }
                }
            },
        };
        summary.unlinked.push(Unlinked {
            marker: Marker::Response,
            index: i,
            at,
            signal: reply.signal,
            issue,
        });
    }
    summary.requests = requests.into_values().collect();
    summary.count(gaps);
    Ok(summary)
}
