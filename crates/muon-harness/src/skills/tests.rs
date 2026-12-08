use super::*;

fn write_skill(dir: &Path, name: &str, description: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join(SKILL_FILE),
        format!("---\nname: {name}\ndescription: \"{description}\"\n---\nSteps here.\n"),
    )
    .unwrap();
}

/// Places with only the given folders (never the real `~/.claude/skills`).
fn places(project: &Path, personal: &Path, extensions: Vec<SkillRoot>) -> Places {
    Places {
        projects: vec![project.to_path_buf()],
        personal: vec![personal.to_path_buf()],
        extensions,
    }
}

fn names(skills: &[Skill]) -> Vec<&str> {
    skills.iter().map(|s| s.name.as_str()).collect()
}

#[test]
fn loads_frontmatter_and_project_skills_win() {
    let project = tempfile::tempdir().unwrap();
    let personal = tempfile::tempdir().unwrap();
    write_skill(
        &project.path().join(".claude/skills/release"),
        "release-notes",
        "Write release notes",
    );
    let skills = discover(
        &places(project.path(), personal.path(), vec![]),
        &Disabled::default(),
    );
    let skill = skills.iter().find(|s| s.name == "release-notes").unwrap();
    assert_eq!(skill.description, "Write release notes");
    assert_eq!(skill.instructions, "Steps here.");
    assert_eq!(skill.origin, SkillOrigin::Project);
    assert_eq!(skill.folder, ".claude/skills");
}

#[test]
fn lower_extension_skills_are_renamed_and_personal_ones_shadowed() {
    let project = tempfile::tempdir().unwrap();
    let personal = tempfile::tempdir().unwrap();
    let ext = tempfile::tempdir().unwrap();
    write_skill(
        &project.path().join(".muon/skills/review"),
        "review",
        "Project review",
    );
    write_skill(&personal.path().join("review"), "review", "Personal review");
    write_skill(&personal.path().join("web-ui"), "web-ui", "My web UI");
    write_skill(&ext.path().join("review"), "review", "Kit review");
    write_skill(&ext.path().join("web-ui"), "web-ui", "Bundled web UI");
    write_skill(&ext.path().join("deploy"), "deploy", "Kit deploy");
    let root = |extension_name: &str, skill: &str| SkillRoot {
        extension_id: format!("acme.{extension_name}"),
        extension_name: extension_name.into(),
        display_name: extension_name.to_uppercase(),
        bundled: extension_name == "building",
        dir: ext.path().join(skill),
    };
    let places = places(
        project.path(),
        personal.path(),
        vec![
            root("kit", "review"),
            root("kit", "deploy"),
            root("building", "web-ui"),
        ],
    );
    let skills = discover(&places, &Disabled::default());
    let described = |name: &str| {
        skills
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.description.as_str())
    };
    assert_eq!(described("review"), Some("Project review"));
    assert_eq!(described("kit:review"), Some("Kit review"));
    assert_eq!(described("deploy"), Some("Kit deploy"));
    assert_eq!(
        described("web-ui"),
        Some("My web UI"),
        "~/.muon/skills shadows a bundled skill"
    );
    assert_eq!(described("building:web-ui"), None);
    assert!(!skills.iter().any(|s| s.description == "Personal review"));

    // The listing keeps the losers, each pointing at the skill that wins.
    let listed = list(&places);
    let loser = |description: &str| {
        listed
            .iter()
            .find(|l| l.skill.description == description)
            .unwrap()
    };
    let winner = project.path().join(".muon/skills/review/SKILL.md");
    assert_eq!(
        loser("Personal review").shadowed_by.as_deref(),
        Some(winner.as_path())
    );
    assert!(loser("Kit review").shadowed_by.is_none());
    assert_eq!(loser("Kit review").skill.folder, "KIT");
    assert_eq!(
        loser("Kit review").skill.extension_id.as_deref(),
        Some("acme.kit")
    );
    assert_eq!(
        loser("Bundled web UI").shadowed_by.as_deref(),
        Some(personal.path().join("web-ui/SKILL.md").as_path())
    );
}

#[test]
fn disabled_skills_are_listed_but_not_discovered() {
    let project = tempfile::tempdir().unwrap();
    let personal = tempfile::tempdir().unwrap();
    write_skill(&project.path().join(".muon/skills/review"), "review", "R");
    write_skill(&project.path().join(".muon/skills/deploy"), "deploy", "D");
    write_skill(&personal.path().join("review"), "review", "Personal R");
    write_skill(&personal.path().join("notes"), "notes", "N");
    let places = places(project.path(), personal.path(), vec![]);
    let disabled = Disabled {
        everywhere: vec!["notes".into()],
        project: vec!["review".into()],
    };
    assert_eq!(names(&discover(&places, &disabled)), ["deploy"]);
    assert_eq!(disabled.of("notes"), Some(SkillDisabled::Everywhere));
    assert_eq!(disabled.of("review"), Some(SkillDisabled::Project));
    assert_eq!(disabled.of("deploy"), None);
    // Turning a name off doesn't hand it to the skill it shadowed.
    assert!(
        !discover(&places, &disabled)
            .iter()
            .any(|s| s.description == "Personal R")
    );
    assert_eq!(list(&places).len(), 4);
}

#[test]
fn worktree_skills_come_before_the_checkouts() {
    let worktree = tempfile::tempdir().unwrap();
    let checkout = tempfile::tempdir().unwrap();
    write_skill(&worktree.path().join(".muon/skills/a"), "a", "Branch A");
    write_skill(&checkout.path().join(".muon/skills/a"), "a", "Checkout A");
    write_skill(&checkout.path().join(".muon/skills/b"), "b", "Only here");
    let places = Places {
        projects: vec![worktree.path().into(), checkout.path().into()],
        ..Places::default()
    };
    let skills = discover(&places, &Disabled::default());
    assert_eq!(names(&skills), ["a", "b"]);
    assert_eq!(skills[0].description, "Branch A");
}

#[test]
fn reads_claude_code_frontmatter() {
    let text = "---\nname: fix-issue\ndescription: >-\n  Fix a GitHub issue\n  by number.\nwhen_to_use: When the user names an issue.\nargument-hint: \"[issue-number]\"\nallowed-tools:\n  - Bash(gh *)\n  - Read\ndisable-model-invocation: true\nuser-invocable: true\n# a comment\nmetadata:\n  version: 2\n---\nFix issue $ARGUMENTS.\n";
    let file = parse_skill_md(text);
    assert_eq!(file.name.as_deref(), Some("fix-issue"));
    assert_eq!(
        file.description.as_deref(),
        Some("Fix a GitHub issue by number.")
    );
    assert_eq!(
        file.when_to_use.as_deref(),
        Some("When the user names an issue.")
    );
    assert_eq!(file.argument_hint.as_deref(), Some("[issue-number]"));
    assert!(file.user_only);
    assert!(file.slash);
    assert_eq!(file.body, "Fix issue $ARGUMENTS.");

    let hidden = parse_skill_md("---\nname: x\nuser-invocable: false\n---\n");
    assert!(!hidden.slash && !hidden.user_only);
    let plain = parse_skill_md("No frontmatter here.");
    assert_eq!(plain.name, None);
    assert_eq!(plain.body, "No frontmatter here.");
}

#[test]
fn when_to_use_joins_the_description_and_scripts_are_noticed() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("deploy");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join(SKILL_FILE),
        "---\nname: deploy\ndescription: Deploy the app.\nwhen_to_use: After merging to main.\n---\nRun the script.",
    )
    .unwrap();
    std::fs::write(dir.join("reference.md"), "notes").unwrap();
    let skills = load_folder(root.path(), SkillOrigin::Personal, "~/.muon/skills");
    assert_eq!(
        skills[0].description,
        "Deploy the app. After merging to main."
    );
    assert!(!skills[0].has_scripts, "markdown isn't a script");
    std::fs::write(dir.join("scripts/release.sh"), "echo hi").unwrap();
    assert!(has_scripts(&dir));

    // Too deep to look through counts as having scripts.
    let deep = root.path().join("deep");
    std::fs::create_dir_all(deep.join("a/b/c/d/e")).unwrap();
    assert!(has_scripts(&deep));
    let shallow = root.path().join("shallow");
    std::fs::create_dir_all(shallow.join("a/b")).unwrap();
    std::fs::write(shallow.join("a/b/notes.md"), "x").unwrap();
    assert!(!has_scripts(&shallow));
}

#[test]
fn a_scaffolded_skill_parses_back() {
    assert!(check_name("release-notes").is_ok());
    for bad in ["", "Release", "a b", "-x", "x-", "ä", &"a".repeat(65)] {
        assert!(check_name(bad).is_err(), "{bad:?}");
    }
    let description = check_description("  Write \"release\" notes:\n from merged PRs ").unwrap();
    assert_eq!(description, "Write \"release\" notes: from merged PRs");
    assert!(check_description(" \n").is_err());

    let text = scaffold("release-notes", &description);
    let parsed = parse_skill_md(&text);
    assert_eq!(parsed.name.as_deref(), Some("release-notes"));
    assert_eq!(parsed.description.as_deref(), Some(description.as_str()));
    assert!(parsed.body.starts_with("# Release notes"));
    assert!(parsed.slash && !parsed.user_only);
}

fn skill(name: &str, instructions: &str) -> Skill {
    Skill {
        name: name.into(),
        description: format!("{name} things"),
        dir: PathBuf::from("/skills").join(name),
        instructions: instructions.into(),
        origin: SkillOrigin::Project,
        folder: ".muon/skills".into(),
        extension_id: None,
        user_only: false,
        slash: true,
        argument_hint: None,
        has_scripts: false,
    }
}

#[test]
fn slash_starts_a_skill_only_at_the_start_of_a_line() {
    let mut hidden = skill("secret", "x");
    hidden.slash = false;
    let skills = vec![
        skill("review", "Review."),
        skill("deploy", "Deploy."),
        hidden,
    ];
    let started = |text: &str| -> Vec<(String, String)> {
        invocations(text, &skills)
            .into_iter()
            .map(|i| (i.skill.name.clone(), i.arguments))
            .collect()
    };
    let one = |name: &str, args: &str| vec![(name.to_owned(), args.to_owned())];
    assert_eq!(
        started("/review the auth module"),
        one("review", "the auth module")
    );
    assert_eq!(started("  /review"), one("review", ""));
    assert_eq!(
        started("Please\n/deploy staging\nthanks"),
        one("deploy", "Please\nstaging\nthanks")
    );
    for none in [
        "look at /review",
        "/reviewer x",
        "/Users/me/review",
        "a/review",
        "/secret now",
        "/unknown",
    ] {
        assert!(started(none).is_empty(), "{none:?}");
    }
    let both = started("/review\n/deploy now\n/review");
    assert_eq!(both.len(), 2);
    assert_eq!(both[0], ("review".to_owned(), "now".to_owned()));
}

#[test]
fn the_note_carries_the_instructions_with_arguments_filled_in() {
    let fix = skill(
        "fix",
        "Fix $ARGUMENTS. First: $0, second: $ARGUMENTS[1], missing: [$5].\nScripts: ${CLAUDE_SKILL_DIR}/run.sh costs \\$5.",
    );
    let skills = vec![fix];
    let started = invocations("/fix 12 \"the login\"", &skills);
    let note = started[0].note();
    assert!(note.starts_with("<skill name=\"fix\" folder=\"/skills/fix\">"));
    assert!(note.contains("The user started this skill with /fix."));
    assert!(note.contains(
        "Fix 12 \"the login\". First: 12, second: the login, missing: [].\nScripts: /skills/fix/run.sh costs $5."
    ));
    assert!(note.ends_with("</skill>"));
    // Loaded by the agent itself, only the folder is filled in.
    assert!(render(&skills[0], None).starts_with("Fix $ARGUMENTS. First: $0"));
}

#[test]
fn the_book_reports_what_changed_among_offered_skills() {
    let mut only_people = skill("ship", "Ship.");
    only_people.user_only = true;
    let book = SkillBook::new(
        vec![skill("a", "A."), skill("b", "B."), only_people.clone()],
        1,
    );
    let mut b2 = skill("b", "B, better.");
    b2.description = "b things".into();
    let mut ship2 = only_people;
    ship2.instructions = "Ship it.".into();
    let changes = book.replace(vec![b2, skill("c", "C."), ship2], 2);
    assert_eq!(book.generation(), 2);
    assert_eq!(changes.added, [("c".to_owned(), "c things".to_owned())]);
    assert_eq!(changes.updated, [("b".to_owned(), "b things".to_owned())]);
    assert_eq!(changes.removed, ["a"]);
    let note = changes.note();
    assert!(note.starts_with(CHANGES_NOTE));
    assert!(note.contains("- Added: c: c things"));
    assert!(note.contains("- Removed: a"));
    assert!(!note.contains("ship"), "people-only skills aren't offered");
    assert!(book.replace(book.skills(), 3).is_empty());
    assert_eq!(book.find("c").unwrap().instructions, "C.");
}
