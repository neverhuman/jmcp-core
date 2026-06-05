# jankurai Repo Score

- Standard: `jankurai`
- Auditor: `1.6.0`
- Schema: `1.9.0`
- Paper edition: `2026.05-ed8`
- Target stack ID: `rust-ts-vite-react`
- Target stack: `Rust core + TypeScript/React/Vite + PostgreSQL + generated contracts + exception-only Python AI/data service`
- Repo: `.`
- Run ID: `1780662324`
- Started at: `1780662324`
- Elapsed: `8680` ms
- Scope: `full`
- Raw score: `83`
- Final score: `64`
- Decision: `advisory`
- Minimum score: `85`
- Caps applied: `python-direct-product-truth-or-db-ownership, non-optimal-product-language-found, fallback-soup-in-product-code, future-hostile-dead-language-in-product-code, false-green-test-risk`

## Hard Rule Caps

| Rule | Max Score | Applied |
| --- | ---: | --- |
| `no-root-agent-instructions` | 75 | no |
| `no-one-command-setup-or-validation` | 70 | no |
| `no-deterministic-fast-lane` | 65 | no |
| `no-security-lane-on-high-risk-repo` | 60 | no |
| `generated-contracts-or-public-api-drift-untested` | 80 | no |
| `python-direct-product-truth-or-db-ownership` | 72 | yes |
| `no-secret-or-dependency-scanning-in-ci` | 78 | no |
| `no-jankurai-audit-lane-in-ci` | 82 | no |
| `jankurai-required-tool-ci-evidence-gap` | 88 | no |
| `non-optimal-product-language-found` | 74 | yes |
| `too-much-python-in-product-surface` | 72 | no |
| `boundary-reclassification-evidence-gap` | 72 | no |
| `vibe-placeholders-in-product-code` | 68 | no |
| `fallback-soup-in-product-code` | 70 | yes |
| `future-hostile-dead-language-in-product-code` | 64 | yes |
| `severe-duplication-in-product-code` | 70 | no |
| `generated-zone-mutation-risk` | 76 | no |
| `direct-db-access-from-wrong-layer` | 66 | no |
| `missing-web-e2e-lane` | 82 | no |
| `missing-rendered-ux-qa-lane` | 84 | no |
| `prompt-injection-risk` | 78 | no |
| `overbroad-agent-agency` | 65 | no |
| `secret-like-content-detected` | 60 | no |
| `false-green-test-risk` | 76 | yes |
| `destructive-migration-risk` | 70 | no |
| `authz-or-data-isolation-gap` | 78 | no |
| `input-boundary-gap` | 78 | no |
| `agent-tool-supply-chain-gap` | 78 | no |
| `release-readiness-gap` | 80 | no |
| `missing-rust-property-or-integration-tests` | 82 | no |
| `no-agent-friendly-exception-pattern` | 76 | no |
| `missing-agent-readable-docs` | 80 | no |
| `streaming-runtime-drift` | 78 | no |
| `rust-bad-behavior` | 72 | no |
| `sql-bad-behavior` | 72 | no |
| `typescript-bad-behavior` | 72 | no |
| `docker-bad-behavior` | 72 | no |
| `python-bad-behavior` | 72 | no |
| `ci-bad-behavior` | 70 | no |
| `git-bad-behavior` | 70 | no |
| `gittools-bad-behavior` | 70 | no |
| `release-bad-behavior` | 70 | no |
| `web-security-bad-behavior` | 68 | no |
| `repo-rot-bad-behavior` | 88 | no |
| `comment-hygiene-dangerous-residue` | 72 | no |
| `ci-local-parity` | 70 | no |

## Copy-Code Redundancy

- Status: `review` hard=`0` warning=`22` files=`318`
- Policy: min-lines=`10` min-tokens=`100` max-findings=`50` include-tests=`false` strict=`false`
- Duplicate volume: lines=`59` tokens=`178` bytes=`1716`

- Notes:
  - hard classes are limited to exact active-source file matches and substantial exact same-name units
  - warning classes include same-body different-name units and token/block duplication
  - tests, fixtures, stories, config, Docker, and migrations are omitted unless --include-tests is set

| Kind | Severity | Language | Lines | Tokens | Instances | Reason |
| --- | --- | --- | ---: | ---: | --- | --- |
| `ExactUnitDifferentName` | `Warning` | `rust` | 1 | 7 | `crates/jmcp-app/src/tests.rs:24-25, crates/jmcp-app/src/tests.rs:137-138, crates/jmcp-app/src/tests.rs:172-173, crates/jmcp-app/src/tests.rs:195-196, crates/jmcp-app/src/tests.rs:259-260, crates/jmcp-app/src/tests.rs:285-286, crates/jmcp-app/src/tests.rs:323-324, crates/jmcp-app/src/tests.rs:338-339, crates/jmcp-app/src/tests.rs:366-367, crates/jmcp-app/src/tests.rs:395-396, crates/jmcp-app/src/tests.rs:406-407, crates/jmcp-app/src/tests.rs:447-448, crates/jmcp-app/src/tests.rs:465-466, crates/jmcp-app/src/tests.rs:585-586, crates/jmcp-app/src/tests.rs:597-598` | `same body appears under different names across files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 2 | 6 | `apps/cockpit/src/jitux/client.ts:36-38, apps/cockpit/src/jitux/guards.ts:16-18, apps/cockpit/src/lib/speechClient.ts:42-44, apps/cockpit/src/lib/voiceJituxSession.ts:25-27, apps/cockpit/src/lib/voiceTools.ts:10-12, apps/cockpit/src/runtime-api-guards-platform.ts:4-6, apps/cockpit/src/runtime-api-guards.ts:23-25, apps/cockpit/src/runtime-mappers-core.ts:144-146` | `same-name semantic unit copied across multiple files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 6 | 10 | `apps/cockpit/src/jitux/session-channel.ts:39-45, apps/cockpit/src/lib/voiceJituxSession.ts:38-44, apps/cockpit/src/lib/voiceTools.ts:27-33` | `same-name semantic unit copied across multiple files` |
| `ExactUnitDifferentName` | `Warning` | `typescript` | 8 | 15 | `apps/cockpit/src/runtime-api-guards.ts:92-100, apps/cockpit/src/runtime-api-guards.ts:176-184` | `same body appears under different names across files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 7 | 26 | `crates/jmcp-app/src/autonomous_actions.rs:174-181, crates/jmcp-app/src/autonomous_actions.rs:183-190` | `same body appears under different names across files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 7 | 25 | `crates/jmcp-app/src/microtasks/submission.rs:176-183, crates/jmcp-app/src/microtasks/submission.rs:185-192` | `same body appears under different names across files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 1 | 2 | `crates/jmcp-domain/src/errors.rs:75-76, crates/jmcp-domain/src/errors.rs:90-91, crates/jmcp-domain/src/errors.rs:105-106, crates/jmcp-domain/src/errors.rs:120-121, crates/jmcp-domain/src/errors.rs:135-136, crates/jmcp-domain/src/errors.rs:150-151, crates/jmcp-domain/src/errors.rs:165-166` | `same body appears under different names across files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 2 | 4 | `apps/cockpit/src/jitux/guards.ts:20-22, apps/cockpit/src/runtime-api-guards-platform.ts:8-10, apps/cockpit/src/runtime-api-guards.ts:27-29, apps/cockpit/src/runtime-mappers-core.ts:148-150` | `same-name semantic unit copied across multiple files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 1 | 4 | `crates/jmcp-app/src/tests.rs:37-38, crates/jmcp-app/src/tests.rs:64-65, crates/jmcp-app/src/tests.rs:77-78, crates/jmcp-app/src/tests.rs:94-95, crates/jmcp-app/src/tests.rs:111-112` | `same body appears under different names across files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 2 | 7 | `apps/cockpit/src/jitux/guards.ts:24-26, apps/cockpit/src/runtime-api-guards-platform.ts:12-14, apps/cockpit/src/runtime-api-guards.ts:31-33` | `same-name semantic unit copied across multiple files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 2 | 5 | `apps/cockpit/src/lib/speechClient.ts:46-48, apps/cockpit/src/lib/voiceJituxSession.ts:29-31, apps/cockpit/src/lib/voiceTools.ts:14-16` | `same-name semantic unit copied across multiple files` |
| `ExactUnitSameName` | `Warning` | `rust` | 4 | 10 | `crates/jmcp-app/src/microtasks.rs:82-86, crates/jmcp-app/src/toolplane_ask_flow.rs:83-87` | `same-name semantic unit copied across multiple files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 3 | 15 | `apps/cockpit/src/lib/voiceJituxSession.ts:33-36, apps/cockpit/src/lib/voiceTools.ts:22-25` | `same-name semantic unit copied across multiple files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 1 | 1 | `crates/jmcp-api/src/routes_fleet_board_support.rs:240-241, crates/jmcp-api/src/routes_fleet_board_support.rs:255-256, crates/jmcp-api/src/routes_fleet_board_support.rs:266-267, crates/jmcp-approval-telegram/src/config.rs:130-131` | `same body appears under different names across files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 2 | 9 | `apps/cockpit/src/runtime-api-guards-platform.ts:20-22, apps/cockpit/src/runtime-api-guards.ts:39-41` | `same-name semantic unit copied across multiple files` |
| `ExactUnitSameName` | `Warning` | `typescript` | 2 | 7 | `apps/cockpit/src/runtime-api-guards-platform.ts:16-18, apps/cockpit/src/runtime-api-guards.ts:35-37` | `same-name semantic unit copied across multiple files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 1 | 3 | `crates/jmcp-app/src/tests.rs:220-221, crates/jmcp-app/src/tests.rs:518-519, crates/jmcp-app/src/tests.rs:547-548` | `same body appears under different names across files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 2 | 4 | `crates/jmcp-broker/src/mcp.rs:199-201, crates/jmcp-broker/src/mcp.rs:203-205` | `same body appears under different names across files` |
| `ExactUnitSameName` | `Warning` | `rust` | 2 | 3 | `apps/jmcpctl/src/commands/jailgun.rs:153-155, crates/jmcp-api/src/routes_jailgun_policy.rs:52-54` | `same-name semantic unit copied across multiple files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 1 | 9 | `crates/jcp-core/src/lib.rs:261-262, crates/jcp-core/src/lib.rs:270-271` | `same body appears under different names across files` |
| `ExactUnitDifferentName` | `Warning` | `rust` | 1 | 5 | `crates/jmcp-adapter-jankurai/src/lib.rs:86-87, crates/jmcp-app/src/toolplane_effects.rs:81-82` | `same body appears under different names across files` |
| `ExactUnitSameName` | `Warning` | `rust` | 1 | 1 | `crates/jmcp-domain/src/errors.rs:40-41, crates/jmcp-domain/src/errors.rs:201-202` | `same-name semantic unit copied across multiple files` |

## Dimensions

| Dimension | Weight | Score | Weighted | Evidence |
| --- | ---: | ---: | ---: | --- |
| Ownership and navigation surface | 13 | 100 | 13.00 | root `AGENTS.md` present; owner map present |
| Contract and boundary integrity | 13 | 100 | 13.00 | contract surface found; generated contract artifacts found |
| Proof lanes and test routing | 12 | 100 | 12.00 | one-command setup/validation lane found; deterministic fast lane found |
| Security and supply-chain posture | 12 | 100 | 12.00 | lockfile present; secret or dependency scan tooling found |
| Code shape and semantic surface | 12 | 23 | 2.76 | largest authored code file: apps/cockpit/src/jitux/command-scenes.ts (905 LOC); code file exceeds 500 LOC |
| Data truth and workflow safety | 8 | 85 | 6.80 | database surface present; structured db boundary manifest present |
| Observability and repair evidence | 8 | 100 | 8.00 | observability libraries or patterns found; diagnostic shaping hints found |
| Context economy and agent instructions | 7 | 100 | 7.00 | root `AGENTS.md` present; root `AGENTS.md` stays short |
| Jankurai tool adoption and CI replacement | 7 | 66 | 4.62 | control-plane files present; applicable=19 |
| Python containment and polyglot hygiene | 4 | 0 | 0.00 | Python appears outside the allowed roots: services/speech/asr_sidecar.py; non-optimal product language marker: services/speech/asr_sidecar.py |
| Build speed signals | 4 | 85 | 3.40 | build acceleration markers found; targeted test/build commands found |

## Reference Profile Structure

- Applicable cells: `9` canonical=`9` noncanonical=`0` guidance missing=`0`

| Cell | Status | Canonical | Detected | Aliases | Guidance | Owner | Proof lane | Agent fix |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `web` | `canonical` | `apps/web/` | `apps/web` | `frontend/, ui/, packages/web/, packages/ui/` | `present` | `apps/web` | `rendered UX / Playwright` | `keep `apps/web/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `api` | `canonical` | `apps/api/` | `apps/api` | `api/, server/, backend/` | `present` | `apps/api` | `edge handler / contract tests` | `keep `apps/api/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `domain` | `canonical` | `crates/domain/` | `crates/domain` | `domain/, core/` | `present` | `crates/domain` | `unit / property tests` | `keep `crates/domain/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `application` | `canonical` | `crates/application/` | `crates/application` | `application/, usecases/, use-cases/` | `present` | `crates/application` | `use-case / authz tests` | `keep `crates/application/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `adapters` | `canonical` | `crates/adapters/` | `crates/adapters` | `adapters/, infra/, integrations/` | `present` | `crates/adapters` | `adapter integration tests` | `keep `crates/adapters/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `workers` | `canonical` | `crates/workers/` | `crates/workers` | `workers/, jobs/, scheduler/, queue/` | `present` | `crates/workers` | `workflow / replay tests` | `keep `crates/workers/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `contracts` | `canonical` | `contracts/` | `contracts` | `openapi/, protobuf/, json-schema/, generated/` | `present` | `contracts` | `generation / drift checks` | `keep `contracts/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `db` | `canonical` | `db/` | `db` | `migrations/, constraints/, sql/` | `present` | `db` | `migration / constraint tests` | `keep `db/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |
| `python-ai` | `not_applicable` | `python/ai-service/` | `-` | `python/, ai-service/, evals/, embeddings/, model/` | `not_required` | `python/ai-service` | `eval / contract tests` | `no action` |
| `ops` | `canonical` | `ops/` | `.github, .github/workflows, ops` | `.github/, .github/workflows/, ci/, release/, observability/, security/` | `present` | `ops` | `security lane / workflow lint` | `keep `ops/AGENTS.md` aligned with owns / forbidden / proof lane guidance` |

## Rendered UX QA

- Web surface: `true`
- Layered UX lane: `true`
- Missing: `none`

## Tool Adoption

- Control plane present: `true`
- Applicable tools: `19`
- Configured: `18`
- CI evidence: `10`
- Artifact verified: `10`
- Replaced count: `10`
- Missing CI evidence: `audit-ci, proof-routing, contract-drift, coverage-evidence, authz-matrix, input-boundary, agent-tool-supply, release-readiness, cost-budget`

| Tool | Category | Mode | Status | Replaced | Artifacts |
| --- | --- | --- | --- | --- | --- |
| `audit-ci` | `audit` | `auto` | `configured` | `manual repo scoring, ad hoc score gates` | `agent/repo-score.json, agent/repo-score.md` |
| `proof-routing` | `proof` | `auto` | `configured` | `ad hoc proof lane selection, manual proof receipts` | `agent/repo-score.json, agent/repo-score.md, target/jankurai/repair-queue.jsonl` |
| `proofbind` | `proof` | `auto` | `artifact_verified` | `manual changed-surface routing, ad hoc proof obligation lists` | `target/jankurai/proofbind/surface-witness.json, target/jankurai/proofbind/obligations.json` |
| `proofmark-rust` | `proof` | `auto` | `artifact_verified` | `line-only coverage review, manual in-diff mutation review` | `target/jankurai/proofmark/proofmark-receipt.json, target/jankurai/proofmark/proof-receipt.json` |
| `copy-code` | `audit` | `auto` | `artifact_verified` | `ad hoc copy-code review, manual duplication triage` | `target/jankurai/copy-code.json, target/jankurai/copy-code.md` |
| `security` | `security` | `auto` | `artifact_verified` | `gitleaks, dependency review, SBOM/provenance` | `target/jankurai/security/evidence.json` |
| `ci-bad-behavior` | `security` | `auto` | `artifact_verified` | `mutable workflow refs, secret echo/debug workflow checks, non-blocking security scans` | `target/jankurai/language-bad-behavior.log` |
| `git-bad-behavior` | `audit` | `auto` | `artifact_verified` | `destructive git automation, force-push release scripts, hidden stash-based state` | `target/jankurai/language-bad-behavior.log` |
| `release-bad-behavior` | `release` | `auto` | `artifact_verified` | `manual release checklist, ad hoc tag and artifact review, manual provenance review` | `target/jankurai/language-bad-behavior.log` |
| `ux-qa` | `ux` | `auto` | `artifact_verified` | `playwright, axe-core, visual baselines` | `target/jankurai/ux-qa.json` |
| `db-migration-analyze` | `db` | `auto` | `artifact_verified` | `manual migration review` | `target/jankurai/migration-report.json` |
| `contract-drift` | `contract` | `auto` | `configured` | `handwritten contract drift checks, openapi diff` | `agent/repo-score.json, agent/repo-score.md` |
| `rust-witness` | `rust` | `auto` | `artifact_verified` | `manual witness graphing` | `target/jankurai/rust/witness-graph.json` |
| `vibe-coverage` | `audit` | `auto` | `not_applicable` | `manual vibe-coding coverage spreadsheet` | `target/jankurai/vibe-coverage.json, target/jankurai/vibe-coverage.md` |
| `coverage-evidence` | `proof` | `auto` | `missing` | `manual coverage report review, ad hoc mutation survivor review` | `target/jankurai/coverage/coverage-audit.json, target/jankurai/coverage/coverage-audit.md` |
| `authz-matrix` | `security` | `auto` | `configured` | `manual authz matrix review` | `agent/repo-score.json, agent/repo-score.md` |
| `input-boundary` | `security` | `auto` | `configured` | `manual unsafe sink review` | `agent/repo-score.json, agent/repo-score.md` |
| `agent-tool-supply` | `security` | `auto` | `configured` | `manual MCP/tool trust review` | `agent/repo-score.json, agent/repo-score.md` |
| `release-readiness` | `release` | `auto` | `configured` | `manual launch checklist` | `agent/repo-score.json, agent/repo-score.md` |
| `cost-budget` | `release` | `auto` | `configured` | `manual spend review` | `agent/repo-score.json, agent/repo-score.md` |

## Boundary manifest (ingested)

- Path: `agent/boundaries.toml`
- Stack: `rust-ts-vite-react` · version: `0.5.0`
- Queue path counts — adapter: `2`, event_contract: `1`, generated_type: `1`, client_marker: `7`, streaming_exception: `1`
- Content fingerprint: `sha256:ed6ef2754ca5bb71df52e1663a30f12a48e42ad2718bd0b1eb718d29a37536fd`

## Boundary Reclassifications

No audited runtime boundary reclassifications declared.

## Coverage Evidence

- Artifact: `target/jankurai/coverage/coverage-audit.json`
- Status: `pass`
- Sources: total=`1` present=`1`
- Findings: hard=`0` soft=`0`

## Findings

1. `medium` `shape` `.`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:shape` `soft` confidence `0.76`
   Route: TLR `Entropy`, lane `fast`, owner `tools`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: `Code shape and semantic surface` scored 23 below the standard floor of 85
   Fix: split large or ambiguous authored code into smaller semantic modules with focused tests
   Rerun: `just fast`
   Fingerprint: `sha256:3eced65af9b4a4d9319c7f03a0d11664210408b8003d65258ea79a0ddd64d0fa`
   Evidence: largest authored code file: apps/cockpit/src/jitux/command-scenes.ts (905 LOC), code file exceeds 500 LOC, most code files stay under 300 LOC, copy-code advisory classes found: 22 (advisory only, no score impact)
2. `high` `proof` `agent/test-map.json`
   Rule: `HLT-004-UNMAPPED-PROOF`
   Check: `HLT-004-UNMAPPED-PROOF:proof` `hard` confidence `0.88`
   Route: TLR `Verification`, lane `fast`, owner `agent`
   Docs: `agent/JANKURAI_STANDARD.md#proof-lanes`
   Reason: path `.github/actionlint.yaml` has no test-map proof route
   Fix: add the narrowest stable prefix and runnable proof command to `agent/test-map.json`
   Rerun: `just fast`
   Fingerprint: `sha256:c8f7321cdedfc482ad06d973ca441ce7e91b348bd99bf003f596a6342238b586`
   Evidence: .github/actionlint.yaml
3. `high` `proof` `agent/test-map.json`
   Rule: `HLT-004-UNMAPPED-PROOF`
   Check: `HLT-004-UNMAPPED-PROOF:proof` `hard` confidence `0.88`
   Route: TLR `Verification`, lane `fast`, owner `agent`
   Docs: `agent/JANKURAI_STANDARD.md#proof-lanes`
   Reason: path `services/llm/.gitignore` has no test-map proof route
   Fix: add the narrowest stable prefix and runnable proof command to `agent/test-map.json`
   Rerun: `just fast`
   Fingerprint: `sha256:4e52975241a0efd77c08c90c2b5837bc025bd605c689a21d765b5e5f9aead9f3`
   Evidence: services/llm/.gitignore
4. `high` `proof` `agent/test-map.json`
   Rule: `HLT-004-UNMAPPED-PROOF`
   Check: `HLT-004-UNMAPPED-PROOF:proof` `hard` confidence `0.88`
   Route: TLR `Verification`, lane `fast`, owner `agent`
   Docs: `agent/JANKURAI_STANDARD.md#proof-lanes`
   Reason: path `services/llm/README.md` has no test-map proof route
   Fix: add the narrowest stable prefix and runnable proof command to `agent/test-map.json`
   Rerun: `just fast`
   Fingerprint: `sha256:8b3832c46f5b047acbdd96a5b7384089eb14b6843def28cbe21d36e65b6bb310`
   Evidence: services/llm/README.md
5. `high` `proof` `agent/test-map.json`
   Rule: `HLT-004-UNMAPPED-PROOF`
   Check: `HLT-004-UNMAPPED-PROOF:proof` `hard` confidence `0.88`
   Route: TLR `Verification`, lane `fast`, owner `agent`
   Docs: `agent/JANKURAI_STANDARD.md#proof-lanes`
   Reason: path `services/llm/realtime-voice.sh` has no test-map proof route
   Fix: add the narrowest stable prefix and runnable proof command to `agent/test-map.json`
   Rerun: `just fast`
   Fingerprint: `sha256:6f462fe1c0051039207c080b124bb73f7f2f73209be3d82110599c59aeab4281`
   Evidence: services/llm/realtime-voice.sh
6. `high` `proof` `agent/test-map.json`
   Rule: `HLT-004-UNMAPPED-PROOF`
   Check: `HLT-004-UNMAPPED-PROOF:proof` `hard` confidence `0.88`
   Route: TLR `Verification`, lane `fast`, owner `agent`
   Docs: `agent/JANKURAI_STANDARD.md#proof-lanes`
   Reason: path `services/llm/requirements-llm.txt` has no test-map proof route
   Fix: add the narrowest stable prefix and runnable proof command to `agent/test-map.json`
   Rerun: `just fast`
   Fingerprint: `sha256:0e973af3b52358e9e84cc9b91a5af2c5b4f7e738911c6862cc901ff88f1fd331`
   Evidence: services/llm/requirements-llm.txt
7. `high` `proof` `agent/test-map.json`
   Rule: `HLT-004-UNMAPPED-PROOF`
   Check: `HLT-004-UNMAPPED-PROOF:proof` `hard` confidence `0.88`
   Route: TLR `Verification`, lane `fast`, owner `agent`
   Docs: `agent/JANKURAI_STANDARD.md#proof-lanes`
   Reason: path `services/llm/run-llm.sh` has no test-map proof route
   Fix: add the narrowest stable prefix and runnable proof command to `agent/test-map.json`
   Rerun: `just fast`
   Fingerprint: `sha256:d223a5bcc0c38a7d8cedee7e570afc2e899a9a4abc1b17f4aa40b9a78fc1d983`
   Evidence: services/llm/run-llm.sh
8. `high` `test` `apps/cockpit/e2e/voice-live.spec.ts:131`
   Rule: `HLT-008-FALSE-GREEN-RISK`
   Check: `HLT-008-FALSE-GREEN-RISK:test` `hard` confidence `0.88`
   Route: TLR `Verification`, lane `fast`, owner `apps`
   Docs: `docs/testing.md`
   Reason: test code contains disabled, focused, tautological, or snapshot-only proof
   Fix: replace false-green tests with behavior assertions, red/green evidence, and mutation or fault checks for changed behavior
   Rerun: `just fast`
   Fingerprint: `sha256:f1319546d9ddcc2ad0fa73b81252f2dcaffcca87f6f1792078ff35c7041311f1`
   Evidence: test.skip(liveBaseURL === undefined, "voice-live lane is not active");
9. `high` `vibe` `apps/cockpit/src/jitux/command-scenes.ts:243`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `apps`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: future-hostile/dead-language term `stale` appears in product/runtime code
   Fix: remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Rerun: `just fast`
   Fingerprint: `sha256:664f016ddf18a8627f2f03aafc765c6f170140f21b0f3aed87cb19b1d55ee5ee`
   Evidence: apps/cockpit/src/jitux/command-scenes.ts:243, future-hostile/dead-language term `stale` appears
10. `high` `vibe` `apps/cockpit/src/jitux/command-scenes.ts:252`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `apps`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: future-hostile/dead-language term `stale` appears in product/runtime code
   Fix: remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Rerun: `just fast`
   Fingerprint: `sha256:22a44488c574f5410ea343a1d5261d5f72eda6d057c76483d796a33e457d592d`
   Evidence: apps/cockpit/src/jitux/command-scenes.ts:252, future-hostile/dead-language term `stale` appears
11. `high` `vibe` `apps/cockpit/src/jitux/command-scenes.ts:271`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `apps`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: future-hostile/dead-language term `stale` appears in product/runtime code
   Fix: remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Rerun: `just fast`
   Fingerprint: `sha256:3a95e296705db2829262e3d7654313b16bd2bb24252a80f78954361bb94082c0`
   Evidence: apps/cockpit/src/jitux/command-scenes.ts:271, future-hostile/dead-language term `stale` appears
12. `high` `vibe` `apps/cockpit/src/jitux/command-scenes.ts:867`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `apps`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: fallback soup detected in product code
   Fix: collapse fallback chains into explicit typed states with bounded retry policy, telemetry, and documented repair guidance
   Rerun: `just fast`
   Fingerprint: `sha256:6ed49a5ab5ffa77e471500a996b33adfb9f6b26c9c94ad8cc28e0d76c811648d`
   Evidence: apps/cockpit/src/jitux/command-scenes.ts:867 return null;
13. `high` `vibe` `apps/cockpit/src/jitux/components/NowCommandDeck.tsx:51`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `apps`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: future-hostile/dead-language term `fallback` appears in product/runtime code
   Fix: remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Rerun: `just fast`
   Fingerprint: `sha256:20588ab0c5cdc172a9cc535a31be272fece05ab0b3b24281522ddee9a09b0a90`
   Evidence: apps/cockpit/src/jitux/components/NowCommandDeck.tsx:51, future-hostile/dead-language term `fallback` appears
14. `high` `vibe` `apps/cockpit/src/jitux/components/NowCommandDeck.tsx:58`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `apps`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: future-hostile/dead-language term `fallback` appears in product/runtime code
   Fix: remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Rerun: `just fast`
   Fingerprint: `sha256:405668b38500f0f2c785e2fdc3646c2affe07c348612b96a644885963da2323c`
   Evidence: apps/cockpit/src/jitux/components/NowCommandDeck.tsx:58, future-hostile/dead-language term `fallback` appears
15. `high` `vibe` `apps/cockpit/src/jitux/components/NowCommandDeck.tsx:59`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `apps`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: future-hostile/dead-language term `fallback` appears in product/runtime code
   Fix: remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Rerun: `just fast`
   Fingerprint: `sha256:3a8361b2995af88a83bdf1f066ec3296e4bd8d1c1d762f77e25154d3277e3d52`
   Evidence: apps/cockpit/src/jitux/components/NowCommandDeck.tsx:59, future-hostile/dead-language term `fallback` appears
16. `high` `vibe` `crates/jmcp-api/src/jitux_live_cards.rs:261`
   Rule: `HLT-001-DEAD-MARKER`
   Check: `HLT-001-DEAD-MARKER:vibe` `hard` confidence `0.88`
   Route: TLR `Entropy`, lane `fast`, owner `tools`
   Docs: `docs/audit-rubric.md#future-hostile-language-rule`
   Reason: future-hostile/dead-language term `stale` appears in product/runtime code
   Fix: remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Rerun: `just fast`
   Fingerprint: `sha256:40dfd20a3f563535f7c1ea47e1b898dcfd37c5822e663fde087649511b6066ff`
   Evidence: crates/jmcp-api/src/jitux_live_cards.rs:261, future-hostile/dead-language term `stale` appears
17. `high` `python` `python/`
   Rule: `HLT-005-PYTHON-PRODUCT-TRUTH`
   Check: `HLT-005-PYTHON-PRODUCT-TRUTH:python` `hard` confidence `0.88`
   Route: TLR `Business truth`, lane `contract`, owner `tools`
   Docs: `docs/agent-native-standard.md`
   Reason: Python appears without a rare advanced-ML/data exception or owns product truth
   Fix: remove Python or box it under `python/ai-service` only when a dated advanced-ML/data exception exists; otherwise migrate it to Rust
   Rerun: `just fast`
   Fingerprint: `sha256:a9ed62b36b036c9cc50ca8f42844065f4bb44a12c1b6a715d99db7453617b019`
   Evidence: Python must stay away from product truth, repo tooling, proof lanes, backend glue, and production DB ownership
18. `medium` `python` `python/ai-service`
   Rule: `HLT-005-PYTHON-PRODUCT-TRUTH`
   Check: `HLT-005-PYTHON-PRODUCT-TRUTH:python` `soft` confidence `0.76`
   Route: TLR `Business truth`, lane `contract`, owner `tools`
   Docs: `docs/agent-native-standard.md`
   Reason: `Python containment and polyglot hygiene` scored 0 below the standard floor of 85
   Fix: remove Python unless it is a dated advanced-ML/data exception and move product truth into Rust, SQL, and generated contracts
   Rerun: `just fast`
   Fingerprint: `sha256:368ccb66eac0399810342420e1ebb35a3897858223d57c8ec2f849ea1b347f03`
   Evidence: Python appears outside the allowed roots: services/speech/asr_sidecar.py, non-optimal product language marker: services/speech/asr_sidecar.py, Python leaks into product surface, runtime code should converge to Rust, TypeScript, SQL, generated contracts, and rare advanced-ML/data Python exceptions
19. `high` `stack` `services/speech/asr_sidecar.py`
   Check: `HLT-000-SCORE-DIMENSION:stack` `hard` confidence `0.88`
   Route: TLR `Context/setup`, lane `audit`, owner `ops`
   Reason: runtime code uses a language outside the chosen optimal stack
   Fix: move product runtime behavior to Rust core, TypeScript web, SQL migrations, or generated contracts; Python needs a dated advanced-ML/data exception
   Rerun: `just score`
   Fingerprint: `sha256:ad24cbaefd44a081dfb5f4c799bb11b92e23cb062bb48e906b464e9298dcf489`
   Evidence: services/speech/asr_sidecar.py uses `.py`, Rust core + TypeScript/React/Vite + PostgreSQL + generated contracts + exception-only Python AI/data service

## Policy

- Policy file: `./agent/audit-policy.toml`
- Minimum score: `85`
- Fail on: `critical, high`

## Agent Fix Queue

1. `high` `HLT-005-PYTHON-PRODUCT-TRUTH` `python/` - remove Python or box it under `python/ai-service` only when a dated advanced-ML/data exception exists; otherwise migrate it to Rust
   Route: `Business truth`/`contract`
2. `medium` `HLT-005-PYTHON-PRODUCT-TRUTH` `python/ai-service` - remove Python unless it is a dated advanced-ML/data exception and move product truth into Rust, SQL, and generated contracts
   Route: `Business truth`/`contract`
3. `high` `HLT-004-UNMAPPED-PROOF` `agent/test-map.json` - add the narrowest stable prefix and runnable proof command to `agent/test-map.json`
   Route: `Verification`/`fast`
4. `high` `HLT-008-FALSE-GREEN-RISK` `apps/cockpit/e2e/voice-live.spec.ts` - replace false-green tests with behavior assertions, red/green evidence, and mutation or fault checks for changed behavior
   Route: `Verification`/`fast`
5. `high` `services/speech/asr_sidecar.py` - move product runtime behavior to Rust core, TypeScript web, SQL migrations, or generated contracts; Python needs a dated advanced-ML/data exception
   Route: `Context/setup`/`audit`
6. `high` `HLT-001-DEAD-MARKER` `apps/cockpit/src/jitux/command-scenes.ts` - remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Route: `Entropy`/`fast`
7. `high` `HLT-001-DEAD-MARKER` `apps/cockpit/src/jitux/command-scenes.ts` - collapse fallback chains into explicit typed states with bounded retry policy, telemetry, and documented repair guidance
   Route: `Entropy`/`fast`
8. `high` `HLT-001-DEAD-MARKER` `apps/cockpit/src/jitux/components/NowCommandDeck.tsx` - remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Route: `Entropy`/`fast`
9. `high` `HLT-001-DEAD-MARKER` `crates/jmcp-api/src/jitux_live_cards.rs` - remove or rename the marker, implement the intended behavior, model a typed unsupported state, or move docs/generated/vendor/product-copy text into an allowlisted context
   Route: `Entropy`/`fast`
10. `medium` `HLT-001-DEAD-MARKER` `.` - split large or ambiguous authored code into smaller semantic modules with focused tests
   Route: `Entropy`/`fast`
