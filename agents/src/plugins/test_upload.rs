use super::*;
use serde_json::json;

#[test]
fn uploads_are_pinned_and_bounded() {
    let dir=std::env::temp_dir().join(format!("upload-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let path=dir.join("blob.bin");
    let bytes=[0,255,13,10];
    std::fs::write(&path,bytes).unwrap();
    let mut file=json!({"project_id":"shop","path":"blob.bin","sha256":format!("{:x}",Sha256::digest(bytes))});
    assert_eq!(encode(&dir,&parse(&file).unwrap()).unwrap().1,bytes);
    file["field"]=json!("data");
    let (mime,body)=encode(&dir,&parse(&file).unwrap()).unwrap();
    assert!(mime.starts_with("multipart/form-data; boundary="));
    assert!(body.windows(4).any(|p|p==bytes));
    assert!(body.ends_with(b"--\r\n"));
    std::fs::write(&path,b"different").unwrap();
    assert!(encode(&dir,&parse(&file).unwrap()).is_err());
    std::fs::write(&path,vec![0;65537]).unwrap();
    assert!(encode(&dir,&parse(&file).unwrap()).is_err());
    for invalid in ["production.env","secret.pem","../x",".env","/abs","x/../b","C:\\escape","foo:bar","a\r\nheader"] {
        file["path"]=json!(invalid);
        assert!(parse(&file).is_err());
    }
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn upload_check_requires_a_trusted_project() {
    let input=serde_json::json!({"url":"https://example.com/upload","method":"POST","file":{"project_id":"example","path":"data.txt","sha256":"0".repeat(64)}});
    assert!(super::super::check(&input,None).is_err());
}

#[cfg(windows)]
#[test]
fn hidden_windows_files_are_denied_and_normal_files_remain_readable() {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL};
    let root=std::env::temp_dir().join(format!("upload-hidden-{}",uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let path=root.join("fixture.txt");
    let bytes=b"synthetic-windows-upload";
    std::fs::write(&path,bytes).unwrap();
    let file=json!({"project_id":"fixture","path":"fixture.txt","sha256":format!("{:x}",Sha256::digest(bytes))});
    let wide:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: wide owns a NUL-terminated path and stays live for the Win32 call.
    assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(),FILE_ATTRIBUTE_HIDDEN) },0);
    let denied=encode(&root,&parse(&file).unwrap()).is_err();
    // SAFETY: the same owned NUL-terminated fixture path remains valid.
    assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(),FILE_ATTRIBUTE_NORMAL) },0);
    assert!(denied,"hidden attributes must block an otherwise valid upload");
    assert_eq!(encode(&root,&parse(&file).unwrap()).unwrap().1,bytes);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
}
