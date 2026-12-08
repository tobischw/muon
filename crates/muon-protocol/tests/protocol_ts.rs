//! Generates `src/lib/protocol.generated.ts`, the TypeScript wire types, from
//! `protocol.rs` with ts-rs. `pnpm gen:protocol` runs this with
//! `MUON_WRITE_PROTOCOL=1`, then formats the file with Prettier.
//!
//! Without the variable the test checks the file instead: its header stamps a
//! hash of the unformatted declarations, so a stale file fails `cargo test`
//! without needing Node. CI also regenerates it and diffs, which catches hand
//! edits.
//!
//! Declarations come out in `protocol.rs` order, so the generated file reads
//! like its source. Every type `visit_roots` reaches is written; a wire type
//! that nothing reaches has to be added there, and the test says so.

use std::any::TypeId;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use muon_protocol::*;
use sha2::{Digest, Sha256};
use ts_rs::{Config, TS, TypeVisitor};

const REGENERATE: &str = "pnpm gen:protocol";

/// The types nothing else in `protocol.rs` refers to: event payloads, command
/// arguments and command results. Everything they use comes along.
fn visit_roots(v: &mut impl TypeVisitor) {
    v.visit::<Snapshot>();
    v.visit::<EngineEvent>();
    v.visit::<ArtifactFile>();
    v.visit::<AttachmentUpload>();
    v.visit::<AutoGroupResult>();
    v.visit::<ChangedFile>();
    v.visit::<CodeHookRegistration>();
    v.visit::<DiscoveredAgent>();
    v.visit::<EngineInfo>();
    v.visit::<ExtensionAgentCall>();
    v.visit::<ExtensionCommandOutput>();
    v.visit::<ExtensionDetail>();
    v.visit::<ExtensionList>();
    v.visit::<ExternalAgentSummary>();
    v.visit::<FetchRequest>();
    v.visit::<FetchResponse>();
    v.visit::<FileVersions>();
    v.visit::<GitBranches>();
    v.visit::<GitLog>();
    v.visit::<GitCommitFiles>();
    v.visit::<GitComparison>();
    v.visit::<CreateBranch>();
    v.visit::<CreateBranchOutcome>();
    v.visit::<HookEventInput>();
    v.visit::<HookOutput>();
    v.visit::<InstallPlan>();
    v.visit::<InstallRequest>();
    v.visit::<MarketplaceDetail>();
    v.visit::<MarketplaceQuery>();
    v.visit::<MarketplaceResults>();
    v.visit::<MarketplaceSource>();
    v.visit::<McpServerAdd>();
    v.visit::<McpServerStatus>();
    v.visit::<MergeOutcome>();
    v.visit::<ModelProfileSummary>();
    v.visit::<NewProject>();
    v.visit::<InvitePreview>();
    v.visit::<Profile>();
    v.visit::<JoinStatus>();
    v.visit::<Reachability>();
    v.visit::<TeamDirectory>();
    v.visit::<CreatedInvite>();
    v.visit::<MemberEntry>();
    v.visit::<Preferences>();
    v.visit::<ProcessLog>();
    v.visit::<ProjectContext>();
    v.visit::<ProjectMemory>();
    v.visit::<SkillList>();
    v.visit::<ProjectHookFileStatus>();
    v.visit::<RecurringRequest>();
    v.visit::<ScheduleEdit>();
    v.visit::<ScheduleRequest>();
    v.visit::<SearchHit>();
    v.visit::<SearchOptions>();
    v.visit::<Settings>();
    v.visit::<StorageOp>();
    v.visit::<UiContributions>();
}

#[test]
fn protocol_ts_matches_rust() {
    let source = std::fs::read_to_string(manifest_dir().join("src/protocol.rs")).unwrap();
    let order = declaration_order(&source);

    // u64 millis and counters stay far below 2^53, so `number` is exact.
    let cfg = Config::new().with_large_int("number");
    let mut collect = Collect {
        cfg: &cfg,
        seen: HashSet::new(),
        decls: BTreeMap::new(),
    };
    visit_roots(&mut collect);

    let unreached: Vec<&str> = order
        .keys()
        .filter(|name| !collect.decls.contains_key(*name))
        .map(String::as_str)
        .collect();
    assert!(
        unreached.is_empty(),
        "no root reaches {unreached:?}; add them to `visit_roots` in {}",
        file!()
    );

    // Types from outside protocol.rs (ts-rs's `JsonValue`) go first.
    let mut decls: Vec<(usize, String, String)> = collect
        .decls
        .into_iter()
        .map(|(name, text)| (order.get(&name).copied().unwrap_or(0), name, text))
        .collect();
    decls.sort();

    let body: String = decls
        .into_iter()
        .map(|(_, _, decl)| format!("\n{decl}\n"))
        .collect();
    let stamp = format!("{STAMP}{}", hash(&body));

    let path = manifest_dir().join("../../src/lib/protocol.generated.ts");
    if std::env::var("MUON_WRITE_PROTOCOL").is_ok_and(|v| v == "1") {
        let header = format!(
            "// Generated from crates/muon-protocol/src/protocol.rs by crates/muon-protocol/tests/protocol_ts.rs.\n\
             // Don't edit. Change the Rust types, then run `{REGENERATE}`.\n\
             {stamp}\n"
        );
        std::fs::write(&path, header + &body).unwrap();
        return;
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        on_disk.lines().any(|line| line == stamp),
        "{} is out of date with protocol.rs. Run `{REGENERATE}`.",
        path.display()
    );
}

/// The header line that records which declarations the file was formatted from.
const STAMP: &str = "// Source hash: ";

fn hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// Walks the type graph like ts-rs's own export, keeping each declaration.
struct Collect<'a> {
    cfg: &'a Config,
    seen: HashSet<TypeId>,
    decls: BTreeMap<String, String>,
}

impl TypeVisitor for Collect<'_> {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        // Primitives and containers have no declaration of their own.
        if T::output_path().is_none() || !self.seen.insert(TypeId::of::<T>()) {
            return;
        }
        let decl = format!(
            "{}export {}",
            T::docs().unwrap_or_default(),
            T::decl(self.cfg)
        );
        self.decls.insert(T::ident(self.cfg), decl);
        T::visit_dependencies(self);
    }
}

/// Each `pub struct` and `pub enum` in `protocol.rs`, with its position.
fn declaration_order(source: &str) -> BTreeMap<String, usize> {
    source
        .lines()
        .filter_map(|line| {
            let rest = line
                .strip_prefix("pub struct ")
                .or_else(|| line.strip_prefix("pub enum "))?;
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            Some(name)
        })
        .enumerate()
        .map(|(i, name)| (name, i + 1))
        .collect()
}

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
