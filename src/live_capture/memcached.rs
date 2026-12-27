//! Reuse exactly the same content-free reply type as the saved reader.
#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
pub(crate) use gewyvern_evidence_memcached::Reply;

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
pub(super) mod memory;
