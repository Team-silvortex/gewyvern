use super::{CompilerFinding, Draft, Report};
use crate::dsl;
use crate::ir::{FlowPredicate, SignalKind, UdpMessageKind};
use crate::ledger::PacketDir;
use crate::program::{ProgramModel, UdpTransactionSpec};
use crate::template::WindowProfile;
use gewylang_contract::{Completion, RetryPolicy, TransactionPlan};
use gewylang_syntax::{PipelineCall, is_pipeline_identifier};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    step: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default, deserialize_with = "super::unique_fields")]
    options: BTreeMap<String, Value>,
}

impl Step {
    pub(super) fn call(&self, i: usize) -> Result<PipelineCall, &'static str> {
        match self.step.as_str() {
            "sequence" | "transaction" | "branch" | "key" | "reply" | "follow" | "assert"
            | "timing" | "when" | "optional" | "repeat" | "partition" | "bind" | "compare" => {}
            _ => return Err("Expected a completion, timing or dependent step."),
        }
        let mut args = Vec::new();
        for atom in &self.args {
            if !atom.split('.').all(is_pipeline_identifier) {
                return Err("Positional arguments must be bare atom names.");
            }
            args.push(format!(":{atom}"));
        }
        for (name, value) in &self.options {
            if !is_pipeline_identifier(name) {
                return Err("Invalid option name.");
            }
            if name == "overflow" {
                let Some(atom) = value.as_str().filter(|v| is_pipeline_identifier(v)) else {
                    return Err("Overflow must be a bare policy name.");
                };
                args.push(format!("overflow: :{atom}"));
            } else {
                let Some(n) = value.as_u64() else {
                    return Err("Numeric options must be unsigned integers.");
                };
                args.push(format!("{name}: {n}"));
            }
        }
        // A synthetic line is a one-based JSON step index, never a source location.
        Ok(PipelineCall {
            name: self.step.clone(),
            line_no: i + 1,
            column_no: 1,
            arg_columns: vec![1; args.len()],
            args,
        })
    }
}

fn path(draft: &Draft, name: &str) -> String {
    draft
        .steps
        .iter()
        .position(|s| s.step == name)
        .map_or_else(|| "/steps".into(), |i| format!("/steps/{i}"))
}

pub(super) fn check(
    draft: &Draft,
    model: &mut ProgramModel,
    window: &WindowProfile,
    indices: &[usize],
    report: &mut Report,
) {
    if draft
        .operation
        .as_deref()
        .is_some_and(|s| !s.split('.').all(is_pipeline_identifier))
        || (!draft.steps.is_empty() && draft.operation.is_none())
    {
        report.issue(
            "invalid_operation",
            "/operation",
            "Completion needs a named operation.",
            "Supply a bare operation ID. For transactions query catalog transactions.",
            Value::Null,
        );
    }
    if draft.steps.is_empty() {
        return;
    }
    let mut calls = Vec::new();
    for (i, step) in draft.steps.iter().enumerate() {
        match step.call(i) {
            Ok(call) => calls.push(call),
            Err(msg) => report.issue(
                "invalid_step",
                format!("/steps/{i}"),
                msg,
                "Check catalog constraints; use args for atoms and options for keywords.",
                Value::Null,
            ),
        }
    }
    if calls.len() != draft.steps.len() {
        return;
    }
    if let Err(err) = dsl::lower_completion_calls(calls, model) {
        let index = err.line().and_then(|n| n.checked_sub(1));
        let step = index.and_then(|i| draft.steps.get(i));
        report.issue("step_constraint", index.map_or_else(|| "/steps".into(), |i| format!("/steps/{i}")),
            CompilerFinding::from(&err).message,
            "Check the indicated step's arguments, limits and preceding steps in catalog constraints.",
            json!({"step":step.map(|s| &s.step)}));
        return;
    }
    if let Some(ms) = model.timeout_ms.filter(|&ms| !window.accepts_timeout(ms)) {
        report.issue(
            "timeout_window",
            path(draft, "timing"),
            "Timeout exceeds the observation window.",
            "Reduce timeout_ms or increase window_ms.",
            json!({"timeout_ms":ms,"window_ms":window.duration_ms}),
        );
    }
    let start = report.findings.len();
    let (policy, phases) = match &model.completion {
        Some(Completion::Transaction(plan)) => {
            if let Some(ms) = plan
                .follow()
                .and_then(|f| f.required_window_ms())
                .filter(|&ms| !window.accepts_timeout(ms))
            {
                report.issue(
                    "chain_window",
                    path(draft, "follow"),
                    "Chain timeout or assertion exceeds the window.",
                    "Increase window_ms or reduce the chain budgets.",
                    json!({"required_ms":ms,"window_ms":window.duration_ms}),
                );
            }
            transaction(draft, model, plan, indices, report);
            ("transaction", &[][..])
        }
        Some(Completion::Sequence { phases, .. }) => ("sequence", phases.as_slice()),
        Some(Completion::Branch(branch)) => ("branch", branch.phases()),
        None => return,
    };
    if let Err(message) = model.resolve_completion()
        && report.findings.len() == start
    {
        let missing = phases
            .iter()
            .filter(|name| {
                !model
                    .rules
                    .iter()
                    .any(|r| r.signal.is_some() && r.phase.as_ref() == Some(*name))
            })
            .collect::<Vec<_>>();
        let suggestion = if policy == "transaction" {
            "Check reply pairs and follow markers; use unique send and receive phases in one module."
        } else {
            "Give each declared phase one emitting observation in the same module; check scope and order."
        };
        report.issue(
            "completion_constraint",
            path(draft, policy),
            message,
            suggestion,
            json!({"policy":policy,"missing_phases":missing}),
        );
    }
}

fn transaction(
    draft: &Draft,
    model: &ProgramModel,
    plan: &TransactionPlan,
    indices: &[usize],
    report: &mut Report,
) {
    let Some((kind, spec)) = draft
        .operation
        .as_deref()
        .and_then(UdpMessageKind::from_label)
        .and_then(|kind| UdpTransactionSpec::for_kind(kind).map(|spec| (kind, spec)))
    else {
        report.issue(
            "unpaired_operation",
            "/operation",
            "No paired transaction for this operation.",
            "Choose an operation from catalog transactions or omit transaction.",
            Value::Null,
        );
        return;
    };
    if !matches!(
        model.udp_phases(kind),
        Some(gewylang_ir::ObservationPhases::Exchange { .. })
    ) {
        let missing = [
            (PacketDir::Egress, "local_to_remote"),
            (PacketDir::Ingress, "remote_to_local"),
        ]
        .into_iter()
        .filter_map(|(dir, label)| {
            let present = model.rules.iter().any(|r| {
                r.signal == Some(SignalKind::DatagramObserved)
                    && r.predicate == FlowPredicate::UdpMessageObserved { dir, kind }
            });
            (!present).then(|| format!("udp_message_observed:{label}:{}", kind.label()))
        })
        .collect::<Vec<_>>();
        report.issue(
            "transaction_phases",
            "/observations",
            "Cannot resolve a unique send/receive pair.",
            "Emit datagram_observed once per direction with distinct phase names and the same mod.",
            json!({"missing_predicates":missing,"stage":"datagram_observed"}),
        );
    }
    if spec.retry == RetryPolicy::Ambiguous && plan.policy.retry == RetryPolicy::Coalesce {
        let step = path(draft, "transaction");
        if let Some(candidate) = &mut report.candidate {
            candidate.replace(&format!("{step}/args/0"), json!("ambiguous"));
        }
        report.issue(
            "unsupported_retry",
            step,
            "This operation cannot coalesce retries.",
            "Use the ambiguous policy.",
            json!({"retry":"ambiguous"}),
        );
    }
    if !spec.timing && model.timeout_ms.is_some() {
        report.issue(
            "unsupported_timing",
            path(draft, "timing"),
            "Operation does not support transaction timing.",
            "Remove timing for this operation.",
            Value::Null,
        );
    }
    let mut required = spec
        .required
        .iter()
        .map(|f| f.0.to_owned())
        .collect::<Vec<_>>();
    required.sort_unstable();
    let key = plan.key();
    let missing = required
        .iter()
        .filter(|name| !key.is_empty() && !key.contains(name))
        .collect::<Vec<_>>();
    let unsupported = key
        .iter()
        .filter(|name| !required.contains(name) && !spec.optional.iter().any(|(n, _)| n == *name))
        .collect::<Vec<_>>();
    if !missing.is_empty() || !unsupported.is_empty() {
        let step = path(draft, "key");
        if let Some(candidate) = &mut report.candidate
            && let Some(original) = draft.steps.iter().find(|s| s.step == "key")
        {
            // The contract sorts keys for matching. Minimize the diff in the author's order.
            let fields = original
                .args
                .iter()
                .filter(|name| !unsupported.contains(name))
                .chain(missing.iter().copied())
                .collect::<Vec<_>>();
            candidate.replace(&format!("{step}/args"), json!(fields));
        }
        report.issue("transaction_key", step, "Explicit key does not match the operation.",
            "Include all required fields and remove unsupported fields, or omit key for the default.",
            json!({"missing":missing,"unsupported":unsupported,"required":required,
                "optional":spec.optional.iter().map(|f|f.0).collect::<Vec<_>>()}));
    } else {
        report.effective_key = Some(if key.is_empty() {
            required
        } else {
            key.to_owned()
        });
    }
    for (rule, index) in model.rules.iter().zip(indices) {
        if rule.dedupe
            && matches!(rule.predicate, FlowPredicate::UdpMessageObserved{kind:k,..} if k == kind)
        {
            let field = format!("/observations/{index}/dedupe");
            if let Some(candidate) = &mut report.candidate {
                candidate.replace(&field, json!(false));
            }
            report.issue(
                "transaction_dedupe",
                field,
                "Transaction observations cannot be deduplicated.",
                "Set dedupe to false.",
                Value::Null,
            );
        }
    }
}
