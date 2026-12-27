//! An approved one-shot visit reads one immutable projection. A receipt
//! confirms the readback, never the health or completeness of the evidence.
use super::{Comparison, lese};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Card {
    Timeline,
}

impl Card {
    pub fn parse(name: &str) -> Option<Self> {
        (name == "timeline").then_some(Self::Timeline)
    }
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub card: Card,
    pub action: &'static str,
    #[serde(flatten)]
    pub status: Status,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Status {
    Verified {
        effects: u32,
        observations: u32,
        fuel_remaining: u64,
    },
    Unverified,
    Unavailable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema_version: u8,
    visit_id: String,
    card: String,
    action: String,
    readback: String,
    effects: u32,
    observations: u32,
    fuel_remaining: u64,
}

const ACTION: &str = "observe";

fn verify(bytes: &[u8], card: Card, visit: &str, current: &str) -> Status {
    let Ok(receipt) = serde_json::from_slice::<Receipt>(bytes) else {
        return Status::Unverified;
    };
    if !bytes.trim_ascii_start().starts_with(b"{")
        || receipt.schema_version != 1
        || receipt.visit_id != visit
        || Card::parse(&receipt.card) != Some(card)
        || receipt.action != ACTION
        || receipt.readback != current
        || receipt.effects != 2
        || receipt.observations != 1
        || receipt.fuel_remaining >= 10_000
    {
        return Status::Unverified;
    }
    Status::Verified {
        effects: receipt.effects,
        observations: receipt.observations,
        fuel_remaining: receipt.fuel_remaining,
    }
}

impl Comparison {
    pub fn with_harness(mut self, card: Option<Card>) -> Self {
        self.lese_harness = card.map(|card| Report {
            card,
            action: ACTION,
            status: self.visit(card).unwrap_or(Status::Unavailable),
        });
        self
    }

    fn visit(&self, card: Card) -> Option<Status> {
        let mut id = [0u8; 16];
        SystemRandom::new().fill(&mut id).ok()?;
        let visit = format!("{:032x}", u128::from_be_bytes(id));
        let current = match card {
            Card::Timeline => serde_json::to_string(&self.timeline).ok()?,
        };
        let request = json!({"schema_version":1, "visit_id":visit, "card":card,
            "proposal":{"action":ACTION, "target":card}, "value":current});
        let output = lese::invoke("harness-v1", request, 4096)?;
        Some(verify(&output, card, &visit, &current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_previous_visit_or_a_different_observation_cannot_confirm_this_one() {
        let expected = json!({"schema_version":1,"visit_id":"this_visit","card":"timeline",
            "action":"observe","readback":"value","effects":2,"observations":1,"fuel_remaining":9900});
        let check = |bytes: &[u8]| verify(bytes, Card::Timeline, "this_visit", "value");
        assert!(matches!(
            check(expected.to_string().as_bytes()),
            Status::Verified { .. }
        ));
        for (key, wrong) in [
            ("visit_id", json!("previous_visit")),
            ("card", json!("other")),
            ("card", json!({"timeline":null})),
            ("schema_version", json!(2)),
            ("action", json!("refresh")),
            ("readback", json!("different")),
            ("effects", json!(3)),
            ("observations", json!(0)),
            ("fuel_remaining", json!(10_000)),
            ("extra", json!(true)),
        ] {
            let mut candidate = expected.clone();
            candidate[key] = wrong;
            assert!(
                matches!(check(candidate.to_string().as_bytes()), Status::Unverified),
                "{key}"
            );
        }
        let duplicate = expected
            .to_string()
            .replacen('{', r#"{"readback":"other","#, 1);
        assert!(matches!(check(duplicate.as_bytes()), Status::Unverified));
        assert!(matches!(
            check(br#"{"status":"passed"}"#),
            Status::Unverified
        ));
    }
}
