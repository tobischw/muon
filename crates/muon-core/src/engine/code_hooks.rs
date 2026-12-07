//! Code hooks: hooks registered by extension `main` pages with
//! `muon.hooks.on`. The engine asks the UI to run one with
//! `EngineEvent::ExtensionHookCall` and waits for `extension_hook_result`;
//! the frame bridge (WP-E) connects the two to the page.
//!
//! Only extensions that are on may register or be called. When one is
//! turned off (everywhere or in a project), uninstalled or stopped by safe
//! mode, its registrations go and its waiting calls end at once.

use std::time::Duration;

use anyhow::{Result, bail};

use super::{Engine, Inner};
use crate::extensions::HOOKS_PERMISSION_PREFIX;
use crate::protocol::{CodeHookRegistration, EngineEvent, HookInput, HookOutput, ProjectId};

/// Forgets a code hook call however its wait ends: answered, timed out, or
/// dropped because the agent's turn was stopped.
struct WaitingCall<'a> {
    inner: &'a Inner,
    id: String,
}

impl Drop for WaitingCall<'_> {
    fn drop(&mut self) {
        self.inner.hooks.calls.forget(&self.id);
        self.inner
            .hooks
            .call_owners
            .lock()
            .expect("hooks lock")
            .remove(&self.id);
    }
}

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
        if self
            .extension_grants(extension_id, Some(&input.project_id))
            .is_err()
        {
            return Err("the extension is turned off".into());
        }
        let (call_id, answer) = self.hooks.calls.register();
        let call = WaitingCall {
            inner: self,
            id: call_id.clone(),
        };
        self.hooks.call_owners.lock().expect("hooks lock").insert(
            call_id.clone(),
            (extension_id.to_owned(), input.project_id.clone()),
        );
        self.emitter.engine_event(EngineEvent::ExtensionHookCall {
            call_id,
            extension_id: extension_id.to_owned(),
            registration_id: registration_id.to_owned(),
            input: Box::new(input.clone()),
        });
        let answer = tokio::time::timeout(timeout, answer).await;
        drop(call);
        match answer {
            Ok(Ok(Some(output))) => Ok(output),
            Ok(Ok(None)) => Err("the handler failed".into()),
            Ok(Err(_)) => match self.extension_grants(extension_id, Some(&input.project_id)) {
                Ok(_) => Err("the extension's page went away".into()),
                Err(_) => Err("the extension was turned off".into()),
            },
            Err(_) => Err(format!("no answer within {} s", timeout.as_secs())),
        }
    }

    /// After the registry changes: drop the registrations of extensions that
    /// may no longer run, and end the calls waiting on extensions that are
    /// now off in the call's project.
    pub(super) fn retire_code_hooks(&self) {
        self.hooks
            .registrations
            .lock()
            .expect("hooks lock")
            .retain(|id, _| self.extension_grants(id, None).is_ok());
        let owners: Vec<(String, (String, ProjectId))> = self
            .hooks
            .call_owners
            .lock()
            .expect("hooks lock")
            .iter()
            .map(|(call, owner)| (call.clone(), owner.clone()))
            .collect();
        for (call, (extension, project)) in owners {
            if self.extension_grants(&extension, Some(&project)).is_err() {
                // Dropping the waiting sender ends the call with an error.
                self.hooks.calls.forget(&call);
            }
        }
    }
}

impl Engine {
    /// Replace the code hooks an extension's `main` page registered. Each
    /// event needs `hooks:<event>` or `hooks:*`. An empty list removes them.
    /// Refused for an extension that is off.
    pub fn extension_set_code_hooks(
        &self,
        id: &str,
        hooks: Vec<CodeHookRegistration>,
    ) -> Result<()> {
        let grants = self.inner.extension_grants(id, None)?;
        let all = format!("{HOOKS_PERMISSION_PREFIX}*");
        for hook in &hooks {
            let needed = format!("{HOOKS_PERMISSION_PREFIX}{:?}", hook.event);
            if grants.require(&needed).is_err() && grants.require(&all).is_err() {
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

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::extensions::install::{self, Expected};
    use crate::protocol::{Envelope, ExtensionSource, HookEvent, HookEventInput};

    struct Quiet;
    impl crate::engine::EventSink for Quiet {
        fn emit(&self, _: &Envelope) {}
        fn engine_event(&self, _: &EngineEvent) {}
    }

    /// An engine with `acme.hooks` installed, granted everything it declares.
    fn engine_with_extension(home: &Path, permissions: Value, contributes: Value) -> Engine {
        std::fs::write(
            home.join("settings.json"),
            json!({ "context.projectContext": false }).to_string(),
        )
        .unwrap();
        let bundled =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/extensions");
        let engine = Engine::open(home.to_path_buf(), bundled, Arc::new(Quiet)).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let manifest = json!({
            "manifestVersion": 1, "id": "acme.hooks", "version": "1.0.0",
            "engines": { "muon": ">=0.1.0" }, "displayName": "Hooks",
            "description": "Test extension.", "categories": ["other"],
            "main": "main.html", "permissions": permissions, "contributes": contributes
        });
        std::fs::write(
            folder.path().join("muon-extension.json"),
            manifest.to_string(),
        )
        .unwrap();
        std::fs::write(folder.path().join("main.html"), "<p>main</p>").unwrap();
        let report = install::install_folder(
            &engine.inner.store.extensions_dir(),
            folder.path(),
            &Expected::default(),
            crate::preferences::is_core_key,
        )
        .unwrap();
        let source = ExtensionSource::Folder {
            path: folder.path().to_string_lossy().into(),
        };
        let manifest = crate::extensions::manifest::parse(&manifest.to_string()).unwrap();
        let granted = crate::extensions::capabilities::capabilities(&manifest, &[])
            .into_iter()
            .map(|c| c.id)
            .collect();
        engine
            .inner
            .finish_install(&report, source, granted)
            .unwrap();
        engine
    }

    fn engine_with_hooks_extension(home: &Path) -> Engine {
        engine_with_extension(home, json!(["hooks:*"]), json!({}))
    }

    /// Consent to a command hook covers its command and matcher, not code
    /// that sees every call.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_command_hook_doesnt_unlock_code_hooks() {
        let home = tempfile::tempdir().unwrap();
        let hooks = json!({ "hooks": { "Stop": [{ "matcher": "bash", "hooks": [{ "type": "command", "command": "./a.sh" }] }] } });
        let engine = engine_with_extension(home.path(), json!([]), hooks);
        let hook = CodeHookRegistration {
            id: "h1".into(),
            event: HookEvent::Stop,
            matcher: None,
        };
        let refused = engine
            .extension_set_code_hooks("acme.hooks", vec![hook])
            .unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("doesn't have the hooks:Stop permission"),
            "{refused}"
        );
    }

    fn input() -> HookInput {
        HookInput {
            session_id: "t1".into(),
            agent_id: "t1".into(),
            project_id: "p1".into(),
            cwd: "/tmp".into(),
            event: HookEventInput::Stop {
                stop_hook_active: false,
                last_reply: "Done.".into(),
            },
        }
    }

    fn waiting_calls(engine: &Engine) -> Vec<String> {
        let owners = engine.inner.hooks.call_owners.lock().unwrap();
        owners.keys().cloned().collect()
    }

    async fn until_waiting(engine: &Engine) -> String {
        for _ in 0..200 {
            if let Some(call) = waiting_calls(engine).pop() {
                return call;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("no call started");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn turning_an_extension_off_ends_its_calls_and_registrations() {
        let home = tempfile::tempdir().unwrap();
        let engine = engine_with_hooks_extension(home.path());
        let hook = CodeHookRegistration {
            id: "h1".into(),
            event: HookEvent::Stop,
            matcher: None,
        };
        engine
            .extension_set_code_hooks("acme.hooks", vec![hook.clone()])
            .unwrap();

        let inner = engine.inner.clone();
        let call = tokio::spawn(async move {
            inner
                .call_code_hook("acme.hooks", "h1", &input(), Duration::from_secs(60))
                .await
        });
        let id = until_waiting(&engine).await;
        engine
            .extension_set_enabled("acme.hooks", false, None)
            .unwrap();
        let answer = tokio::time::timeout(Duration::from_secs(5), call)
            .await
            .expect("the call ends at once")
            .unwrap();
        assert_eq!(answer.unwrap_err(), "the extension was turned off");
        assert!(waiting_calls(&engine).is_empty());
        assert!(
            engine.extension_hook_result(&id, None).is_err(),
            "forgotten"
        );
        assert!(
            engine.inner.hooks.registrations.lock().unwrap().is_empty(),
            "its registrations are gone"
        );
        assert!(
            engine
                .inner
                .call_code_hook("acme.hooks", "h1", &input(), Duration::from_secs(1))
                .await
                .is_err()
        );
        assert!(
            engine
                .extension_set_code_hooks("acme.hooks", vec![hook])
                .is_err()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stopped_wait_forgets_its_call() {
        let home = tempfile::tempdir().unwrap();
        let engine = engine_with_hooks_extension(home.path());
        let inner = engine.inner.clone();
        let call = tokio::spawn(async move {
            inner
                .call_code_hook("acme.hooks", "h1", &input(), Duration::from_secs(60))
                .await
        });
        let id = until_waiting(&engine).await;
        // What the hook runner does when the agent's turn is stopped.
        call.abort();
        let _ = call.await;
        assert!(waiting_calls(&engine).is_empty());
        assert!(engine.extension_hook_result(&id, None).is_err());
    }
}
