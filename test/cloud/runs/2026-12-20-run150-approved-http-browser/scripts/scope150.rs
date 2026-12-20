use cluaiz_agents::{ToolsEngine,workspace::projects::Projects,memory::{SessionHeader,store_for,directory::LOCAL_USER},plugins::http::connection::Scope};
#[tokio::test]
async fn two_projects_and_one_session() -> anyhow::Result<()> {
    let home=std::path::PathBuf::from(std::env::var_os("CLUAIZ_HOME").unwrap());
    assert!(home.ends_with("scope150"));
    let projects=Projects::shared();
    let a=projects.create(&format!("orders-{}",uuid::Uuid::new_v4()),None)?;
    let b=projects.create(&format!("other-{}",uuid::Uuid::new_v4()),None)?;
    let session=uuid::Uuid::new_v4().to_string();
    store_for(&session).put_header(&SessionHeader{id:session.clone(),project_id:Some(a.project.id.clone()),..Default::default()})?;
    for (found,ok) in [(&a,true),(&b,false)] {
        let dirs=projects.dirs(&found.project.id)?.unwrap();
        ToolsEngine::in_project(Some(std::sync::Arc::new(dirs)),async {
            assert_eq!(Scope::chat(Some(LOCAL_USER),&session).is_ok(),ok);
            assert!(Scope::chat(Some("other"),&session).is_err());
        }).await;
    }
    Ok(())
}
