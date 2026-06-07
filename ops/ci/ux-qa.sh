#!/usr/bin/env bash
set -Eeuo pipefail

source "$(dirname "${BASH_SOURCE[0]}")/common.sh"

cd "$ROOT_DIR"
mkdir -p target/jankurai

log "ux-qa: core delegates browser proof to jmcp-web"
python3 - <<'PY'
import json
from pathlib import Path

evidence = json.loads(Path("agent/ux-qa-evidence.json").read_text())
receipt = {
    "ok": True,
    "repo": "jmcp-core",
    "owned_surface": "core API and TUI contracts",
    "delegated_repo": evidence["delegated_repo"],
    "evidence": "agent/ux-qa-evidence.json",
    "playwright_visual": evidence["playwright_visual"],
    "accessibility": evidence["accessibility"],
    "api_mocks": evidence["api_mocks"],
}
Path("target/jankurai/ux-qa.json").write_text(json.dumps(receipt, indent=2) + "\n")
PY

log "ux-qa: complete"
