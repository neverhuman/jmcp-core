use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use crate::projection::{append_event_on, project_control_plane_on, projection_record_key};
use crate::{SqliteStore, StoreResult};

impl SqliteStore {
    pub(crate) fn list_json<T>(&self, sql: &str) -> StoreResult<Vec<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut values = Vec::new();
        for row in rows {
            let data = row?;
            values.push(serde_json::from_str(&data)?);
        }
        Ok(values)
    }

    pub(crate) fn get_json<T, P>(&self, sql: &str, params: P) -> StoreResult<Option<T>>
    where
        T: serde::de::DeserializeOwned,
        P: rusqlite::Params,
    {
        let data: Option<String> = self
            .conn
            .query_row(sql, params, |row| row.get(0))
            .optional()?;
        data.map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(Into::into)
    }

    pub(crate) fn list_control_plane<T>(&self, kind: &str) -> StoreResult<Vec<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let mut stmt = self.conn.prepare(
            "select data from control_plane_records where kind = ?1 order by updated_at desc",
        )?;
        let rows = stmt.query_map([kind], |row| row.get::<_, String>(0))?;
        let mut values = Vec::new();
        for row in rows {
            let data = row?;
            values.push(serde_json::from_str(&data)?);
        }
        Ok(values)
    }

    pub(crate) fn get_control_plane<T>(&self, kind: &str, id: &str) -> StoreResult<Option<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let id = projection_record_key(kind, id);
        let data: Option<String> = self
            .conn
            .query_row(
                "select data from control_plane_records where kind = ?1 and id = ?2",
                [kind, id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        data.map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(Into::into)
    }

    pub(crate) fn record_control_plane<T>(
        &self,
        kind: &str,
        event_type: &str,
        record: &T,
    ) -> StoreResult<()>
    where
        T: serde::Serialize,
    {
        let data = serde_json::to_value(record)?;
        let id = record_id(&data)?;
        let updated_at = record_updated_at(&data)?;
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, id, event_type, &data)?;
        project_control_plane_on(&tx, id, kind, &data, &updated_at)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn list_toolplane<T>(&self, kind: &str) -> StoreResult<Vec<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let mut stmt = self.conn.prepare(
            "select data from toolplane_records where kind = ?1 order by updated_at desc",
        )?;
        let rows = stmt.query_map([kind], |row| row.get::<_, String>(0))?;
        let mut values = Vec::new();
        for row in rows {
            let data = row?;
            values.push(serde_json::from_str(&data)?);
        }
        Ok(values)
    }

    pub(crate) fn get_toolplane<T>(&self, kind: &str, id: &str) -> StoreResult<Option<T>>
    where
        T: serde::de::DeserializeOwned,
    {
        let id = projection_record_key(kind, id);
        let data: Option<String> = self
            .conn
            .query_row(
                "select data from toolplane_records where kind = ?1 and id = ?2",
                [kind, id.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        data.map(|data| serde_json::from_str(&data))
            .transpose()
            .map_err(Into::into)
    }

    pub(crate) fn record_toolplane<T>(
        &self,
        kind: &str,
        event_type: &str,
        id: &str,
        record: &T,
    ) -> StoreResult<()>
    where
        T: serde::Serialize,
    {
        let data = serde_json::to_value(record)?;
        let updated_at = record_updated_at(&data)?;
        let record_key = projection_record_key(kind, id);
        let tx = self.conn.unchecked_transaction()?;
        append_event_on(&tx, aggregate_id(id), event_type, &data)?;
        tx.execute(
            "insert into toolplane_records (id, kind, data, updated_at) values (?1, ?2, ?3, ?4)
             on conflict(id) do update set kind=excluded.kind, data=excluded.data, updated_at=excluded.updated_at",
            params![record_key, kind, data.to_string(), updated_at],
        )?;
        tx.commit()?;
        Ok(())
    }
}

fn aggregate_id(id: &str) -> Uuid {
    Uuid::parse_str(id).unwrap_or_else(|_| Uuid::nil())
}

fn record_id(data: &serde_json::Value) -> StoreResult<Uuid> {
    let Some(id) = data.get("id").and_then(|value| value.as_str()) else {
        return Ok(Uuid::new_v4());
    };
    Ok(Uuid::parse_str(id)?)
}

fn record_updated_at(data: &serde_json::Value) -> StoreResult<String> {
    let Some(updated_at) = data
        .get("updatedAt")
        .and_then(|value| value.as_str())
        .or_else(|| data.get("observedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("updated_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("observed_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("decidedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("decided_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("observedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("observed_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("createdAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("created_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("openedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("opened_at").and_then(|value| value.as_str()))
        .or_else(|| data.get("startedAt").and_then(|value| value.as_str()))
        .or_else(|| data.get("started_at").and_then(|value| value.as_str()))
    else {
        return Ok(chrono::Utc::now().to_rfc3339());
    };
    Ok(updated_at.to_owned())
}
