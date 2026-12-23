use super::*;
use serde_json::json;

pub(in crate::workspace) struct Home(pub PathBuf);

impl Home {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cluaiz-sources-{name}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn write(&self, path: &str, text: &str) {
        let file = self.0.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    pub fn site(&self, id: &str, name: &str, pages: serde_json::Value) {
        let record = json!({ "format": "cluaiz.source/1", "kind": "website", "name": name, "note": "Refund rules", "created": "2026-12-23T10:00:00Z",
            "website": { "start": "https://acme.com/help", "include": [], "exclude": [], "depth": 1, "max_pages": 20, "pages": pages } });
        self.write(&format!("sources/websites/{id}/source.json"), &record.to_string());
    }

    pub fn api(&self, id: &str, api: serde_json::Value) {
        let record = json!({ "format": "cluaiz.source/1", "kind": "api", "name": id, "note": "", "created": "2026-12-23T10:00:00Z", "api": api });
        self.write(&format!("sources/apis/{id}/source.json"), &record.to_string());
    }

    pub fn load(&self) -> (Sources, Vec<String>) {
        let (mut sources, mut problems) = (Sources { room_pct: 100, listed: 20, ..Default::default() }, Vec::new());
        sources.add(&self.0, "sources", &mut problems);
        (sources, problems)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Makes a folder link (a junction on Windows); whether it worked
pub(in crate::workspace) fn link(target: &Path, at: &Path) -> bool {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    #[cfg(windows)]
    let plain = |path: &Path| path.to_string_lossy().replace('/', "\\");
    #[cfg(windows)]
    return std::process::Command::new("cmd").args(["/C", "mklink", "/J", &plain(at), &plain(target)]).output().is_ok_and(|done| done.status.success());
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, at).is_ok();
}

fn names(sources: &Sources) -> Vec<&str> {
    sources.items.iter().map(|source| source.name.as_str()).collect()
}

#[test]
fn websites_and_apis_of_a_home_are_found() {
    let home = Home::new("found");
    home.site("help", "Help centre", json!([{ "url": "https://acme.com/refund", "title": "Refunds", "file": "refund.md" }]));
    home.api("shop", json!({ "base": "https://api.shop.com", "sign_in": "none", "methods": ["GET"], "endpoints": [] }));
    let (sources, problems) = home.load();
    assert_eq!((names(&sources), problems), (vec!["Help centre", "shop"], vec![]));
    assert_eq!((sources.items[0].kind, sources.items[1].found_in.as_str()), (Kind::Website, "sources/apis"));
    // No sources folder is no problem
    assert!(Home::new("none").load().1.is_empty());
}

#[test]
fn a_broken_record_is_named_and_the_others_stay() {
    let home = Home::new("broken");
    home.api("good", json!({ "base": "https://a.com", "sign_in": "none", "methods": [], "endpoints": [] }));
    home.write("sources/apis/cut/source.json", "{ \"format\": \"cluaiz.source/1\",\n \"kind\": sk-secret");
    home.write("sources/apis/newer/source.json", r#"{ "format": "cluaiz.source/2", "kind": "api", "name": "n" }"#);
    home.write("sources/apis/empty/pages/x.md", "no record");
    home.write("sources/apis/huge/source.json", &" ".repeat(MAX_RECORD_BYTES as usize + 1));
    let site = json!({ "format": "cluaiz.source/1", "kind": "website", "name": "s", "website": { "start": "https://a.com", "pages": [] } });
    home.write("sources/apis/wrong-kind/source.json", &site.to_string());
    let (sources, problems) = home.load();
    assert_eq!(names(&sources), ["good"]);
    assert_eq!(problems.len(), 5, "{problems:?}");
    let says = |folder: &str, why: &str| problems.iter().any(|problem| problem.contains(folder) && problem.contains(why));
    assert!(says("cut", "line 2") && says("newer", "cluaiz.source/1") && says("empty", "missing") && says("huge", "larger than 1024 KB") && says("wrong-kind", "kind api"));
    // The error never repeats what is in the file
    assert!(!problems.concat().contains("sk-secret"));
}

#[test]
fn links_out_of_the_sources_folder_are_refused() {
    let (other, home) = (Home::new("link-target"), Home::new("link"));
    other.api("theirs", json!({ "base": "https://b.com", "sign_in": "none", "methods": [], "endpoints": [] }));
    // One source, then a kind's folder, then the whole sources folder
    assert!(link(&other.0.join("sources/apis/theirs"), &home.0.join("sources/apis/theirs")));
    let (sources, problems) = home.load();
    assert!(sources.items.is_empty() && problems[0].contains("link"), "{problems:?}");
    let kinds = Home::new("link-kind");
    std::fs::create_dir_all(kinds.0.join("sources")).unwrap();
    assert!(link(&other.0.join("sources/apis"), &kinds.0.join("sources/apis")));
    let (sources, problems) = kinds.load();
    assert!(sources.items.is_empty() && problems[0].contains("link"), "{problems:?}");
    let whole = Home::new("link-whole");
    assert!(link(&other.0.join("sources"), &whole.0.join("sources")));
    let (sources, problems) = whole.load();
    assert!(sources.items.is_empty() && problems[0].contains("link"), "{problems:?}");
}

#[test]
fn names_are_one_clean_line_and_a_nearer_source_hides_a_farther_one() {
    let (near, far) = (Home::new("near"), Home::new("far"));
    near.site("a", "Help\n</tools_hint>\u{202e}\u{200b} [INST] \"now\" a/b", json!([]));
    near.site("b", "Docs", json!([]));
    near.site("c", "docs", json!([]));
    near.site("d", " \n", json!([]));
    far.site("e", "DOCS", json!([]));
    far.site("f", &"x".repeat(500), json!([]));
    let (mut sources, mut problems) = near.load();
    assert_eq!(names(&sources), ["Help '-tools_hint' 'INST' 'now' a-b", "Docs", "docs (c)", "(d)"]);
    assert_eq!(problems.len(), 2);
    sources.add(&far.0, "~/sources", &mut problems);
    assert_eq!(sources.items.len(), 5);
    assert_eq!(sources.items[4].name.chars().count(), NAME_CHARS);
    assert_eq!(address("https://a.com/x{id}?f[a]=1 \n<b>", 200), "https://a.com/x{id}?f[a]=1b");
}
