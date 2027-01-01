//! One VM request proposes one local desktop action. No controls or services are bound.
use leselang_vm::{
    embedding::{
        Arguments, Fuel, Host, HostBuilder, HostFailure, Limits, Poll, ScalarType as Type,
        ScalarValue as Scalar, parameter,
    },
    native::syntax::{Expression, parse},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub const REQUEST_BYTES: u64 = 8192;
const SOURCE_BYTES: usize = 1024;
const FUEL: u64 = 4096;
const GRANT: &str = "desktop.plan";
const FILTER_UNITS: usize = 128;
const PREFERENCE_BYTES: usize = 32;
const SOURCE_ID_BYTES: usize = 128;
const ID_HEX_DIGITS: usize = 32;
const CARD_PREFIX: char = 'c';
const ROW_PREFIX: char = 'r';
const DAEMON_PREFIX: char = 'd';
const INSTANCE_PREFIX: char = 'i';
const EDITOR_CONTROLS: [char; 3] = ['\t', '\n', '\r'];
const LAST_STEP: u64 = 6;
const REVIEW_SIDES: [&str; 2] = ["A", "B"];
const REVIEW_MODES: [&str; 2] = ["on", "off"];
const REVIEW_PROTOCOLS: [&str; 16] = [
    "off",
    "saved",
    "dns",
    "http",
    "http2",
    "grpc",
    "otlp",
    "redis",
    "postgres",
    "mysql",
    "memcached",
    "mqtt",
    "kafka",
    "amqp",
    "nats",
    "smtp",
];
// The primary report slot represents UDP for DNS. Only the UI resolves files.
const REVIEW_REPORT_SLOTS: [&str; 3] = ["report", "tcp", "status"];
const ALIAS_PART_BYTES: usize = 96;
const SINCE_MAX_MS: u64 = 253_402_300_799_999;
const SINCE_UTC: &str = "yyyy-MM-dd HH:mm:ss.fff";

#[derive(Clone, Copy)]
enum Input {
    Empty,
    HumanRequest,
    Filter,
    Step,
    Preference,
    PackSource,
    Card,
    Row,
    RuleSource,
    ReviewSide,
    ReviewSince,
    ReviewMode,
    ReviewAlias,
    ReviewRevision,
    ReviewProtocol,
    ReviewReportSlot,
    ReviewCount,
    ReviewLive,
    ReviewDaemon,
    ReviewInstance,
    ReviewDraft,
}

const OPERATIONS: [(&str, &str, Input); 83] = [
    ("hub-open-tutorial", "hub.open_tutorial", Input::Empty),
    ("hub-open-language", "hub.open_language", Input::Empty),
    ("hub-open-review", "hub.open_review", Input::Empty),
    ("hub-advanced", "hub.advanced", Input::Empty),
    ("hub-filter-focus", "hub.filter_focus", Input::Empty),
    ("hub-filter-set", "hub.filter_set", Input::Filter),
    ("hub-filter-clear", "hub.filter_clear", Input::Empty),
    ("hub-open-rule", "hub.open_rule", Input::Card),
    ("hub-open-daemon", "hub.open_daemon", Input::Card),
    ("hub-manage", "hub.manage", Input::Card),
    ("hub-open-runtime", "hub.open_runtime", Input::Row),
    ("hub-add-daemon", "hub.add_daemon", Input::Empty),
    ("hub-deploy-daemon", "hub.deploy_daemon", Input::Empty),
    ("hub-retire-daemon", "hub.retire_daemon", Input::Empty),
    (
        "hub-provision-runtime",
        "hub.provision_runtime",
        Input::Empty,
    ),
    ("hub-retire-runtime", "hub.retire_runtime", Input::Empty),
    ("hub-refresh", "hub.refresh", Input::Empty),
    ("hub-refresh-all", "hub.refresh_all", Input::Empty),
    ("hub-close", "hub.request_close", Input::HumanRequest),
    (
        "account-sign-in",
        "account.request_sign_in",
        Input::HumanRequest,
    ),
    (
        "account-cancel-sign-in",
        "account.request_cancel_sign_in",
        Input::HumanRequest,
    ),
    (
        "account-sign-out",
        "account.request_sign_out",
        Input::HumanRequest,
    ),
    ("tutorial-select", "tutorial.select", Input::Step),
    ("tutorial-previous", "tutorial.previous", Input::Empty),
    ("tutorial-next", "tutorial.next", Input::Empty),
    ("tutorial-close", "tutorial.close", Input::Empty),
    ("language-select", "language.select", Input::Preference),
    (
        "language-pack-source",
        "language.pack_source",
        Input::PackSource,
    ),
    (
        "language-pack-download",
        "language.pack_download",
        Input::Empty,
    ),
    (
        "language-pack-install",
        "language.pack_install",
        Input::Empty,
    ),
    ("language-pack-remove", "language.pack_remove", Input::Empty),
    ("language-apply", "language.apply", Input::Empty),
    ("language-cancel", "language.cancel", Input::Empty),
    ("rule-edit", "rule.edit", Input::RuleSource),
    ("rule-run", "rule.run", Input::Empty),
    ("rule-reset", "rule.reset", Input::Empty),
    ("rule-close", "rule.close", Input::Empty),
    ("review-pick-file", "review.pick_file", Input::ReviewSide),
    ("review-clear-file", "review.clear_file", Input::ReviewSide),
    ("review-since", "review.since", Input::ReviewSince),
    ("review-pick-rule", "review.pick_rule", Input::Empty),
    ("review-clear-rule", "review.clear_rule", Input::Empty),
    (
        "review-verify-records",
        "review.verify_records",
        Input::ReviewMode,
    ),
    (
        "review-pick-record",
        "review.pick_record",
        Input::ReviewSide,
    ),
    (
        "review-clear-record",
        "review.clear_record",
        Input::ReviewSide,
    ),
    ("review-alias", "review.alias", Input::ReviewAlias),
    ("review-revision", "review.revision", Input::ReviewRevision),
    ("review-compare", "review.compare", Input::Empty),
    (
        "review-compare-verify",
        "review.compare_verify",
        Input::Empty,
    ),
    ("review-run", "review.run", Input::Empty),
    ("review-continue", "review.continue", Input::Empty),
    ("review-why", "review.why", Input::Empty),
    ("review-previous", "review.previous", Input::Empty),
    ("review-take-over", "review.take_over", Input::Empty),
    ("review-hand-back", "review.hand_back", Input::Empty),
    ("review-end-takeover", "review.end_takeover", Input::Empty),
    ("review-protocol", "review.protocol", Input::ReviewProtocol),
    (
        "review-pick-report",
        "review.pick_report",
        Input::ReviewReportSlot,
    ),
    (
        "review-clear-report",
        "review.clear_report",
        Input::ReviewReportSlot,
    ),
    ("review-completed", "review.completed", Input::ReviewCount),
    ("review-secondary", "review.secondary", Input::ReviewCount),
    ("review-timeouts", "review.timeouts", Input::ReviewCount),
    (
        "review-retransmissions",
        "review.retransmissions",
        Input::ReviewCount,
    ),
    ("review-diagnose", "review.diagnose", Input::Empty),
    ("review-live", "review.live", Input::ReviewLive),
    (
        "review-select-daemon",
        "review.select_daemon",
        Input::ReviewDaemon,
    ),
    (
        "review-select-instance",
        "review.select_instance",
        Input::ReviewInstance,
    ),
    ("review-cancel", "review.cancel", Input::Empty),
    (
        "review-clear-previous",
        "review.clear_previous",
        Input::Empty,
    ),
    ("review-restart", "review.restart", Input::Empty),
    ("review-save", "review.request_save", Input::HumanRequest),
    (
        "review-restore",
        "review.request_restore",
        Input::HumanRequest,
    ),
    (
        "review-forget",
        "review.request_forget",
        Input::HumanRequest,
    ),
    ("review-cancel-run", "review.cancel_run", Input::Empty),
    ("review-planner", "review.planner", Input::Empty),
    (
        "review-set-key",
        "review.request_set_key",
        Input::HumanRequest,
    ),
    ("review-prepare", "review.prepare", Input::Empty),
    ("review-fresh", "review.fresh", Input::Empty),
    (
        "review-generate",
        "review.request_generate",
        Input::HumanRequest,
    ),
    ("review-draft", "review.draft", Input::ReviewDraft),
    ("review-check", "review.check", Input::Empty),
    (
        "review-approve",
        "review.request_approve",
        Input::HumanRequest,
    ),
    ("review-local-work", "review.local_work", Input::Empty),
];

fn lower_hex_id(value: &str) -> bool {
    value.len() == ID_HEX_DIGITS
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// Includes system, pt-BR, local-orchestra and daemon-<id>. Availability is a UI decision.
fn identifier(value: &str, limit: usize, punctuation: &[u8]) -> bool {
    value.len() <= limit
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || punctuation.contains(&b))
}

fn review_alias(value: &str) -> bool {
    let part = |s: &str| identifier(s, ALIAS_PART_BYTES, b"_.-");
    value
        .split_once('/')
        .is_some_and(|(a, b)| part(a) && part(b))
}

fn canonical_u64(value: &str) -> Option<u64> {
    value.parse::<u64>().ok().filter(|n| n.to_string() == value)
}

// Match SavedEvidenceClient's canonical milliseconds and the window's exact UTC formats.
fn review_since(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    if !value.contains('-') {
        return canonical_u64(value).is_some_and(|ms| ms <= SINCE_MAX_MS);
    }

    let stamp = value.strip_suffix(" UTC").unwrap_or(value);
    if !matches!(stamp.len(), 19 | 23)
        || !stamp.bytes().zip(SINCE_UTC.bytes()).all(|(byte, part)| {
            if part.is_ascii_alphabetic() {
                byte.is_ascii_digit()
            } else {
                byte == part
            }
        })
    {
        return false;
    }
    let number = |s: &str| s.parse::<u16>().expect("checked fixed-width ASCII digits");
    let year = number(&stamp[..4]);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match number(&stamp[5..7]) {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year >= 1970
        && (1..=days).contains(&number(&stamp[8..10]))
        && number(&stamp[11..13]) < 24
        && number(&stamp[14..16]) < 60
        && number(&stamp[17..19]) < 60
}

#[derive(Default)]
struct Proposal {
    action: &'static str,
    value: String,
    side: Option<String>,
}

impl Input {
    fn signature(self) -> &'static [(&'static str, Type)] {
        match self {
            Self::Empty | Self::HumanRequest => &[],
            Self::Filter => &[("text", Type::String)],
            Self::Step => &[("step", Type::Integer)],
            Self::Preference => &[("preference", Type::String)],
            Self::PackSource | Self::RuleSource => &[("source", Type::String)],
            Self::Card => &[("card", Type::String)],
            Self::Row => &[("row", Type::String)],
            Self::ReviewSide => &[("side", Type::String)],
            Self::ReviewSince
            | Self::ReviewLive
            | Self::ReviewDraft
            | Self::ReviewProtocol
            | Self::ReviewReportSlot
            | Self::ReviewCount => &[("value", Type::String)],
            Self::ReviewMode => &[("mode", Type::String)],
            Self::ReviewAlias
            | Self::ReviewRevision
            | Self::ReviewDaemon
            | Self::ReviewInstance => &[("side", Type::String), ("value", Type::String)],
        }
    }

    fn proposal(self, action: &'static str, args: &Arguments) -> Option<Proposal> {
        let signature = self.signature();
        if args.iter().len() != signature.len() {
            return None;
        }
        let (side, value) = match signature {
            [] => (None, String::new()),
            [(key, _)] => (None, self.value(args.get(key)?)?),
            [("side", _), ("value", _)] => (
                Some(Self::ReviewSide.value(args.get("side")?)?),
                self.value(args.get("value")?)?,
            ),
            _ => return None,
        };
        Some(Proposal {
            action,
            value,
            side,
        })
    }

    fn value(self, scalar: &Scalar) -> Option<String> {
        match (self, scalar) {
            (Self::Step, Scalar::Integer(n)) if (1..=LAST_STEP).contains(n) => Some(n.to_string()),
            (Self::Filter, Scalar::String(s))
                if !s.is_empty()
                    && s.encode_utf16().count() <= FILTER_UNITS
                    && !s.chars().any(char::is_control) =>
            {
                Some(s.clone())
            }
            (Self::Preference, Scalar::String(s)) if identifier(s, PREFERENCE_BYTES, b"-_") => {
                Some(s.clone())
            }
            (Self::PackSource, Scalar::String(s)) if identifier(s, SOURCE_ID_BYTES, b"-_") => {
                Some(s.clone())
            }
            // Only the UI knows whether a well-formed handle is still current.
            (Self::Card, Scalar::String(s))
                if s.strip_prefix(CARD_PREFIX).is_some_and(lower_hex_id) =>
            {
                Some(s.clone())
            }
            (Self::Row, Scalar::String(s))
                if s.strip_prefix(ROW_PREFIX).is_some_and(lower_hex_id) =>
            {
                Some(s.clone())
            }
            (Self::ReviewDaemon, Scalar::String(s))
                if s.strip_prefix(DAEMON_PREFIX).is_some_and(lower_hex_id) =>
            {
                Some(s.clone())
            }
            (Self::ReviewInstance, Scalar::String(s))
                if s.strip_prefix(INSTANCE_PREFIX).is_some_and(lower_hex_id) =>
            {
                Some(s.clone())
            }
            // Both editors accept unfinished literal data, bounded by the outer source.
            (Self::RuleSource | Self::ReviewDraft, Scalar::String(s))
                if s.chars()
                    .all(|c| !c.is_control() || EDITOR_CONTROLS.contains(&c)) =>
            {
                Some(s.clone())
            }
            (Self::ReviewSide, Scalar::String(s)) if REVIEW_SIDES.contains(&s.as_str()) => {
                Some(s.clone())
            }
            (Self::ReviewSince, Scalar::String(s)) if review_since(s) => Some(s.clone()),
            (Self::ReviewMode | Self::ReviewLive, Scalar::String(s))
                if REVIEW_MODES.contains(&s.as_str()) =>
            {
                Some(s.clone())
            }
            (Self::ReviewAlias, Scalar::String(s)) if review_alias(s) => Some(s.clone()),
            (Self::ReviewRevision, Scalar::String(s))
                if canonical_u64(s).is_some_and(|n| n > 0) =>
            {
                Some(s.clone())
            }
            (Self::ReviewProtocol, Scalar::String(s)) if REVIEW_PROTOCOLS.contains(&s.as_str()) => {
                Some(s.clone())
            }
            (Self::ReviewReportSlot, Scalar::String(s))
                if REVIEW_REPORT_SLOTS.contains(&s.as_str()) =>
            {
                Some(s.clone())
            }
            (Self::ReviewCount, Scalar::String(s))
                if s.is_empty() || canonical_u64(s).is_some() =>
            {
                Some(s.clone())
            }
            _ => None,
        }
    }
}

pub fn catalog() -> Value {
    let operations: Vec<_> = OPERATIONS
        .into_iter()
        .map(|(id, name, input)| {
            let parameters: Vec<_> = input
                .signature()
                .iter()
                .map(|(key, ty)| json!({"name":key, "type":ty, "required":true}))
                .collect();
            let mut operation = json!({"id":id, "name":name, "parameters":parameters});
            if matches!(input, Input::HumanRequest) {
                // The desktop must ask the person. A plan never supplies their answer.
                operation["requires_human_confirmation"] = Value::Bool(true);
            }
            operation
        })
        .collect();
    json!({
        "schema_version":1, "profile":"leserpent.desktop", "operations":operations,
        "limits":{
            "request_bytes":REQUEST_BYTES, "source_bytes":SOURCE_BYTES, "fuel":FUEL,
            "requests":1, "filter_utf16_units":FILTER_UNITS, "step_min":1, "step_max":LAST_STEP,
            "preference_bytes":PREFERENCE_BYTES, "source_id_bytes":SOURCE_ID_BYTES,
            "card_prefix":CARD_PREFIX, "row_prefix":ROW_PREFIX,
            "handle_lower_hex_digits":ID_HEX_DIGITS, "rule_allowed_controls":EDITOR_CONTROLS,
            "review_daemon_prefix":DAEMON_PREFIX, "review_instance_prefix":INSTANCE_PREFIX,
            "review_live_modes":REVIEW_MODES, "review_draft_allowed_controls":EDITOR_CONTROLS,
            "review_verify_modes":REVIEW_MODES, "review_alias_part_bytes":ALIAS_PART_BYTES,
            "review_revision_min":"1", "review_revision_max":u64::MAX.to_string(),
            "review_sides":REVIEW_SIDES, "review_since_max_ms":SINCE_MAX_MS,
            "review_since_utc":"yyyy-MM-dd HH:mm:ss[.fff][ UTC]", "review_since_clear":"",
            "review_protocols":REVIEW_PROTOCOLS, "review_report_slots":REVIEW_REPORT_SLOTS,
            "review_count_min":"0", "review_count_max":u64::MAX.to_string(), "review_count_clear":""
        }
    })
}

fn host(name: &str, input: Input) -> Option<Host<'static>> {
    // The full catalog exceeds the VM's default 64 slots. Bind only the one
    // allowlisted callee from the direct-call AST, without raising VM limits.
    let mut builder = HostBuilder::with_limits(Limits {
        max_source_bytes: SOURCE_BYTES,
        ..Limits::default()
    });
    let parameters = input
        .signature()
        .iter()
        .map(|&(key, ty)| parameter(key, ty))
        .collect();
    builder
        .register(name, parameters, Type::Boolean, GRANT, |_, fuel| {
            fuel.charge(1)
                .map_err(|_| HostFailure::Failed("fuel".into()))?;
            Ok(Scalar::Boolean(true))
        })
        .ok()?;
    Some(builder.build())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    schema_version: u8,
    request_id: String,
    source: String,
}

impl Request {
    pub fn plan(&self) -> Option<Value> {
        if self.schema_version != 1
            || !lower_hex_id(&self.request_id)
            || self.source.len() > SOURCE_BYTES
        {
            return None;
        }
        let (status, proposal) = match propose(&self.source) {
            Ok(proposal) => ("planned", proposal),
            Err(status) => (status, Proposal::default()),
        };
        let mut reply = json!({
            "schema_version":1, "request_id":self.request_id, "status":status,
            "action":proposal.action, "value":proposal.value
        });
        if let Some(side) = proposal.side {
            reply["side"] = Value::String(side);
        }
        Some(reply)
    }
}

fn propose(source: &str) -> Result<Proposal, &'static str> {
    // Restrict the native AST, including dead branches. Never form a plan from syntax alone.
    let syntax = parse(source);
    if !syntax.diagnostics.is_empty() {
        return Err("compile_error");
    }
    let main = syntax.function.ok_or("compile_error")?;
    let Expression::Call {
        callee, arguments, ..
    } = main.body
    else {
        return Err("denied");
    };
    let (id, name, input) = OPERATIONS
        .into_iter()
        .find(|(_, name, _)| *name == callee)
        .ok_or("denied")?;
    if main.name != "main"
        || !main.parameters.is_empty()
        || !syntax.helpers.is_empty()
        // Keep single-argument mistakes as VM compile errors, even on zero-argument calls.
        || arguments.len() > input.signature().len().max(1)
        || arguments.iter().any(|arg| {
            !matches!(
                arg.value,
                Expression::String { .. } | Expression::Integer { .. }
            )
        })
    {
        return Err("denied");
    }

    let host = host(name, input).ok_or("execution_error")?;
    let program = host
        .compile(source, &[GRANT])
        .map_err(|_| "compile_error")?;
    let mut session = host
        .start(&program, &[GRANT], Fuel::new(FUEL))
        .map_err(|_| "execution_error")?;
    let Ok(Poll::Request(request)) = session.poll() else {
        return Err("execution_error");
    };
    if request.operation() != name {
        return Err("denied");
    }
    let proposal = input
        .proposal(id, request.arguments())
        .ok_or("invalid_argument")?;
    let permission = session.authorize(request).map_err(|_| "denied")?;
    let receipt = session
        .dispatch(permission)
        .map_err(|_| "execution_error")?;
    session.accept(receipt).map_err(|_| "execution_error")?;
    match session.poll() {
        Ok(Poll::Value(Scalar::Boolean(true))) => Ok(proposal),
        _ => Err("execution_error"),
    }
}
