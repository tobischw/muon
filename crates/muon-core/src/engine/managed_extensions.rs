//! The extensions an organization's managed.json lists (see `crate::managed`):
//! installed at launch when they're missing, with what they declare
//! granted, since the organization chose them. They can be disabled but
//! not uninstalled while listed.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Result, bail};

use super::{Engine, Inner};
use crate::managed::ManagedExtension;
use crate::protocol::{ExtensionSource, InstallRequest};

/// Install what's missing, in the background, after the engine opens.
#[cfg_attr(
    test,
    expect(dead_code, reason = "Engine::open starts it outside tests")
)]
pub(super) fn start(inner: &Arc<Inner>) {
    if inner.store.managed().extensions.is_empty() {
        return;
    }
    let engine = Engine {
        inner: inner.clone(),
    };
    inner.runtime.spawn(async move {
        for (id, error) in engine.install_managed_extensions().await {
            tracing::warn!("couldn't install {id}, which your organization lists: {error:#}");
        }
    });
}

impl Engine {
    /// Install each listed extension that isn't installed yet; returns
    /// the ones that failed, with why. They're tried again at next launch.
    pub async fn install_managed_extensions(&self) -> Vec<(String, anyhow::Error)> {
        let listed = self.inner.store.managed().extensions.clone();
        let mut failed = Vec::new();
        for wanted in listed {
            let installed = self
                .inner
                .extensions()
                .extension(&wanted.id)
                .is_some_and(|e| e.source != ExtensionSource::Bundled);
            if installed {
                continue;
            }
            if let Err(error) = self.install_managed(&wanted).await {
                failed.push((wanted.id, error));
            }
        }
        failed
    }

    async fn install_managed(&self, wanted: &ManagedExtension) -> Result<()> {
        let plan = self.extension_plan_install(request(wanted)).await?;
        if plan.id != wanted.id {
            bail!("the package is {}, not {}", plan.id, wanted.id);
        }
        self.extension_install(&plan.plan_id).await?;
        Ok(())
    }
}

/// Where a listed extension comes from: a path to a package or folder, a
/// marketplace's id, or any enabled marketplace.
fn request(wanted: &ManagedExtension) -> InstallRequest {
    match wanted.source.as_deref() {
        Some(path) if Path::new(path).is_absolute() => {
            if Path::new(path).is_dir() {
                InstallRequest::Folder { path: path.into() }
            } else {
                InstallRequest::File { path: path.into() }
            }
        }
        source => InstallRequest::Marketplace {
            id: wanted.id.clone(),
            source: source.map(str::to_owned),
            version: None,
        },
    }
}
