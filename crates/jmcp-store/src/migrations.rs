#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct StoreMigration {
    pub(crate) name: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) required: bool,
}

const STORE_MIGRATIONS: &[StoreMigration] = &[
    StoreMigration {
        name: "0001_initial.sql",
        sql: include_str!("../../../db/migrations/0001_initial.sql"),
        required: true,
    },
    StoreMigration {
        name: "0002_memory_fts.sql",
        sql: include_str!("../../../db/migrations/0002_memory_fts.sql"),
        required: false,
    },
    StoreMigration {
        name: "0003_projection_record_keys.sql",
        sql: include_str!("../../../db/migrations/0003_projection_record_keys.sql"),
        required: true,
    },
];

pub(crate) fn migration_sources() -> &'static [StoreMigration] {
    STORE_MIGRATIONS
}
