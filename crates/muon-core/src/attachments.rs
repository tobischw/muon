//! Files the user attaches to a message.
//!
//! Every file is saved with the thread's artifacts, so the agent can copy, edit
//! or run it with its tools, and is shown to the model as Messages API content
//! blocks: images as `image` blocks, PDFs as `document` blocks, text inline in a
//! fenced block, anything else as a note with the path it was saved at.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::assets::MAX_MODEL_IMAGE_BYTES;
use crate::image_fit;
use crate::protocol::{ARTIFACT_PREFIX, Attachment, AttachmentKind, AttachmentUpload};

/// Where attachments go inside the thread's artifacts.
const FOLDER: &str = "attachments";
/// The UI enforces the same limits; these guard the engine on their own.
const MAX_FILES: usize = 20;
const MAX_TOTAL_BYTES: usize = 30 * 1024 * 1024;
/// Larger text files are left for the agent to read with its tools.
const MAX_INLINE_TEXT_BYTES: usize = 200 * 1024;
/// Larger PDFs aren't sent inline: the whole history, PDFs included, is re-sent
/// with every request, and some platforms cap a request at 32 MB.
const MAX_INLINE_PDF_BYTES: usize = 20 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 120;

/// Saved files, and the content blocks that show them to the model.
#[derive(Debug, Default)]
pub(crate) struct Attached {
    pub attachments: Vec<Attachment>,
    pub blocks: Vec<Value>,
}

/// Save `uploads` into `artifacts/attachments/` and describe them for the model.
pub(crate) fn attach(artifacts: &Path, uploads: &[AttachmentUpload]) -> Result<Attached> {
    if uploads.is_empty() {
        return Ok(Attached::default());
    }
    if uploads.len() > MAX_FILES {
        bail!("Attach at most {MAX_FILES} files at a time");
    }
    let files = uploads.iter().map(decode).collect::<Result<Vec<_>>>()?;
    if files.iter().map(|f| f.bytes.len()).sum::<usize>() > MAX_TOTAL_BYTES {
        bail!(
            "Attachments are limited to {} MB in total",
            MAX_TOTAL_BYTES >> 20
        );
    }
    let dir = artifacts.join(FOLDER);
    fs::create_dir_all(&dir).context("Couldn't create the attachments folder")?;

    let mut attached = Attached::default();
    for file in files {
        let saved_name = save(&dir, &sanitize(&file.name), &file.bytes)?;
        let path = format!("{ARTIFACT_PREFIX}{FOLDER}/{saved_name}");
        let (kind, blocks) = describe(&file, &path);
        attached.blocks.extend(blocks);
        attached.attachments.push(Attachment {
            name: file.name,
            path,
            kind,
            bytes: file.bytes.len() as u64,
        });
    }
    Ok(attached)
}

struct Decoded {
    name: String,
    bytes: Vec<u8>,
    model_image: Option<Vec<u8>>,
}

fn decode(upload: &AttachmentUpload) -> Result<Decoded> {
    let base64 = |data: &str| {
        STANDARD
            .decode(data)
            .with_context(|| format!("{} couldn't be read", upload.name))
    };
    Ok(Decoded {
        name: upload.name.clone(),
        bytes: base64(&upload.data)?,
        model_image: upload.model_image.as_deref().map(base64).transpose()?,
    })
}

/// How the model sees one file, and what kind it is.
fn describe(file: &Decoded, path: &str) -> (AttachmentKind, Vec<Value>) {
    let shell_path = path.replacen(ARTIFACT_PREFIX, "$MUON_ARTIFACTS/", 1);
    let saved = format!(
        "`{}`, saved as `{path}` (`{shell_path}` in shell)",
        file.name
    );

    let image = file.model_image.as_deref().and_then(|image| {
        let media_type = image_media_type(image)?;
        // The app fits images before sending them; this guards other callers.
        let image = image_fit::fit(image).unwrap_or_else(|| image.to_vec());
        (image.len() as u64 <= MAX_MODEL_IMAGE_BYTES).then_some((media_type, image))
    });
    if let Some((media_type, image)) = image {
        let block = json!({
            "type": "image",
            "source": { "type": "base64", "media_type": media_type, "data": STANDARD.encode(&image) },
        });
        return (
            AttachmentKind::Image,
            vec![text(format!("Attached image {saved}:")), block],
        );
    }
    if image_media_type(&file.bytes).is_some() {
        let note = format!("Attached image {saved}. It's too large to show here.");
        return (AttachmentKind::Image, vec![text(note)]);
    }

    if file.bytes.starts_with(b"%PDF-") {
        if file.bytes.len() > MAX_INLINE_PDF_BYTES {
            let note = format!(
                "Attached PDF {saved}. It's too large to include here; read it with your tools if needed."
            );
            return (AttachmentKind::Pdf, vec![text(note)]);
        }
        let block = json!({
            "type": "document",
            "source": { "type": "base64", "media_type": "application/pdf", "data": STANDARD.encode(&file.bytes) },
            "title": file.name,
        });
        return (
            AttachmentKind::Pdf,
            vec![text(format!("Attached PDF {saved}:")), block],
        );
    }

    if let Some(content) = as_text(&file.bytes) {
        if content.len() > MAX_INLINE_TEXT_BYTES {
            let note = format!(
                "Attached file {saved} ({}). It's too large to include here; read it with your tools.",
                human_size(file.bytes.len())
            );
            return (AttachmentKind::Text, vec![text(note)]);
        }
        let fence = fence_for(content);
        let language = Path::new(&file.name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let content = content.strip_suffix('\n').unwrap_or(content);
        let body = format!("Attached file {saved}:\n\n{fence}{language}\n{content}\n{fence}");
        return (AttachmentKind::Text, vec![text(body)]);
    }

    let note = format!(
        "Attached file {saved} ({}). It isn't shown here; inspect it with your tools if needed.",
        human_size(file.bytes.len())
    );
    (AttachmentKind::File, vec![text(note)])
}

fn text(text: String) -> Value {
    json!({ "type": "text", "text": text })
}

/// The formats the model reads, by their magic bytes (names and declared types can lie).
pub(crate) fn image_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// UTF-8 without NUL bytes: text, not a binary that happens to decode.
fn as_text(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
}

/// A code fence longer than any run of backticks in `content`, so it can't end early.
fn fence_for(content: &str) -> String {
    let longest = content.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat((longest + 1).max(3))
}

fn human_size(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b} bytes"),
        b if b < 1024 * 1024 => format!("{:.0} KB", b as f64 / 1024.0),
        b => format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)),
    }
}

/// A plain file name the model can type back exactly: no folders, no hidden
/// files, only ASCII letters, digits, `.`, `_` and `-`. Anything else, spaces
/// included, becomes `-`. macOS screenshot names hold an invisible narrow
/// no-break space before "AM", which a model retypes as a plain space, so a
/// name kept as-is was one agents couldn't find.
pub(crate) fn sanitize(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut cleaned = String::new();
    for c in base.chars().take(MAX_NAME_CHARS) {
        let c = if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            c
        } else {
            '-'
        };
        // One dash for a run of replaced characters, as in "a - b" or "a  b".
        if !(c == '-' && cleaned.ends_with('-')) {
            cleaned.push(c);
        }
    }
    let cleaned = cleaned.trim_end_matches('-');
    match cleaned.rsplit_once('.') {
        // Nothing typeable before the extension: keep the extension.
        Some((stem, ext)) if !stem.is_empty() && stem.chars().all(|c| c == '-') => {
            format!("file.{ext}")
        }
        _ => match cleaned.trim_start_matches(['-', '.']) {
            "" => "file".to_owned(),
            name => name.to_owned(),
        },
    }
}

/// Write `bytes` as `dir/name`, or `name-2`, `name-3`… if taken. Returns the name used.
pub(crate) fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<String> {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    for n in 1.. {
        let candidate = if n == 1 {
            name.to_owned()
        } else {
            format!("{stem}-{n}{extension}")
        };
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(&candidate))
        {
            Ok(mut file) => {
                file.write_all(bytes)
                    .with_context(|| format!("Couldn't save {candidate}"))?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("Couldn't save {candidate}")),
        }
    }
    unreachable!("some name is always free")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC";

    fn upload(name: &str, bytes: &[u8]) -> AttachmentUpload {
        AttachmentUpload {
            name: name.into(),
            data: STANDARD.encode(bytes),
            model_image: None,
        }
    }

    #[test]
    fn images_pdfs_text_and_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let image = AttachmentUpload {
            name: "logo.png".into(),
            data: PIXEL_PNG.into(),
            model_image: Some(PIXEL_PNG.into()),
        };
        let uploads = [
            image,
            upload("spec.pdf", b"%PDF-1.7\n..."),
            upload("main.rs", b"fn main() {}\n"),
            upload("data.bin", &[0, 1, 2, 3]),
        ];
        let attached = attach(dir.path(), &uploads).unwrap();

        let kinds: Vec<_> = attached.attachments.iter().map(|a| a.kind).collect();
        use AttachmentKind::*;
        assert_eq!(kinds, [Image, Pdf, Text, File]);
        assert_eq!(
            attached.attachments[0].path,
            "artifact:attachments/logo.png"
        );
        assert!(dir.path().join("attachments/data.bin").exists());

        let types: Vec<_> = attached
            .blocks
            .iter()
            .map(|b| b["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, ["text", "image", "text", "document", "text", "text"]);
        assert_eq!(attached.blocks[1]["source"]["media_type"], "image/png");
        assert_eq!(
            attached.blocks[3]["source"]["media_type"],
            "application/pdf"
        );
        let code = attached.blocks[4]["text"].as_str().unwrap();
        assert!(code.ends_with("```rs\nfn main() {}\n```"), "{code}");
        let note = attached.blocks[5]["text"].as_str().unwrap();
        assert!(
            note.contains("$MUON_ARTIFACTS/attachments/data.bin"),
            "{note}"
        );
    }

    #[test]
    fn an_image_without_a_model_copy_is_only_described() {
        let dir = tempfile::tempdir().unwrap();
        let mut image = upload("shot.png", b"");
        image.data = PIXEL_PNG.into();
        let attached = attach(dir.path(), &[image]).unwrap();
        assert_eq!(attached.attachments[0].kind, AttachmentKind::Image);
        assert_eq!(attached.blocks.len(), 1);
        assert!(
            attached.blocks[0]["text"]
                .as_str()
                .unwrap()
                .contains("too large")
        );
    }

    #[test]
    fn names_are_cleaned_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let uploads = [
            upload("../../etc/notes.txt", b"a"),
            upload("notes.txt", b"b"),
            upload(".env", b"c"),
        ];
        let attached = attach(dir.path(), &uploads).unwrap();
        let paths: Vec<_> = attached
            .attachments
            .iter()
            .map(|a| a.path.as_str())
            .collect();
        assert_eq!(
            paths,
            [
                "artifact:attachments/notes.txt",
                "artifact:attachments/notes-2.txt",
                "artifact:attachments/env",
            ]
        );
        assert_eq!(attached.attachments[1].name, "notes.txt");
    }

    #[test]
    fn names_are_ones_a_model_can_type_back() {
        // macOS puts a narrow no-break space (U+202F) before "AM".
        assert_eq!(
            sanitize("Screenshot 2026-12-06 at 10.21.33\u{202f}AM.png"),
            "Screenshot-2026-12-06-at-10.21.33-AM.png"
        );
        assert_eq!(
            sanitize("my notes (final) & $HOME.md"),
            "my-notes-final-HOME.md"
        );
        assert_eq!(sanitize("café menu.pdf"), "caf-menu.pdf");
        assert_eq!(sanitize("日本語.png"), "file.png");
        assert_eq!(sanitize("???"), "file");
    }

    #[test]
    fn fences_outlast_backticks_in_the_file() {
        assert_eq!(fence_for("plain"), "```");
        assert_eq!(fence_for("a ```` b"), "`````");
    }

    #[test]
    fn limits_are_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let many: Vec<_> = (0..=MAX_FILES)
            .map(|i| upload(&format!("{i}.txt"), b"x"))
            .collect();
        assert!(attach(dir.path(), &many).is_err());
        let bad = AttachmentUpload {
            name: "x".into(),
            data: "not base64!".into(),
            model_image: None,
        };
        assert!(attach(dir.path(), &[bad]).is_err());
    }
}
