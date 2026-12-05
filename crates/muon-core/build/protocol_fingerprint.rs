//! The protocol fingerprint: a short hash of the wire types' source. The engine's build script and
//! the UI's Vite plugin (`vite/protocol-fingerprint.ts`) compute it the same way from the same
//! files, so a UI built from newer wire types than the running engine can tell. Shared by
//! `build.rs` and the tests in `src/build_info.rs`; keep it in step with the TypeScript copy.

use std::fs;
use std::io;
use std::path::Path;

use sha2::{Digest, Sha256};

/// One source file: its path relative to `crates/muon-core/src` (with `/`) and its bytes.
pub type SourceFile = (String, Vec<u8>);

/// The first 12 hex characters of a SHA-256 over every file, sorted by path, each framed as
/// `<path>\n<byte length>\n<contents>` so no two file sets hash alike by concatenation.
pub fn fingerprint(files: &[SourceFile]) -> String {
    let mut sorted: Vec<&SourceFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    for (path, contents) in sorted {
        hasher.update(format!("{path}\n{}\n", contents.len()).as_bytes());
        hasher.update(contents);
    }
    let digest = hasher.finalize();
    digest.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// `protocol.rs`, plus every `.rs` file under `protocol/` if the module has been split.
pub fn protocol_files(src: &Path) -> io::Result<Vec<SourceFile>> {
    let mut files = vec![(
        "protocol.rs".to_string(),
        fs::read(src.join("protocol.rs"))?,
    )];
    let dir = src.join("protocol");
    if dir.is_dir() {
        collect_rs(&dir, "protocol", &mut files)?;
    }
    Ok(files)
}

fn collect_rs(dir: &Path, relative: &str, files: &mut Vec<SourceFile>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{relative}/{name}");
        if entry.file_type()?.is_dir() {
            collect_rs(&entry.path(), &path, files)?;
        } else if name.ends_with(".rs") {
            files.push((path, fs::read(entry.path())?));
        }
    }
    Ok(())
}
