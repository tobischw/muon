//! Which files an external agent may be sent (docs/external-agents.md §8).
//!
//! This is a trust decision of its own: files leave the machine for another
//! service. The thread's permission mode (Ask, Auto-edit, Auto-allow) never
//! applies here; only the agent's declared default and the user's rules for
//! the project do, and the user's rules always win.

use globset::{GlobBuilder, GlobMatcher, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};

use super::ProjectRules;
use crate::protocol::{ExternalFilePolicy, FileAccess};

/// The file access an agent declares as its default (docs/external-agents.md
/// §8). The user's choices in a project always win.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FilesDecl {
    #[serde(default)]
    pub access: FileAccess,
    /// With `allowReads`: worktree globs sent without asking, e.g. `src/**`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow: Vec<String>,
}

/// The user's choices for one external agent in a project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalFileRule {
    /// The participant id, e.g. `acme.river/river`.
    pub agent: String,
    /// Replaces the declared access when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<FileAccess>,
    /// "Always allow" globs: matching files go without asking.
    #[serde(default)]
    pub allow: Vec<String>,
}

/// `agent`'s file access in a project: the user's rule over its declaration.
pub fn file_policy(declared: &FilesDecl, rules: &ProjectRules, agent: &str) -> ExternalFilePolicy {
    let user = rules.external_files.iter().find(|r| r.agent == agent);
    let user_access = user.and_then(|r| r.access);
    let user_globs = user.map(|r| r.allow.clone()).unwrap_or_default();
    let access = user_access.unwrap_or(declared.access);
    // The declared globs count with `allowReads`, declared or chosen; the
    // user's own globs count unless the access is `never`.
    let mut globs = match access {
        FileAccess::AllowReads => declared.allow.clone(),
        _ => Vec::new(),
    };
    for glob in &user_globs {
        if !globs.contains(glob) {
            globs.push(glob.clone());
        }
    }
    if access == FileAccess::Never {
        globs.clear();
    }
    ExternalFilePolicy {
        access,
        globs,
        declared_access: declared.access,
        declared_globs: declared.allow.clone(),
        user_access,
        user_globs,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileVerdict {
    Allow,
    Ask,
    Refuse,
}

/// A policy, compiled for checking paths.
pub struct FileGate {
    access: FileAccess,
    globs: GlobSet,
}

impl FileGate {
    pub fn new(policy: &ExternalFilePolicy) -> Self {
        let mut set = GlobSetBuilder::new();
        for glob in &policy.globs {
            if let Ok(glob) = compile(glob) {
                set.add(glob);
            }
        }
        Self {
            access: policy.access,
            globs: set.build().unwrap_or_else(|_| GlobSet::empty()),
        }
    }

    /// `path` is worktree-relative with `/`, or an `artifact:` path. A file
    /// that looks like a secret is never sent without asking.
    pub fn check(&self, path: &str, secret: bool) -> FileVerdict {
        match self.access {
            FileAccess::Never => FileVerdict::Refuse,
            _ if secret => FileVerdict::Ask,
            _ if self.globs.is_match(path) => FileVerdict::Allow,
            _ => FileVerdict::Ask,
        }
    }
}

/// Save an "Always allow" glob for `agent`. False if it was already saved.
pub fn remember_file_glob(rules: &mut ProjectRules, agent: &str, glob: &str) -> bool {
    let rule = rule_for(rules, agent);
    if rule.allow.iter().any(|g| g == glob) {
        return false;
    }
    rule.allow.push(glob.to_owned());
    true
}

/// Replace the user's rule for `agent`; no access and no globs removes it.
pub fn set_file_rule(
    rules: &mut ProjectRules,
    agent: &str,
    access: Option<FileAccess>,
    allow: Vec<String>,
) -> bool {
    let before = rules.external_files.clone();
    rules.external_files.retain(|r| r.agent != agent);
    if access.is_some() || !allow.is_empty() {
        rules.external_files.push(ExternalFileRule {
            agent: agent.to_owned(),
            access,
            allow,
        });
    }
    rules.external_files != before
}

fn rule_for<'a>(rules: &'a mut ProjectRules, agent: &str) -> &'a mut ExternalFileRule {
    let index = match rules.external_files.iter().position(|r| r.agent == agent) {
        Some(i) => i,
        None => {
            rules.external_files.push(ExternalFileRule {
                agent: agent.to_owned(),
                ..Default::default()
            });
            rules.external_files.len() - 1
        }
    };
    &mut rules.external_files[index]
}

/// Whether `glob` is usable as a file rule.
pub fn check_file_glob(glob: &str) -> Result<GlobMatcher, String> {
    let trimmed = glob.trim();
    if trimmed.is_empty() || trimmed != glob {
        return Err("a glob can't be empty or start or end with spaces".into());
    }
    if glob.starts_with('/') || glob.split('/').any(|part| part == "..") {
        return Err("a glob is relative to the worktree, without ..".into());
    }
    compile(glob)
        .map(|g| g.compile_matcher())
        .map_err(|e| e.to_string())
}

/// `*` stays within one folder; `**` crosses folders.
fn compile(glob: &str) -> Result<globset::Glob, globset::Error> {
    GlobBuilder::new(glob).literal_separator(true).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(access: FileAccess, allow: &[&str]) -> FilesDecl {
        FilesDecl {
            access,
            allow: allow.iter().map(|g| g.to_string()).collect(),
        }
    }

    #[test]
    fn declared_globs_apply_until_the_user_chooses() {
        let decl = declared(FileAccess::AllowReads, &["src/**"]);
        let mut rules = ProjectRules::default();
        let gate = FileGate::new(&file_policy(&decl, &rules, "river"));
        assert_eq!(gate.check("src/app.ts", false), FileVerdict::Allow);
        assert_eq!(gate.check("src/.env", true), FileVerdict::Ask);
        assert_eq!(gate.check("README.md", false), FileVerdict::Ask);
        assert_eq!(gate.check("srcx/a.ts", false), FileVerdict::Ask);

        // Choosing Ask turns the declared globs off.
        assert!(set_file_rule(
            &mut rules,
            "river",
            Some(FileAccess::Ask),
            vec![]
        ));
        let policy = file_policy(&decl, &rules, "river");
        assert_eq!(policy.access, FileAccess::Ask);
        assert!(policy.globs.is_empty());
        assert_eq!(
            FileGate::new(&policy).check("src/app.ts", false),
            FileVerdict::Ask
        );

        assert!(remember_file_glob(&mut rules, "river", "docs/*.md"));
        assert!(!remember_file_glob(&mut rules, "river", "docs/*.md"));
        let gate = FileGate::new(&file_policy(&decl, &rules, "river"));
        assert_eq!(gate.check("docs/a.md", false), FileVerdict::Allow);
        assert_eq!(gate.check("docs/x/a.md", false), FileVerdict::Ask);
        // Other agents are unaffected.
        let other = FileGate::new(&file_policy(&FilesDecl::default(), &rules, "mika"));
        assert_eq!(other.check("docs/a.md", false), FileVerdict::Ask);

        // Choosing "allow reads" brings the declared globs back, beside the user's.
        set_file_rule(
            &mut rules,
            "river",
            Some(FileAccess::AllowReads),
            vec!["docs/*.md".into()],
        );
        let policy = file_policy(&decl, &rules, "river");
        assert_eq!(policy.globs, ["src/**", "docs/*.md"]);
    }

    #[test]
    fn never_refuses_everything_and_user_rules_win() {
        let rules = ProjectRules::default();
        let decl = declared(FileAccess::Never, &[]);
        let gate = FileGate::new(&file_policy(&decl, &rules, "river"));
        assert_eq!(gate.check("src/app.ts", false), FileVerdict::Refuse);

        let mut rules = ProjectRules::default();
        set_file_rule(
            &mut rules,
            "river",
            Some(FileAccess::Never),
            vec!["**".into()],
        );
        let decl = declared(FileAccess::AllowReads, &["**"]);
        let policy = file_policy(&decl, &rules, "river");
        assert_eq!(policy.access, FileAccess::Never);
        assert_eq!(
            FileGate::new(&policy).check("a.ts", false),
            FileVerdict::Refuse
        );

        assert!(set_file_rule(&mut rules, "river", None, vec![]));
        assert!(rules.external_files.is_empty());
    }

    #[test]
    fn globs_are_checked() {
        assert!(check_file_glob("src/**").is_ok());
        assert!(check_file_glob("**/*.test.ts").is_ok());
        for bad in ["", " src/**", "/etc/**", "../x/**", "src/[", "a/../b"] {
            assert!(check_file_glob(bad).is_err(), "{bad}");
        }
    }
}
