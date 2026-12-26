use std::collections::{BTreeMap, BTreeSet};

use super::aliases::{protocol_aliases, protocol_entry_aliases, split_protocol_alias};
use super::clusters::built_in_protocol_cluster_hint;
use super::profiles::{PROTOCOL_PROFILES, ProtocolProfile, find_protocol_profile};
use super::{ProtocolEntrySummary, ProtocolSummary, RegistryManifest};

pub(super) fn protocol_summaries_from_registry(
    registry: &[RegistryManifest],
) -> Vec<ProtocolSummary> {
    let mut protocols = BTreeMap::<String, RegistryProtocolSummary>::new();
    for manifest in registry {
        protocols
            .entry(manifest.protocol.clone())
            .or_default()
            .add(manifest);
    }
    protocols
        .into_iter()
        .map(|(protocol, summary)| summary.finish(protocol))
        .collect()
}

pub(super) fn protocol_summary_from_registry(
    registry: &[RegistryManifest],
    protocol: &str,
) -> Option<ProtocolSummary> {
    let alias = super::resolve_registry_alias(registry, protocol);
    let canonical = alias.as_deref().unwrap_or(protocol);
    let mut summary = RegistryProtocolSummary::default();
    for manifest in registry.iter().filter(|m| m.protocol == canonical) {
        summary.add(manifest);
    }
    (!summary.entries.is_empty()).then(|| summary.finish(canonical.to_owned()))
}

pub(super) fn built_in_protocol_summaries() -> Vec<ProtocolSummary> {
    PROTOCOL_PROFILES.iter().map(summary_for_profile).collect()
}

pub(super) fn built_in_protocol_summary(protocol: &str) -> Option<ProtocolSummary> {
    let (canonical, _) = split_protocol_alias(protocol);
    find_protocol_profile(canonical).map(summary_for_profile)
}

#[derive(Default)]
struct RegistryEntrySummary {
    aliases: BTreeSet<String>,
    default: bool,
}

#[derive(Default)]
struct RegistryProtocolSummary {
    aliases: BTreeSet<String>,
    entries: BTreeMap<String, RegistryEntrySummary>,
}

impl RegistryProtocolSummary {
    fn add(&mut self, manifest: &RegistryManifest) {
        self.aliases.extend(manifest.aliases.iter().cloned());
        let entry = self.entries.entry(manifest.entry.clone()).or_default();
        entry.default |= manifest.default;
        entry.aliases.extend(manifest.aliases.iter().cloned());
        entry.aliases.extend(manifest.entry_aliases.iter().cloned());
    }

    fn finish(mut self, protocol: String) -> ProtocolSummary {
        self.aliases.extend(protocol_aliases_for(&protocol));
        ProtocolSummary {
            cluster_hint: built_in_protocol_cluster_hint(&protocol),
            default_entry: self.default_entry(),
            entries: self.entries(&protocol),
            aliases: self.aliases.into_iter().collect(),
            protocol,
        }
    }

    fn default_entry(&self) -> String {
        self.entries
            .iter()
            .find(|(_, summary)| summary.default)
            .or_else(|| self.entries.iter().next())
            .map(|(entry, _)| entry.clone())
            .unwrap_or_default()
    }

    fn entries(&self, protocol: &str) -> Vec<ProtocolEntrySummary> {
        self.entries
            .iter()
            .map(|(mode, summary)| ProtocolEntrySummary {
                mode: mode.clone(),
                default: summary.default,
                aliases: summary
                    .aliases
                    .iter()
                    .cloned()
                    .chain(entry_aliases_for(protocol, mode))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            })
            .collect()
    }
}

fn summary_for_profile(profile: &ProtocolProfile) -> ProtocolSummary {
    ProtocolSummary {
        protocol: profile.name.to_string(),
        default_entry: profile.default_entry.to_string(),
        aliases: protocol_aliases_for(profile.name),
        cluster_hint: built_in_protocol_cluster_hint(profile.name),
        entries: profile
            .entries
            .iter()
            .map(|entry| ProtocolEntrySummary {
                mode: entry.mode.to_string(),
                default: entry.mode == profile.default_entry,
                aliases: entry_aliases_for(profile.name, entry.mode),
            })
            .collect(),
    }
}

fn protocol_aliases_for(protocol: &str) -> Vec<String> {
    protocol_aliases()
        .filter(|alias| alias.protocol == protocol && alias.entry.is_none())
        .map(|alias| alias.alias.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn entry_aliases_for(protocol: &str, mode: &str) -> Vec<String> {
    protocol_aliases()
        .chain(protocol_entry_aliases())
        .filter(|alias| alias.protocol == protocol && alias.entry == Some(mode))
        .map(|alias| alias.alias.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
