//! Compile symbolic references to bounded per-cursor registers. Neither
//! registers nor candidate writes are part of the serializable outcome.
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use gewylang_contract::{BranchPlan, CompareOp};

#[derive(Default)]
pub(super) struct StageFields<'a> {
    checks: Vec<(&'a str, CompareOp, usize)>,
    writes: Vec<(&'a str, usize)>,
}

pub(super) fn compile<'a>(plan: &'a BranchPlan) -> BTreeMap<&'a str, StageFields<'a>> {
    let mut programs = BTreeMap::<_, StageFields>::new();
    for (slot, (variable, phase, field)) in plan.bindings().enumerate() {
        programs
            .entry(phase)
            .or_default()
            .writes
            .push((field, slot));
        for (target, field, op, reference) in plan.comparisons() {
            if variable == reference {
                programs
                    .entry(target)
                    .or_default()
                    .checks
                    .push((field, op, slot));
            }
        }
    }
    programs
}

#[derive(Default)]
pub(super) struct Registers {
    values: [u64; BranchPlan::MAX_BINDINGS],
    present: u8,
}

pub(super) enum Miss {
    Missing,
    Unequal,
}

impl StageFields<'_> {
    // Do not mutate the cursor until exactly one candidate has survived.
    pub fn evaluate(
        &self,
        registers: Option<&Registers>,
        mut read: impl FnMut(&str) -> Option<u64>,
    ) -> Result<Option<Registers>, Miss> {
        for &(field, op, slot) in &self.checks {
            let old = registers
                .filter(|r| r.present & (1 << slot) != 0)
                .ok_or(Miss::Missing)?;
            if !op.test(read(field).ok_or(Miss::Missing)?, old.values[slot]) {
                return Err(Miss::Unequal);
            }
        }
        if self.writes.is_empty() {
            return Ok(None);
        }
        let mut writes = Registers::default();
        for &(field, slot) in &self.writes {
            writes.values[slot] = read(field).ok_or(Miss::Missing)?;
            writes.present |= 1 << slot;
        }
        Ok(Some(writes))
    }
}

impl Registers {
    pub fn commit(&mut self, writes: Self) {
        for slot in 0..BranchPlan::MAX_BINDINGS {
            if writes.present & (1 << slot) != 0 {
                self.values[slot] = writes.values[slot];
            }
        }
        self.present |= writes.present;
    }
}
