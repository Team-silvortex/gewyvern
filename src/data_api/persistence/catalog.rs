use super::super::protocol_catalog::{
    api_protocol_catalog_json_from_summaries, api_protocol_cluster_json_from_summaries,
    api_protocol_clusters_json_from_summaries, api_protocol_summary_json_from_summary,
    api_protocol_surface_from_summary_json,
};
use super::MAX_PERSISTED_SNAPSHOT_FILE_BYTES;
use gewyvern::protocol_profiles::ProtocolSummary;
use silvortex_bounded_io::refresh_bounded_private_file;
use std::fs;
use std::path::Path;

// The same family owns all of its entry paths. Only run independent directories
// concurrently, and keep small registries on the caller's thread.
const MAX_WRITERS: usize = 4;
const MIN_FAMILIES_PER_CHUNK: usize = 16;

fn write_text_file(path: &Path, body: &str) -> Result<(), String> {
    refresh_bounded_private_file(path, body.as_bytes(), MAX_PERSISTED_SNAPSHOT_FILE_BYTES).map_err(
        |err| {
            format!(
                "failed to persist protocol catalog file '{}': {err}",
                path.display()
            )
        },
    )
}

pub(super) fn persist_protocol_catalog(
    root: &Path,
    summaries: &[ProtocolSummary],
) -> Result<(), String> {
    write_text_file(
        &root.join("protocols.json"),
        &api_protocol_catalog_json_from_summaries(summaries),
    )?;
    write_text_file(
        &root.join("protocol-clusters.json"),
        &api_protocol_clusters_json_from_summaries(summaries),
    )?;
    let protocols_root = root.join("protocols");
    fs::create_dir_all(&protocols_root).map_err(|err| {
        format!(
            "failed to create protocol catalog root '{}': {err}",
            protocols_root.display()
        )
    })?;
    persist_family_directories(&protocols_root, summaries)?;
    let clusters_root = root.join("protocol-clusters");
    fs::create_dir_all(&clusters_root).map_err(|err| {
        format!(
            "failed to create protocol cluster catalog root '{}': {err}",
            clusters_root.display()
        )
    })?;
    let mut written_clusters = std::collections::BTreeSet::new();
    for summary in summaries {
        let Some(hint) = summary.cluster_hint.as_ref() else {
            continue;
        };
        if !written_clusters.insert(hint.key.clone()) {
            continue;
        }
        if let Some(body) = api_protocol_cluster_json_from_summaries(summaries, &hint.key) {
            write_text_file(&clusters_root.join(format!("{}.json", hint.key)), &body)?;
        }
    }
    Ok(())
}

fn persist_family_directories(root: &Path, summaries: &[ProtocolSummary]) -> Result<(), String> {
    let size = summaries
        .len()
        .div_ceil(MAX_WRITERS)
        .max(MIN_FAMILIES_PER_CHUNK);
    if summaries.len() <= size {
        return persist_families(root, summaries);
    }
    let (caller, rest) = summaries.split_at(size);
    std::thread::scope(|scope| {
        let mut writers = Vec::with_capacity(MAX_WRITERS - 1);
        let mut result = Ok(());
        for chunk in rest.chunks(size) {
            match std::thread::Builder::new()
                .spawn_scoped(scope, move || persist_families(root, chunk))
            {
                Ok(writer) => writers.push(writer),
                // Resource pressure must not make a valid serial write impossible.
                Err(_) => result = result.and(persist_families(root, chunk)),
            }
        }
        result = persist_families(root, caller).and(result);
        // Join on every path before a stage can be published, cleaned or reused.
        for writer in writers {
            let written = writer
                .join()
                .unwrap_or_else(|_| Err("protocol catalog writer panicked".to_owned()));
            result = result.and(written);
        }
        result
    })
}

fn persist_families(protocols_root: &Path, summaries: &[ProtocolSummary]) -> Result<(), String> {
    for summary in summaries {
        let protocol_root = protocols_root.join(&summary.protocol);
        fs::create_dir_all(protocol_root.join("entries")).map_err(|err| {
            format!(
                "failed to create protocol catalog directory '{}': {err}",
                protocol_root.display()
            )
        })?;
        write_text_file(
            &protocol_root.join("summary.json"),
            &api_protocol_summary_json_from_summary(summary),
        )?;
        for entry in &summary.entries {
            if let Some(body) = api_protocol_surface_from_summary_json(summary, &entry.mode) {
                let directory = protocol_root.join("entries").join(&entry.mode);
                fs::create_dir_all(&directory).map_err(|err| {
                    format!(
                        "failed to create protocol entry directory '{}': {err}",
                        directory.display()
                    )
                })?;
                write_text_file(&directory.join("surface.json"), &body)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp_root;
    use super::*;

    #[test]
    fn failed_family_write_stops_publication_and_retries_at_the_same_path() {
        let root = temp_root("catalog-retry");
        let families: Vec<_> = gewyvern::protocol_profiles::protocol_summaries()
            .into_iter()
            .take(MIN_FAMILIES_PER_CHUNK * 2 + 1)
            .collect();
        // Break the first path in a worker, not the caller's own chunk.
        let protocols = root.join("protocols");
        fs::create_dir_all(&protocols).unwrap();
        let blocked = protocols.join(&families[MIN_FAMILIES_PER_CHUNK].protocol);
        fs::write(&blocked, b"not a directory").unwrap();
        let error = persist_protocol_catalog(&root, &families).unwrap_err();
        assert!(error.contains(blocked.to_str().unwrap()), "{error}");
        assert_eq!(fs::read(&blocked).unwrap(), b"not a directory");
        assert!(!root.join("protocol-clusters").exists());

        fs::remove_file(&blocked).unwrap();
        persist_protocol_catalog(&root, &families).unwrap();
        for summary in &families {
            let dir = protocols.join(&summary.protocol);
            assert_eq!(
                fs::read_to_string(dir.join("summary.json")).unwrap(),
                api_protocol_summary_json_from_summary(summary)
            );
            for entry in &summary.entries {
                let path = dir.join("entries").join(&entry.mode).join("surface.json");
                assert_eq!(
                    fs::read_to_string(path).unwrap(),
                    api_protocol_surface_from_summary_json(summary, &entry.mode).unwrap()
                );
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
}
