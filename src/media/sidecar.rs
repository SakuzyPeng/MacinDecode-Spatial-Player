//! Local artwork and lyrics beside a media file.
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub const MAX_COVER_BYTES: usize = 24 * 1024 * 1024;

/// Both the library and the lyrics view use the first decodable image in this order.
#[rustfmt::skip]
pub const COVER_NAMES: &[&str] = &[
    "cover.jpg", "cover.png", "cover.jpeg",
    "folder.jpg", "folder.png", "folder.jpeg",
    "front.jpg", "front.png", "front.jpeg",
    "Cover.jpg", "Cover.png", "Cover.jpeg",
    "Folder.jpg", "Folder.png", "Folder.jpeg",
    "Front.jpg", "Front.png", "Front.jpeg",
    "album.jpg", "album.png", "album.jpeg",
    "Album.jpg", "Album.png", "Album.jpeg",
];

/// Bound the read itself in case a file grows after the metadata check.
pub fn read(path: &Path, max: usize) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > max as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= max).then_some(bytes)
}
