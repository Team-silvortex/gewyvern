use super::*;
use crate::diagnosis_runtime::AnalysisSnapshot;
use gewyvern::protocol_profiles::ProtocolSurfaceSummary;
use std::borrow::Cow;

pub(super) struct TargetView<'a> {
    pub(super) name: &'a str,
    pub(super) export: &'a ExportBundle,
    pub(super) analysis: &'a AnalysisSnapshot,
    pub(super) surface: Option<&'a ProtocolSurfaceSummary>,
}

impl TargetView<'_> {
    fn report_json(&self) -> String {
        single_target_report_json_with_analysis_and_surface(
            self.name,
            self.export,
            self.analysis,
            self.surface,
        )
    }

    fn report_html(&self) -> String {
        single_target_report_html_with_analysis_and_surface(
            self.name,
            self.export,
            self.analysis,
            self.surface,
        )
    }

    // A capture without an API consumer only needs the selected representation.
    pub(super) fn output<'a>(
        &self,
        cli: &Cli,
        cached: Option<&'a ApiRenderedTarget>,
    ) -> Cow<'a, str> {
        let select = |field: fn(&ApiRenderedTarget) -> &str| {
            cached.map(|target| Cow::Borrowed(field(target)))
        };
        let (name, export, analysis) = (self.name, self.export, self.analysis);
        match cli.report_format {
            Some(ReportFormat::Json) => {
                select(|t| &t.report_json).unwrap_or_else(|| self.report_json().into())
            }
            Some(ReportFormat::Html) => {
                select(|t| &t.report_html).unwrap_or_else(|| self.report_html().into())
            }
            None if cli.findings && cli.json => select(|t| &t.findings_json)
                .unwrap_or_else(|| findings_json_with_analysis(name, export, analysis).into()),
            None if cli.findings => findings_text(name, export).into(),
            None if cli.json && cli.summary_only => select(|t| &t.summary_json)
                .unwrap_or_else(|| summary_json_with_analysis(name, export, analysis).into()),
            None if cli.json => {
                select(|t| &t.export_json).unwrap_or_else(|| export.to_json().into())
            }
            None => select(|t| &t.summary_text)
                .unwrap_or_else(|| summary_line_with_analysis(name, export, analysis).into()),
        }
    }

    pub(super) fn api_target(&self) -> ApiRenderedTarget {
        let (name, export, analysis) = (self.name, self.export, self.analysis);
        let (
            has_external_sidecar_context,
            has_external_evidence_chain_enrichment,
            has_external_diagnostic_opinion,
        ) = external_sidecar_presence(analysis);
        let (
            has_external_capability_profile,
            external_capability_status,
            external_hint_status,
            external_context_status,
        ) = external_capability_summary(analysis);
        let external_sidecar_consumption_mode = external_sidecar_consumption_mode(analysis);
        let external_sidecar_trust_level = external_sidecar_trust_level(analysis);
        ApiRenderedTarget {
            name: name.to_owned(),
            primary_module_family: analysis.primary_module_family.clone(),
            evidence_posture: analysis.evidence_posture.clone(),
            automation_outcome: analysis.automation_outcome.clone(),
            summary_text: summary_line_with_analysis(name, export, analysis),
            summary_json: summary_json_with_analysis(name, export, analysis),
            findings_json: findings_json_with_analysis(name, export, analysis),
            analysis_json: analysis_snapshot_json(analysis),
            training_example_json: training_example_json_with_analysis(name, export, analysis),
            has_external_sidecar_context,
            has_external_evidence_chain_enrichment,
            has_external_diagnostic_opinion,
            has_external_capability_profile,
            external_capability_status,
            external_hint_status,
            external_context_status,
            external_sidecar_trust_level,
            external_sidecar_consumption_mode,
            export_json: export.to_json(),
            report_json: self.report_json(),
            report_html: self.report_html(),
        }
    }
}
