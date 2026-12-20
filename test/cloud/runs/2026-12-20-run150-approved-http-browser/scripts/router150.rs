#[tokio::test(flavor="multi_thread",worker_threads=4)]
async fn isolated_api() -> anyhow::Result<()> {
    let home=std::path::PathBuf::from(std::env::var_os("CLUAIZ_HOME").unwrap());
    assert!(home.ends_with("router150"));
    cluaiz_runtime::register_loadable_quantizations();
    let state=cluaiz_api::boot::boot();
    let project=cluaiz_agents::workspace::projects::Projects::shared().create(&format!("web-{}",uuid::Uuid::new_v4()),None)?;
    *state.current_workspace_dir.write().await=project.work_dir;
    let listener=tokio::net::TcpListener::bind("127.0.0.1:8011").await?;
    let task=tokio::spawn(async move { axum::serve(listener,cluaiz_api::create_router(state)).await });
    let status=tokio::process::Command::new("python3").arg(home.parent().unwrap().join("router150.py"))
        .arg(project.project.id).current_dir(home).status().await?;
    task.abort();
    assert!(status.success());
    Ok(())
}
