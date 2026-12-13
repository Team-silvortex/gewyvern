//! Host field catalog. The language owns key composition and retry handling.
use crate::ir::{UdpMessageKind, UdpObservation};
use crate::ledger::PacketMetaFact;
use gewylang_contract::{RetryPolicy, TransactionPlan, TransactionPolicy};
use gewylang_ir::{KeyValue, ReplyPair, TransactionKey, TransactionKeyPlan, TransactionReplies};

#[derive(Clone, Copy)]
pub(crate) enum Field {
    LocalPort,
    RemotePort,
    CoapId,
    CoapToken,
    SipBranch,
    SipCallId,
    SipCseq,
    SsdpTarget,
    RadiusId,
}

impl Field {
    pub(crate) fn value_type(self) -> &'static str {
        match self {
            Self::CoapToken | Self::SipBranch | Self::SipCallId | Self::SsdpTarget => "opaque",
            Self::LocalPort | Self::RemotePort | Self::CoapId | Self::SipCseq | Self::RadiusId => {
                "u64"
            }
        }
    }
}

type KeyFields = &'static [(&'static str, Field)];

pub(crate) struct UdpTransactionSpec {
    pub retry: RetryPolicy,
    pub required: KeyFields,
    pub optional: KeyFields,
    pub timing: bool,
    pub follow: Option<[&'static str; 4]>,
}

pub(crate) struct UdpTransaction {
    pub policy: TransactionPolicy,
    pub supports_timing: bool,
    pub replies: TransactionReplies<u8>,
    key: TransactionKeyPlan<Field>,
}

impl UdpTransactionSpec {
    pub fn for_kind(kind: UdpMessageKind) -> Option<Self> {
        use Field::*;
        use RetryPolicy::*;
        use UdpMessageKind::*;
        const PORT: (&str, Field) = ("local_port", LocalPort);
        let (retry, required): (_, KeyFields) = match kind {
            CoapGet | CoapPost | CoapPut | CoapDelete => (
                Coalesce,
                &[("coap_message_id", CoapId), ("coap_token", CoapToken), PORT],
            ),
            SipRegister | SipInvite | SipBye => (
                Coalesce,
                &[
                    PORT,
                    ("sip_branch", SipBranch),
                    ("sip_call_id", SipCallId),
                    ("sip_cseq", SipCseq),
                ],
            ),
            SsdpDiscovery => (Coalesce, &[PORT, ("ssdp_target", SsdpTarget)]),
            RadiusAccess | RadiusDenied | RadiusChallenge => {
                (Ambiguous, &[PORT, ("radius_identifier", RadiusId)])
            }
            TftpRead | TftpWrite | TftpError | KerberosAs | KerberosTgs | KerberosAsError => {
                (Ambiguous, &[PORT])
            }
            SsdpNotify | SyslogUdp | SipResponse | Sip4xx | Sip5xx | Sip6xx => return None,
        };
        Some(Self {
            retry,
            required,
            optional: if required.len() < TransactionPlan::MAX_KEY_FIELDS {
                &[("remote_port", RemotePort)]
            } else {
                &[]
            },
            timing: kind != SsdpDiscovery,
            follow: matches!(kind, RadiusAccess | RadiusDenied | RadiusChallenge).then_some([
                "access_request",
                "access_challenge",
                "access_request",
                "radius_state",
            ]),
        })
    }
}

impl UdpTransaction {
    pub fn compile(
        kind: UdpMessageKind,
        plan: Option<&TransactionPlan>,
    ) -> Result<Option<Self>, &'static str> {
        let Some(spec) = UdpTransactionSpec::for_kind(kind) else {
            return Ok(None);
        };
        let policy = plan.map_or_else(|| spec.retry.into(), |p| p.policy);
        if spec.retry == RetryPolicy::Ambiguous && policy.retry == RetryPolicy::Coalesce {
            return Err("transaction cannot coalesce requests without a reliable echoed key");
        }
        let key = TransactionKeyPlan::bind(plan, spec.required, spec.optional)?;
        if let Some(rule) = plan.and_then(TransactionPlan::follow)
            && spec.follow != Some([&rule.request, &rule.reply, &rule.next_request, &rule.field])
        {
            return Err("follow marker is not available for this reply and successor");
        }
        let replies = TransactionReplies::bind(
            plan,
            kind.identity_pairs().iter().map(|pair| ReplyPair {
                request: pair.request,
                reply: pair.reply,
                selectable: pair.operation == Some(kind),
            }),
        )?;
        Ok(Some(Self {
            policy,
            supports_timing: spec.timing,
            key,
            replies,
        }))
    }

    pub fn project(
        &self,
        packet: &PacketMetaFact,
        observation: &UdpObservation<'_>,
    ) -> Option<TransactionKey> {
        use Field::*;
        use KeyValue::*;
        use UdpObservation::*;
        self.key.project(|field| {
            Some(match (field, observation) {
                (LocalPort, _) => Unsigned(packet.local_port?.into()),
                (RemotePort, _) => Unsigned(packet.remote_port?.into()),
                (CoapId, Coap { message_id, .. }) => Unsigned((*message_id).into()),
                (CoapToken, Coap { token, .. }) => Opaque(token),
                (SipBranch, Sip { branch, .. }) => Opaque(branch.as_bytes()),
                (SipCallId, Sip { call_id, .. }) => Opaque(call_id.as_bytes()),
                (SipCseq, Sip { number, .. }) => Unsigned((*number).into()),
                (SsdpTarget, Ssdp(target)) => Opaque(target),
                (RadiusId, Identity(header)) => Unsigned(header.identifier?.into()),
                _ => return None,
            })
        })
    }
}
