//! One server of one project over time: started on first use, restarted with
//! backoff when it crashes, given up on after too many crashes, stopped when
//! idle, and retired when it's removed or its definition changes.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rmcp::ServiceError;
use rmcp::model::{CallToolResult, JsonObject, Tool};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::client::{Connection, Failure};
use super::{ServerEvent, ServerSpec, ServerState};

/// More crashes than this within [`CRASH_WINDOW`] and the server is failed.
const MAX_RESTARTS: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(60);
/// The wait before the first restart; it doubles with each recent crash.
const FIRST_BACKOFF: Duration = Duration::from_millis(250);

pub struct Server {
    pub spec: ServerSpec,
    project: PathBuf,
    events: mpsc::UnboundedSender<ServerEvent>,
    /// Held while starting, so concurrent calls wait for one start.
    starting: tokio::sync::Mutex<()>,
    life: Mutex<Life>,
}

struct Life {
    connection: Option<Arc<Connection>>,
    /// Why it was given up on, and when.
    failure: Option<(Failure, Instant)>,
    crashes: VecDeque<Instant>,
    last_used: Instant,
    /// Removed from the project, or its definition changed: it never starts again.
    retired: bool,
}

impl Server {
    pub fn new(
        project: &Path,
        spec: ServerSpec,
        events: mpsc::UnboundedSender<ServerEvent>,
    ) -> Arc<Self> {
        Arc::new(Self {
            spec,
            project: project.to_path_buf(),
            events,
            starting: tokio::sync::Mutex::new(()),
            life: Mutex::new(Life {
                connection: None,
                failure: None,
                crashes: VecDeque::new(),
                last_used: Instant::now(),
                retired: false,
            }),
        })
    }

    /// Its tools, starting it if needed. A server that can't start is
    /// reported and offers none.
    pub async fn tools(&self) -> Result<Vec<Tool>, String> {
        self.connection().await?.tools().await
    }

    pub async fn call(
        &self,
        tool: &str,
        arguments: Option<JsonObject>,
        cancel: &CancellationToken,
    ) -> Result<CallToolResult, String> {
        let timeout = self.spec.timeout;
        // Starting the server (and its restart backoff) can take a while; a stop cuts that short too.
        let call = async {
            let connection = self.connection().await?;
            match tokio::time::timeout(timeout, connection.call(tool, arguments)).await {
                Ok(Ok(result)) => Ok(result),
                Ok(Err(ServiceError::McpError(error))) => Err(error.message.to_string()),
                Ok(Err(ServiceError::TransportClosed)) => Err(format!(
                    "The {} MCP server stopped while running this call. It restarts on the next call.",
                    self.spec.name
                )),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err(format!("Timed out after {}s.", timeout.as_secs())),
            }
        };
        tokio::select! {
            result = call => result,
            _ = cancel.cancelled() => Err("Cancelled.".into()),
        }
    }

    pub fn state(&self) -> ServerState {
        let life = self.life.lock().expect("life lock");
        match (&life.connection, &life.failure) {
            (Some(connection), _) if !connection.is_closed() => ServerState::Running {
                tools: connection.tool_names(),
            },
            (_, Some((failure, _))) => ServerState::Failed {
                message: failure.message.clone(),
                stderr: failure.stderr.clone(),
            },
            _ => ServerState::Stopped,
        }
    }

    pub fn stop_if_idle(&self, after: Duration) {
        let mut life = self.life.lock().expect("life lock");
        if life.last_used.elapsed() < after {
            return;
        }
        let Some(connection) = life.connection.take() else {
            return;
        };
        drop(life);
        connection.kill();
        self.status_changed();
    }

    pub fn retire(&self) {
        let mut life = self.life.lock().expect("life lock");
        life.retired = true;
        if let Some(connection) = life.connection.take() {
            connection.kill();
        }
        drop(life);
        self.status_changed();
    }

    /// The live connection, starting or restarting the server as needed.
    async fn connection(&self) -> Result<Arc<Connection>, String> {
        let _starting = self.starting.lock().await;
        let backoff = {
            let mut life = self.life.lock().expect("life lock");
            life.last_used = Instant::now();
            if life.retired {
                return Err(format!(
                    "The {} MCP server was removed or changed. Start a new thread to use it.",
                    self.spec.name
                ));
            }
            // A server given up on gets another chance once the window has passed.
            if let Some((failure, at)) = &life.failure {
                if at.elapsed() < CRASH_WINDOW {
                    return Err(format!(
                        "The {} MCP server failed: {}",
                        self.spec.name, failure.message
                    ));
                }
                life.failure = None;
                life.crashes.clear();
            }
            match life.connection.take() {
                Some(connection) if !connection.is_closed() => {
                    life.connection = Some(connection.clone());
                    return Ok(connection);
                }
                Some(crashed) => self.record_crash(&mut life, &crashed)?,
                None => Duration::ZERO,
            }
        };
        tokio::time::sleep(backoff).await;
        let opened = Connection::open(&self.spec, &self.project).await;
        let mut life = self.life.lock().expect("life lock");
        let result = match opened {
            // Retired while starting: don't keep it.
            Ok(connection) if life.retired => {
                connection.kill();
                Err(format!("The {} MCP server was removed.", self.spec.name))
            }
            Ok(connection) => {
                let connection = Arc::new(connection);
                life.connection = Some(connection.clone());
                Ok(connection)
            }
            Err(failure) => {
                let message = failure.message.clone();
                self.problem(&message);
                life.failure = Some((failure, Instant::now()));
                Err(format!(
                    "The {} MCP server failed: {message}",
                    self.spec.name
                ))
            }
        };
        drop(life);
        self.status_changed();
        result
    }

    /// Count a crash. Returns how long to wait before restarting, or fails
    /// the server when it has crashed too often.
    fn record_crash(&self, life: &mut Life, crashed: &Connection) -> Result<Duration, String> {
        let now = Instant::now();
        life.crashes
            .retain(|at| now.duration_since(*at) < CRASH_WINDOW);
        life.crashes.push_back(now);
        let stderr = crashed.stderr();
        if life.crashes.len() > MAX_RESTARTS {
            let message = format!(
                "It stopped {} times within {}s, so it isn't restarted for now",
                life.crashes.len(),
                CRASH_WINDOW.as_secs()
            );
            self.problem(&message);
            life.failure = Some((
                Failure {
                    message: message.clone(),
                    stderr,
                },
                now,
            ));
            self.status_changed();
            return Err(format!(
                "The {} MCP server failed: {message}",
                self.spec.name
            ));
        }
        self.problem("It stopped unexpectedly and is being restarted");
        Ok(FIRST_BACKOFF * 2u32.pow(life.crashes.len() as u32 - 1))
    }

    fn problem(&self, message: &str) {
        let _ = self.events.send(ServerEvent::Problem {
            project: self.project.clone(),
            server: self.spec.name.clone(),
            origin: self.spec.origin.clone(),
            message: message.to_owned(),
        });
    }

    fn status_changed(&self) {
        let _ = self.events.send(ServerEvent::StatusChanged {
            project: self.project.clone(),
        });
    }
}
