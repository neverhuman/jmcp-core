//! A process-global warm [`FabricFingertips`], mirroring the agent-bus `OnceLock`
//! pattern. A background loop (in `jmcpd`) calls [`refresh`] on a cadence to keep
//! the snapshot current; latency-sensitive readers (the voice-brain capsule) call
//! [`warm_snapshot`] for a lock-free read that only recomputes when stale.

use std::sync::{Arc, OnceLock};

use chrono::Utc;
use jmcp_app::AppState;

use crate::registry::{default_registry, IntelContext};
use crate::snapshot::{FabricFingertips, FabricSnapshot};

static FINGERTIPS: OnceLock<FabricFingertips> = OnceLock::new();

/// The shared fingertips holder (lazily initialized with the default registry).
pub fn fingertips() -> &'static FabricFingertips {
    FINGERTIPS.get_or_init(|| FabricFingertips::new(Arc::new(default_registry()), Utc::now()))
}

fn watermark_of(state: &AppState) -> i64 {
    match state.event_watermark() {
        Ok(watermark) => watermark,
        Err(_) => -1,
    }
}

/// Lock-free read of the warm snapshot; recomputes only when the event watermark
/// has advanced past the cached generation (or the cache is still cold).
pub async fn warm_snapshot(state: AppState) -> Arc<FabricSnapshot> {
    let fingertips = fingertips();
    let watermark = watermark_of(&state);
    let current = fingertips.load();
    if watermark >= 0 && current.generation == watermark {
        return current;
    }
    let ctx = IntelContext::new(state, Utc::now());
    fingertips.recompute(&ctx, watermark).await
}

/// Force a recompute and swap it in. The background loop calls this each tick so
/// time-based signals (CI age, freshness) stay current even without new events.
pub async fn refresh(state: AppState) -> Arc<FabricSnapshot> {
    let fingertips = fingertips();
    let watermark = watermark_of(&state);
    let ctx = IntelContext::new(state, Utc::now());
    fingertips.recompute(&ctx, watermark).await
}
