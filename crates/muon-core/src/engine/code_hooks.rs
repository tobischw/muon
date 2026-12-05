//! Code hooks: hooks registered by extension `main` pages with
//! `muon.hooks.on`. The engine asks the UI to run one with
//! `EngineEvent::ExtensionHookCall` and waits for `extension_hook_result`;
//! the frame bridge (WP-E) connects the two to the page.

use std::time::Duration;

use anyhow::{Result, anyhow, bail};

use super::{Engine, Inner};
use crate::extensions::HOOKS_PERMISSION_PREFIX;
use crate::protocol::{CodeHookRegistration, EngineEvent, HookInput, HookOutput};

impl Inner {
    /// Run one registered code hook and wait for its output, at most
    /// `timeout`. Errors count as "proceed".
    pub(super) async fn call_code_hook(
        &self,
        extension_id: &str,
        registration_id: &str,
        input: &HookInput,
        timeout: Duration,
    ) -> Result<HookOutput, String> {
        let (call_id, answer) = self.hooks.calls.register();
        self.emitter.engine_event(EngineEvent::ExtensionHookCall {
            call_id: call_id.clone(),
            extension_id: extension_id.to_owned(),
            registration_id: registration_id.to_owned(),
            input: Box::new(input.clone()),
        });
        match tokio::time::timeout(timeout, answer).await {
            Ok(Ok(Some(output))) => Ok(output),
            Ok(Ok(None)) => Err("the handler failed".into()),
            Ok(Err(_)) => Err("the extension's page went away".into()),
            Err(_) => {
                self.hooks.calls.forget(&call_id);
                Err(format!("no answer within {} s", timeout.as_secs()))
            }
        }
    }
}

impl Engine {
    /// Replace the code hooks an extension's `main` page registered. Each
    /// event needs `hooks:<event>` or `hooks:*`. An empty list removes them.
    pub fn extension_set_code_hooks(
        &self,
        id: &str,
        hooks: Vec<CodeHookRegistration>,
    ) -> Result<()> {
        let registry = self.inner.extensions();
        let extension = registry
            .extension(id)
            .ok_or_else(|| anyhow!("No extension {id}"))?;
        let all = format!("{HOOKS_PERMISSION_PREFIX}*");
        for hook in &hooks {
            let needed = format!("{HOOKS_PERMISSION_PREFIX}{:?}", hook.event);
            if !extension.granted.iter().any(|g| *g == needed || *g == all) {
                bail!("{id} doesn't have the {needed} permission");
            }
        }
        let mut registrations = self.inner.hooks.registrations.lock().expect("hooks lock");
        if hooks.is_empty() {
            registrations.remove(id);
        } else {
            registrations.insert(id.to_owned(), hooks);
        }
        Ok(())
    }

    /// The answer to `EngineEvent::ExtensionHookCall`; `None` when the
    /// handler failed or timed out, which counts as "proceed".
    pub fn extension_hook_result(&self, call_id: &str, output: Option<HookOutput>) -> Result<()> {
        if !self.inner.hooks.calls.resolve(call_id, output) {
            bail!("No hook call {call_id} is waiting; it may have timed out");
        }
        Ok(())
    }
}
