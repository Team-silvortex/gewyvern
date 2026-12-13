use super::{FlowPredicate, ProgramModel, ProgramOperation};
use crate::ir::{SignalKind, TcpMessageKind, UdpMessageKind};
use crate::ledger::PacketDir;
use gewylang_contract::{Completion, RetryPolicy, SequenceScope};
use gewylang_ir::{ObservationPhases, ObservationRole, ObservationRule, observation_phases};

#[derive(Default)]
pub(crate) struct CompletionPlan<'a> {
    pub branch: Option<&'a gewylang_contract::BranchPlan>,
    pub sequence: Option<(SequenceScope, &'a [String])>,
    pub udp: Option<UdpPlan<'a>>,
}

pub(crate) struct UdpPlan<'a> {
    pub kind: UdpMessageKind,
    pub phases: Option<ObservationPhases<'a>>,
    pub retry: Option<RetryPolicy>,
}

impl CompletionPlan<'_> {
    pub fn timing(
        &self,
        timeout_ms: u64,
        end: Option<std::time::SystemTime>,
    ) -> Option<gewylang_ir::TimingCollector> {
        if let Some((_, phases)) = self.sequence {
            return gewylang_ir::TimingCollector::new(timeout_ms, end, phases);
        }
        let ObservationPhases::Exchange { send, receive } = self.udp.as_ref()?.phases? else {
            return None;
        };
        gewylang_ir::TimingCollector::new(timeout_ms, end, &[send, receive])
    }
}

impl ProgramModel {
    fn udp_phases(&self, kind: UdpMessageKind) -> Option<ObservationPhases<'_>> {
        observation_phases(self.rules.iter().filter(|r| r.signal.is_some()).map(|r| {
            let role = match (&r.predicate, &r.signal) {
                (
                    FlowPredicate::UdpMessageObserved {
                        dir,
                        kind: candidate,
                    },
                    Some(SignalKind::DatagramObserved),
                ) if *candidate == kind => Some(match dir {
                    PacketDir::Egress => ObservationRole::Send,
                    PacketDir::Ingress => ObservationRole::Receive,
                }),
                _ => None,
            };
            ObservationRule {
                module: r.module.as_deref(),
                phase: r.phase.as_deref(),
                role,
            }
        }))
    }

    // Resolve once per export. Validate again here because hosts can also
    // construct a program directly, without going through the DSL compiler.
    pub(crate) fn resolve_completion(&self) -> Result<CompletionPlan<'_>, &'static str> {
        let ProgramOperation::Custom(operation) = &self.operation else {
            return if self.completion.is_none() {
                Ok(CompletionPlan::default())
            } else {
                Err("completion requires a protocol operation")
            };
        };
        let kind = match operation.as_str() {
            "syslog_udp_message" => Some(UdpMessageKind::SyslogUdp),
            _ => UdpMessageKind::from_label(operation),
        };
        let mut plan = CompletionPlan {
            sequence: None,
            branch: None,
            udp: kind.map(|kind| UdpPlan {
                kind,
                phases: self.udp_phases(kind),
                retry: kind.retry_policy(),
            }),
        };
        match &self.completion {
            None => {}
            Some(Completion::Transaction(retry)) => {
                let Some(udp) = plan.udp.as_mut().filter(|udp| udp.retry.is_some()) else {
                    return Err("transaction requires a paired UDP message operation");
                };
                if *retry == RetryPolicy::Coalesce && udp.retry == Some(RetryPolicy::Ambiguous) {
                    return Err(
                        "transaction cannot coalesce requests without a reliable echoed key",
                    );
                }
                if !matches!(udp.phases, Some(ObservationPhases::Exchange { .. })) {
                    return Err(
                        "transaction requires unique send and receive phases in one module",
                    );
                }
                if self.rules.iter().any(|r| {
                    r.dedupe && matches!(r.predicate, FlowPredicate::UdpMessageObserved { kind, .. } if kind == udp.kind)
                }) {
                    return Err("transaction requires non-deduplicating observations");
                }
                // These adapters inspect extra outcomes or wildcard replies.
                // Do not time their selected stages as a direct one-to-one exchange.
                if self.timeout_ms.is_some()
                    && !matches!(
                        udp.kind,
                        UdpMessageKind::CoapGet
                            | UdpMessageKind::CoapPut
                            | UdpMessageKind::CoapPost
                            | UdpMessageKind::CoapDelete
                            | UdpMessageKind::TftpRead
                            | UdpMessageKind::TftpWrite
                            | UdpMessageKind::TftpError
                            | UdpMessageKind::SipRegister
                            | UdpMessageKind::SipInvite
                            | UdpMessageKind::SipBye
                    )
                {
                    return Err("timing requires a direct one-to-one transaction adapter");
                }
                udp.retry = Some(*retry);
            }
            Some(Completion::Branch(branch)) => {
                if self.timeout_ms.is_some() {
                    return Err("timing cannot be combined with branch");
                }
                if imap_messages(operation).is_some() {
                    return Err("IMAP requires the complete socket sequence");
                }
                self.validate_phases(branch.scope(), branch.phases(), None)?;
                plan.branch = Some(branch);
            }
            Some(Completion::Sequence { scope, phases }) => {
                let expected = imap_messages(operation);
                if let Some(kinds) = expected
                    && (*scope != SequenceScope::Socket || kinds.len() != phases.len())
                {
                    return Err("IMAP requires the complete socket sequence");
                }
                self.validate_phases(*scope, phases, expected)?;
                plan.sequence = Some((*scope, phases));
            }
        }
        Ok(plan)
    }

    fn validate_phases(
        &self,
        scope: SequenceScope,
        phases: &[String],
        expected: Option<&[TcpMessageKind]>,
    ) -> Result<(), &'static str> {
        let rules = self
            .rules
            .iter()
            .filter(|r| r.signal.is_some())
            .map(|r| (r.module.as_deref(), r.phase.as_deref(), r));
        gewylang_ir::validate_sequence(phases, rules, |i, rule| {
            if scope == SequenceScope::Socket
                && !matches!(
                    rule.signal,
                    Some(SignalKind::PacketObserved | SignalKind::DatagramObserved)
                )
            {
                return Err("socket sequence requires packet or datagram stages");
            }
            if let Some(kinds) = expected
                && !matches!(rule.predicate, FlowPredicate::TcpMessageObserved { kind } if kind == kinds[i])
            {
                return Err("IMAP sequence does not match the operation's message order");
            }
            Ok(())
        })
    }
}

// Protocol evidence cannot be weakened by declaring a shorter sequence.
fn imap_messages(operation: &str) -> Option<&'static [TcpMessageKind]> {
    use TcpMessageKind::*;
    match operation {
        "imap_auth" => Some(&[ImapBanner, ImapLogin, ImapLoginOk]),
        "imap_auth_denied" => Some(&[ImapBanner, ImapLogin, ImapLoginNo]),
        "imap_select" => Some(&[ImapBanner, ImapLogin, ImapLoginOk, ImapSelect, ImapSelectOk]),
        _ => None,
    }
}

impl UdpMessageKind {
    // An explicit policy may be stricter, never more optimistic than the key.
    fn retry_policy(self) -> Option<RetryPolicy> {
        use UdpMessageKind::*;
        match self {
            CoapGet | CoapPost | CoapPut | CoapDelete | SsdpDiscovery | SipRegister | SipInvite
            | SipBye => Some(RetryPolicy::Coalesce),
            TftpRead | TftpWrite | TftpError | KerberosAs | KerberosTgs | KerberosAsError
            | RadiusAccess | RadiusDenied | RadiusChallenge => Some(RetryPolicy::Ambiguous),
            SsdpNotify | SyslogUdp | SipResponse | Sip4xx | Sip5xx | Sip6xx => None,
        }
    }
}
