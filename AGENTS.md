# JMCP Core Agent Instructions

This repository follows the runtime toolchain instructions at:

@/home/ubuntu/.codex/RTK.md

## Scope

`jmcp-core` owns the authoritative backend, data, protocol,
MPC/control-plane, approvals, audit, replay, governance, and Rust operator
surfaces for JMCP. JCP/1.0.0 remains the protocol and JPCM remains the backbone
and transport profile.

## Agent Rules

- Use the `rtk` prefix for shell commands.
- Treat `AGENT_CHAT.md` as append-only.
- Keep work scoped to core-owned Rust crates, backend apps, data, contracts,
  governance docs, and proof lanes.
- Do not hand-edit generated contracts; regenerate through declared commands.
- Preserve other agents' edits. If a file has changed unexpectedly, inspect and merge rather than overwrite.

## Jankurai

<!-- jankurai generated adapter -->
<!-- jankurai agent request v1 sha256:REPLACE_WITH_HASH -->

Read `agent/JANKURAI_STANDARD.md` before Jankurai-scoped work. For explicit phase or MASTER_PLAN work only, read `agent/MASTER_PLAN.md` before `tips/phases/00-phase-index.md`; otherwise, user-provided implementation or handoff plans are controlling. Keep generated artifacts under their declared source commands.
