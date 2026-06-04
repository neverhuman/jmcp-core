# Database

Migrations live in `db/migrations/`. Constraint truth lives in `db/constraints/`.

The `jmcp-store` crate embeds the migration SQL from this directory and tests
that every committed `*.sql` migration is represented by the embedded migration
list. Run `just db-migration-analyze` for the migration receipt consumed by the
release and Jankurai lanes.
