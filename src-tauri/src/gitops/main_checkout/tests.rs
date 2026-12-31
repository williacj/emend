// ABOUTME: Pure tests of the checkpoint's commit scope. Repository tests that spawn Git live in
// ABOUTME: `tests/main_checkout.rs`, apart from the lib's OS-lock tests.

use super::scope::{NameRules, Scope};

#[test]
fn the_scope_is_the_projects_documents_and_portable_sidecars() {
    let workdir = tempfile::tempdir().unwrap();
    let project = workdir.path().join("book");
    std::fs::create_dir(&project).unwrap();
    let scope = Scope::new(workdir.path(), &project, NameRules::default()).unwrap();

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

#[test]
fn names_are_composed_only_where_git_composes_them() {
    let workdir = tempfile::tempdir().unwrap();
    let project = workdir.path().join("re\u{301}sume\u{301}");
    std::fs::create_dir(&project).unwrap();
    let decomposed = "cafe\u{301}.md";
    // Composed already: normalization would replace this ideograph with another character.
    let compatibility = "\u{fa19}.md";
    for name in [decomposed, compatibility] {
        std::fs::write(project.join(name), name).unwrap();
    }

    for (composes, expected) in [
        (
            true,
            [
                "r\u{e9}sum\u{e9}/caf\u{e9}.md",
                "r\u{e9}sum\u{e9}/\u{fa19}.md",
            ],
        ),
        (
            false,
            [
                "re\u{301}sume\u{301}/cafe\u{301}.md",
                "re\u{301}sume\u{301}/\u{fa19}.md",
            ],
        ),
    ] {
        let scope = Scope::new(
            workdir.path(),
            &project,
            NameRules {
                composes,
                ignores_case: false,
            },
        )
        .unwrap();
        let walk = scope.walk().unwrap();
        let files = walk.files_as_recorded(std::iter::empty()).unwrap();
        assert_eq!(files.keys().collect::<Vec<_>>(), expected.each_ref());
        // The file is still opened under the name the disk holds.
        for (path, contents) in files.values().zip([decomposed, compatibility]) {
            assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
        }
    }
}
