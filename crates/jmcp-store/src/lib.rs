mod migrations;
mod projection;
mod recording;
mod replay;
mod replay_projection;
mod replay_rebuild;
mod store_queries;
mod store_records;

#[cfg(test)]
mod memory_tests;
#[cfg(test)]
mod tests;

use jmcp_domain::MemoryRecord;
use migrations::migration_sources;
use projection::projection_record_key;
use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

pub use replay::StoredEvent;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite store error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("stored json decode failed: {0}")]
    Json(#[from] serde_json::Error),
    #[error("stored uuid decode failed: {0}")]
    Uuid(#[from] uuid::Error),
}

pub type StoreResult<T> = std::result::Result<T, StoreError>;

pub struct SqliteStore {
    pub(crate) conn: Connection,
}

impl SqliteStore {
    pub fn open(path: impl AsRef<std::path::Path>) -> StoreResult<Self> {
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn in_memory() -> StoreResult<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> StoreResult<()> {
        self.conn.execute_batch(
            "create table if not exists schema_migrations (
                name text primary key,
                applied_at text not null
            );",
        )?;
        for migration in migration_sources() {
            let applied = self
                .conn
                .query_row(
                    "select 1 from schema_migrations where name = ?1",
                    [migration.name],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if applied {
                continue;
            }
            let result = self.conn.execute_batch(migration.sql);
            if migration.required {
                result?;
                self.conn.execute(
                    "insert or replace into schema_migrations (name, applied_at) values (?1, ?2)",
                    params![migration.name, chrono::Utc::now().to_rfc3339()],
                )?;
            } else {
                if result.is_ok() {
                    self.conn.execute(
                        "insert or replace into schema_migrations (name, applied_at) values (?1, ?2)",
                        params![migration.name, chrono::Utc::now().to_rfc3339()],
                    )?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn memory_fts_available(&self) -> bool {
        self.conn
            .query_row(
                "select 1 from sqlite_master where name = 'memory_records_fts'",
                [],
                |_| Ok(()),
            )
            .is_ok()
    }

    pub(crate) fn rebuild_memory_fts(&self) {
        if !self.memory_fts_available() {
            return;
        }
        let _ = self.conn.execute("delete from memory_records_fts", []);
        if let Ok(records) = self.list_memory_records() {
            for record in records {
                self.index_memory_record(&record);
            }
        }
    }

    pub(crate) fn index_memory_record(&self, record: &MemoryRecord) {
        if !self.memory_fts_available() {
            return;
        }
        let state = serde_json::to_string(&record.state).unwrap_or_default();
        let id = projection_record_key("memory_record", &record.id.to_string());
        let _ = self
            .conn
            .execute("delete from memory_records_fts where id = ?1", params![id]);
        let _ = self.conn.execute(
            "insert into memory_records_fts (id, lesson, scope, state) values (?1, ?2, ?3, ?4)",
            params![id, &record.lesson, &record.scope, state],
        );
    }
}
