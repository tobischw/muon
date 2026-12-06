//! The projects a host shares, with their names and policies, in
//! `shared.json` (owner-only). A project's policy is shared state on its
//! host (protocol §4.5); every change is also a project item in the stream.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::protocol::{ProjectId, ProjectPolicy};
use crate::store::{OWNER_ONLY, write_atomic};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedProject {
    pub name: String,
    #[serde(default)]
    pub policy: ProjectPolicy,
}

pub struct SharedProjects {
    path: PathBuf,
    projects: Mutex<BTreeMap<ProjectId, SharedProject>>,
}

impl SharedProjects {
    pub fn open(path: PathBuf) -> Result<Self> {
        let projects = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("{} isn't valid", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            path,
            projects: Mutex::new(projects),
        })
    }

    pub fn get(&self, project: &str) -> Option<SharedProject> {
        self.lock().get(project).cloned()
    }

    pub fn is_shared(&self, project: &str) -> bool {
        self.lock().contains_key(project)
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    pub fn ids(&self) -> Vec<ProjectId> {
        self.lock().keys().cloned().collect()
    }

    /// Share `project`, or replace what's kept about it.
    pub fn insert(&self, project: &str, shared: SharedProject) -> Result<()> {
        let mut projects = self.lock();
        projects.insert(project.to_owned(), shared);
        self.save(&projects)
    }

    /// Change a shared project's policy; `None` when it isn't shared.
    pub fn set_policy(&self, project: &str, policy: ProjectPolicy) -> Result<Option<()>> {
        let mut projects = self.lock();
        let Some(shared) = projects.get_mut(project) else {
            return Ok(None);
        };
        shared.policy = policy;
        self.save(&projects)?;
        Ok(Some(()))
    }

    /// Stop sharing `project`; whether it was shared.
    pub fn remove(&self, project: &str) -> Result<bool> {
        let mut projects = self.lock();
        let removed = projects.remove(project).is_some();
        if removed {
            self.save(&projects)?;
        }
        Ok(removed)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<ProjectId, SharedProject>> {
        self.projects.lock().expect("shared projects lock")
    }

    fn save(&self, projects: &BTreeMap<ProjectId, SharedProject>) -> Result<()> {
        write_atomic(
            &self.path,
            &serde_json::to_vec_pretty(projects)?,
            OWNER_ONLY,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_projects_survive_a_reopen_and_stay_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.json");
        let shared = SharedProjects::open(path.clone()).unwrap();
        let project = SharedProject {
            name: "shop-app".into(),
            policy: ProjectPolicy::default(),
        };
        shared.insert("p_shop", project.clone()).unwrap();
        assert!(
            shared
                .set_policy("p_other", ProjectPolicy::default())
                .unwrap()
                .is_none()
        );

        let reopened = SharedProjects::open(path.clone()).unwrap();
        assert_eq!(reopened.get("p_shop"), Some(project));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(reopened.remove("p_shop").unwrap());
        assert!(reopened.is_empty());
    }
}
