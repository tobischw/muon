//! Keeping a remote runner's stream flowing (docs/remote-runners.md §6, §8):
//! connect, resume at the cursor, reconcile, pull code, and retry with
//! backoff when the runner can't be reached.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::Duration;

use anyhow::{Result, bail};
use futures::StreamExt;

use super::git_sync::{self, Pulled};
use super::hub::HubInner;
use super::link::Link;
use super::transport::LinkError;
use super::wire::{Command, PROTOCOL};
use crate::engine::HostedThread;
use crate::protocol::{AgentEvent, AgentId, Envelope, RunnerState, now_ms};

const FIRST_RETRY: Duration = Duration::from_millis(500);
const LAST_RETRY: Duration = Duration::from_secs(30);

/// Keep `link` connected until it's stopped.
pub(super) fn start(hub: Weak<HubInner>, link: Arc<Link>) {
    tokio::spawn(async move {
        let mut wait = FIRST_RETRY;
        loop {
            if link.stop.is_cancelled() {
                return;
            }
            set_state(&hub, &link, RunnerState::Connecting, None);
            let outcome = tokio::select! {
                () = link.stop.cancelled() => return,
                outcome = follow(&hub, &link, &mut wait) => outcome,
            };
            match outcome {
                // Shown as refused, but tried again: signing in again brings
                // it back without re-adding anything.
                Err(e) if matches!(e.downcast_ref(), Some(LinkError::SignInAgain)) => {
                    set_state(&hub, &link, RunnerState::SignInAgain, None);
                }
                // Disconnected by an admin: back only when the person says.
                Err(e) if matches!(e.downcast_ref(), Some(LinkError::Disconnected)) => {
                    set_state(&hub, &link, RunnerState::Disconnected, None);
                    tokio::select! {
                        () = link.stop.cancelled() => return,
                        () = link.retry.notified() => {}
                    }
                    wait = FIRST_RETRY;
                    continue;
                }
                Err(e) if refused_for_good(&e) => {
                    let why = refusal(&hub, &link, &e);
                    set_state(&hub, &link, RunnerState::AuthFailed, Some(why));
                    // Only re-adding the runner (with a new token) tries again.
                    link.stop.cancelled().await;
                    return;
                }
                Err(e) => {
                    set_state(
                        &hub,
                        &link,
                        RunnerState::Unreachable,
                        Some(format!("{e:#}")),
                    );
                }
                Ok(Followed::Again) => continue,
                Ok(Followed::Ended) => {
                    let lost = "The connection dropped".to_owned();
                    set_state(&hub, &link, RunnerState::Unreachable, Some(lost));
                }
            }
            tokio::select! {
                () = link.stop.cancelled() => return,
                () = tokio::time::sleep(wait) => {}
                () = link.retry.notified() => {}
            }
            wait = (wait * 2).min(LAST_RETRY);
        }
    });
}

/// Errors that retrying won't fix: a refused token, a shared host with
/// another key, or one that removed this member (protocol §12.8).
fn refused_for_good(e: &anyhow::Error) -> bool {
    matches!(
        e.downcast_ref(),
        Some(LinkError::Refused | LinkError::HostKeyChanged | LinkError::Removed)
    )
}

/// What to tell the person, naming the host's owner where there's one.
fn refusal(hub: &Weak<HubInner>, link: &Link, e: &anyhow::Error) -> String {
    let owner = hub
        .upgrade()
        .and_then(|_| link.owner_name())
        .unwrap_or_else(|| "its owner".to_owned());
    match e.downcast_ref() {
        Some(LinkError::HostKeyChanged) => {
            format!("This isn't the computer you joined. Ask {owner} for a new invite.")
        }
        Some(LinkError::Removed) => format!("{owner} removed you."),
        _ => e.to_string(),
    }
}

fn set_state(hub: &Weak<HubInner>, link: &Link, state: RunnerState, error: Option<String>) {
    if link.set_state(state, error)
        && let Some(hub) = hub.upgrade()
    {
        hub.announce(link);
        if state != RunnerState::Connected {
            hub.forget_presence(link);
        }
    }
}

/// How a connection that didn't fail ended.
enum Followed {
    /// The stream ended.
    Ended,
    /// `retry` woke it while connected: connect again at once, from the
    /// start when this device was let in to another project of a shared host.
    Again,
}

/// One connection: resume the stream at the cursor and apply it until it ends.
async fn follow(hub: &Weak<HubInner>, link: &Arc<Link>, wait: &mut Duration) -> Result<Followed> {
    if link.start_over.swap(false, Ordering::SeqCst) {
        let Some(hub) = hub.upgrade() else {
            return Ok(Followed::Ended);
        };
        hub.start_over(link);
    }
    let hello = link.transport.hello().await?;
    if hello.protocol != PROTOCOL {
        bail!(
            "The runner speaks protocol {}, this Muon {PROTOCOL}",
            hello.protocol
        );
    }
    if link.cursor() > hello.stream_end {
        // The runner's data was reset: what we mirror is gone there.
        link.cursor.store(0, Ordering::SeqCst);
    }
    let mut stream = link.transport.subscribe(link.cursor()).await?;
    let threads = link.transport.call(Command::ListThreads).await?;
    let threads: Vec<HostedThread> = serde_json::from_value(threads)?;
    {
        let Some(hub) = hub.upgrade() else {
            return Ok(Followed::Ended);
        };
        if let Some(shared) = &link.shared {
            link.welcome(&hello.identity);
            *link.about.lock().expect("about lock") = shared.transport.about();
        }
        set_state(&Arc::downgrade(&hub), link, RunnerState::Connected, None);
        super::avatars::send_picture_if_changed(&hub, link);
        *wait = FIRST_RETRY;
        reconcile(&hub, link, &threads);
        // A shared host's code stays there (git fetch is for later).
        let mirrored: Vec<AgentId> = match link.is_shared() {
            true => Vec::new(),
            false => link
                .threads
                .lock()
                .expect("threads lock")
                .iter()
                .cloned()
                .collect(),
        };
        for thread in mirrored {
            pull_soon(&hub, link, thread);
        }
    }
    loop {
        let frame = tokio::select! {
            frame = stream.next() => frame,
            () = link.retry.notified() => return Ok(Followed::Again),
        };
        let Some(frame) = frame else {
            return Ok(Followed::Ended);
        };
        let frame = frame?;
        let Some(hub) = hub.upgrade() else {
            return Ok(Followed::Ended);
        };
        hub.apply(link, frame);
    }
}

/// Drop mirrored threads the runner no longer has (deleted while we were away).
fn reconcile(hub: &Arc<HubInner>, link: &Arc<Link>, threads: &[HostedThread]) {
    let alive: HashSet<&str> = threads.iter().map(|t| t.id.as_str()).collect();
    let gone: Vec<AgentId> = link
        .threads
        .lock()
        .expect("threads lock")
        .iter()
        .filter(|t| !alive.contains(t.as_str()))
        .cloned()
        .collect();
    for thread in gone {
        if let Some(mirror) = &link.mirror {
            mirror.forget(&thread, link.cursor());
        }
        link.threads.lock().expect("threads lock").remove(&thread);
        hub.drop_thread(&thread);
    }
}

/// Bring a thread's code home soon; one pull at a time per thread, with one
/// more after it if something changed meanwhile.
pub(super) fn pull_soon(hub: &Arc<HubInner>, link: &Arc<Link>, thread: AgentId) {
    {
        let mut pulling = link.pulling.lock().expect("pulling lock");
        if let Some(again) = pulling.get_mut(&thread) {
            *again = true;
            return;
        }
        pulling.insert(thread.clone(), false);
    }
    let (hub, link) = (Arc::downgrade(hub), link.clone());
    tokio::spawn(async move {
        loop {
            let Some(strong) = hub.upgrade() else { return };
            pull(&strong, &link, &thread).await;
            drop(strong);
            let mut pulling = link.pulling.lock().expect("pulling lock");
            if pulling.get(&thread) == Some(&true) {
                pulling.insert(thread.clone(), false);
                continue;
            }
            pulling.remove(&thread);
            return;
        }
    });
}

async fn pull(hub: &Arc<HubInner>, link: &Link, thread: &AgentId) {
    let Some(info) = hub.emitter.info_of(thread) else {
        return;
    };
    let Ok(project) = hub.project(&info.project_id) else {
        return;
    };
    let repo = PathBuf::from(&project.path);
    if info.branch.is_none() || !crate::git::is_repo(&repo).await {
        return;
    }
    let pulled = git_sync::pull_thread(
        link.transport.as_ref(),
        &repo,
        thread,
        info.branch.as_deref(),
    )
    .await;
    match pulled {
        Ok(Pulled::Diverged) => {
            let message = format!(
                "The branch here has changes of its own, so the runner's work is at refs/muon/{thread}/remote"
            );
            // Said only here: the runner doesn't know, so it isn't mirrored.
            let envelope = Envelope {
                seq: 0,
                agent_id: thread.clone(),
                at: now_ms(),
                by: None,
                loop_owner: None,
                event: AgentEvent::Notice { message },
            };
            hub.emitter.relay(thread, envelope);
        }
        Ok(_) => {}
        Err(e) => tracing::warn!("couldn't bring {thread}'s code from {}: {e:#}", link.name),
    }
}
