//! Blobs in an object store: one adapter over the `object_store` crate, which covers local folders
//! (`file:///…`), S3 and S3-compatible stores (`s3://bucket/prefix`, with `endpoint` for MinIO,
//! R2 and others), Google Cloud Storage (`gs://…`) and Azure (`az://…`). Options (keys, region,
//! endpoint) are passed through as the crate names them, e.g. `aws_access_key_id`.

use super::{block, BlobStore};
use anyhow::{Context, Result};
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, PutPayload};
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct ObjectBlobs {
    store: Arc<dyn ObjectStore>,
    prefix: ObjectPath,
}

impl ObjectBlobs {
    pub fn connect(url: &str, options: &BTreeMap<String, String>) -> Result<Self> {
        let parsed = url::Url::parse(url).context("Not an object store URL")?;
        let (store, prefix) = object_store::parse_url_opts(&parsed, options.iter().map(|(k, v)| (k.to_ascii_lowercase(), v.clone())))
            .context("Could not open the object store")?;
        Ok(Self { store: Arc::from(store), prefix })
    }

    fn path(&self, hex: &str) -> ObjectPath {
        self.prefix.child("blobs").child(&hex[..2]).child(hex)
    }
}

impl BlobStore for ObjectBlobs {
    fn put(&self, hex: &str, bytes: &[u8]) -> Result<()> {
        let (store, path, payload) = (self.store.clone(), self.path(hex), PutPayload::from(bytes.to_vec()));
        block(async move { store.put(&path, payload).await }).context("Could not write the blob")?;
        Ok(())
    }

    fn get(&self, hex: &str) -> Result<Option<Vec<u8>>> {
        let (store, path) = (self.store.clone(), self.path(hex));
        block(async move {
            match store.get(&path).await {
                Ok(result) => Ok(Some(result.bytes().await?.to_vec())),
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(e),
            }
        })
        .context("Could not read the blob")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::{blob_reference, WithAssets};
    use crate::memory::store::{EventStore, JsonlStore, BLOB_BYTES};
    use crate::memory::NewEvent;

    #[test]
    fn test_blobs_go_to_the_object_store() {
        let root = std::env::temp_dir().join(format!("cluaiz-objects-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&root).unwrap();
        let url = url::Url::from_directory_path(&root).unwrap().to_string();
        let blobs = Arc::new(ObjectBlobs::connect(&url, &BTreeMap::new()).unwrap());
        let events_root = root.join("events");
        let store = WithAssets { inner: Arc::new(JsonlStore::new(events_root.clone())), blobs: blobs.clone() };
        let big = "q".repeat(BLOB_BYTES + 1);
        let written = store.append("c", vec![NewEvent::new("tool_result", serde_json::json!({ "result": big }))]).unwrap();
        let reference = written[0].data["result"]["blob"].as_str().unwrap();
        let (_, hex) = blob_reference(big.as_bytes());
        assert_eq!(blobs.get(&hex).unwrap().unwrap(), big.as_bytes());
        assert_eq!(store.get_blob("c", reference).unwrap(), big.as_bytes());
        // The events store got the reference, not the bytes
        assert!(!events_root.join("blobs").exists());
        assert!(blobs.get(&"0".repeat(64)).unwrap().is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    /// Against a real S3-compatible server when CLUAIZ_TEST_S3_URL is set (with
    /// CLUAIZ_TEST_S3_ENDPOINT, CLUAIZ_TEST_S3_KEY, CLUAIZ_TEST_S3_SECRET)
    #[test]
    fn test_s3_blobs() {
        let Ok(url) = std::env::var("CLUAIZ_TEST_S3_URL") else { return };
        let mut options = BTreeMap::new();
        for (key, var) in [("aws_endpoint", "CLUAIZ_TEST_S3_ENDPOINT"), ("aws_access_key_id", "CLUAIZ_TEST_S3_KEY"), ("aws_secret_access_key", "CLUAIZ_TEST_S3_SECRET")] {
            if let Ok(value) = std::env::var(var) {
                options.insert(key.to_string(), value);
            }
        }
        options.insert("aws_allow_http".into(), "true".into());
        options.insert("aws_region".into(), "us-east-1".into());
        let blobs = ObjectBlobs::connect(&url, &options).unwrap();
        let (_, hex) = blob_reference(b"hello s3");
        blobs.put(&hex, b"hello s3").unwrap();
        assert_eq!(blobs.get(&hex).unwrap().unwrap(), b"hello s3");
        eprintln!("s3: blobs passed");
    }
}
