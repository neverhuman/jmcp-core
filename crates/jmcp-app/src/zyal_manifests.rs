use std::{
    env, fs,
    path::{Path, PathBuf},
};

use jmcp_domain::{
    AutonomousActionManifestMetadata, AutonomousActionSafetyDefaults, CapabilityAuth,
    CapabilityCard, CapabilityExample, CapabilityTransport, EscalationRequirement, HealthLevel,
    RiskTier, SideEffectClass,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{AppError, AppResult};

const DEFAULT_MAX_STAGES: u32 = 4;
const DEFAULT_TIME_BUDGET_HOURS: f64 = 0.5;
const DEFAULT_PHASE_TIMEOUT_SECS: u64 = 600;
const DEFAULT_POLL_TIMEOUT_SECS: u64 = 1800;

#[derive(Clone, Debug)]
pub(crate) struct ZyalManifest {
    pub id: String,
    pub path: String,
    pub manifest: Value,
    pub metadata: AutonomousActionManifestMetadata,
    pub safety: AutonomousActionSafetyDefaults,
    pub summary: String,
}

#[derive(Clone, Debug)]
pub(crate) struct ZyalManifestCatalog {
    pub directory: PathBuf,
    pub manifests: Vec<ZyalManifest>,
    pub diagnostics: Vec<String>,
}

impl ZyalManifestCatalog {
    pub(crate) fn degraded(&self) -> bool {
        !self.diagnostics.is_empty()
    }

    pub(crate) fn to_value(&self) -> Value {
        json!({
            "directory": self.directory.display().to_string(),
            "degraded": self.degraded(),
            "diagnostics": self.diagnostics,
            "manifests": self.manifests.iter().map(ZyalManifest::to_value).collect::<Vec<_>>(),
        })
    }
}

impl ZyalManifest {
    pub(crate) fn subject(&self) -> String {
        format!("jmcp/zyal/{}", self.id)
    }

    pub(crate) fn to_value(&self) -> Value {
        json!({
            "id": &self.id,
            "path": &self.path,
            "sha256": &self.metadata.sha256,
            "manifest": &self.manifest,
            "metadata": &self.metadata,
            "safety": &self.safety,
            "summary": &self.summary,
        })
    }

    pub(crate) fn capability_card(&self) -> CapabilityCard {
        CapabilityCard {
            id: format!("zyal.manifest.{}.run", self.id),
            name: self.metadata.name.clone(),
            owner: "jekko".to_owned(),
            provider: "zyal".to_owned(),
            description: self.metadata.objective.clone(),
            transport: CapabilityTransport::Workflow,
            risk_tier: RiskTier::R4,
            schema: json!({
                "type": "object",
                "properties": {
                    "manifestId": { "const": &self.id },
                    "overrides": { "type": "object" }
                },
                "required": ["manifestId"]
            }),
            cost: "external durable mutation budget after approval".to_owned(),
            latency: "bounded superworkflow".to_owned(),
            health: HealthLevel::Watch,
            auth: CapabilityAuth::HumanApproval,
            side_effects: SideEffectClass::ExternalMutation,
            escalation: EscalationRequirement::for_risk(RiskTier::R4),
            examples: vec![CapabilityExample {
                label: "plan manifest run".to_owned(),
                input: json!({ "manifestId": &self.id, "dryRun": true }),
                expected_evidence: vec![format!("jmcp://zyal/manifest/{}", self.id)],
            }],
            source: self.path.clone(),
            updated_at: chrono::Utc::now(),
        }
    }
}

pub(crate) fn load_zyal_catalog() -> ZyalManifestCatalog {
    load_zyal_catalog_from_dir(zyal_manifest_dir())
}

pub(crate) fn zyal_manifest_dir() -> PathBuf {
    env::var_os("JMCP_ZYAL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../agent/zyal"))
}

pub(crate) fn load_zyal_catalog_from_dir(directory: PathBuf) -> ZyalManifestCatalog {
    let mut diagnostics = Vec::new();
    let mut manifests = Vec::new();
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(err) => {
            diagnostics.push(format!(
                "zyal manifest directory unavailable: {} ({err})",
                directory.display()
            ));
            return ZyalManifestCatalog {
                directory,
                manifests,
                diagnostics,
            };
        }
    };

    let mut paths = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("zyal"))
        .collect::<Vec<_>>();
    paths.sort();

    for path in paths {
        match load_zyal_manifest(&path) {
            Ok(manifest) => manifests.push(manifest),
            Err(err) => diagnostics.push(format!("{}: {err}", path.display())),
        }
    }
    manifests.sort_by(|left, right| left.id.cmp(&right.id));
    ZyalManifestCatalog {
        directory,
        manifests,
        diagnostics,
    }
}

pub(crate) fn load_zyal_manifest(path: &Path) -> AppResult<ZyalManifest> {
    let source = fs::read_to_string(path)?;
    let body = manifest_body(&source)?;
    let manifest = serde_json::from_str::<Value>(body).map_err(|err| {
        AppError::State(format!("autonomous action manifest JSON is invalid: {err}"))
    })?;
    let id = required_manifest_string(&manifest, "id")?.to_owned();
    let name = required_manifest_job_string(&manifest, "name")?.to_owned();
    let objective = required_manifest_job_string(&manifest, "objective")?.to_owned();
    let summary = manifest
        .get("job")
        .and_then(|job| job.get("risk"))
        .and_then(Value::as_str)
        .unwrap_or(&objective)
        .to_owned();
    let sha256 = format!("sha256:{}", hex::encode(Sha256::digest(source.as_bytes())));
    let path = path.display().to_string();
    let safety = safety_defaults(&manifest);
    Ok(ZyalManifest {
        id: id.clone(),
        path: path.clone(),
        manifest,
        metadata: AutonomousActionManifestMetadata {
            path,
            manifest_id: id,
            name,
            objective,
            sha256,
        },
        safety,
        summary,
    })
}

pub(crate) fn manifest_body(source: &str) -> AppResult<&str> {
    let body_start = source
        .find(">>>\n")
        .map(|index| index + ">>>\n".len())
        .ok_or_else(|| AppError::State("autonomous action manifest missing open marker".into()))?;
    let body_end = source
        .find("\n<<<END_ZYAL ")
        .ok_or_else(|| AppError::State("autonomous action manifest missing close marker".into()))?;
    if body_end <= body_start {
        return Err(AppError::State(
            "autonomous action manifest body is empty".into(),
        ));
    }
    Ok(&source[body_start..body_end])
}

pub(crate) fn required_manifest_string<'a>(manifest: &'a Value, key: &str) -> AppResult<&'a str> {
    manifest.get(key).and_then(Value::as_str).ok_or_else(|| {
        AppError::State(format!(
            "autonomous action manifest missing string field {key}"
        ))
    })
}

pub(crate) fn required_manifest_job_string<'a>(
    manifest: &'a Value,
    key: &str,
) -> AppResult<&'a str> {
    manifest
        .get("job")
        .and_then(|value| value.get(key))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            AppError::State(format!(
                "autonomous action manifest missing string field job.{key}"
            ))
        })
}

fn safety_defaults(manifest: &Value) -> AutonomousActionSafetyDefaults {
    let run = manifest
        .get("budgets")
        .and_then(|budgets| budgets.get("run"))
        .unwrap_or(&Value::Null);
    AutonomousActionSafetyDefaults {
        evidence_oriented: true,
        live: false,
        max_stages: run
            .get("max_stages")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(DEFAULT_MAX_STAGES),
        time_budget_hours: run
            .get("time_budget_hours")
            .and_then(Value::as_f64)
            .unwrap_or(DEFAULT_TIME_BUDGET_HOURS),
        per_phase_timeout_secs: run
            .get("per_phase_timeout_secs")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_PHASE_TIMEOUT_SECS),
        poll_timeout_secs: run
            .get("poll_timeout_secs")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_POLL_TIMEOUT_SECS),
        submitted_by: "jmcp.full_auto".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("jmcp-zyal-{label}-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_manifest(dir: &Path, id: &str, name: &str) {
        fs::write(
            dir.join(format!("{id}.zyal")),
            format!(
                "<<<ZYAL v1:daemon id={id}>>>\n{{\"id\":\"{id}\",\"job\":{{\"name\":\"{name}\",\"objective\":\"Run {name}\"}}}}\n<<<END_ZYAL id={id}>>>\n"
            ),
        )
        .unwrap();
    }

    #[test]
    fn missing_manifest_dir_degrades_without_inventing_cards() {
        let dir = env::temp_dir().join("jmcp-zyal-missing-dir");
        let _ = fs::remove_dir_all(&dir);

        let catalog = load_zyal_catalog_from_dir(dir);

        assert!(catalog.degraded());
        assert!(catalog.manifests.is_empty());
        assert_eq!(catalog.diagnostics.len(), 1);
    }

    #[test]
    fn malformed_manifest_is_reported_and_skipped() {
        let dir = temp_dir("malformed");
        fs::write(dir.join("bad.zyal"), "not a manifest").unwrap();

        let catalog = load_zyal_catalog_from_dir(dir.clone());

        assert!(catalog.degraded());
        assert!(catalog.manifests.is_empty());
        assert!(catalog.diagnostics[0].contains("missing open marker"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn valid_manifests_are_hashed_and_sorted_by_id() {
        let dir = temp_dir("valid");
        write_manifest(&dir, "zulu", "Zulu");
        write_manifest(&dir, "alpha", "Alpha");
        fs::write(dir.join("ignored.txt"), "ignore").unwrap();

        let catalog = load_zyal_catalog_from_dir(dir.clone());

        assert!(!catalog.degraded());
        assert_eq!(
            catalog
                .manifests
                .iter()
                .map(|manifest| manifest.id.as_str())
                .collect::<Vec<_>>(),
            vec!["alpha", "zulu"]
        );
        assert!(catalog.manifests[0].metadata.sha256.starts_with("sha256:"));
        let _ = fs::remove_dir_all(dir);
    }
}
