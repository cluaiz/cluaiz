use super::{Approved,connection::Scope};
use anyhow::{ensure,Result};
use serde_json::Value;
use sha2::{Digest,Sha256};
use std::{io::Read,path::Path};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Upload {
    project_id:String,
    path:String,
    sha256:String,
    field:Option<String>,
}

fn parse(v:&Value)->Result<Upload> {
    let u:Upload=serde_json::from_value(v.clone()).map_err(|_|anyhow::anyhow!("Expected project_id, path and sha256"))?;
    ensure!(u.path.len()<=512 && u.path.split('/').all(|s|!s.is_empty() && !s.starts_with('.')
        && !s.ends_with([' ','.']) && s.chars().all(|c|c.is_alphanumeric() || "-_. ".contains(c))),"Use a relative project file path");
    ensure!(!u.path.split('/').any(|s| {
        let name=s.to_ascii_lowercase();
        name.ends_with(".env") || name.contains(".env.") || name.ends_with(".pem") || name.ends_with(".key")
            || matches!(name.as_str(),"session.token"|"tool_settings.json"|"id_rsa"|"id_ed25519")
    }), "Private files cannot be uploaded");
    ensure!(u.sha256.len()==64 && u.sha256.bytes().all(|b|b.is_ascii_hexdigit()),"Expected SHA-256");
    ensure!(!u.project_id.is_empty() && u.project_id.len()<=100 && u.project_id.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-' || b==b'_'),"Invalid project");
    if let Some(field)=&u.field {
        ensure!(!field.is_empty() && field.len()<=64 && field.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_' || b==b'-'),"Invalid multipart field");
    }
    Ok(u)
}

pub(super) fn label(v:&Value)->Result<String>{
    let u=parse(v)?;
    Ok(format!("upload {}/{} sha256 {}",u.project_id,u.path,u.sha256))
}

pub(super) fn attach(scope:&Scope,v:&Value,req:&mut Approved)->Result<()> {
    let u=parse(v)?;
    ensure!(u.project_id==scope.id,"Wrong upload project");
    let project=crate::workspace::projects::Projects::shared().get(&u.project_id)?
        .ok_or_else(||anyhow::anyhow!("Unknown upload project"))?;
    ensure!(scope.work==project.work_dir.canonicalize()?,"Upload project moved");
    let (mime,body)=encode(&scope.work,&u)?;
    req.headers.insert("content-type".to_string(),mime);
    req.upload=Some(body);
    Ok(())
}

fn encode(root:&Path,u:&Upload)->Result<(String,Vec<u8>)>{
    let root=root.canonicalize()?;
    let mut path=root.clone();
    for part in u.path.split('/') {
        path.push(part);
        let metadata=path.symlink_metadata()?;
        ensure!(!metadata.file_type().is_symlink(),"Links cannot be uploaded");
        #[cfg(windows)] {
            use std::os::windows::fs::MetadataExt;
            ensure!(metadata.file_attributes() & (0x2|0x400)==0,"Hidden files and links cannot be uploaded");
        }
    }
    let path=path.canonicalize()?;
    ensure!(path.starts_with(&root) && path.is_file(),"Expected a project file");
    let mut bytes=Vec::new();
    std::fs::File::open(path)?.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=65536,"Upload exceeds 64 KiB");
    ensure!(format!("{:x}",Sha256::digest(&bytes)).eq_ignore_ascii_case(&u.sha256),"Upload content changed");
    let Some(field)=&u.field else {return Ok(("application/octet-stream".into(),bytes))};
    let boundary=format!("cluaiz{}",uuid::Uuid::new_v4().simple());
    let filename=u.path.rsplit('/').next().unwrap_or("file");
    let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
    body.extend(bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").bytes());
    ensure!(body.len()<=65536,"Multipart body exceeds 64 KiB");
    Ok((format!("multipart/form-data; boundary={boundary}"),body))
}

#[cfg(test)]
#[path="test_upload.rs"]
mod tests;
