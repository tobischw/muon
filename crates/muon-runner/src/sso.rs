//! `muon-runner sso`: company sign-in for the runner (docs/multiplayer/sso.md).
//!
//! - `sso test` checks the `multiplayer.sso` setting against the provider.
//! - `sso set-secret` keeps the app registration's client secret, read from
//!   standard input, in the runner's `config.json`; empty clears it.

use std::io::Read;

use anyhow::{Context, Result, bail};
use muon_core::Store;
use muon_core::chamber::host::SharedProjects;
use muon_core::chamber::sso::check::{self, Mark, Shared};
use muon_core::chamber::sso::config::SsoConfig;

use crate::Args;

pub fn run(args: &Args) -> Result<()> {
    match args.positional.as_deref() {
        Some("test") => test(args),
        Some("set-secret") => set_secret(args),
        _ => bail!("usage: muon-runner sso test | sso set-secret"),
    }
}

fn test(args: &Args) -> Result<()> {
    let settings = args.data.join("settings.json");
    let Some(config) = SsoConfig::configured(&args.data)? else {
        bail!(
            "No company sign-in is set up: add multiplayer.sso to {} (docs/multiplayer/sso.md)",
            settings.display()
        );
    };
    let shared = SharedProjects::open(args.data.join("shared.json"))?;
    let shared: Vec<Shared> = shared
        .ids()
        .into_iter()
        .filter_map(|id| {
            let project = shared.get(&id)?;
            Some(Shared {
                id,
                name: project.name,
            })
        })
        .collect();
    let has_secret = Store::open(args.data.clone())?
        .config()
        .sso
        .client_secret
        .is_some();
    let runtime = tokio::runtime::Runtime::new()?;
    let lines = runtime.block_on(check::check(&config, &shared, has_secret));
    for line in &lines {
        let mark = match line.mark {
            Mark::Fine => "ok  ",
            Mark::Look => "look",
            Mark::Broken => "FAIL",
        };
        println!("{mark}  {}", line.text);
    }
    if lines.iter().any(|l| l.mark == Mark::Broken) {
        bail!("company sign-in won't work until the lines marked FAIL are fixed");
    }
    Ok(())
}

fn set_secret(args: &Args) -> Result<()> {
    let mut secret = String::new();
    std::io::stdin()
        .read_to_string(&mut secret)
        .context("couldn't read the secret from stdin")?;
    let secret = secret.trim().to_owned();
    let store = Store::open(args.data.clone())?;
    let cleared = secret.is_empty();
    store.update_config(|config| {
        config.sso.client_secret = (!cleared).then_some(secret);
    })?;
    let config = args.data.join("config.json");
    match cleared {
        true => println!("Cleared the client secret in {}.", config.display()),
        false => println!("Saved the client secret in {}.", config.display()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str, data: &std::path::Path) -> Args {
        let words = line
            .split_whitespace()
            .map(str::to_owned)
            .chain(["--data".into(), data.display().to_string()]);
        crate::parse(words).unwrap()
    }

    #[test]
    fn test_without_a_setting_says_where_it_goes() {
        let dir = tempfile::tempdir().unwrap();
        let error = run(&args("sso test", dir.path())).unwrap_err().to_string();
        assert!(error.contains("multiplayer.sso"), "{error}");
        assert!(run(&args("sso", dir.path())).is_err());
    }

    #[test]
    fn a_bad_setting_says_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let settings =
            r#"{ "multiplayer.sso": { "issuer": "http://acme.okta.com", "clientId": "x" } }"#;
        std::fs::write(dir.path().join("settings.json"), settings).unwrap();
        let error = run(&args("sso test", dir.path())).unwrap_err().to_string();
        assert!(error.contains("https://"), "{error}");
    }
}
