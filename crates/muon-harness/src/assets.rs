//! Images agents produce or look at: screenshots, generated assets.

use std::path::Path;
use std::sync::LazyLock;
use std::time::SystemTime;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;

use crate::attachments::image_media_type;
use crate::image_fit;
use crate::tools::Roots;

/// Largest image previewed in the UI.
const MAX_PREVIEW_BYTES: u64 = 10 * 1024 * 1024;
/// Largest image sent to the model. The Messages API rejects images whose
/// base64 data exceeds 5 MB, and an image stays in the conversation, so it's
/// re-sent with every later request: 3.75 MB of file is 5 MB of base64.
pub const MAX_MODEL_IMAGE_BYTES: u64 = 5 * 1024 * 1024 / 4 * 3;
/// At most this many images are attached to one tool call.
const MAX_ATTACHED: usize = 6;

/// MIME type for images the UI can preview.
pub fn preview_mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "svg" => Some("image/svg+xml"),
        _ => model_mime(path),
    }
}

/// MIME type for images the model can see (SVG is text to the model): files
/// named as one, typed by their bytes. A wrong type would stay in the
/// append-only history and fail every later request.
pub fn model_mime(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") {
        return None;
    }
    let mut head = [0u8; 12];
    let read = std::fs::File::open(path)
        .and_then(|mut file| std::io::Read::read(&mut file, &mut head))
        .ok()?;
    image_media_type(&head[..read])
}

/// Base64 contents of an image for the model, if it is one (by its bytes),
/// fitted to the pixel size the model reads, and not too large then.
pub async fn read_for_model(path: &Path) -> Option<String> {
    // Past this, even decoding it to fit is too much.
    let size = tokio::fs::metadata(path).await.ok()?.len();
    if size > MAX_PREVIEW_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    image_media_type(&bytes)?;
    // Decoding and resizing a large image takes a while.
    let bytes = tokio::task::spawn_blocking(move || image_fit::fit(&bytes).unwrap_or(bytes))
        .await
        .ok()?;
    (bytes.len() as u64 <= MAX_MODEL_IMAGE_BYTES).then(|| STANDARD.encode(bytes))
}

pub async fn data_url(path: &Path) -> Option<String> {
    let mime = preview_mime(path)?;
    let base64 = read_base64(path, MAX_PREVIEW_BYTES).await?;
    Some(format!("data:{mime};base64,{base64}"))
}

async fn read_base64(path: &Path, max_bytes: u64) -> Option<String> {
    let size = tokio::fs::metadata(path).await.ok()?.len();
    if size > max_bytes {
        return None;
    }
    let bytes = tokio::fs::read(path).await.ok()?;
    Some(STANDARD.encode(bytes))
}

static IMAGE_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[\w~./@+-]*[\w-]\.(?:png|jpe?g|gif|webp|svg)\b").expect("valid regex")
});

/// Image files mentioned in `text` (a command and its output) that exist in
/// the worktree or artifacts and were written at or after `since`, as display paths.
pub fn produced_images(text: &str, roots: &Roots, since: SystemTime) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for candidate in IMAGE_PATH.find_iter(text) {
        let Ok(path) = roots.resolve(candidate.as_str()) else {
            continue;
        };
        let fresh = path
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|modified| modified >= since);
        let relative = roots.display(&path);
        if fresh && !found.contains(&relative) {
            found.push(relative);
        }
        if found.len() == MAX_ATTACHED {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn image_types_come_from_the_bytes_not_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let jpeg = dir.path().join("really-a-jpeg.png");
        std::fs::write(&jpeg, b"\xff\xd8\xff\xe0 rest of a jpeg").unwrap();
        assert_eq!(model_mime(&jpeg), Some("image/jpeg"));
        let text = dir.path().join("notes.png");
        std::fs::write(&text, b"not an image").unwrap();
        assert_eq!(model_mime(&text), None);
        assert_eq!(read_for_model(&text).await, None);
        assert!(read_for_model(&jpeg).await.is_some());
        assert_eq!(model_mime(&dir.path().join("missing.png")), None);
    }

    #[test]
    fn finds_fresh_images_mentioned_in_output() {
        let dir = tempfile::tempdir().unwrap();
        let before = SystemTime::now() - std::time::Duration::from_secs(1);
        std::fs::create_dir_all(dir.path().join("shots")).unwrap();
        std::fs::write(dir.path().join("shots/home.png"), b"x").unwrap();
        let roots = Roots {
            cwd: dir.path().to_path_buf(),
            artifacts: dir.path().join(".artifacts"),
        };
        std::fs::create_dir_all(&roots.artifacts).unwrap();
        std::fs::write(roots.artifacts.join("mock.png"), b"x").unwrap();
        let mock = roots.artifacts.join("mock.png");
        let text = format!(
            "saved shots/home.png and ./missing.jpg; logo.svg; also {}",
            mock.display()
        );
        assert_eq!(
            produced_images(&text, &roots, before),
            vec!["shots/home.png", "artifact:mock.png"]
        );
        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        assert!(produced_images(&text, &roots, later).is_empty());
    }
}
