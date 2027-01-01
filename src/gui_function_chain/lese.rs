//! Source-backed Lese action coverage. Never an execution permission or a test result.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use silvortex_bounded_io::read_bounded_utf8_regular_file;

use super::{
    GuiFunctionChainCatalog, GuiOperationAudience, GuiSourceAnchor, MAX_CATALOG_BYTES, valid_date,
    validate_slug, validate_source_anchor,
};

pub const INVENTORY_PATH: &str = "project/status/leserpent-lese-operations.json";
const DESKTOP_ROOT: &str = "apps/leserpent-avalonia/src/Leserpent.Avalonia";
const PRODUCT_PROFILE: &str = "crates/leserpent-hir/src/leserpent_profile.rs";
const STANDALONE_ROOT: &str = "apps/leserpent-lese/src/";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeseInventory {
    schema_version: u32,
    as_of: String,
    desktop: Vec<DesktopGroup>,
    bindings: Vec<Binding>,
    product_session: Vec<ActionBinding>,
    desktop_bindings: DesktopBindings,
    observations: Vec<Observation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopGroup {
    area: String,
    source: String,
    actions: Vec<Action>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    id: String,
    group: Option<String>,
    entry: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopBindings {
    proof: GuiSourceAnchor,
    actions: Vec<ActionBinding>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionBinding {
    id: String,
    call: String,
    #[serde(default, deserialize_with = "present_parameter")]
    parameter: Option<Parameter>,
    #[serde(default, deserialize_with = "present_parameter")]
    parameters: Option<[Parameter; 2]>,
}

// Only omission means absent. An explicit null must not mask a second signature.
fn present_parameter<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Parameter {
    name: String,
    #[serde(rename = "type")]
    kind: ParameterType,
}

impl Parameter {
    fn is_string(&self, name: &str) -> bool {
        self.name == name && matches!(self.kind, ParameterType::String)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum ParameterType {
    String,
    Integer,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    id: String,
    call: String,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    profile: Option<&'static str>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    requires_human_confirmation: Option<bool>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    parameter: Option<Parameter>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    parameters: Option<[Parameter; 2]>,
    implementation: GuiSourceAnchor,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    route: Option<GuiSourceAnchor>,
    proof: GuiSourceAnchor,
}

impl ActionBinding {
    // The report stays independent of the product VM. Bind the complete tuple
    // in its source catalog and the matching native switch, not just the name.
    fn bind_session(self, errors: &mut Vec<String>) -> Binding {
        let request = self
            .call
            .split_once('.')
            .is_some_and(|(_, name)| name.starts_with("request_"));
        let grant = if request { "REQUEST" } else { "READ" };
        let input = match (&self.parameter, &self.parameters) {
            (None, None) => "NONE",
            (Some(param), None) if param.is_string("row") => "ROW",
            (Some(param), None) if param.is_string("command_id") => "COMMAND",
            _ => {
                errors.push(format!("invalid product Lese parameters: {}", self.id));
                "INVALID"
            }
        };
        Binding {
            profile: Some("product"),
            requires_human_confirmation: request.then_some(true),
            implementation: GuiSourceAnchor {
                path: PRODUCT_PROFILE.into(),
                contains: format!("(\"{}\", \"{}\", {input}, {grant})", self.id, self.call),
            },
            route: Some(GuiSourceAnchor {
                path: if self.call.starts_with("lifecycle.") {
                    format!("{DESKTOP_ROOT}/DesktopProductForm.cs")
                } else {
                    format!("{DESKTOP_ROOT}/RemoteMainWindow.Product.cs")
                },
                contains: format!("case \"{}\":", self.id),
            }),
            proof: GuiSourceAnchor {
                path: "crates/leserpentd/tests/product_lese.rs".into(),
                contains: "fn product_session_catalog_plans_exactly_one_visit_without_dispatch()"
                    .into(),
            },
            id: self.id,
            call: self.call,
            parameter: self.parameter,
            parameters: self.parameters,
        }
    }

    // Derive both anchors from the actual pair; an arbitrary probe must not count.
    fn bind(self, proof: &GuiSourceAnchor) -> Binding {
        let request_only = matches!(
            self.id.as_str(),
            "hub-close"
                | "account-sign-in"
                | "account-cancel-sign-in"
                | "account-sign-out"
                | "review-save"
                | "review-restore"
                | "review-forget"
                | "review-set-key"
                | "review-generate"
                | "review-approve"
        );
        Binding {
            profile: None,
            requires_human_confirmation: request_only.then_some(true),
            implementation: GuiSourceAnchor {
                path: format!("{STANDALONE_ROOT}desktop.rs"),
                contains: format!("\"{}\"", self.call),
            },
            route: Some(GuiSourceAnchor {
                path: if self.id.starts_with("review-") {
                    format!("{DESKTOP_ROOT}/SavedEvidenceWindow.Lese.cs")
                } else {
                    format!("{DESKTOP_ROOT}/DesktopLeseRoutes.cs")
                },
                contains: format!("case \"{}\":", self.id),
            }),
            id: self.id,
            call: self.call,
            parameter: self.parameter,
            parameters: self.parameters,
            proof: proof.clone(),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    control: String,
    field: String,
    source: GuiSourceAnchor,
}

#[derive(Serialize)]
pub struct LeseCoverage {
    schema_version: u32,
    pub as_of: String,
    pub target_percent: u8,
    pub scope_note: &'static str,
    pub product: CoverageCount,
    pub desktop: CoverageCount,
    pub desktop_areas: BTreeMap<String, CoverageCount>,
    pub desktop_groups: BTreeMap<String, CoverageCount>,
    pub operations: Vec<Operation>,
    observations: Vec<Observation>,
}

#[derive(Serialize)]
pub struct Operation {
    pub scope: &'static str,
    pub area: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub id: String,
    entry: GuiSourceAnchor,
    binding: Option<Binding>,
}

impl Operation {
    pub fn call(&self) -> Option<&str> {
        self.binding.as_ref().map(|b| b.call.as_str())
    }

    pub fn requires_human_confirmation(&self) -> bool {
        self.binding
            .as_ref()
            .is_some_and(|binding| binding.requires_human_confirmation == Some(true))
    }
}

#[derive(Serialize)]
pub struct CoverageCount {
    pub mapped: usize,
    pub total: usize,
    pub remaining: usize,
    pub percent: f64,
    pub complete: bool,
}

impl CoverageCount {
    fn breakdown(
        operations: &[Operation],
        key: impl Fn(&Operation) -> Option<&str>,
    ) -> BTreeMap<String, Self> {
        let mut groups = BTreeMap::<&str, Vec<&Operation>>::new();
        for operation in operations {
            if let Some(name) = key(operation) {
                groups.entry(name).or_default().push(operation);
            }
        }
        groups
            .into_iter()
            .map(|(name, rows)| (name.to_owned(), Self::count(rows.into_iter())))
            .collect()
    }

    fn count<'a>(operations: impl Iterator<Item = &'a Operation>) -> Self {
        let (mut mapped, mut total) = (0, 0);
        for operation in operations {
            total += 1;
            mapped += usize::from(operation.binding.is_some());
        }
        let complete = total != 0 && mapped == total;
        let hundredths = (mapped * 10_000 + total / 2) / total.max(1);
        Self {
            mapped,
            total,
            remaining: total - mapped,
            percent: if complete {
                100.0
            } else {
                hundredths.min(9_999) as f64 / 100.0
            },
            complete,
        }
    }
}

impl LeseCoverage {
    pub fn observation_count(&self) -> usize {
        self.observations.len()
    }
}

impl LeseInventory {
    pub fn load(root: &Path) -> Result<Self, String> {
        let payload = read_bounded_utf8_regular_file(&root.join(INVENTORY_PATH), MAX_CATALOG_BYTES)
            .map_err(|error| format!("cannot read Lese inventory: {error}"))?;
        serde_json::from_str(&payload)
            .map_err(|error| format!("cannot decode Lese inventory: {error}"))
    }

    /// Join from the user operations, not the bindings: unbound additions are gaps.
    pub fn report(
        self,
        root: &Path,
        gui: &GuiFunctionChainCatalog,
    ) -> Result<LeseCoverage, Vec<String>> {
        let mut errors = Vec::new();
        if self.schema_version != 1 || !valid_date(&self.as_of) {
            errors.push("Lese inventory requires schema 1 and YYYY-MM-DD as_of".into());
        }
        let mut operations = Vec::new();
        for op in gui
            .operations
            .iter()
            .filter(|op| op.audience == GuiOperationAudience::Operator)
        {
            let area = gui
                .chains
                .iter()
                .find(|chain| chain.operations.contains(&op.id))
                .map_or("unassigned", |chain| &chain.id);
            operations.push(Operation {
                scope: "product",
                area: area.into(),
                group: None,
                id: op.id.clone(),
                entry: op.definition.clone(),
                binding: None,
            });
        }
        let product_len = operations.len();
        let mut entries = BTreeSet::new();
        for group in self.desktop {
            validate_slug("desktop area", &group.area, &mut errors);
            if group.actions.is_empty()
                || !group.source.ends_with(".cs")
                || group.source.contains(['/', '\\'])
            {
                errors.push(format!("invalid or empty desktop group: {}", group.source));
                continue;
            }
            for action in group.actions {
                validate_slug("desktop action", &action.id, &mut errors);
                if let Some(name) = &action.group {
                    validate_slug("desktop group", name, &mut errors);
                }
                let entry = GuiSourceAnchor {
                    path: format!("{DESKTOP_ROOT}/{}", group.source),
                    contains: action.entry,
                };
                if !entries.insert((entry.path.clone(), entry.contains.clone())) {
                    errors.push(format!("duplicate desktop entry: {}", action.id));
                }
                validate_source_anchor(root, &entry, &action.id, &mut errors);
                operations.push(Operation {
                    scope: "desktop",
                    area: group.area.clone(),
                    group: action.group,
                    id: action.id,
                    entry,
                    binding: None,
                });
            }
        }
        if product_len == 0 || operations.len() == product_len {
            errors.push("Lese coverage needs both product and desktop operations".into());
        }
        let operation_count = operations.len();
        let mut indexed: BTreeMap<_, _> = operations
            .iter_mut()
            .map(|op| (op.id.clone(), op))
            .collect();
        if indexed.len() != operation_count {
            errors.push("duplicate Lese operation id".into());
        }
        let mut calls = BTreeSet::new();
        let DesktopBindings { proof, actions } = self.desktop_bindings;
        if proof.path != "apps/leserpent-lese/tests/desktop.rs" {
            errors.push("invalid desktop Lese regression".into());
        } else {
            if proof.contains != "fn desktop_catalog_and_all_vm_proposals_agree()" {
                errors
                    .push("invalid desktop Lese regression: expected the VM catalog cases".into());
            }
            validate_source_anchor(root, &proof, "desktop Lese regression", &mut errors);
        }
        let desktop_bindings = actions.into_iter().map(|action| action.bind(&proof));
        let sessions = self
            .product_session
            .into_iter()
            .map(|item| item.bind_session(&mut errors))
            .collect::<Vec<_>>();
        for binding in self
            .bindings
            .into_iter()
            .chain(sessions)
            .chain(desktop_bindings)
        {
            let Some(op) = indexed.get_mut(&binding.id) else {
                errors.push(format!(
                    "unknown or internal Lese operation: {}",
                    binding.id
                ));
                continue;
            };
            if op.binding.is_some() || !calls.insert(binding.call.clone()) {
                errors.push(format!("duplicate Lese binding: {}", binding.id));
                continue;
            }
            binding.validate(root, op.scope, &mut errors);
            op.binding = Some(binding);
        }
        let mut fields = BTreeSet::new();
        for item in &self.observations {
            for part in item.control.split('.') {
                validate_slug("readback control", part, &mut errors);
            }
            validate_slug("readback field", &item.field, &mut errors);
            if !fields.insert((&item.control, &item.field))
                || !item.source.path.starts_with(STANDALONE_ROOT)
                || !item
                    .source
                    .contains
                    .contains(&format!("\"{}\"", item.control))
            {
                errors.push(format!(
                    "duplicate or invalid Lese readback: {}",
                    item.control
                ));
            }
            validate_source_anchor(root, &item.source, &item.control, &mut errors);
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let (product, desktop) = operations.split_at(product_len);
        Ok(LeseCoverage {
            schema_version: self.schema_version,
            as_of: self.as_of,
            target_percent: 100,
            scope_note: concat!(
                "Product and desktop overlap. Desktop counts operations, not controls. ",
                "Static mappings are not permissions, readbacks or installed-app test results. ",
                "Session visits use profile=product and a fresh desktop offer. ",
                "request_ calls require human confirmation and do not attest completion. ",
                "No whole-app percentage."
            ),
            product: CoverageCount::count(product.iter()),
            desktop: CoverageCount::count(desktop.iter()),
            desktop_areas: CoverageCount::breakdown(desktop, |op| Some(op.area.as_str())),
            desktop_groups: CoverageCount::breakdown(desktop, |op| op.group.as_deref()),
            operations,
            observations: self.observations,
        })
    }
}

impl Binding {
    fn valid_desktop_call(&self) -> bool {
        // A request is its own contract, not an optional alias for a direct action.
        let (Some((area, action)), Some((namespace, method))) =
            (self.id.split_once('-'), self.call.split_once('.'))
        else {
            return false;
        };
        let request = method.strip_prefix("request_");
        area == namespace
            && request.is_some() == self.requires_human_confirmation.unwrap_or(false)
            && request.unwrap_or(method) == action.replace('-', "_")
    }

    fn valid_desktop_parameters(&self) -> bool {
        let single = |name| self.parameter.as_ref().is_some_and(|p| p.is_string(name));
        match self.call.as_str() {
            "review.alias"
            | "review.revision"
            | "review.select_daemon"
            | "review.select_instance" => {
                self.parameter.is_none()
                    && self.parameters.as_ref().is_some_and(|[side, value]| {
                        side.is_string("side") && value.is_string("value")
                    })
            }
            _ if self.parameters.is_some() => false,
            "hub.filter_set" => single("text"),
            "hub.open_rule" | "hub.open_daemon" | "hub.manage" => single("card"),
            "hub.open_runtime" => single("row"),
            "rule.edit" | "language.pack_source" => single("source"),
            "language.select" => single("preference"),
            "tutorial.select" => self
                .parameter
                .as_ref()
                .is_some_and(|p| p.name == "step" && matches!(p.kind, ParameterType::Integer)),
            "review.verify_records" => single("mode"),
            "review.pick_record"
            | "review.clear_record"
            | "review.pick_file"
            | "review.clear_file" => single("side"),
            "review.since"
            | "review.live"
            | "review.draft"
            | "review.protocol"
            | "review.pick_report"
            | "review.clear_report"
            | "review.completed"
            | "review.secondary"
            | "review.timeouts"
            | "review.retransmissions" => single("value"),
            _ => self.parameter.is_none(),
        }
    }

    fn validate(&self, root: &Path, scope: &str, errors: &mut Vec<String>) {
        let call = self.call.as_str();
        for part in call.split('.') {
            validate_slug("Lese call component", part, errors);
        }
        if !call.contains('.')
            || matches!(call, "gui.observe" | "gui.find" | "gui.list" | "gui.read")
            || call.starts_with("evidence.")
            || !self.implementation.path.contains("/src/")
            || (self.route.is_none() && !self.proof.contains.starts_with("fn "))
            || self.implementation.contains == self.proof.contains
        {
            errors.push(format!("invalid Lese action binding: {}", self.id));
        }
        if let Some(route) = &self.route
            && self.profile == Some("product")
        {
            if scope != "product" {
                errors.push(format!("mismatched product Lese binding: {}", self.id));
            }
            validate_source_anchor(root, route, &self.id, errors);
            validate_source_anchor(root, &self.proof, &self.id, errors);
        } else if let Some(route) = &self.route {
            if scope != "desktop" || !self.valid_desktop_call() {
                errors.push(format!("mismatched desktop Lese binding: {}", self.id));
            }
            if let Some(parameter) = &self.parameter {
                validate_slug("desktop parameter", &parameter.name, errors);
            }
            if !self.valid_desktop_parameters() {
                errors.push(format!("invalid desktop Lese parameters: {}", self.id));
            }
            validate_source_anchor(root, route, &self.id, errors);
        } else if scope == "product" {
            // A session request cannot be moved to the direct-command list
            // to drop its native route, row argument and confirmation flag.
            let (id, path) = match call {
                "ui.activate" => ("ui-presentation".into(), "crates/leselang-ui/src/lib.rs"),
                _ => {
                    let id = match call {
                        "runtime.refresh_capabilities" => "runtime-capabilities-refresh".into(),
                        _ => call.replace(['.', '_'], "-"),
                    };
                    (id, "crates/leselang-command/src/lib.rs")
                }
            };
            if self.id != id
                || self.implementation.path != path
                || call.contains(".request_")
                || self.parameter.is_some()
                || self.parameters.is_some()
            {
                errors.push(format!("invalid direct Lese binding: {}", self.id));
            }
            let syntax = GuiSourceAnchor {
                path: PRODUCT_PROFILE.into(),
                contains: format!("\"{call}\""),
            };
            validate_source_anchor(root, &syntax, &self.id, errors);
            validate_source_anchor(root, &self.proof, &self.id, errors);
        } else {
            errors.push(format!(
                "desktop binding requires its own Lese host: {}",
                self.id
            ));
        }
        validate_source_anchor(root, &self.implementation, &self.id, errors);
    }
}
