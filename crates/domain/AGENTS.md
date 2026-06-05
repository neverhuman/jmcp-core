# crates/domain/AGENTS.md

<!-- jankurai generated adapter -->
<!-- jankurai agent request v1 sha256:REPLACE_WITH_HASH -->
Read `AGENTS.md` first. Use `agent/JANKURAI_STANDARD.md` as the canonical jankurai standard.
## Workspace Boundary

- Work only in the user-named active repo/worktree.
- Never switch to sibling clones, archives, backups, resolved symlink targets, `/tmp` worktrees, or duplicate roots.
- Never create repo copies or side folders outside the active repo; preserve work with git branches.
- Before edits, report `pwd`, `git rev-parse --show-toplevel`, and `git status --short --branch`.
- Use Jeryu APIs/CLI for local GitLab/MR work; no `glab`, credential scraping, or raw local GitLab API calls.

When a user provides a paper, release, implementation, or handoff plan in the conversation, treat that plan as the controlling plan. Do not route such plans through the separate local phase workflow unless the user explicitly names MASTER_PLAN phase work.
Owns `crates/domain/`.
Forbidden: I/O glue, transport routing, and persistence code.
Proof lane: `unit / property tests`.
If jankurai is installed, run `jankurai update --client-start --quiet` before work; do not apply updates unless the user asks.

## Exception Surface

`crates/domain/` is the pure-domain boundary placeholder. It is intentionally
agent-readable until a Rust domain crate is introduced, but any repair routed
here must preserve an agent-friendly typed error surface:

- type: `DomainError`
- purpose: describe domain-rule violations without reaching into I/O,
  transport, or persistence concerns.
- reason: name the failed invariant, the aggregate or value object involved,
  and the correlation id when one exists.
- diagnostic_class: `domain.boundary.invariant`
- common_fixes: add or refine the pure domain invariant, add deterministic
  unit or property coverage, or route non-domain behavior back to the runtime
  boundary.
- docs_url: `docs/boundaries.md#data-boundary`
- repair_hint: keep durable truth and side effects out of this path; prove the
  repair with the mapped `crates/` fast lane or narrower unit/property tests.
