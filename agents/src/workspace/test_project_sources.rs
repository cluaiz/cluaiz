use super::concurrency_tests::isolated;
use super::*;
use crate::memory::directory::{self, Member, LOCAL_USER};
use crate::workspace::{same_file, Workspace};
use serde_json::json;

fn save_api(home: &Path, name: &str) -> Result<()> {
    let record = json!({ "format": "cluaiz.source/1", "kind": "api", "name": name, "note": "", "created": "",
        "api": { "base": format!("https://{name}.com"), "sign_in": "none", "methods": ["GET"], "endpoints": [] } });
    let folder = home.join("sources/apis").join(name);
    std::fs::create_dir_all(&folder)?;
    Ok(std::fs::write(folder.join("source.json"), record.to_string())?)
}

/// The names a chat in `dir` lists, checked to be the only ones it can read
fn seen(dir: &Path, user: &str) -> Vec<String> {
    let workspace = Workspace::for_folder_as(dir, &[], user);
    let names: Vec<String> = workspace.sources.items.iter().map(|source| source.name.clone()).collect();
    let text = workspace.prompt(8_000).text;
    for name in ["alpha", "beta", "personal", "stray"] {
        let mine = names.iter().any(|seen| seen == name);
        assert_eq!(workspace.read_item(name, Some("api")).is_ok(), mine, "{name}");
        assert_eq!(text.contains(&format!("https://{name}.com")), mine, "{name}: {text}");
    }
    names
}

#[test]
fn a_chat_sees_only_the_sources_of_its_own_project() -> Result<()> {
    isolated("workspace::projects::source_tests::a_chat_sees_only_the_sources_of_its_own_project", || {
        let projects = Projects::shared();
        let alpha = projects.create("u_owner", "Alpha", None)?;
        let outside = std::env::temp_dir().join(format!("cluaiz-sources-linked-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&outside)?;
        let (beta, _) = projects.link("u_owner", &outside, Some("Beta"), None)?;
        let personal = Projects::default_root();
        save_api(&alpha.folder, "alpha")?;
        save_api(&beta.folder, "beta")?;
        save_api(&personal, "personal")?;
        // The linked real folder's own `sources` is the user's code, never knowledge
        save_api(&outside, "stray")?;
        assert_eq!(seen(&alpha.work_dir, LOCAL_USER), ["alpha"]);
        assert_eq!(seen(&beta.work_dir, LOCAL_USER), ["beta"]);
        assert_eq!(seen(&personal, LOCAL_USER), ["personal"]);
        // A folder that is no project, though it says it is one
        let other = outside.join("other");
        std::fs::create_dir_all(other.join(".agents"))?;
        std::fs::copy(alpha.folder.join(".agents").join(FILE), other.join(".agents").join(FILE))?;
        save_api(&other, "stray")?;
        assert!(seen(&other, LOCAL_USER).is_empty());
        // In a chat of project A, looking at B's folder shows B's, never A's
        let dirs = std::sync::Arc::new(projects.dirs(&beta.project.id)?.context("dirs")?);
        let runtime = tokio::runtime::Runtime::new()?;
        assert_eq!(runtime.block_on(crate::ToolsEngine::in_project(Some(dirs), async { seen(&alpha.work_dir, LOCAL_USER) })), ["alpha"]);
        // After a rename they are still there; a removed project has none
        let renamed = projects.update(&alpha.project.id, 1, Some("Gamma"), None)?;
        assert_eq!(seen(&renamed.work_dir, LOCAL_USER), ["alpha"]);
        projects.remove(&beta.project.id)?;
        assert!(seen(&outside, LOCAL_USER).is_empty());
        std::fs::remove_dir_all(outside)?;
        Ok(())
    })
}

#[test]
fn another_user_or_key_sees_no_sources_until_it_is_a_member() -> Result<()> {
    isolated("workspace::projects::source_tests::another_user_or_key_sees_no_sources_until_it_is_a_member", || {
        let alpha = Projects::shared().create("u_owner", "Alpha", None)?;
        save_api(&alpha.folder, "alpha")?;
        save_api(&Projects::default_root(), "personal")?;
        std::fs::create_dir_all(alpha.folder.join("sources/apis/broken"))?;
        directory::ensure_user(LOCAL_USER)?;
        for user in ["u_token_ci", "u_oidc_1"] {
            directory::ensure_user(user)?;
            assert!(seen(&alpha.work_dir, user).is_empty() && seen(&Projects::default_root(), user).is_empty());
            // Not even that there is a broken one
            assert!(!Workspace::for_folder_as(&alpha.work_dir, &[], user).problems.concat().contains("broken"));
        }
        assert!(Workspace::for_folder(&alpha.work_dir, &[]).problems.concat().contains("broken"));
        let mut org = directory::org(&directory::personal_org(LOCAL_USER))?.context("personal organisation")?;
        org.members.push(Member::new("u_token_ci", "viewer"));
        directory::save_org(&org)?;
        assert!(seen(&alpha.work_dir, "u_token_ci").is_empty(), "a member, and the project is closed");
        Projects::shared().change(&alpha.project.id, 1, super::Change { share: Some("org".into()), ..Default::default() })?;
        assert_eq!(seen(&alpha.work_dir, "u_token_ci"), ["alpha"]);
        assert!(seen(&alpha.work_dir, "u_oidc_1").is_empty());
        Ok(())
    })
}

#[test]
fn a_project_never_gets_the_folder_of_the_personal_sources() -> Result<()> {
    isolated("workspace::projects::source_tests::a_project_never_gets_the_folder_of_the_personal_sources", || {
        let projects = Projects::shared();
        projects.create("u_owner", "Sources", None)?;
        assert!(!Projects::default_root().join("sources").exists());
        save_api(&Projects::default_root(), "personal")?;
        assert!(projects.link("u_owner", &Projects::default_root().join("sources"), None, None).is_err());
        let made = projects.create("u_owner", "Sources", None)?;
        assert!(same_file(&made.folder, &Projects::default_root().join(&made.project.id)));
        Ok(())
    })
}
