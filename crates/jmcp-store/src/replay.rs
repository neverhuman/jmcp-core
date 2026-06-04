use crate::{SqliteStore, StoreResult};
use jmcp_domain::WorkOrder;
use rusqlite::types::Type;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StoredEvent {
    pub id: i64,
    pub aggregate_id: Uuid,
    pub event_type: String,
    pub data: Value,
    pub created_at: String,
}

impl SqliteStore {
    pub fn event_count(&self) -> StoreResult<i64> {
        Ok(self
            .conn
            .query_row("select count(*) from events", [], |row| row.get(0))?)
    }

    pub fn event_watermark(&self) -> StoreResult<i64> {
        Ok(self
            .conn
            .query_row("select coalesce(max(id), 0) from events", [], |row| {
                row.get(0)
            })?)
    }

    pub fn replay_work_orders(&self) -> StoreResult<Vec<WorkOrder>> {
        Ok(self
            .replay_projection()?
            .work_orders
            .into_values()
            .collect())
    }

    pub fn events_after(&self, after: i64) -> StoreResult<Vec<StoredEvent>> {
        let mut stmt = self.conn.prepare(
            "select id, aggregate_id, event_type, data, created_at from events where id > ?1 order by id asc",
        )?;
        let rows = stmt.query_map([after], |row| {
            let aggregate_id: String = row.get(1)?;
            let data: String = row.get(3)?;
            let aggregate_id = Uuid::parse_str(&aggregate_id).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(1, Type::Text, Box::new(err))
            })?;
            let data = serde_json::from_str(&data).map_err(|err| {
                rusqlite::Error::FromSqlConversionFailure(3, Type::Text, Box::new(err))
            })?;
            Ok(StoredEvent {
                id: row.get(0)?,
                aggregate_id,
                event_type: row.get(2)?,
                data,
                created_at: row.get(4)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }
}
