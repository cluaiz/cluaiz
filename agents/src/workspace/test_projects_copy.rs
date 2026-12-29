use super::*;
use crate::memory::{test_home, backends::config::{self, StorageConfig}};
use serde_json::json;

#[test]
fn native_project_copy_preserves_folders_raw_metadata_and_linked_paths() -> Result<()> {
    if !test_home::run("workspace::projects::copy_tests::native_project_copy_preserves_folders_raw_metadata_and_linked_paths")? { return Ok(()); }
    let home=crate::memory::memory_root().join("native-project-copy");
    let source=Projects::new(home.join("source"));
    let target=Projects::new(home.join("target"));
    let active=source.create("u_owner", "Source project",Some(json!({"icon":"test"})))?;
    let removed=source.create("u_owner", "Removed source",None)?;
    source.remove(&removed.project.id)?;
    let linked_path=home.join("user-files"); std::fs::create_dir_all(&linked_path)?;
    std::fs::write(linked_path.join("keep.txt"),"user content")?;
    let (linked,_)=source.link("u_owner", &linked_path,Some("Linked"),None)?;
    let mut value=serde_json::to_value(&active.project)?;
    value["future"]=json!({"keep":true});
    let body=serde_json::to_string_pretty(&value)?+"\n";
    Projects::write_native_file(&active.folder,&body)?;
    let org=directory::personal_org(directory::LOCAL_USER);
    let first=target.merge_native(&active.project.id,&org,&body)?;
    std::fs::write(first.folder.join("keep.txt"),"target content")?;
    target.remove(&active.project.id)?;
    assert!(first.folder.join(".agents").join(REMOVED).is_file());
    let settings:StorageConfig=serde_json::from_value(json!({"stores":{"db":{"kind":"sql","url":format!("sqlite:{}",home.join("projects.db").to_string_lossy().replace('\\',"/"))}},"default":{"primary":"db"}}))?;
    settings.save()?;
    let snapshot=source.native_records()?;
    assert_eq!(snapshot.len(),2);
    assert!(!snapshot.iter().any(|(id,_,_)| id==&removed.project.id));
    assert!(source.list()?.is_empty());
    for (id,org,body) in &snapshot { target.merge_native(id,org,body)?; }
    assert_eq!(target.native_records()?,snapshot);
    let restored=target.merge_native(&active.project.id,&org,&body)?;
    assert_eq!(restored.folder,first.folder);
    assert_eq!(std::fs::read_to_string(restored.folder.join("keep.txt"))?,"target content");
    assert_eq!(std::fs::read_to_string(restored.folder.join(".agents").join(FILE))?,body);
    value["name"]=json!("Copied renamed metadata");
    let renamed=serde_json::to_string(&value)?;
    assert_eq!(target.merge_native(&active.project.id,&org,&renamed)?.folder,first.folder);
    assert_eq!(std::fs::read_dir(&target.root)?.count(),2);
    let linked_body=snapshot.iter().find(|(id,_,_)| id==&linked.project.id).context("linked metadata")?;
    let copied_link=target.merge_native(&linked.project.id,&org,&linked_body.2)?;
    assert_eq!(copied_link.work_dir,linked_path);
    assert_eq!(std::fs::read_to_string(copied_link.work_dir.join("keep.txt"))?,"user content");
    assert!(config::named_store("db")?.records("project")?.is_empty());
    Ok(())
}

#[test]
fn native_project_copy_rejects_corrupt_duplicate_and_foreign_records() -> Result<()> {
    if !test_home::run("workspace::projects::copy_tests::native_project_copy_rejects_corrupt_duplicate_and_foreign_records")? { return Ok(()); }
    let root=crate::memory::memory_root().join("bad-native-project-copy");
    let projects=Projects::new(root);
    assert!(projects.native_records()?.is_empty());
    let found=projects.create("u_owner", "Keep",None)?;
    let org=directory::personal_org(directory::LOCAL_USER);
    let body=std::fs::read_to_string(found.folder.join(".agents").join(FILE))?;
    assert!(projects.merge_native(&found.project.id,"org_foreign",&body).is_err());
    assert!(projects.merge_native("../escape",&org,&body).is_err());
    for (field,value) in [("id",json!("different")),("kind",json!("unknown")),("kind",json!("linked"))] {
        let mut invalid=serde_json::from_str::<Value>(&body)?;
        invalid[field]=value;
        assert!(projects.merge_native(&found.project.id,&org,&invalid.to_string()).is_err());
        assert_eq!(std::fs::read_to_string(found.folder.join(".agents").join(FILE))?,body);
    }
    let mut relative=serde_json::from_str::<Value>(&body)?;
    relative["kind"]=json!("linked"); relative["path"]=json!("relative-folder");
    assert!(projects.merge_native(&found.project.id,&org,&relative.to_string()).is_err());
    let duplicate=projects.root.join("duplicate");
    Projects::write_native_file(&duplicate,&body)?;
    assert!(projects.native_records().is_err());
    assert!(projects.merge_native(&found.project.id,&org,&body).is_err());
    assert_eq!(std::fs::read_to_string(found.folder.join(".agents").join(FILE))?,body);
    std::fs::write(duplicate.join(".agents").join(FILE),"malformed JSON")?;
    assert!(projects.native_records().is_err());
    Projects::write_native_file(&duplicate,&body)?;
    std::fs::rename(duplicate.join(".agents").join(FILE),duplicate.join(".agents").join(REMOVED))?;
    assert_eq!(projects.native_records()?.len(),1);
    assert!(projects.merge_native(&found.project.id,&org,&body).is_err());
    std::fs::write(duplicate.join(".agents").join(REMOVED),"malformed removed metadata")?;
    assert!(projects.merge_native(&found.project.id,&org,&body).is_err());
    assert_eq!(std::fs::read_to_string(found.folder.join(".agents").join(FILE))?,body);
    Ok(())
}
