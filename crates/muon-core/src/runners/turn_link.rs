//! A remote turn's way to its host (docs/multiplayer/plan.md WP5): the
//! [`TurnLink`] the engine's client loop (`Engine::claim_remote_turn`) runs
//! against, over the hub's session with a shared host.

use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use bytes::Bytes;
use serde_json::Value;

use super::shared::SharedTransport;
use super::wire::Command;
use crate::chamber::{ChamberError, ErrorCode};
use crate::engine::turns::{StreamDelta, TurnCommand, TurnLink};

/// The most a host may send as a turn's context or a command's answer. A
/// whole history fits easily; more is a host trying to fill memory.
const MAX_TURN_ANSWER: usize = 16 << 20;

/// How the turn is taken. The client loop always starts with `claimTurn`;
/// a takeover or a resume sends its own command in its place, which the
/// host answers the same way, with a lease and the context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Claim {
    /// An offer the host made to this device.
    Offer,
    /// Someone's paused or waiting turn, continued on this person's account.
    TakeOver,
    /// This person's own paused turn.
    Resume,
}

pub(super) struct HubTurnLink {
    pub transport: Arc<dyn SharedTransport>,
    pub claim: Claim,
}

impl HubTurnLink {
    fn as_claimed(&self, cmd: TurnCommand) -> TurnCommand {
        match (self.claim, cmd) {
            (Claim::TakeOver, TurnCommand::ClaimTurn { agent_id, turn }) => {
                TurnCommand::TakeOverTurn { agent_id, turn }
            }
            (Claim::Resume, TurnCommand::ClaimTurn { agent_id, .. }) => {
                TurnCommand::ResumeTurn { agent_id }
            }
            (_, cmd) => cmd,
        }
    }
}

#[async_trait]
impl TurnLink for HubTurnLink {
    async fn call(&self, cmd: TurnCommand) -> Result<Value> {
        let answer = self
            .transport
            .call(Command::Turn(self.as_claimed(cmd)))
            .await?;
        check_size(serde_json::to_vec(&answer)?.len())?;
        Ok(answer)
    }

    async fn blob(&self, id: u32) -> Result<Bytes> {
        let bytes = self.transport.blob(id).await?;
        check_size(bytes.len())?;
        Ok(bytes)
    }

    fn stream(&self, lease: &str, delta: StreamDelta) {
        self.transport.stream(lease, delta);
    }
}

fn check_size(len: usize) -> Result<()> {
    if len > MAX_TURN_ANSWER {
        return Err(ChamberError::new(
            ErrorCode::TooLarge,
            "The host sent more than a turn can hold.",
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_takeover_or_resume_claims_with_its_own_command() {
        let claim = || TurnCommand::ClaimTurn {
            agent_id: "t_1".into(),
            turn: 3,
        };
        let link = |claim| HubTurnLink {
            transport: Arc::new(super::super::shared::Unconnected),
            claim,
        };
        assert_eq!(link(Claim::Offer).as_claimed(claim()), claim());
        assert_eq!(
            link(Claim::TakeOver).as_claimed(claim()),
            TurnCommand::TakeOverTurn {
                agent_id: "t_1".into(),
                turn: 3
            }
        );
        assert_eq!(
            link(Claim::Resume).as_claimed(claim()),
            TurnCommand::ResumeTurn {
                agent_id: "t_1".into()
            }
        );
        // Everything else passes as it is.
        let end = TurnCommand::EndTurn {
            lease: "l".into(),
            stop: crate::engine::turns::TurnEnd::Done,
        };
        assert_eq!(link(Claim::TakeOver).as_claimed(end.clone()), end);
        assert!(check_size(MAX_TURN_ANSWER + 1).is_err());
    }
}
