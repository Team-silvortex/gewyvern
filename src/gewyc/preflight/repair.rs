//! Suggestions are produced alongside the checks, never by parsing diagnostic text.
use super::{Finding, parse_draft};
use serde_json::{Value, json};

pub(super) struct Candidate {
    original: Value,
    draft: Value,
    edits: Vec<Value>,
}

impl Candidate {
    pub(super) fn new(original: Value) -> Self {
        Self {
            draft: original.clone(),
            original,
            edits: Vec::new(),
        }
    }

    pub(super) fn replace(&mut self, path: &str, value: Value) {
        if let Some(old) = self.draft.pointer_mut(path)
            && *old != value
        {
            self.edits
                .push(json!({"op":"replace","path":path,"value":value}));
            *old = value;
        }
    }

    pub(super) fn require_fragment(&mut self, id: &str) {
        if self.draft.get("fragments").is_none() {
            self.edits
                .push(json!({"op":"add","path":"/fragments","value":[]}));
            self.draft["fragments"] = json!([]);
        }
        if let Some(ids) = self.draft["fragments"].as_array_mut()
            && !ids.iter().any(|existing| existing == id)
        {
            self.edits
                .push(json!({"op":"add","path":"/fragments/-","value":id}));
            ids.push(json!(id));
        }
    }

    pub(super) fn sample(&mut self, parameter: &str, offsets: &str) {
        if self.draft.get("parameters").is_none() {
            self.edits
                .push(json!({"op":"add","path":"/parameters","value":{}}));
            self.draft["parameters"] = json!({});
        }
        let path = super::evidence::parameter_path(parameter);
        if self.draft["parameters"].get(parameter).is_some() {
            self.replace(&path, json!(offsets));
        } else {
            self.edits
                .push(json!({"op":"add","path":path,"value":offsets}));
            self.draft["parameters"][parameter] = json!(offsets);
        }
    }

    pub(super) fn finish(self, findings: &[Finding]) -> Value {
        if findings.is_empty() {
            return json!({"status":"not_needed", "patch":[], "remaining":[]});
        }
        let manual = || json!({"status":"manual", "patch":[], "remaining":(0..findings.len()).collect::<Vec<_>>()});
        if self.edits.is_empty() {
            return manual();
        }
        // Repeat size, shape and semantic checks without generating another patch.
        // Do not publish an edit which exposes a new conflict or fails to help.
        let Ok(repaired) = parse_draft(&self.draft.to_string()) else {
            return manual();
        };
        let after = repaired.check(None);
        if after.findings.len() >= findings.len() {
            return manual();
        }
        let mut remaining = Vec::new();
        for issue in &after.findings {
            let Some(index) = findings.iter().position(|f| f == issue) else {
                return manual();
            };
            remaining.push(index);
        }
        let mut patch = Vec::with_capacity(self.edits.len() + 1);
        patch.push(json!({"op":"test","path":"","value":self.original}));
        patch.extend(self.edits);
        json!({
            "status":if remaining.is_empty() {"complete"} else {"partial"},
            "patch":patch, "remaining":remaining,
        })
    }
}
