use super::*;
use crate::memory::backends::{records, config::StorageConfig};
use serde_json::json;

#[test]
fn organisation_connections_require_matching_project_and_current_admin() -> anyhow::Result<()> {
    let root=match std::env::var_os("CLUAIZ_CONNECTION_ORG_FIXTURE") {
        Some(root)=>std::path::PathBuf::from(root),
        None=>{
            let root=std::env::temp_dir().join(format!("connection-org-{}",uuid::Uuid::new_v4()));
            std::fs::create_dir_all(root.join("home"))?;
            let output=std::process::Command::new(std::env::current_exe()?)
                .args(["plugins::http::connection::organisation_tests::organisation_connections_require_matching_project_and_current_admin","--exact","--nocapture"])
                .env("CLUAIZ_HOME",root.join("home")).env("CLUAIZ_PORT","8011")
                .env("CLUAIZ_CONNECTION_ORG_FIXTURE",&root).output()?;
            assert!(output.status.success(),"{} {}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return Ok(());
        }
    };
    assert_eq!(std::env::var_os("CLUAIZ_HOME"),Some(root.join("home").into_os_string()));
    directory::ensure_user(LOCAL_USER)?;
    let projects=crate::workspace::projects::Projects::shared();
    let personal=projects.create("personal",None)?;
    let original=Scope::owner(&personal.work_dir,true)?;
    assert!(original.refreshed().is_ok());
    let shared=projects.create("shared",None)?;
    let mut config=json!({"stores":{"db":{"kind":"sql","url":format!("sqlite://{}",root.join("fixture.db").to_string_lossy().replace('\\',"/"))}},"projects":{}});
    config["projects"][&shared.project.id]=json!({"primary":"db"});
    serde_json::from_value::<StorageConfig>(config)?.save()?;
    let mut org=directory::Org{id:"org_fixture".into(),owner:LOCAL_USER.into(),..Default::default()};
    directory::save_org(&org)?;
    records::put("project",&shared.project.id,&org.id,&serde_json::to_string(&shared.project)?)?;
    let mut user=directory::ensure_user(LOCAL_USER)?;
    user.active_org=Some(org.id.clone()); directory::save_user(&user)?;
    assert!(Scope::owner(&personal.work_dir,true).is_err(),"native project is personal");
    assert!(original.refreshed().is_err(),"old personal scope must not survive organisation switch");
    let scope=Scope::owner(&shared.work_dir,true)?;
    let env=cluaiz_core::EnvironmentManager::current();
    let name=format!("connection:{}:orders",shared.project.id);
    let raw=json!({"origin":"https://fixture.test","kind":"bearer","methods":["HEAD"],"secret":"synthetic-org-value"}).to_string();
    scope.save(&env.config_dir(),&name,&raw)?;
    assert!(scope.list(&env.config_dir()).iter().any(|item|item.name==name && item.set));
    assert!(!serde_json::to_string(&scope.list(&env.config_dir()))?.contains("synthetic-org-value"));
    let personal_name=format!("connection:{}:orders",personal.project.id);
    assert!(scope.save(&env.config_dir(),&personal_name,&raw).is_err());
    user.active_org=None; directory::save_user(&user)?;
    assert!(scope.refreshed().is_err(),"stale shared scope must fail before transport");
    assert!(Scope::owner(&shared.work_dir,true).is_err(),"project envelope belongs to another organisation");
    user.active_org=Some(org.id.clone()); directory::save_user(&user)?;
    org.owner="u_other".into();
    org.members=vec![directory::Member{user:LOCAL_USER.into(),role:"viewer".into()}]; directory::save_org(&org)?;
    assert!(scope.refreshed().is_err(),"viewer cannot use organisation connection");
    org.members[0].role="admin".into(); directory::save_org(&org)?;
    assert!(scope.refreshed().is_ok());
    scope.save(&env.config_dir(),&name,"")?;
    org.deleting_after=Some(chrono::Utc::now().to_rfc3339()); directory::save_org(&org)?;
    assert!(scope.refreshed().is_err(),"organisation pending deletion cannot use saved scope");
    Ok(())
}
