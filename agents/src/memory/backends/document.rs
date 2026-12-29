//! Document databases (MongoDB and servers that speak its protocol): one document per event, never
//! one document per session, because MongoDB caps a document at 16 MiB
//! (https://www.mongodb.com/docs/manual/reference/limits/#bson-documents). Blobs are cut into
//! parts of 8 MiB for the same reason.
//!
//! Collections: `cluaiz_events` (`session_id`, `seq`, `id`, `body`; unique `{session_id, seq}` and
//! `{session_id, id}`), `cluaiz_sessions` (`_id` = session id, `header`), `cluaiz_blobs` (`_id` =
//! `<sha256>:<part>`, `bytes`), `cluaiz_records` (`_id` = `<kind>:<id>`, `kind`, `id`, `org_id`, `body`:
//! users, organisations and activity lines).

use super::{block, Backend};
use crate::memory::{events::Event, unreadable};
use cluaiz_core::later::saved;
use crate::memory::store::{SessionHeader, DeleteReport, Page};
use anyhow::{Context, Result};
use futures::TryStreamExt;
use mongodb::bson::{doc, spec::BinarySubtype, Binary, Document};
use mongodb::options::{FindOptions, IndexOptions};
use mongodb::{Collection, IndexModel};
use std::collections::HashSet;

/// Bytes per blob part
const PART_BYTES: usize = 8 * 1024 * 1024;

pub struct DocumentBackend {
    events: Collection<Document>,
    sessions: Collection<Document>,
    blobs: Collection<Document>,
    records: Collection<Document>,
}

impl DocumentBackend {
    /// `url`: `mongodb://…` or `mongodb+srv://…`; `database`: the database name (default `cluaiz`)
    /// `timeout`: server selection and connect timeout (`connect_timeout_seconds`)
    pub fn connect(url: &str, database: Option<&str>, timeout: std::time::Duration) -> Result<Self> {
        let url = url.to_string();
        let name = database.unwrap_or("cluaiz").to_string();
        let db = block(async move {
            let mut options = mongodb::options::ClientOptions::parse(&url).await?;
            options.server_selection_timeout = Some(timeout);
            options.connect_timeout = Some(timeout);
            options.app_name = Some("cluaiz".into());
            let client = mongodb::Client::with_options(options)?;
            let db = client.database(&name);
            let events = db.collection::<Document>("cluaiz_events");
            let unique = || IndexOptions::builder().unique(true).build();
            events.create_index(IndexModel::builder().keys(doc! { "session_id": 1, "seq": 1 }).options(unique()).build()).await?;
            events.create_index(IndexModel::builder().keys(doc! { "session_id": 1, "id": 1 }).options(unique()).build()).await?;
            Ok::<_, mongodb::error::Error>(db)
        })
        .context("Could not connect to the document store")?;
        Ok(Self { events: db.collection("cluaiz_events"), sessions: db.collection("cluaiz_sessions"), blobs: db.collection("cluaiz_blobs"), records: db.collection("cluaiz_records") })
    }

    fn event_of(document: &Document) -> Result<Event> {
        Ok(serde_json::from_str(document.get_str("body")?)?)
    }
}

impl Backend for DocumentBackend {
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
        let records = self.records.clone();
        let key = format!("{kind}:{id}");
        let document = doc! { "_id": &key, "kind": kind, "id": id, "org_id": org, "body": body };
        block(async move { records.replace_one(doc! { "_id": key }, document).upsert(true).await }).context("Could not write the record")?;
        Ok(())
    }

    fn record(&self, kind: &str, id: &str) -> Result<Option<String>> {
        let (records, key) = (self.records.clone(), format!("{kind}:{id}"));
        let found = block(async move { records.find_one(doc! { "_id": key }).await })?;
        found.map(|document| Ok(document.get_str("body")?.to_owned())).transpose()
    }

    fn delete_record(&self, kind: &str, id: &str) -> Result<()> {
        let (records, key) = (self.records.clone(), format!("{kind}:{id}"));
        block(async move { records.delete_one(doc! { "_id": key }).await })?;
        Ok(())
    }

    fn records(&self, kind: &str) -> Result<Vec<String>> {
        let (records, kind) = (self.records.clone(), kind.to_string());
        let found: Vec<Document> = block(async move { records.find(doc! { "kind": kind }).sort(doc! { "id": 1 }).await?.try_collect().await })?;
        found.iter().map(|d| Ok(d.get_str("body")?.to_string())).collect()
    }

    fn last_seq(&self, session: &str) -> Result<u64> {
        let (events, session) = (self.events.clone(), session.to_string());
        let last = block(async move { events.find_one(doc! { "session_id": session }).sort(doc! { "seq": -1 }).await })?;
        Ok(last.and_then(|d| d.get_i64("seq").ok()).map_or(0, |s| s as u64))
    }

    fn known_ids(&self, session: &str, ids: &[String]) -> Result<HashSet<String>> {
        let (events, session, ids) = (self.events.clone(), session.to_string(), ids.to_vec());
        let found: Vec<Document> =
            block(async move { events.find(doc! { "session_id": session, "id": { "$in": ids } }).projection(doc! { "id": 1 }).await?.try_collect().await })?;
        Ok(found.iter().filter_map(|d| d.get_str("id").ok().map(str::to_string)).collect())
    }

    fn insert(&self, session: &str, events: &[Event]) -> Result<()> {
        let documents: Vec<Document> = events
            .iter()
            .map(|e| Ok(doc! { "session_id": session, "seq": e.seq as i64, "id": &e.id, "ts": &e.ts, "kind": &e.kind, "body": serde_json::to_string(e)? }))
            .collect::<Result<_>>()?;
        let collection = self.events.clone();
        block(async move { collection.insert_many(documents).ordered(true).await }).context("Could not write the events")?;
        Ok(())
    }

    fn page(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Page> {
        let before = before.map_or(i64::MAX, |b| b as i64);
        let (events, session) = (self.events.clone(), session.to_string());
        let options = FindOptions::builder().sort(doc! { "seq": -1 }).limit((limit + 1) as i64).build();
        let found: Vec<Document> =
            block(async move { events.find(doc! { "session_id": session, "seq": { "$lt": before } }).with_options(options).await?.try_collect().await })?;
        let more = found.len() > limit;
        let mut page = found.iter().take(limit).map(Self::event_of).collect::<Result<Vec<_>>>()?;
        page.reverse();
        Ok(Page { events: page, more })
    }

    fn all(&self, session: &str) -> Result<Vec<Event>> {
        let (events, session) = (self.events.clone(), session.to_string());
        let found: Vec<Document> = block(async move { events.find(doc! { "session_id": session }).sort(doc! { "seq": 1 }).await?.try_collect().await })?;
        found.iter().map(Self::event_of).collect()
    }

    fn get_header(&self, session: &str) -> Result<Option<SessionHeader>> {
        let (sessions, id) = (self.sessions.clone(), session.to_string());
        let found = block(async move { sessions.find_one(doc! { "_id": id }).await })?;
        found.map(|d| unreadable::parse("session", session, d.get_str("header").unwrap_or_default().as_bytes())).transpose()
    }

    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        let (sessions, id, updated, body) = (self.sessions.clone(), header.id.clone(), header.updated.clone(), saved(|| serde_json::to_string(header))?);
        block(async move { sessions.replace_one(doc! { "_id": &id }, doc! { "_id": &id, "updated": updated, "header": body }).upsert(true).await })
            .context("Could not write the session header")?;
        Ok(())
    }

    fn headers(&self) -> Result<Vec<SessionHeader>> {
        let sessions = self.sessions.clone();
        let found: Vec<Document> = block(async move { sessions.find(doc! {}).sort(doc! { "updated": -1 }).await?.try_collect().await })?;
        Ok(found.iter().filter_map(|d| unreadable::parse("session", d.get_str("_id").unwrap_or_default(), d.get_str("header").unwrap_or_default().as_bytes()).ok()).collect())
    }

    fn delete(&self, session: &str) -> Result<DeleteReport> {
        let (events, sessions, session) = (self.events.clone(), self.sessions.clone(), session.to_string());
        let removed = block(async move {
            let removed = events.delete_many(doc! { "session_id": &session }).await?.deleted_count;
            sessions.delete_one(doc! { "_id": &session }).await?;
            Ok::<_, mongodb::error::Error>(removed)
        })?;
        Ok(DeleteReport { files: usize::from(removed > 0), bytes: 0 })
    }

    fn put_blob(&self, hex: &str, bytes: &[u8]) -> Result<()> {
        if self.get_blob(hex)?.is_some() {
            return Ok(());
        }
        let parts: Vec<Document> = bytes
            .chunks(PART_BYTES)
            .enumerate()
            .map(|(n, chunk)| doc! { "_id": format!("{hex}:{n}"), "parts": (bytes.len().div_ceil(PART_BYTES)).max(1) as i64, "bytes": Binary { subtype: BinarySubtype::Generic, bytes: chunk.to_vec() } })
            .collect();
        let parts = if parts.is_empty() { vec![doc! { "_id": format!("{hex}:0"), "parts": 1_i64, "bytes": Binary { subtype: BinarySubtype::Generic, bytes: Vec::new() } }] } else { parts };
        let blobs = self.blobs.clone();
        block(async move {
            for part in parts {
                let id = part.get_str("_id").unwrap_or_default().to_string();
                blobs.replace_one(doc! { "_id": id }, part).upsert(true).await?;
            }
            Ok::<_, mongodb::error::Error>(())
        })
        .context("Could not write the blob")
    }

    fn get_blob(&self, hex: &str) -> Result<Option<Vec<u8>>> {
        let (blobs, prefix) = (self.blobs.clone(), format!("^{hex}:"));
        let mut found: Vec<Document> = block(async move { blobs.find(doc! { "_id": { "$regex": prefix } }).await?.try_collect().await })?;
        if found.is_empty() {
            return Ok(None);
        }
        let part_no = |d: &Document| d.get_str("_id").ok().and_then(|id| id.rsplit(':').next()).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        found.sort_by_key(part_no);
        let expected = found[0].get_i64("parts").unwrap_or(1) as usize;
        // A blob whose parts are not all written yet is missing
        if found.len() != expected {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        for part in &found {
            bytes.extend_from_slice(&part.get_binary_generic("bytes")?.clone());
        }
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::Generic;

    /// Runs the contract against a real server when CLUAIZ_TEST_MONGODB_URL is set (an empty database)
    #[test]
    fn test_document_store_conformance() {
        if let Ok(url) = std::env::var("CLUAIZ_TEST_MONGODB_URL") {
            let store = Generic::new(DocumentBackend::connect(&url, Some("cluaiz_test"), std::time::Duration::from_secs(10)).unwrap());
            crate::memory::store::tests::conformance(&store);
            assert!(crate::memory::backends::tests::record_conformance(&store.backend).is_ok());
            eprintln!("mongodb: conformance passed");
        }
    }
}
