//! Record file operations of the existing JsonlStore.
use super::*;

impl JsonlStore {
    pub(super) fn put_file_record(&self, kind: &str, id: &str, _org: &str, body: &str) -> Result<()> {
        let dir = self.root.join("records").join(format!("{:x}", Sha256::digest(kind.as_bytes())));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{:x}", Sha256::digest(id.as_bytes())));
        let temp = dir.join(format!("{}.part", uuid::Uuid::new_v4().simple()));
        let mut file = File::create(&temp)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(temp, path)?;
        Ok(())
    }
    pub(super) fn file_record(&self, kind: &str, id: &str) -> Result<Option<String>> {
        let path = self.root.join("records").join(format!("{:x}", Sha256::digest(kind.as_bytes()))).join(format!("{:x}", Sha256::digest(id.as_bytes())));
        match std::fs::read_to_string(path) { Ok(body) => Ok(Some(body)), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None), Err(e) => Err(e.into()) }
    }
    pub(super) fn file_records(&self, kind: &str) -> Result<Vec<String>> {
        let dir = self.root.join("records").join(format!("{:x}", Sha256::digest(kind.as_bytes())));
        let entries = match std::fs::read_dir(dir) { Ok(entries) => entries, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()), Err(e) => return Err(e.into()) };
        let mut paths = entries.map(|entry| entry.map(|entry| entry.path())).collect::<std::io::Result<Vec<_>>>()?;
        paths.sort();
        paths.into_iter().filter(|path| path.extension().is_none()).map(|path| Ok(std::fs::read_to_string(path)?)).collect()
    }
    pub(super) fn delete_file_record(&self, kind: &str, id: &str) -> Result<()> {
        let path = self.root.join("records").join(format!("{:x}", Sha256::digest(kind.as_bytes()))).join(format!("{:x}", Sha256::digest(id.as_bytes())));
        match std::fs::remove_file(path) { Ok(()) => Ok(()), Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()), Err(e) => Err(e.into()) }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_record_files_round_trip_and_safe_ids() -> Result<()> {
        let root = std::env::temp_dir().join(format!("cluaiz-file-records-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        assert_eq!(store.record("note", "../id")?, None);
        store.put_record("note", "../id", "org", "first ☂")?;
        store.put_record("agent", "../id", "org", "other")?;
        assert_eq!(store.record("note", "../id")?.as_deref(), Some("first ☂"));
        store.put_record("note", "../id", "org", "edited")?;
        assert_eq!(store.records("note")?, vec!["edited"]);
        store.delete_record("note", "../id")?;
        store.delete_record("note", "../id")?;
        assert_eq!(store.record("note", "../id")?, None);
        assert_eq!(store.record("agent", "../id")?.as_deref(), Some("other"));
        assert!(root.join("records").is_dir());
        crate::memory::test_home::remove_folder(root)?;
        Ok(())
    }
}
