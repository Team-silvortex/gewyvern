//! Host field catalog. The language owns key composition and retry handling.
use crate::ir::{UdpMessageKind, UdpObservation};
use crate::ledger::PacketMetaFact;
use gewylang_contract::{RetryPolicy, TransactionPlan, TransactionPolicy};
use gewylang_ir::{KeyValue, TransactionKey, TransactionKeyPlan};

#[derive(Clone, Copy)]
enum Field {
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

pub(crate) struct UdpTransaction {
    pub policy: TransactionPolicy,
    key: TransactionKeyPlan<Field>,
}

impl UdpTransaction {
    pub fn compile(
        kind: UdpMessageKind,
        plan: Option<&TransactionPlan>,
    ) -> Result<Option<Self>, &'static str> {
        use Field::*;
        use RetryPolicy::*;
        use UdpMessageKind::*;
        const PORT: (&str, Field) = ("local_port", LocalPort);
        let (retry, required): (_, &[(&str, Field)]) = match kind {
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
            SsdpNotify | SyslogUdp | SipResponse | Sip4xx | Sip5xx | Sip6xx => return Ok(None),
        };
        let policy = plan.map_or_else(|| retry.into(), |p| p.policy);
        if retry == Ambiguous && policy.retry == Coalesce {
            return Err("transaction cannot coalesce requests without a reliable echoed key");
        }
        let key = TransactionKeyPlan::bind(plan, required, &[("remote_port", RemotePort)])?;
        Ok(Some(Self { policy, key }))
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
