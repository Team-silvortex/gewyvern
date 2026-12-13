use crate::template::FragmentParamValue;

use super::{FragmentParamSpec, FragmentParamType};

pub(crate) fn fragment_param_type_matches(
    spec: &FragmentParamSpec,
    value: &FragmentParamValue,
) -> bool {
    spec.accepted_types().contains(&match value {
        FragmentParamValue::Bool(_) => FragmentParamType::Bool,
        FragmentParamValue::U64(_) => FragmentParamType::U64,
        FragmentParamValue::String(_) => FragmentParamType::String,
    })
}

impl FragmentParamSpec {
    pub(crate) fn accepted_types(&self) -> &[FragmentParamType] {
        if self.key == "sample_payload_offsets" {
            &[FragmentParamType::String, FragmentParamType::U64]
        } else {
            std::slice::from_ref(&self.value_type)
        }
    }
}

impl FragmentParamType {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::U64 => "u64",
            Self::String => "string",
        }
    }
}
