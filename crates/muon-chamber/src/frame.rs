//! Framing inside the Noise session (docs/multiplayer/protocol.md §3.4):
//! each plaintext starts with a byte that says whether it's part of a JSON
//! message or a chunk of a blob, and the [`Assembler`] puts them back
//! together, enforcing the size limits.

use std::collections::HashMap;

use aws_lc_rs::digest::{Context, SHA256};
use bytes::Bytes;
use serde::{Deserialize, Serialize};

use super::BlobPurpose;

/// The largest Noise message, and the largest plaintext inside one.
pub const MAX_NOISE: usize = 65_535;
pub const MAX_PLAINTEXT: usize = MAX_NOISE - 16;
/// The largest JSON message.
pub const MAX_JSON: usize = 16 << 20;
/// Blobs being received at once, per session.
const MAX_PENDING_BLOBS: usize = 16;

const JSON_FINAL: u8 = 0x01;
const JSON_MORE: u8 = 0x02;
const BLOB: u8 = 0x10;
const BLOB_LAST: u8 = 0x11;

/// The largest blob of each kind: attachments and assets 64 MiB, git
/// bundles 1 GiB, pictures 256 KiB. A turn's context is held to the
/// attachment limit.
pub fn blob_limit(purpose: BlobPurpose) -> u64 {
    match purpose {
        BlobPurpose::Bundle => 1 << 30,
        BlobPurpose::Attachment | BlobPurpose::Asset | BlobPurpose::Context => 64 << 20,
        BlobPurpose::Avatar => super::picture::MAX_BYTES as u64,
    }
}

/// A blob's announcement, sent as JSON before its chunks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobStart {
    pub blob: u32,
    pub size: u64,
    /// SHA-256 of the whole blob, hex.
    pub sha256: String,
    pub purpose: BlobPurpose,
}

impl BlobStart {
    pub fn of(blob: u32, purpose: BlobPurpose, bytes: &[u8]) -> Self {
        Self {
            blob,
            size: bytes.len() as u64,
            sha256: hex(aws_lc_rs::digest::digest(&SHA256, bytes).as_ref()),
            purpose,
        }
    }
}

/// The plaintexts that carry one JSON message.
pub fn json_parts(json: &[u8]) -> Vec<Vec<u8>> {
    let room = MAX_PLAINTEXT - 1;
    let count = json.len().div_ceil(room).max(1);
    (0..count)
        .map(|i| {
            let part = &json[(i * room).min(json.len())..((i + 1) * room).min(json.len())];
            let kind = if i + 1 == count {
                JSON_FINAL
            } else {
                JSON_MORE
            };
            let mut plaintext = Vec::with_capacity(part.len() + 1);
            plaintext.push(kind);
            plaintext.extend_from_slice(part);
            plaintext
        })
        .collect()
}

/// The plaintexts that carry blob `id`; an empty blob is one empty last chunk.
pub fn blob_chunks(id: u32, bytes: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let room = MAX_PLAINTEXT - 5;
    let count = bytes.len().div_ceil(room).max(1);
    (0..count).map(move |i| {
        let chunk = &bytes[(i * room).min(bytes.len())..((i + 1) * room).min(bytes.len())];
        let kind = if i + 1 == count { BLOB_LAST } else { BLOB };
        let mut plaintext = Vec::with_capacity(chunk.len() + 5);
        plaintext.push(kind);
        plaintext.extend_from_slice(&id.to_be_bytes());
        plaintext.extend_from_slice(chunk);
        plaintext
    })
}

/// What a plaintext completed.
#[derive(Debug, Clone, PartialEq)]
pub enum Assembled {
    Json(Vec<u8>),
    Blob {
        id: u32,
        purpose: BlobPurpose,
        bytes: Bytes,
    },
}

/// Why a session must end: over a limit (close 1009), or not Chamber (1002).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    #[error("{0}")]
    TooLarge(String),
    #[error("{0}")]
    Invalid(String),
}

struct Pending {
    start: BlobStart,
    bytes: Vec<u8>,
    hash: Context,
}

/// Joins JSON parts and blob chunks back into messages and blobs.
#[derive(Default)]
pub struct Assembler {
    json: Vec<u8>,
    blobs: HashMap<u32, Pending>,
}

impl Assembler {
    /// Expect blob `start.blob`'s chunks.
    pub fn announce(&mut self, start: BlobStart) -> Result<(), FrameError> {
        if start.size > blob_limit(start.purpose) {
            return Err(FrameError::TooLarge(format!(
                "A blob of {} bytes is over the limit",
                start.size
            )));
        }
        if self.blobs.len() >= MAX_PENDING_BLOBS || self.blobs.contains_key(&start.blob) {
            return Err(FrameError::Invalid(
                "Too many blobs at once, or one announced twice".into(),
            ));
        }
        let pending = Pending {
            bytes: Vec::with_capacity(start.size.min(MAX_JSON as u64) as usize),
            hash: Context::new(&SHA256),
            start,
        };
        self.blobs.insert(pending.start.blob, pending);
        Ok(())
    }

    /// Take one plaintext; answers what it completed, if anything.
    pub fn push(&mut self, plaintext: &[u8]) -> Result<Option<Assembled>, FrameError> {
        let Some((&kind, rest)) = plaintext.split_first() else {
            return Err(FrameError::Invalid("An empty frame".into()));
        };
        match kind {
            JSON_FINAL | JSON_MORE => {
                if self.json.len() + rest.len() > MAX_JSON {
                    return Err(FrameError::TooLarge("A message over 16 MiB".into()));
                }
                self.json.extend_from_slice(rest);
                Ok((kind == JSON_FINAL)
                    .then(|| std::mem::take(&mut self.json))
                    .map(Assembled::Json))
            }
            BLOB | BLOB_LAST => {
                let Some((id, chunk)) = rest.split_first_chunk::<4>() else {
                    return Err(FrameError::Invalid("A blob chunk without its id".into()));
                };
                let id = u32::from_be_bytes(*id);
                let pending = self.blobs.get_mut(&id).ok_or_else(|| {
                    FrameError::Invalid(format!("A chunk of blob {id}, which wasn't announced"))
                })?;
                if (pending.bytes.len() + chunk.len()) as u64 > pending.start.size {
                    return Err(FrameError::Invalid(format!(
                        "Blob {id} is longer than announced"
                    )));
                }
                pending.bytes.extend_from_slice(chunk);
                pending.hash.update(chunk);
                if kind == BLOB {
                    return Ok(None);
                }
                let pending = self.blobs.remove(&id).expect("found above");
                let digest = hex(pending.hash.finish().as_ref());
                if pending.bytes.len() as u64 != pending.start.size
                    || digest != pending.start.sha256.to_ascii_lowercase()
                {
                    return Err(FrameError::Invalid(format!(
                        "Blob {id} doesn't match its size or hash"
                    )));
                }
                Ok(Some(Assembled::Blob {
                    id,
                    purpose: pending.start.purpose,
                    bytes: Bytes::from(pending.bytes),
                }))
            }
            other => Err(FrameError::Invalid(format!(
                "Unknown frame kind {other:#04x}"
            ))),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_split_across_parts_reassembles_interleaved_with_blobs() {
        let json: Vec<u8> = serde_json::to_vec(&"x".repeat(200_000)).unwrap();
        let parts = json_parts(&json);
        assert_eq!(parts.len(), 4);
        assert!(parts.iter().all(|p| p.len() <= MAX_PLAINTEXT));

        let blob: Vec<u8> = (0..150_000u32).map(|i| i as u8).collect();
        let mut assembler = Assembler::default();
        assembler
            .announce(BlobStart::of(7, BlobPurpose::Attachment, &blob))
            .unwrap();
        let mut chunks = blob_chunks(7, &blob);
        let mut done = Vec::new();
        for part in &parts {
            if let Some(chunk) = chunks.next() {
                done.extend(assembler.push(&chunk).unwrap());
            }
            done.extend(assembler.push(part).unwrap());
        }
        for chunk in chunks {
            done.extend(assembler.push(&chunk).unwrap());
        }
        // The blob's last chunk went before the JSON's last part.
        assert_eq!(
            done,
            vec![
                Assembled::Blob {
                    id: 7,
                    purpose: BlobPurpose::Attachment,
                    bytes: Bytes::from(blob),
                },
                Assembled::Json(json),
            ]
        );
    }

    #[test]
    fn empty_messages_and_blobs_still_frame() {
        let mut assembler = Assembler::default();
        assert_eq!(
            assembler.push(&json_parts(b"")[0]).unwrap(),
            Some(Assembled::Json(Vec::new()))
        );
        assembler
            .announce(BlobStart::of(1, BlobPurpose::Asset, b""))
            .unwrap();
        let chunks: Vec<_> = blob_chunks(1, b"").collect();
        assert_eq!(chunks.len(), 1);
        assert!(matches!(
            assembler.push(&chunks[0]).unwrap(),
            Some(Assembled::Blob { .. })
        ));
    }

    #[test]
    fn limits_and_mismatches_end_the_session() {
        let mut assembler = Assembler::default();
        let huge = BlobStart {
            blob: 1,
            size: (64 << 20) + 1,
            sha256: String::new(),
            purpose: BlobPurpose::Attachment,
        };
        assert!(matches!(
            assembler.announce(huge),
            Err(FrameError::TooLarge(_))
        ));
        let bundle = BlobStart {
            blob: 2,
            size: 64 << 20,
            sha256: String::new(),
            purpose: BlobPurpose::Bundle,
        };
        assembler.announce(bundle).unwrap();

        let part = vec![JSON_MORE; MAX_PLAINTEXT];
        let mut refused = None;
        for _ in 0..(MAX_JSON / MAX_PLAINTEXT + 2) {
            if let Err(e) = assembler.push(&part) {
                refused = Some(e);
                break;
            }
        }
        assert!(matches!(refused, Some(FrameError::TooLarge(_))));

        let mut assembler = Assembler::default();
        let unannounced: Vec<_> = blob_chunks(9, b"data").collect();
        assert!(assembler.push(&unannounced[0]).is_err());
        assembler
            .announce(BlobStart::of(9, BlobPurpose::Asset, b"date"))
            .unwrap();
        assert!(assembler.push(&unannounced[0]).is_err(), "wrong hash");
        assert!(assembler.push(&[0x7f]).is_err());
    }
}
