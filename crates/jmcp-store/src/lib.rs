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
use rusqlite::{params, Connection};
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
        for migration in migration_sources() {
            let result = self.conn.execute_batch(migration.sql);
            if migration.required {
                result?;
            } else {
                let _ = result;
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
        let _ = self.conn.execute(
            "delete from memory_records_fts where id = ?1",
            params![record.id.to_string()],
        );
        let _ = self.conn.execute(
            "insert into memory_records_fts (id, lesson, scope, state) values (?1, ?2, ?3, ?4)",
            params![record.id.to_string(), &record.lesson, &record.scope, state],
        );
    }
}
