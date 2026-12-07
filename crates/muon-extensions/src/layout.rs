//! Layout specs: the shape checks shared by extensions' `layoutProfiles` and
//! the `suggest_layout` tool. The UI turns a spec into dock groups; the
//! engine only makes sure it is small and well formed, and never applies one.

use crate::protocol::{LayoutNode, LayoutProfileContribution, LayoutSpec, PanelRef};

/// Splits nested deeper than this are hard to read at a glance.
pub const MAX_DEPTH: usize = 3;
/// Dock groups right of the sidebar.
pub const MAX_GROUPS: usize = 6;
/// Panels in the whole spec, sidebar included.
pub const MAX_PANELS: usize = 16;

/// What's wrong with `spec`, as (field path, message), e.g.
/// `("main.children[1].panels", "list at least one panel")`. Empty when it's fine.
pub fn problems(spec: &LayoutSpec) -> Vec<(String, String)> {
    let mut check = Check::default();
    for (i, panel) in spec.sidebar.iter().enumerate() {
        check.panel(&format!("sidebar[{i}]"), panel, true);
    }
    check.node("main", &spec.main, 0);
    if check.groups > MAX_GROUPS {
        check.problem("main", format!("use at most {MAX_GROUPS} groups"));
    }
    if check.panels > MAX_PANELS {
        check.problem("", format!("use at most {MAX_PANELS} panels"));
    }
    check.problems
}

/// `problems` as one line each, `<path>: <message>`.
pub fn describe_problems(problems: &[(String, String)]) -> String {
    problems
        .iter()
        .map(|(path, message)| match path.as_str() {
            "" => message.clone(),
            path => format!("{path}: {message}"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The profile `name` refers to: its full id (`<extensionId>/<profileId>`),
/// or its own id when no other profile shares it.
pub fn find_profile<'a>(
    profiles: &'a [LayoutProfileContribution],
    name: &str,
) -> Result<&'a LayoutProfileContribution, String> {
    if let Some(profile) = profiles.iter().find(|p| p.id == name) {
        return Ok(profile);
    }
    let matching: Vec<_> = profiles.iter().filter(|p| local_id(p) == name).collect();
    match matching.as_slice() {
        [profile] => Ok(profile),
        [] => Err(format!("There's no layout profile \"{name}\".")),
        _ => Err(format!(
            "Several extensions have a profile \"{name}\"; name one by its full id ({}).",
            matching
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// How an agent names `profile`: its own id, unless another profile shares it.
pub fn short_id<'a>(
    profiles: &[LayoutProfileContribution],
    profile: &'a LayoutProfileContribution,
) -> &'a str {
    let own = local_id(profile);
    let shared = profiles.iter().filter(|p| local_id(p) == own).count() > 1;
    if shared { &profile.id } else { own }
}

fn local_id(profile: &LayoutProfileContribution) -> &str {
    profile
        .id
        .split_once('/')
        .map_or(profile.id.as_str(), |(_, id)| id)
}

#[derive(Default)]
struct Check {
    problems: Vec<(String, String)>,
    groups: usize,
    panels: usize,
}

impl Check {
    fn problem(&mut self, path: &str, message: impl Into<String>) {
        self.problems.push((path.to_owned(), message.into()));
    }

    fn node(&mut self, path: &str, node: &LayoutNode, depth: usize) {
        match node {
            LayoutNode::Group(group) => {
                self.groups += 1;
                self.size(path, group.size);
                if group.panels.is_empty() {
                    self.problem(&format!("{path}.panels"), "list at least one panel");
                }
                for (i, panel) in group.panels.iter().enumerate() {
                    self.panel(&format!("{path}.panels[{i}]"), panel, false);
                }
            }
            LayoutNode::Split(split) => {
                self.size(path, split.size);
                if depth >= MAX_DEPTH {
                    self.problem(path, format!("nest splits at most {MAX_DEPTH} deep"));
                    return;
                }
                if split.children.len() < 2 {
                    self.problem(
                        &format!("{path}.children"),
                        "a split needs at least two children",
                    );
                }
                let sized: f64 = split.children.iter().filter_map(size_of).sum();
                if sized > 1.0 + 1e-6 {
                    self.problem(
                        &format!("{path}.children"),
                        "the children's sizes add up to more than 1",
                    );
                }
                for (i, child) in split.children.iter().enumerate() {
                    self.node(&format!("{path}.children[{i}]"), child, depth + 1);
                }
            }
        }
    }

    fn size(&mut self, path: &str, size: Option<f64>) {
        if let Some(size) = size
            && !(size > 0.0 && size < 1.0)
        {
            self.problem(
                &format!("{path}.size"),
                "must be a fraction between 0 and 1",
            );
        }
    }

    fn panel(&mut self, path: &str, panel: &PanelRef, in_sidebar: bool) {
        self.panels += 1;
        match panel {
            PanelRef::Kind(kind) => {
                if !is_kind(kind) {
                    self.problem(path, format!("\"{kind}\" isn't a panel kind"));
                } else if kind == "threads" && !in_sidebar {
                    self.problem(path, "Threads always stays in the sidebar");
                }
            }
            PanelRef::Browser { browser } => {
                if !(browser.starts_with("http://") || browser.starts_with("https://")) {
                    self.problem(
                        path,
                        "the browser's URL must start with http:// or https://",
                    );
                }
            }
            PanelRef::Thread { thread } => {
                if thread.trim().is_empty() {
                    self.problem(path, "name the thread");
                }
            }
            PanelRef::Extension { extension } => {
                let parts = extension.split_once('/');
                if !parts.is_some_and(|(id, panel)| {
                    !id.is_empty() && !panel.is_empty() && !panel.contains('/')
                }) {
                    self.problem(path, "an extension panel is <extensionId>/<panelId>");
                }
            }
        }
    }
}

fn size_of(node: &LayoutNode) -> Option<f64> {
    match node {
        LayoutNode::Group(group) => group.size,
        LayoutNode::Split(split) => split.size,
    }
}

/// Panel kinds are camelCase words: `changes`, `fileTree`.
fn is_kind(kind: &str) -> bool {
    let mut chars = kind.chars();
    kind.len() <= 32
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec(value: serde_json::Value) -> LayoutSpec {
        serde_json::from_value(value).unwrap()
    }

    fn messages(value: serde_json::Value) -> Vec<String> {
        problems(&spec(value))
            .into_iter()
            .map(|(path, message)| format!("{path}: {message}"))
            .collect()
    }

    #[test]
    fn a_website_layout_is_fine() {
        let website = json!({
            "sidebar": ["threads", "fileTree"],
            "main": { "split": "row", "children": [
                { "panels": ["thread"], "size": 0.55 },
                { "panels": [{ "browser": "http://localhost:5173" }, "changes"] }
            ] }
        });
        assert_eq!(messages(website), Vec::<String>::new());
    }

    #[test]
    fn parameterized_panels_parse_into_their_variants() {
        let parsed = spec(json!({ "main": { "panels": [
            "terminal", { "thread": "t1" }, { "extension": "acme.board/board" }
        ] } }));
        let LayoutNode::Group(group) = parsed.main else {
            panic!("a group")
        };
        assert_eq!(
            group.panels,
            [
                PanelRef::Kind("terminal".into()),
                PanelRef::Thread {
                    thread: "t1".into()
                },
                PanelRef::Extension {
                    extension: "acme.board/board".into()
                },
            ]
        );
    }

    #[test]
    fn unknown_keys_are_refused() {
        let raw = json!({ "main": { "panels": ["thread"], "width": 3 } });
        assert!(serde_json::from_value::<LayoutSpec>(raw).is_err());
    }

    #[test]
    fn shape_problems_are_named_by_path() {
        let found = messages(json!({ "main": { "split": "row", "children": [
            { "panels": [], "size": 0.7 },
            { "panels": ["threads", "Changes", { "browser": "localhost:3000" }], "size": 0.6 },
            { "split": "column", "children": [{ "panels": ["changes"] }] }
        ] } }));
        assert_eq!(
            found,
            [
                "main.children: the children's sizes add up to more than 1",
                "main.children[0].panels: list at least one panel",
                "main.children[1].panels[0]: Threads always stays in the sidebar",
                "main.children[1].panels[1]: \"Changes\" isn't a panel kind",
                "main.children[1].panels[2]: the browser's URL must start with http:// or https://",
                "main.children[2].children: a split needs at least two children",
            ]
        );
    }

    #[test]
    fn depth_and_size_are_limited() {
        let leaf = || json!({ "panels": ["changes"] });
        let deep = json!({ "main": { "split": "row", "children": [leaf(), { "split": "column", "children": [leaf(),
            { "split": "row", "children": [leaf(), { "split": "column", "children": [leaf(), leaf()] }] }] }] } });
        assert_eq!(
            messages(deep),
            ["main.children[1].children[1].children[1]: nest splits at most 3 deep"]
        );
        let sized = json!({ "main": { "split": "row", "children": [
            { "panels": ["thread"], "size": 1.0 }, leaf()
        ] } });
        assert_eq!(
            messages(sized),
            ["main.children[0].size: must be a fraction between 0 and 1"]
        );
        let many = json!({ "main": { "split": "row", "children": (0..7).map(|_| leaf()).collect::<Vec<_>>() } });
        assert_eq!(messages(many), ["main: use at most 6 groups"]);
    }

    fn profile(id: &str) -> LayoutProfileContribution {
        LayoutProfileContribution {
            id: id.into(),
            extension_id: id.split_once('/').unwrap().0.into(),
            title: id.into(),
            description: String::new(),
            spec: spec(json!({ "main": { "panels": ["thread"] } })),
            detect_files: Vec::new(),
        }
    }

    #[test]
    fn profiles_are_found_by_full_or_unshared_id() {
        let profiles = [
            profile("muon.layouts/website"),
            profile("muon.layouts/review"),
            profile("acme.kit/review"),
        ];
        assert_eq!(
            find_profile(&profiles, "website").unwrap().id,
            "muon.layouts/website"
        );
        assert_eq!(
            find_profile(&profiles, "acme.kit/review").unwrap().id,
            "acme.kit/review"
        );
        assert!(
            find_profile(&profiles, "review")
                .unwrap_err()
                .contains("muon.layouts/review, acme.kit/review")
        );
        assert!(find_profile(&profiles, "game").is_err());
        assert_eq!(short_id(&profiles, &profiles[0]), "website");
        assert_eq!(short_id(&profiles, &profiles[2]), "acme.kit/review");
    }
}
