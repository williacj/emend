// ABOUTME: Pure tests of the checkpoint's commit scope. The repository tests live in
// ABOUTME: `tests/main_checkout.rs`, apart from the lib's OS-lock tests.

use super::scope::Scope;

#[test]
fn the_scope_is_the_projects_documents_and_portable_sidecars() {
    let workdir = tempfile::tempdir().unwrap();
    let project = workdir.path().join("book");
    std::fs::create_dir(&project).unwrap();
    let scope = Scope::new(workdir.path(), &project).unwrap();

    for inside in [
        "book/a.md",
        "book/deep/er/b.TXT",
        "book/.claude/skills/s/SKILL.md",
        "book/.emend/docs.json",
        "book/.emend/comments/d/me.jsonl",
    ] {
        assert!(scope.contains(inside), "{inside}");
    }
    for outside in [
        "a.md",
        ".emend/docs.json",
        "book/a.rs",
        "book/target/a.md",
        "book/.emend/conversations/c/me.jsonl",
        "book/.emend/Conversations/c/me.jsonl",
        "book/.emend/docs.json.tmp",
        "book/.emend/Thumbs.db",
    ] {
        assert!(!scope.contains(outside), "{outside}");
    }
}
