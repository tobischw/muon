//! What Chamber checks of people's pictures (docs/multiplayer/protocol.md §2.2): their size on
//! the wire and their names. Making and accepting one is core's `avatar`.

/// The largest picture, after encoding.
pub const MAX_BYTES: usize = 256 * 1024;

/// Whether `text` is a picture's hash. Checked before one is used as a
/// file name or sent anywhere.
pub fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
