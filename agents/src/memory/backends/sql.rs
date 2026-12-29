//! One SQL adapter for SQLite, Postgres and MySQL (also MariaDB): the user gives a connection URL
//! (`sqlite://…`, `postgres://…`, `mysql://…`). Same tables and queries everywhere; only the
//! placeholders and three column types differ per database.
//!
//! Tables (created when missing): `cluaiz_events` (one row per event, key `(session_id, seq)`, unique
//! `(session_id, id)`), `cluaiz_sessions` (the header as JSON, with its `org_id` and `owner` as columns; Postgres hides other
//! organisations' rows with row level security), `cluaiz_blobs` (bytes by sha256) and `cluaiz_records` (users, organisations and activity
//! lines: `kind`, `id`, `org_id`, the JSON; row level security on Postgres too).

use super::{block, Backend};
use crate::memory::{events::Event, unreadable};
use cluaiz_core::later::saved;
use crate::memory::store::{SessionHeader, DeleteReport, Page};
use anyhow::{Context, Result};
use sqlx::any::{AnyPoolOptions, AnyRow};
// Every dynamic query here is built from constant SQL and the dialect's numbered placeholders
// (`$1` or `?`); values always go through `bind`, never into the text (sqlx 0.9 asks for this marker)
use sqlx::AssertSqlSafe;
use sqlx::{AnyPool, Row};
use std::collections::HashSet;

#[path = "sql_append.rs"]
mod append;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dialect {
    Sqlite,
    Postgres,
    Mysql,
}

impl Dialect {
    pub fn of(url: &str) -> Result<Self> {
        let scheme = url.split(':').next().unwrap_or_default().to_ascii_lowercase();
        Ok(match scheme.as_str() {
            "sqlite" => Self::Sqlite,
            "postgres" | "postgresql" => Self::Postgres,
            "mysql" | "mariadb" => Self::Mysql,
            other => anyhow::bail!("Not a SQL URL (sqlite://, postgres://, mysql://): {other}"),
        })
    }

    /// The `n`-th placeholder, from 1
    fn p(self, n: usize) -> String {
        match self {
            Self::Postgres => format!("${n}"),
            _ => "?".to_string(),
        }
    }

    fn bytes_type(self) -> &'static str {
        match self {
            Self::Sqlite => "BLOB",
            Self::Postgres => "BYTEA",
            Self::Mysql => "LONGBLOB",
        }
    }

    fn text_type(self) -> &'static str {
        match self {
            Self::Mysql => "LONGTEXT",
            _ => "TEXT",
        }
    }
}

/// A SQLite URL the driver reads the same on every system: `sqlite://C:/x.db` and
/// `sqlite:///C:/x.db` (a Windows drive) become `sqlite:C:/x.db`, which URL parsing keeps intact
pub fn sqlite_url(url: &str) -> String {
    let rest = url.trim_start_matches("sqlite:").trim_start_matches("//");
    let drive = |s: &str| s.len() > 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':';
    if drive(rest) {
        return format!("sqlite:{rest}");
    }
    if let Some(stripped) = rest.strip_prefix('/') {
        if drive(stripped) {
            return format!("sqlite:{stripped}");
        }
    }
    url.to_string()
}

/// A text column: MySQL's LONGTEXT reaches the generic driver as bytes
fn text(row: &AnyRow, index: usize) -> Result<String> {
    match row.try_get::<String, _>(index) {
        Ok(text) => Ok(text),
        Err(_) => Ok(String::from_utf8(row.try_get::<Vec<u8>, _>(index)?)?),
    }
}

pub struct SqlBackend {
    pool: AnyPool,
    dialect: Dialect,
    lock_timeout: std::time::Duration,
}

impl SqlBackend {
    /// Connects and creates the tables when missing
    /// `timeout`: how long a call waits for a connection (`connect_timeout_seconds`)
    pub fn connect(url: &str, timeout: std::time::Duration) -> Result<Self> {
        let dialect = Dialect::of(url)?;
        sqlx::any::install_default_drivers();
        let mut url = if dialect == Dialect::Sqlite { sqlite_url(url) } else { url.to_string() };
        if dialect == Dialect::Sqlite && !url.contains("mode=") {
            url.push_str(if url.contains('?') { "&mode=rwc" } else { "?mode=rwc" });
        }
        let pool = block(async move {
            AnyPoolOptions::new().max_connections(if dialect == Dialect::Sqlite { 1 } else { 4 }).acquire_timeout(timeout).connect(&url).await
        })
        .context("Could not connect to the SQL store")?;
        let backend = Self { pool, dialect, lock_timeout: timeout };
        backend.create_tables()?;
        Ok(backend)
    }

    fn create_tables(&self) -> Result<()> {
        let d = self.dialect;
        let statements = vec![
            format!(
                "CREATE TABLE IF NOT EXISTS cluaiz_events (session_id VARCHAR(255) NOT NULL, seq BIGINT NOT NULL, id VARCHAR(160) NOT NULL, ts VARCHAR(40) NOT NULL, kind VARCHAR(64) NOT NULL, body {} NOT NULL, PRIMARY KEY (session_id, seq))",
                d.text_type()
            ),
            format!("CREATE TABLE IF NOT EXISTS cluaiz_sessions (session_id VARCHAR(255) NOT NULL PRIMARY KEY, org_id VARCHAR(255) NOT NULL, owner VARCHAR(255) NOT NULL, updated VARCHAR(40) NOT NULL, header {} NOT NULL)", d.text_type()),
            format!("CREATE TABLE IF NOT EXISTS cluaiz_blobs (hash CHAR(64) NOT NULL PRIMARY KEY, bytes {} NOT NULL)", d.bytes_type()),
            format!("CREATE TABLE IF NOT EXISTS cluaiz_records (kind VARCHAR(32) NOT NULL, id VARCHAR(255) NOT NULL, org_id VARCHAR(255) NOT NULL, body {} NOT NULL, PRIMARY KEY (kind, id))", d.text_type()),
        ];
        // Postgres: rows of other organisations are hidden from every role but the table owner (the
        // Engine), so a database role made for one organisation (`SET cluaiz.org_id = 'org_x'`) reads
        // only that organisation's sessions and events
        let mut statements = statements;
        if d == Dialect::Postgres {
            statements.extend([
                "ALTER TABLE cluaiz_sessions ENABLE ROW LEVEL SECURITY".to_string(),
                "ALTER TABLE cluaiz_events ENABLE ROW LEVEL SECURITY".to_string(),
                "DROP POLICY IF EXISTS cluaiz_org ON cluaiz_sessions".to_string(),
                "CREATE POLICY cluaiz_org ON cluaiz_sessions USING (org_id = current_setting('cluaiz.org_id', true))".to_string(),
                "ALTER TABLE cluaiz_records ENABLE ROW LEVEL SECURITY".to_string(),
                "DROP POLICY IF EXISTS cluaiz_org ON cluaiz_records".to_string(),
                "CREATE POLICY cluaiz_org ON cluaiz_records USING (org_id = current_setting('cluaiz.org_id', true))".to_string(),
                "DROP POLICY IF EXISTS cluaiz_org ON cluaiz_events".to_string(),
                "CREATE POLICY cluaiz_org ON cluaiz_events USING (EXISTS (SELECT 1 FROM cluaiz_sessions s WHERE s.session_id = cluaiz_events.session_id AND s.org_id = current_setting('cluaiz.org_id', true)))".to_string(),
            ]);
        }
        let pool = self.pool.clone();
        block(async move {
            // Postgres: two Engines (or tests) starting at once on an empty database would both
            // create the tables and one would fail on the type catalogue; a transaction-scoped
            // advisory lock lets one create them while the other waits and then finds them
            let mut tx = pool.begin().await?;
            if d == Dialect::Postgres {
                sqlx::query("SELECT pg_advisory_xact_lock(7243012025)").execute(&mut *tx).await?;
            }
            for sql in statements {
                sqlx::query(AssertSqlSafe(sql.as_str())).execute(&mut *tx).await?;
            }
            // MySQL has no CREATE INDEX IF NOT EXISTS: an existing index is an error to ignore
            let index = match d {
                Dialect::Mysql => "CREATE UNIQUE INDEX cluaiz_events_id ON cluaiz_events (session_id, id)",
                _ => "CREATE UNIQUE INDEX IF NOT EXISTS cluaiz_events_id ON cluaiz_events (session_id, id)",
            };
            if let Err(e) = sqlx::query(index).execute(&mut *tx).await {
                if d != Dialect::Mysql || !e.to_string().contains("Duplicate key name") {
                    return Err(e);
                }
            }
            tx.commit().await?;
            Ok::<_, sqlx::Error>(())
        })
        .context("Could not create the session tables")
    }

    fn ids_query(&self, count: usize) -> String {
        let marks: Vec<String> = (0..count).map(|i| self.dialect.p(i + 2)).collect();
        format!("SELECT id FROM cluaiz_events WHERE session_id = {} AND id IN ({})", self.dialect.p(1), marks.join(", "))
    }

    fn event_of(row: &AnyRow) -> Result<Event> {
        Ok(serde_json::from_str(&text(row, 0)?)?)
    }
}

impl Backend for SqlBackend {
    fn append_atomic(&self, session: &str, events: &[Event]) -> Result<Option<Vec<Event>>> {
        self.write_events(session, events, true).map(Some)
    }
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
        let d = self.dialect;
        let delete = format!("DELETE FROM cluaiz_records WHERE kind = {} AND id = {}", d.p(1), d.p(2));
        let insert = format!("INSERT INTO cluaiz_records (kind, id, org_id, body) VALUES ({}, {}, {}, {})", d.p(1), d.p(2), d.p(3), d.p(4));
        let (pool, kind, id, org, body) = (self.pool.clone(), kind.to_string(), id.to_string(), org.to_string(), body.to_string());
        block(async move {
            let mut tx = pool.begin().await?;
            sqlx::query(AssertSqlSafe(delete.as_str())).bind(kind.clone()).bind(id.clone()).execute(&mut *tx).await?;
            sqlx::query(AssertSqlSafe(insert.as_str())).bind(kind).bind(id).bind(org).bind(body).execute(&mut *tx).await?;
            tx.commit().await
        })
        .context("Could not write the record")
    }

    fn record(&self, kind: &str, id: &str) -> Result<Option<String>> {
        let sql = format!("SELECT body FROM cluaiz_records WHERE kind = {} AND id = {}", self.dialect.p(1), self.dialect.p(2));
        let (pool, kind, id) = (self.pool.clone(), kind.to_owned(), id.to_owned());
        let row = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(kind).bind(id).fetch_optional(&pool).await })?;
        row.map(|row| text(&row, 0)).transpose()
    }

    fn delete_record(&self, kind: &str, id: &str) -> Result<()> {
        let sql = format!("DELETE FROM cluaiz_records WHERE kind = {} AND id = {}", self.dialect.p(1), self.dialect.p(2));
        let (pool, kind, id) = (self.pool.clone(), kind.to_owned(), id.to_owned());
        block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(kind).bind(id).execute(&pool).await })?;
        Ok(())
    }

    fn records(&self, kind: &str) -> Result<Vec<String>> {
        let sql = format!("SELECT body FROM cluaiz_records WHERE kind = {} ORDER BY id", self.dialect.p(1));
        let (pool, kind) = (self.pool.clone(), kind.to_string());
        let rows = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(kind).fetch_all(&pool).await })?;
        rows.iter().map(|r| text(r, 0)).collect()
    }

    fn last_seq(&self, session: &str) -> Result<u64> {
        let sql = format!("SELECT COALESCE(MAX(seq), 0) FROM cluaiz_events WHERE session_id = {}", self.dialect.p(1));
        let (pool, session) = (self.pool.clone(), session.to_string());
        let max: i64 = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(session).fetch_one(&pool).await?.try_get::<i64, _>(0) })?;
        Ok(max as u64)
    }

    fn known_ids(&self, session: &str, ids: &[String]) -> Result<HashSet<String>> {
        let sql = self.ids_query(ids.len());
        let (pool, session, ids) = (self.pool.clone(), session.to_string(), ids.to_vec());
        block(async move {
            let mut query = sqlx::query(AssertSqlSafe(sql.as_str())).bind(session);
            for id in ids {
                query = query.bind(id);
            }
            let rows = query.fetch_all(&pool).await?;
            rows.iter().map(|r| r.try_get::<String, _>(0).or_else(|_| r.try_get::<Vec<u8>, _>(0).map(|b| String::from_utf8_lossy(&b).into_owned()))).collect::<Result<HashSet<_>, _>>()
        })
        .map_err(Into::into)
    }

    fn insert(&self, session: &str, events: &[Event]) -> Result<()> {
        self.write_events(session, events, false).map(|_| ())
    }

    fn page(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Page> {
        let d = self.dialect;
        let before = before.map_or(i64::MAX, |b| b as i64);
        // One row more than asked tells whether older events exist
        let sql = format!("SELECT body FROM cluaiz_events WHERE session_id = {} AND seq < {} ORDER BY seq DESC LIMIT {}", d.p(1), d.p(2), limit + 1);
        let (pool, session) = (self.pool.clone(), session.to_string());
        let rows = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(session).bind(before).fetch_all(&pool).await })?;
        let more = rows.len() > limit;
        let mut events = rows.iter().take(limit).map(Self::event_of).collect::<Result<Vec<_>>>()?;
        events.reverse();
        Ok(Page { events, more })
    }

    fn all(&self, session: &str) -> Result<Vec<Event>> {
        let sql = format!("SELECT body FROM cluaiz_events WHERE session_id = {} ORDER BY seq", self.dialect.p(1));
        let (pool, session) = (self.pool.clone(), session.to_string());
        let rows = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(session).fetch_all(&pool).await })?;
        rows.iter().map(Self::event_of).collect()
    }

    fn get_header(&self, session: &str) -> Result<Option<SessionHeader>> {
        let sql = format!("SELECT header FROM cluaiz_sessions WHERE session_id = {}", self.dialect.p(1));
        let (pool, session, id) = (self.pool.clone(), session.to_string(), session.to_string());
        let row = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(session).fetch_optional(&pool).await })?;
        row.map(|r| unreadable::parse("session", &id, text(&r, 0)?.as_bytes())).transpose()
    }

    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        let d = self.dialect;
        let delete = format!("DELETE FROM cluaiz_sessions WHERE session_id = {}", d.p(1));
        let insert = format!("INSERT INTO cluaiz_sessions (session_id, org_id, owner, updated, header) VALUES ({}, {}, {}, {}, {})", d.p(1), d.p(2), d.p(3), d.p(4), d.p(5));
        let (pool, id, updated, body) = (self.pool.clone(), header.id.clone(), header.updated.clone(), saved(|| serde_json::to_string(header))?);
        let (mut org, owner) = (crate::memory::directory::named_org(header), crate::memory::directory::owner_of(header).to_string());
        // An automation and its runs are in the organisation of their project, whose record is in this database
        let project = header.project_id.clone().filter(|_| matches!(header.kind.as_deref(), Some("automation" | "run")));
        let of_project = format!("SELECT org_id FROM cluaiz_records WHERE kind = 'project' AND id = {}", d.p(1));
        block(async move {
            let mut tx = pool.begin().await?;
            if let Some(project) = project {
                if let Some(row) = sqlx::query(AssertSqlSafe(of_project.as_str())).bind(project).fetch_optional(&mut *tx).await? {
                    org = text(&row, 0).map_err(|e| sqlx::Error::Decode(e.into()))?;
                }
            }
            sqlx::query(AssertSqlSafe(delete.as_str())).bind(id.clone()).execute(&mut *tx).await?;
            sqlx::query(AssertSqlSafe(insert.as_str())).bind(id).bind(org).bind(owner).bind(updated).bind(body).execute(&mut *tx).await?;
            tx.commit().await
        })
        .context("Could not write the session header")
    }

    fn headers(&self) -> Result<Vec<SessionHeader>> {
        let pool = self.pool.clone();
        let rows = block(async move { sqlx::query("SELECT session_id, header FROM cluaiz_sessions ORDER BY updated DESC").fetch_all(&pool).await })?;
        let read = |r: &AnyRow| Ok(unreadable::parse("session", &text(r, 0)?, text(r, 1).unwrap_or_default().as_bytes()).ok());
        rows.iter().filter_map(|r| read(r).transpose()).collect()
    }

    fn delete(&self, session: &str) -> Result<DeleteReport> {
        let d = self.dialect;
        let events = format!("DELETE FROM cluaiz_events WHERE session_id = {}", d.p(1));
        let header = format!("DELETE FROM cluaiz_sessions WHERE session_id = {}", d.p(1));
        let (pool, session) = (self.pool.clone(), session.to_string());
        let rows = block(async move {
            let mut tx = pool.begin().await?;
            let removed = sqlx::query(AssertSqlSafe(events.as_str())).bind(session.clone()).execute(&mut *tx).await?.rows_affected();
            sqlx::query(AssertSqlSafe(header.as_str())).bind(session).execute(&mut *tx).await?;
            tx.commit().await?;
            Ok::<_, sqlx::Error>(removed)
        })?;
        Ok(DeleteReport { files: usize::from(rows > 0), bytes: 0 })
    }

    fn put_blob(&self, hex: &str, bytes: &[u8]) -> Result<()> {
        if self.get_blob(hex)?.is_some() {
            return Ok(());
        }
        let d = self.dialect;
        let sql = format!("INSERT INTO cluaiz_blobs (hash, bytes) VALUES ({}, {})", d.p(1), d.p(2));
        let (pool, hex, bytes) = (self.pool.clone(), hex.to_string(), bytes.to_vec());
        let result = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(hex).bind(bytes).execute(&pool).await });
        match result {
            Ok(_) => Ok(()),
            // Another writer stored the same content first
            Err(e) if e.as_database_error().is_some_and(|d| d.is_unique_violation()) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    fn get_blob(&self, hex: &str) -> Result<Option<Vec<u8>>> {
        let sql = format!("SELECT bytes FROM cluaiz_blobs WHERE hash = {}", self.dialect.p(1));
        let (pool, hex) = (self.pool.clone(), hex.to_string());
        let row = block(async move { sqlx::query(AssertSqlSafe(sql.as_str())).bind(hex).fetch_optional(&pool).await })?;
        row.map(|r| r.try_get::<Vec<u8>, _>(0).map_err(Into::into)).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::Generic;
    use crate::memory::store::EventStore;
    use crate::memory::NewEvent;

    fn sqlite() -> (Generic<SqlBackend>, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("cluaiz-sql-test-{}.db", uuid::Uuid::new_v4().simple()));
        let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
        (Generic::new(SqlBackend::connect(&url, std::time::Duration::from_secs(10)).unwrap()), path)
    }

    #[test]
    fn test_record_crud_sqlite() {
        let (store, path) = sqlite();
        assert!(crate::memory::backends::tests::record_conformance(&store.backend).is_ok());
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn test_sqlite_urls_keep_a_windows_drive() {
        assert_eq!(sqlite_url("sqlite://C:/a/b.db"), "sqlite:C:/a/b.db");
        assert_eq!(sqlite_url("sqlite:///C:/a/b.db"), "sqlite:C:/a/b.db");
        assert_eq!(sqlite_url("sqlite:///home/a/b.db"), "sqlite:///home/a/b.db");
    }

    #[test]
    fn test_sqlite_store_conformance() {
        let (store, path) = sqlite();
        crate::memory::store::tests::conformance(&store);
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    /// The column that row level security reads: a run is in its project's organisation, a chat in its own
    #[test]
    fn a_header_is_filed_under_its_organisation() {
        let (store, path) = sqlite();
        store.put_record("project", "p_team", "org_team", "{}").unwrap();
        let header = |id: &str, project: &str, kind: Option<&str>| SessionHeader { id: id.into(), owner: Some("u_ann".into()), project_id: Some(project.into()), kind: kind.map(str::to_string), ..Default::default() };
        for (id, project, kind, org) in [("s_run", "p_team", Some("run"), "org_team"), ("s_lost", "p_gone", Some("run"), "org_u_ann"), ("s_chat", "p_team", None, "org_u_ann")] {
            store.backend.put_header(&header(id, project, kind)).unwrap();
            let (pool, session) = (store.backend.pool.clone(), id.to_string());
            let row = block(async move { sqlx::query("SELECT org_id FROM cluaiz_sessions WHERE session_id = ?").bind(session).fetch_one(&pool).await }).unwrap();
            assert_eq!(text(&row, 0).unwrap(), org, "{id}");
        }
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn test_sqlite_keeps_events_after_reconnect() {
        let (store, path) = sqlite();
        store.append("c", vec![NewEvent::new("message", serde_json::json!({ "role": "user", "text": "hi" })).with_id("m1")]).unwrap();
        drop(store);
        let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
        let again = Generic::new(SqlBackend::connect(&url, std::time::Duration::from_secs(10)).unwrap());
        assert!(again.append("c", vec![NewEvent::new("message", serde_json::json!({ "role": "user", "text": "hi" })).with_id("m1")]).unwrap().is_empty());
        assert_eq!(again.read("c").unwrap().events.len(), 1);
        drop(again);
        let _ = std::fs::remove_file(path);
    }

    /// Two writers on one database (two Engines): every event of both is stored once, seqs 1..n with
    /// no gap or repeat. On a real server too when CLUAIZ_TEST_EMBED_POSTGRES_URL is set.
    fn two_writers(url: &str) {
        let connect = || Generic::new(SqlBackend::connect(url, std::time::Duration::from_secs(30)).unwrap());
        let (a, b) = (std::sync::Arc::new(connect()), std::sync::Arc::new(connect()));
        let session = format!("two-{}", uuid::Uuid::new_v4().simple());
        let writers: Vec<_> = [a.clone(), b.clone()]
            .into_iter()
            .enumerate()
            .map(|(w, store)| {
                let session = session.clone();
                std::thread::spawn(move || {
                    for i in 0..40 {
                        store.append(&session, vec![NewEvent::new("message", serde_json::json!({ "text": format!("{w}-{i}") }))]).unwrap();
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        let events = a.read(&session).unwrap().events;
        let seqs: Vec<u64> = events.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, (1..=80).collect::<Vec<u64>>());
    }

    #[test]
    fn test_two_writers_on_one_database_keep_every_event_once() {
        let (store, path) = sqlite();
        drop(store);
        two_writers(&format!("sqlite://{}", path.to_string_lossy().replace('\\', "/")));
        let _ = std::fs::remove_file(path);
        if let Ok(url) = std::env::var("CLUAIZ_TEST_EMBED_POSTGRES_URL") {
            two_writers(&url);
            eprintln!("postgres: two writers passed");
        }
    }

    /// Runs the contract against a real server when its URL is set (CLUAIZ_TEST_POSTGRES_URL,
    /// CLUAIZ_TEST_MYSQL_URL); the server needs an empty database
    #[test]
    fn test_server_sql_conformance() {
        for var in ["CLUAIZ_TEST_POSTGRES_URL", "CLUAIZ_TEST_MYSQL_URL"] {
            if let Ok(url) = std::env::var(var) {
                let store = Generic::new(SqlBackend::connect(&url, std::time::Duration::from_secs(10)).unwrap());
                crate::memory::store::tests::conformance(&store);
                assert!(crate::memory::backends::tests::record_conformance(&store.backend).is_ok());
                eprintln!("{var}: conformance passed");
            }
        }
    }
}
