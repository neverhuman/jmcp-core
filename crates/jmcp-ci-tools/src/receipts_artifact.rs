use crate::util::{git_lines, write_json};
use anyhow::Result;
use serde_json::json;
use std::fs;
use std::path::Path;

pub(crate) fn artifact_support_receipts(
    out_dir: &Path,
    entrypoint: &str,
    sha: &str,
    tree: &str,
    generated_at: &str,
    workers: u32,
) -> Result<()> {
    fs::create_dir_all(out_dir.join("receipts"))?;
    let files = git_lines(&["ls-files"])?;
    write_json(
        out_dir.join("context.json"),
        &json!({
            "schema_version": 1,
            "generated_by": "ops/ci/artifact_support.sh",
            "repo": repo_name(),
            "sha": sha,
            "tree": tree,
            "generated_at": generated_at,
            "workers": workers,
            "ci_entrypoint": entrypoint,
        }),
    )?;
    write_json(
        out_dir.join("manifest.json"),
        &json!({
            "schema_version": 1,
            "sha": sha,
            "tracked_file_count": files.len(),
            "tracked_files": files,
        }),
    )?;
    write_json(
        out_dir.join("receipts/local-ci.json"),
        &json!({
            "schema_version": 1,
            "sha": sha,
            "entrypoint": entrypoint,
            "status": "success",
        }),
    )
}

fn repo_name() -> String {
    match std::env::current_dir().ok().and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
    }) {
        Some(name) => name,
        None => "jmcp".to_owned(),
    }
}
