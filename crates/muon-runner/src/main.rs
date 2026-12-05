//! `muon-runner`: keeps Muon threads running on a machine that stays on,
//! and serves them to the desktop app (docs/remote-runners.md).
//!
//! ```text
//! muon-runner serve   [--data DIR] [--bind ADDR] [--extensions DIR]
//! muon-runner pair    --name NAME [--data DIR]
//! muon-runner clients [--data DIR]
//! muon-runner revoke  CLIENT_ID [--data DIR]
//! muon-runner set-key PROVIDER [--data DIR]   (reads the key from stdin)
//! ```

use std::io::Read;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use muon_core::Store;
use muon_core::runners::Host;
use muon_core::runners::auth::Clients;

/// Loopback only: reach it through an SSH tunnel or Tailscale.
const DEFAULT_BIND: &str = "127.0.0.1:7390";

const USAGE: &str = "usage:
  muon-runner serve   [--data DIR] [--bind ADDR] [--extensions DIR]
  muon-runner pair    --name NAME [--data DIR]
  muon-runner clients [--data DIR]
  muon-runner revoke  CLIENT_ID [--data DIR]
  muon-runner set-key PROVIDER [--data DIR]   (the key is read from stdin)";

/// The command line, parsed: a command, its one positional argument, and flags.
struct Args {
    command: String,
    positional: Option<String>,
    data: PathBuf,
    bind: String,
    extensions: Option<PathBuf>,
    name: Option<String>,
}

fn parse(mut raw: impl Iterator<Item = String>) -> Result<Args> {
    let command = raw.next().unwrap_or_default();
    let mut args = Args {
        command,
        positional: None,
        data: dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".muon-runner"),
        bind: DEFAULT_BIND.into(),
        extensions: None,
        name: None,
    };
    while let Some(arg) = raw.next() {
        let mut value = || raw.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--data" => args.data = PathBuf::from(value()?),
            "--bind" => args.bind = value()?,
            "--extensions" => args.extensions = Some(PathBuf::from(value()?)),
            "--name" => args.name = Some(value()?),
            other if other.starts_with("--") => bail!("unknown option {other}\n{USAGE}"),
            other if args.positional.is_none() => args.positional = Some(other.to_owned()),
            other => bail!("unexpected {other}\n{USAGE}"),
        }
    }
    Ok(args)
}

/// The extensions bundled with the app: `--extensions`, or an `extensions`
/// folder next to the binary.
fn bundled_extensions(args: &Args) -> PathBuf {
    args.extensions.clone().unwrap_or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("extensions")))
            .unwrap_or_else(|| PathBuf::from("extensions"))
    })
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let args = parse(std::env::args().skip(1))?;
    match args.command.as_str() {
        "serve" => serve(&args),
        "pair" => pair(&args),
        "clients" => clients(&args),
        "revoke" => revoke(&args),
        "set-key" => set_key(&args),
        _ => bail!("{USAGE}"),
    }
}

fn serve(args: &Args) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let host = Host::open(args.data.clone(), bundled_extensions(args))?;
        let listener = tokio::net::TcpListener::bind(&args.bind)
            .await
            .with_context(|| format!("cannot listen on {}", args.bind))?;
        if host.clients().list().iter().all(|c| c.revoked_at.is_some()) {
            tracing::warn!("no clients yet: run `muon-runner pair --name <device>` to add one");
        }
        tracing::info!("serving {} on http://{}", args.data.display(), args.bind);
        let served = tokio::select! {
            served = host.clone().serve(listener) => served,
            _ = tokio::signal::ctrl_c() => Ok(()),
        };
        host.engine().shutdown();
        served
    })
}

fn open_clients(args: &Args) -> Result<Clients> {
    std::fs::create_dir_all(&args.data)
        .with_context(|| format!("cannot create {}", args.data.display()))?;
    Clients::open(args.data.join("clients.json"))
}

fn pair(args: &Args) -> Result<()> {
    let name = args
        .name
        .as_deref()
        .context("pair needs --name, e.g. --name Laptop")?;
    let (client, token) = open_clients(args)?.pair(name)?;
    println!("Paired {} ({}).", client.name, client.id);
    println!("Add this runner in Muon with this token. It isn't shown again:");
    println!();
    println!("{token}");
    Ok(())
}

fn clients(args: &Args) -> Result<()> {
    for client in open_clients(args)?.list() {
        let state = if client.revoked_at.is_some() {
            "revoked"
        } else {
            "active"
        };
        println!("{}  {}  {state}", client.id, client.name);
    }
    Ok(())
}

fn revoke(args: &Args) -> Result<()> {
    let id = args
        .positional
        .as_deref()
        .context("revoke needs a client id")?;
    open_clients(args)?.revoke(id)?;
    println!("Revoked {id}. Its open streams close within 15 seconds.");
    Ok(())
}

/// The runner's own provider keys: the desktop never sends them.
fn set_key(args: &Args) -> Result<()> {
    let provider = args
        .positional
        .as_deref()
        .context("set-key needs a provider id, e.g. anthropic")?;
    let mut key = String::new();
    std::io::stdin().read_to_string(&mut key)?;
    let key = key.trim();
    if key.is_empty() {
        bail!("no key on stdin");
    }
    let store = Store::open(args.data.clone())?;
    store.update_config(|config| config.api_keys.insert(provider.to_owned(), key.to_owned()))?;
    println!(
        "Saved the {provider} key in {}.",
        args.data.join("config.json").display()
    );
    Ok(())
}
