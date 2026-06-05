//! Shared, process-wide env lock + bearer guard for the secret tests.
//!
//! `JMCP_JERYU_MCP_TOKEN` is a single process-global resource. The redaction
//! tests mutate it while the persistence tests read it back through
//! `call_tool`. With independent per-module statics those two suites could race
//! under cargo's parallel runner. This module exports one shared lock so a
//! mutation in either suite can never overlap a broker call in the other.

use std::sync::{Mutex, MutexGuard, OnceLock};

/// Name of the process-global bearer env var both secret suites contend on.
pub const BEARER_ENV: &str = "JMCP_JERYU_MCP_TOKEN";

/// Process-wide lock serializing every test that mutates or reads
/// `JMCP_JERYU_MCP_TOKEN`, shared across the secret test modules so env
/// mutations never race a broker call.
pub fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// RAII guard holding the shared env lock for its whole lifetime so no other
/// test observes a half-applied env. On drop it both removes the var and
/// releases the lock. Use [`BearerEnvGuard::hold`] when a test only needs to
/// pin the env stable (no mutation) for the duration of a broker call.
pub struct BearerEnvGuard {
    _lock: MutexGuard<'static, ()>,
}

impl BearerEnvGuard {
    /// Set the bearer env to `value` under the shared lock.
    pub fn set(value: &str) -> Self {
        let lock = env_lock();
        std::env::set_var(BEARER_ENV, value);
        Self { _lock: lock }
    }

    /// Clear the bearer env under the shared lock.
    pub fn clear() -> Self {
        let lock = env_lock();
        std::env::remove_var(BEARER_ENV);
        Self { _lock: lock }
    }

    /// Hold the shared lock without mutating the env, so a broker call that
    /// reads the var cannot race a mutation in another suite. The var is still
    /// cleared on drop so the test runs against a known-clean env.
    pub fn hold() -> Self {
        Self::clear()
    }
}

impl Drop for BearerEnvGuard {
    fn drop(&mut self) {
        std::env::remove_var(BEARER_ENV);
    }
}
