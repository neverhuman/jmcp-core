# db/AGENTS.md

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
## Local DB Guidance

Owns `db/`, `db/migrations/`, and `db/constraints/`.

Forbidden: application logic, transport routing, UI concerns, stored secrets,
and direct database writes outside backend-owned store transactions.

Proof lane: `just db-migration-analyze` and
`cargo test -p jmcp-store migration --locked`.

Durable schema truth lives in versioned SQL under `db/migrations/`; durable
constraint truth lives under `db/constraints/`. Keep those files aligned with
the embedded migration list in `crates/jmcp-store/src/migrations.rs`.

If jankurai is installed, run `jankurai update --client-start --quiet` before work; do not apply updates unless the user asks.
