//! Session write locks cover allocation, idempotency checks and event insertion together.
use super::*;
use sqlx::{Any, Connection, pool::PoolConnection};
use sha2::{Digest, Sha256};

struct WriteConnection {
    connection: PoolConnection<Any>,
    named_lock: Option<String>,
}

impl Drop for WriteConnection {
    fn drop(&mut self) {
        // MySQL locks outlive rollback. A cancelled/failed operation must not pool a locked connection.
        if self.named_lock.is_some() { self.connection.close_on_drop(); }
    }
}

impl SqlBackend {
    pub(super) fn write_events(&self, session: &str, events: &[Event], allocate: bool) -> Result<Vec<Event>> {
        if events.is_empty() { return Ok(Vec::new()); }
        let (pool, d, timeout, session, events) = (self.pool.clone(), self.dialect, self.lock_timeout, session.to_string(), events.to_vec());
        let ids_sql = self.ids_query(events.len());
        let insert_sql = format!("INSERT INTO cluaiz_events (session_id, seq, id, ts, kind, body) VALUES ({}, {}, {}, {}, {}, {})", d.p(1), d.p(2), d.p(3), d.p(4), d.p(5), d.p(6));
        block(async move {
            let mut writer = WriteConnection { connection: pool.acquire().await?, named_lock: None };
            if d == Dialect::Mysql {
                let name = format!("{:x}", Sha256::digest(format!("cluaiz_events:{session}").as_bytes()));
                writer.named_lock = Some(name.clone());
                let row = sqlx::query("SELECT CAST(GET_LOCK(?, ?) AS SIGNED)").bind(name).bind(timeout.as_secs_f64()).fetch_one(&mut *writer.connection).await?;
                anyhow::ensure!(row.try_get::<i64, _>(0)? == 1, "Session write lock timed out");
            }
            let begin = match d { Dialect::Sqlite => "BEGIN IMMEDIATE", Dialect::Postgres => "BEGIN ISOLATION LEVEL READ COMMITTED", Dialect::Mysql => "BEGIN" };
            let mut tx = writer.connection.begin_with(begin).await?;
            if d == Dialect::Postgres {
                sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))").bind(format!("cluaiz_events:{session}")).execute(&mut *tx).await?;
            }
            let ready = if allocate {
                let sql = format!("SELECT COALESCE(MAX(seq), 0) FROM cluaiz_events WHERE session_id = {}", d.p(1));
                let max: i64 = sqlx::query(AssertSqlSafe(sql.as_str())).bind(&session).fetch_one(&mut *tx).await?.try_get(0)?;
                anyhow::ensure!(max >= 0, "Invalid stored event sequence");
                let mut query = sqlx::query(AssertSqlSafe(ids_sql.as_str())).bind(&session);
                for event in &events { query = query.bind(&event.id); }
                let mut known = HashSet::new();
                for row in query.fetch_all(&mut *tx).await? { known.insert(text(&row, 0)?); }
                super::super::numbered(&events, max as u64 + 1, &known)?
            } else { events };
            for event in &ready {
                sqlx::query(AssertSqlSafe(insert_sql.as_str())).bind(&session).bind(i64::try_from(event.seq)?).bind(&event.id).bind(&event.ts).bind(&event.kind).bind(serde_json::to_string(event)?).execute(&mut *tx).await?;
            }
            tx.commit().await?;
            if let Some(name) = &writer.named_lock {
                let row = sqlx::query("SELECT CAST(RELEASE_LOCK(?) AS SIGNED)").bind(name).fetch_one(&mut *writer.connection).await?;
                anyhow::ensure!(row.try_get::<i64, _>(0)? == 1, "Could not release session write lock");
                writer.named_lock = None;
            }
            Ok(ready)
        }).context("Could not write the events")
    }
}

#[cfg(test)]
#[path = "test_sql_append.rs"]
mod tests;
