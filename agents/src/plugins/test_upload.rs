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
