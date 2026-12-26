use super::super::machine;

type RefusalsByCode = std::collections::BTreeMap<u8, usize>;
type PublishesByQos = [usize; 3];
type Transactions = Vec<super::Transaction>;

#[cfg(test)]
mod tests;

machine::policy!(delivery, "mqtt_delivery", ());

impl Policy {
    #[inline]
    pub fn step(
        &self,
        event: Stage,
        value: Option<u8>,
        state: Option<State>,
        fact: impl FnMut(Fact) -> bool,
    ) -> Decision {
        self.select(event, value.map(u64::from), state, fact)
    }

    #[inline]
    pub fn control(&self, event: Stage, state: Option<State>) -> Decision {
        self.0
            .step(event.into(), None, state, (), false, |_| false)
            .unwrap_or_else(|| self.step(Stage::Control, None, state, |_| false))
    }
}
