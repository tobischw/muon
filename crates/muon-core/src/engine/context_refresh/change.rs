//! Whether a set of changed files is a major change: one the project's
//! context document may no longer describe. Deterministic, no model call.

use std::collections::HashSet;

/// This many changed files is a major change, whatever they are.
pub const MAJOR_FILE_COUNT: usize = 15;

/// Files that declare a project's stack, dependencies, build or tooling,
/// matched by name anywhere in the tree. Lockfiles are left out on purpose:
/// on their own they change for version bumps, which don't change the stack,
/// layout or commands; a new dependency changes its manifest too.
const MANIFESTS: &[&str] = &[
    "package.json",
    "pnpm-workspace.yaml",
    "deno.json",
    "Cargo.toml",
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "requirements.txt",
    "go.mod",
    "Gemfile",
    "composer.json",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "Package.swift",
    "mix.exs",
    "CMakeLists.txt",
    "Makefile",
    "justfile",
    "Dockerfile",
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yaml",
    "tsconfig.json",
    "turbo.json",
    "nx.json",
    "tauri.conf.json",
    "rust-toolchain.toml",
    "rust-toolchain",
    ".tool-versions",
    ".nvmrc",
];

/// Config files with a name prefix, like `vite.config.ts` or `.eslintrc.json`.
const CONFIG_PREFIXES: &[&str] = &[
    "vite.config.",
    "vitest.config.",
    "next.config.",
    "webpack.config.",
    "rollup.config.",
    "eslint.config.",
    ".eslintrc",
    "jest.config.",
    "playwright.config.",
];

/// Paths (from the root) whose changes alter how the project is built or what agents are told.
const ROOT_FILES: &[&str] = &[
    "README.md",
    "CLAUDE.md",
    "AGENTS.md",
    ".gitlab-ci.yml",
    "Jenkinsfile",
];

/// Folders (from the root) holding CI configuration.
const CI_FOLDERS: &[&str] = &[".github/workflows/", ".circleci/", ".buildkite/"];

/// What a set of changes amounts to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Assessment {
    pub files: usize,
    /// Changed paths that alter the project's shape (manifests, CI, config,
    /// agent instructions), and top-level folders added or removed (with a
    /// trailing `/`), in a stable order.
    pub shape: Vec<String>,
}

impl Assessment {
    pub fn is_major(&self) -> bool {
        self.files >= MAJOR_FILE_COUNT || !self.shape.is_empty()
    }

    /// "23 files, including Cargo.toml and web/" for notes and reasons.
    pub fn describe(&self) -> String {
        let files = if self.files == 1 {
            "1 file".to_owned()
        } else {
            format!("{} files", self.files)
        };
        const LISTED: usize = 3;
        if self.shape.is_empty() {
            return files;
        }
        let mut named: Vec<String> = self
            .shape
            .iter()
            .take(LISTED)
            .map(|p| format!("`{p}`"))
            .collect();
        if self.shape.len() > LISTED {
            named.push(format!("{} more", self.shape.len() - LISTED));
        }
        format!("{files}, including {}", join_and(&named))
    }
}

/// Assess `changed` paths, given the top-level folders before and after.
pub fn assess(
    changed: &[String],
    top_before: &HashSet<String>,
    top_after: &HashSet<String>,
) -> Assessment {
    let mut shape: Vec<String> = changed
        .iter()
        .filter(|p| shapes_project(p))
        .cloned()
        .collect();
    let mut moved: Vec<String> = top_before
        .symmetric_difference(top_after)
        .map(|dir| format!("{dir}/"))
        .collect();
    moved.sort();
    shape.extend(moved);
    Assessment {
        files: changed.len(),
        shape,
    }
}

/// The top-level folders after `changed` paths are written into a tree that had `before`.
/// Removed folders can't be told from these paths alone, so they aren't.
pub fn top_level_after(before: &HashSet<String>, changed: &[String]) -> HashSet<String> {
    let mut after = before.clone();
    after.extend(
        changed
            .iter()
            .filter_map(|p| p.split_once('/').map(|(top, _)| top.to_owned())),
    );
    after
}

fn shapes_project(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    MANIFESTS.contains(&name)
        || CONFIG_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
        || ROOT_FILES.contains(&path)
        || CI_FOLDERS.iter().any(|folder| path.starts_with(folder))
}

/// "a", "a and b", "a, b and c".
pub fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|p| (*p).to_owned()).collect()
    }

    fn dirs(list: &[&str]) -> HashSet<String> {
        list.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn a_few_source_files_are_not_major() {
        let changed = paths(&["src/a.rs", "src/b.rs", "tests/c.rs"]);
        let top = dirs(&["src", "tests"]);
        let assessment = assess(&changed, &top, &top_level_after(&top, &changed));
        assert_eq!(assessment.files, 3);
        assert!(!assessment.is_major());
    }

    #[test]
    fn many_files_are_major() {
        let changed: Vec<String> = (0..MAJOR_FILE_COUNT)
            .map(|i| format!("src/f{i}.rs"))
            .collect();
        let top = dirs(&["src"]);
        assert!(assess(&changed, &top, &top).is_major());
        let fewer = &changed[..MAJOR_FILE_COUNT - 1];
        assert!(!assess(fewer, &top, &top).is_major());
    }

    #[test]
    fn manifests_ci_and_config_change_the_shape() {
        let top = dirs(&["crates", "src"]);
        for path in [
            "crates/sync/Cargo.toml",
            "package.json",
            ".github/workflows/ci.yml",
            "vite.config.ts",
            "CLAUDE.md",
        ] {
            let changed = paths(&[path]);
            let assessment = assess(&changed, &top, &top);
            assert!(assessment.is_major(), "{path}");
            assert_eq!(assessment.shape, vec![path.to_owned()]);
        }
    }

    #[test]
    fn lockfiles_and_nested_readmes_alone_are_not_major() {
        let top = dirs(&["docs"]);
        let changed = paths(&["Cargo.lock", "pnpm-lock.yaml", "docs/README.md"]);
        assert!(!assess(&changed, &top, &top).is_major());
    }

    #[test]
    fn new_and_removed_top_level_folders_change_the_shape() {
        let before = dirs(&["src", "old"]);
        let changed = paths(&["web/index.html"]);
        let assessment = assess(&changed, &before, &dirs(&["src", "web"]));
        assert_eq!(assessment.shape, vec!["old/".to_owned(), "web/".to_owned()]);

        // From a worktree's paths: added folders are seen, removed ones aren't.
        let after = top_level_after(&before, &changed);
        assert_eq!(
            assess(&changed, &before, &after).shape,
            vec!["web/".to_owned()]
        );
    }

    #[test]
    fn descriptions_name_a_few_shape_changes() {
        let assessment = Assessment {
            files: 23,
            shape: paths(&["Cargo.toml", "package.json", "web/", ".nvmrc"]),
        };
        assert_eq!(
            assessment.describe(),
            "23 files, including `Cargo.toml`, `package.json`, `web/` and 1 more"
        );
        assert_eq!(
            Assessment {
                files: 1,
                shape: vec![]
            }
            .describe(),
            "1 file"
        );
    }
}
