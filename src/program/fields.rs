//! Host-approved, unsigned observation fields. No arbitrary byte offsets or
//! opaque exchange keys cross the language boundary.
use super::{FlowPredicate, ProgramRule};
use crate::ir::{SignalKind, UdpMessageKind};
use crate::ledger::{FactEnvelope, FactKind};
use gewylang_contract::BranchPlan;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Source {
    LocalPort,
    RemotePort,
    PacketLength,
    CoapMessageId(UdpMessageKind),
}

impl Source {
    fn compatible(self, other: Self) -> bool {
        use Source::*;
        matches!(
            (self, other),
            (LocalPort | RemotePort, LocalPort | RemotePort)
                | (PacketLength, PacketLength)
                | (CoapMessageId(_), CoapMessageId(_))
        )
    }

    fn resolve(rule: &ProgramRule, field: &str) -> Result<Self, &'static str> {
        if !matches!(
            rule.signal,
            Some(SignalKind::PacketObserved | SignalKind::DatagramObserved)
        ) {
            return Err("field references require packet or datagram observations");
        }
        match field {
            "local_port" => Ok(Self::LocalPort),
            "remote_port" => Ok(Self::RemotePort),
            "packet_len" => Ok(Self::PacketLength),
            "coap_message_id" => match rule.predicate {
                FlowPredicate::UdpMessageObserved { kind, .. } if kind.is_coap() => {
                    Ok(Self::CoapMessageId(kind))
                }
                _ => Err("coap_message_id requires a typed CoAP observation"),
            },
            _ => Err(
                "unknown observation field; expected local_port, remote_port, packet_len or coap_message_id",
            ),
        }
    }
}

#[derive(Default)]
pub(crate) struct FieldProjection<'a>(BTreeMap<(&'a str, &'a str), Source>);

impl<'a> FieldProjection<'a> {
    pub fn compile(plan: &'a BranchPlan, rules: &[ProgramRule]) -> Result<Self, &'static str> {
        let mut fields = Self::default();
        let mut resolve = |phase: &'a str, field: &'a str| {
            let rule = rules
                .iter()
                .find(|r| r.signal.is_some() && r.phase.as_deref() == Some(phase))
                .ok_or("field requires an emitting rule")?;
            if rule.dedupe {
                if !plan.partition().is_empty() {
                    return Err("partition requires non-deduplicating observations");
                }
                return Err("bind and compare require non-deduplicating observations");
            }
            let source = Source::resolve(rule, field)?;
            fields.0.insert((phase, field), source);
            Ok(source)
        };
        for field in plan.partition() {
            for phase in plan.phases() {
                resolve(phase, field)?;
            }
        }
        for (variable, phase, field) in plan.bindings() {
            let source = resolve(phase, field)?;
            for (target, current, _, name) in plan.comparisons() {
                if name == variable && !source.compatible(resolve(target, current)?) {
                    return Err("cannot compare observation fields of different kinds");
                }
            }
        }
        Ok(fields)
    }

    pub fn read(&self, fact: &FactEnvelope, phase: &str, field: &str) -> Option<u64> {
        let FactKind::PacketMeta(packet) = &fact.kind else {
            return None;
        };
        match self.0.get(&(phase, field))? {
            Source::LocalPort => packet.local_port.map(u64::from),
            Source::RemotePort => packet.remote_port.map(u64::from),
            Source::PacketLength => Some(u64::from(packet.tot_len)),
            Source::CoapMessageId(kind) => kind.coap_message_id(packet).map(u64::from),
        }
    }
}
