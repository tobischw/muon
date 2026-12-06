//! `muon-relay`: a relay for Chamber hosts that can't accept connections
//! (docs/multiplayer/relay.md).

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use muon_relay::{Config, Relay, tls};

const USAGE: &str = "usage: muon-relay --public-url wss://relay.example.org [options]

  --public-url URL            the address hosts and clients reach this relay at
  --listen ADDR               default 0.0.0.0:443 with TLS, else 127.0.0.1:7392
  --tls-cert PEM --tls-key PEM
                              serve TLS (e.g. Let's Encrypt's fullchain.pem and privkey.pem);
                              without them, serve plain WebSocket behind a reverse proxy
  --trust-forwarded           take client addresses from X-Forwarded-For (behind a proxy)
  --connections-per-host N    default 32
  --mb-per-minute N           per host, both directions; default 256
  --idle SECONDS              close quiet connections after this long; default 90
  --pending-per-ip N          connections from one address waiting for their host; default 8";

struct Args {
    public_url: String,
    listen: Option<String>,
    cert: Option<PathBuf>,
    key: Option<PathBuf>,
    config: Config,
}

fn parse(mut raw: impl Iterator<Item = String>) -> Result<Args> {
    let mut public_url = None;
    let (mut listen, mut cert, mut key) = (None, None, None);
    let mut trust_forwarded = false;
    let mut limits = muon_relay::Limits::default();
    while let Some(arg) = raw.next() {
        let mut value = || raw.next().with_context(|| format!("{arg} needs a value"));
        let number = |text: String| -> Result<u64> {
            text.parse()
                .with_context(|| format!("{arg} takes a number, not {text:?}"))
        };
        match arg.as_str() {
            "--public-url" => public_url = Some(value()?),
            "--listen" => listen = Some(value()?),
            "--tls-cert" => cert = Some(PathBuf::from(value()?)),
            "--tls-key" => key = Some(PathBuf::from(value()?)),
            "--trust-forwarded" => trust_forwarded = true,
            "--connections-per-host" => limits.connections_per_host = number(value()?)? as usize,
            "--mb-per-minute" => limits.bytes_per_minute = number(value()?)? * 1024 * 1024,
            "--idle" => limits.idle = Duration::from_secs(number(value()?)?),
            "--pending-per-ip" => limits.pending_per_ip = number(value()?)? as usize,
            "-h" | "--help" => bail!("{USAGE}"),
            other => bail!("unknown option {other}\n\n{USAGE}"),
        }
    }
    let public_url = public_url.with_context(|| format!("--public-url is needed\n\n{USAGE}"))?;
    if cert.is_some() != key.is_some() {
        bail!("--tls-cert and --tls-key go together");
    }
    let mut config = Config::new(&public_url)?;
    config.limits = limits;
    config.trust_forwarded = trust_forwarded;
    Ok(Args {
        public_url,
        listen,
        cert,
        key,
        config,
    })
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let args = parse(std::env::args().skip(1))?;
    let tls = match (&args.cert, &args.key) {
        (Some(cert), Some(key)) => Some(tls::acceptor(cert, key)?),
        _ => None,
    };
    let listen = args.listen.clone().unwrap_or_else(|| {
        if tls.is_some() {
            "0.0.0.0:443"
        } else {
            "127.0.0.1:7392"
        }
        .to_owned()
    });
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(&listen)
            .await
            .with_context(|| format!("cannot listen on {listen}"))?;
        let local = listener.local_addr()?;
        if tls.is_none() && !local.ip().is_loopback() {
            tracing::warn!(
                "serving plain WebSocket on {local}; hosts and clients only accept wss://, so put TLS in front"
            );
        }
        tracing::info!(
            "relaying for {} on {local}{}",
            args.public_url,
            if tls.is_some() { " with TLS" } else { "" }
        );
        tokio::select! {
            served = Relay::new(args.config).serve(listener, tls) => served,
            _ = tokio::signal::ctrl_c() => Ok(()),
        }
    })
}
