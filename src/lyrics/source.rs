use super::LyricsDocument;
use crate::media::MediaSource;
use macindecode_ac4_mp4::{BoxIter, find_box, find_path};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, Weak, mpsc},
};

#[derive(Debug)]
pub struct TrackArtwork {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

impl TrackArtwork {
    fn decode(data: &[u8]) -> Option<Self> {
        if data.len() > 24 * 1024 * 1024 {
            return None;
        }
        let mut reader = image::ImageReader::new(Cursor::new(data))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(128 * 1024 * 1024);
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        reader.limits(limits);
        let mut img = reader.decode().ok()?;
        if img.width().max(img.height()) > 2048 {
            img = img.thumbnail(2048, 2048);
        }
        Some(Self {
            size: [img.width(), img.height()],
            rgba: img.into_rgba8().into_raw(),
        })
    }
}

#[derive(Debug, Default)]
pub struct Assets {
    pub title: String,
    pub artist: String,
    pub lyrics: Option<LyricsDocument>,
    pub art: Option<Arc<TrackArtwork>>,
    pub origin: Option<PathBuf>,
    pub manual_failed: bool,
}

fn read(path: &Path, max: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > max {
        return None;
    }
    let mut v = Vec::new();
    file.take(max + 1).read_to_end(&mut v).ok()?;
    (v.len() as u64 <= max).then_some(v)
}

impl Assets {
    fn embedded(&mut self, bytes: &[u8]) {
        let Some(meta) = find_path(bytes, &[*b"moov", *b"udta", *b"meta"])
            .or_else(|| find_path(bytes, &[*b"moov", *b"meta"]))
        else {
            return;
        };
        let Some(list) = meta.payload.get(4..).and_then(|p| find_box(p, b"ilst")) else {
            return;
        };
        for atom in BoxIter::new(list.payload).map_while(Result::ok) {
            for child in BoxIter::new(atom.payload)
                .map_while(Result::ok)
                .filter(|b| b.is(b"data"))
            {
                let Some(data) = child.payload.get(8..) else {
                    continue;
                };
                if atom.is(b"\xa9lyr") && self.lyrics.is_none() {
                    self.lyrics = LyricsDocument::parse(data);
                } else if atom.is(b"covr") && self.art.is_none() {
                    self.art = TrackArtwork::decode(data).map(Arc::new);
                } else if data.len() < 8192
                    && let Ok(text) = std::str::from_utf8(data)
                {
                    if atom.is(b"\xa9nam") {
                        text.trim().clone_into(&mut self.title);
                    }
                    if atom.is(b"\xa9ART") || (atom.is(b"aART") && self.artist.is_empty()) {
                        text.trim().clone_into(&mut self.artist);
                    }
                }
            }
        }
    }
    fn external(&mut self, path: PathBuf) {
        if let Some(doc) = read(&path, 4 * 1024 * 1024).and_then(|b| LyricsDocument::parse(&b)) {
            self.lyrics = Some(doc);
            self.origin = Some(path);
        }
    }

    fn load(media: &MediaSource, manual: &Path, folder: &Path) -> Self {
        let path = media.path();
        let mut assets = Self::default();
        if !manual.as_os_str().is_empty() {
            assets.external(manual.to_owned());
            assets.manual_failed = assets.lyrics.is_none();
        }
        if let Ok(open) = media.open()
            && open.is_mp4()
            && let Ok(meta) = open.mp4_metadata()
        {
            assets.embedded(&meta.bytes);
        }
        if assets.title.is_empty() {
            assets.title = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
        }
        if let Some(name) = path.file_name() {
            for dir in [
                path.parent(),
                (!folder.as_os_str().is_empty()).then_some(folder),
            ]
            .into_iter()
            .flatten()
            {
                for ext in ["lrc", "lrcx", "LRC", "LRCX", "txt", "TXT"] {
                    if assets.lyrics.is_none() {
                        assets.external(dir.join(name).with_extension(ext));
                    }
                }
            }
        }
        for name in [
            "cover", "folder", "front", "Cover", "Folder", "Front", "album", "Album",
        ] {
            for ext in ["jpg", "png", "jpeg"] {
                if assets.art.is_some() {
                    return assets;
                }
                let cover = path.with_file_name(name).with_extension(ext);
                assets.art = read(&cover, 24 * 1024 * 1024)
                    .and_then(|b| TrackArtwork::decode(&b))
                    .map(Arc::new);
            }
        }
        assets
    }
}

/// A new request gets a fresh cell. A late worker can only publish to the
/// old one, which an already-open export window may still be following.
#[derive(Clone, Default)]
pub struct Loader {
    pub request: Option<u64>,
    pub path: PathBuf,
    value: Arc<OnceLock<Arc<Assets>>>,
}

struct Work {
    value: Weak<OnceLock<Arc<Assets>>>,
    media: MediaSource,
    manual: PathBuf,
    folder: PathBuf,
    ctx: eframe::egui::Context,
}

// A burst of track changes must not decode many multi-megapixel covers
// concurrently. Drop obsolete work before doing any filesystem I/O.
fn worker() -> Option<&'static mpsc::Sender<Work>> {
    static QUEUE: OnceLock<Option<mpsc::Sender<Work>>> = OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (send, receive) = mpsc::channel::<Work>();
            std::thread::Builder::new()
                .name("track-artwork-and-lyrics".into())
                .spawn(move || {
                    for job in receive {
                        let Some(value) = job.value.upgrade() else {
                            continue;
                        };
                        let assets = Assets::load(&job.media, &job.manual, &job.folder);
                        let _ = value.set(Arc::new(assets));
                        job.ctx.request_repaint();
                    }
                })
                .ok()?;
            Some(send)
        })
        .as_ref()
}
impl Loader {
    pub fn get(&self) -> Option<&Arc<Assets>> {
        self.value.get()
    }
    pub fn pending(&self) -> bool {
        self.request.is_some() && self.get().is_none()
    }
    pub fn start(
        &mut self,
        request: u64,
        media: MediaSource,
        manual: PathBuf,
        folder: PathBuf,
        ctx: eframe::egui::Context,
    ) {
        *self = Self {
            request: Some(request),
            path: media.path().to_owned(),
            ..Self::default()
        };
        let work = Work {
            value: Arc::downgrade(&self.value),
            media,
            manual,
            folder,
            ctx,
        };
        if worker().is_none_or(|send| send.send(work).is_err()) {
            let _ = self.value.set(Arc::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn superseded_load_cannot_replace_the_new_song_or_the_export_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let mut load = Loader::default();
        let ctx = eframe::egui::Context::default();
        let media = |number: u64| MediaSource::new(&dir.path().join(format!("track{number}.ac4")));
        for i in [1, 3] {
            std::fs::write(
                media(i).path().with_extension("lrc"),
                format!("[00:00]song{i}"),
            )
            .unwrap();
        }
        let change =
            |l: &mut Loader, i| l.start(i, media(i), PathBuf::new(), PathBuf::new(), ctx.clone());
        change(&mut load, 1);
        let saved = load.clone();
        change(&mut load, 2);
        change(&mut load, 3);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while saved.pending() || load.pending() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        for (source, expected) in [(saved, "song1"), (load, "song3")] {
            assert_eq!(
                source.get().unwrap().lyrics.as_ref().unwrap().lines[0].text,
                expected
            );
        }
    }
    #[test]
    #[ignore = "reads local fixtures named in MACINDECODE_LYRIC_FIXTURES, one path per line"]
    fn local_collection() {
        let list = std::fs::read_to_string(std::env::var_os("MACINDECODE_LYRIC_FIXTURES").unwrap())
            .unwrap();
        let mut counts = [0; 5];
        for name in list.lines() {
            let p = Path::new(name);
            let doc = if p
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lrc") || e.eq_ignore_ascii_case("lrcx"))
            {
                counts[0] += 1;
                LyricsDocument::parse(&std::fs::read(p).unwrap()).expect("local LRC")
            } else {
                let a = Assets::load(&MediaSource::new(p), Path::new(""), Path::new(""));
                counts[1] += usize::from(a.art.is_some());
                let Some(d) = a.lyrics else { continue };
                counts[2] += 1;
                d
            };
            assert!(doc.lines.windows(2).all(|w| w[0].start <= w[1].start));
            counts[3] += usize::from(doc.lines.iter().any(|l| !l.spans.is_empty()));
            counts[4] += usize::from(doc.lines.iter().any(|l| !l.translation.is_empty()));
        }
        println!("external / cover / media lyrics / word timed / translations {counts:?}");
    }
    fn atom(tag: [u8; 4], payload: &[u8]) -> Vec<u8> {
        [
            u32::try_from(8 + payload.len())
                .unwrap()
                .to_be_bytes()
                .as_slice(),
            &tag,
            payload,
        ]
        .concat()
    }
    #[test]
    fn metadata_and_sidecar_priority() {
        let data =
            |tag: &[u8; 4], v: &[u8]| atom(*tag, &atom(*b"data", &[&[0; 8][..], v].concat()));
        let mut pic = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(12, 8)
            .write_to(&mut pic, image::ImageFormat::Jpeg)
            .unwrap();
        let list = atom(
            *b"ilst",
            &[
                data(b"\xa9lyr", b"[00:02]embedded"),
                data(b"covr", pic.get_ref()),
                data(b"\xa9ART", b"artist"),
            ]
            .concat(),
        );
        let bytes = atom(
            *b"moov",
            &atom(*b"udta", &atom(*b"meta", &[&[0; 4][..], &list].concat())),
        );
        let mut a = Assets::default();
        a.embedded(&bytes);
        assert_eq!(a.lyrics.unwrap().lines[0].text, "embedded");
        assert_eq!(a.art.unwrap().size, [12, 8]);
        assert_eq!(a.artist, "artist");
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("a.b.ac4");
        let source = MediaSource::new(&song);
        std::fs::write(&song, [0xac, 0x40, 0]).unwrap();
        let manual = dir.path().join("manual.lrc");
        std::fs::write(&manual, "[00:01]manual").unwrap();
        let side = song.with_extension("lrc");
        std::fs::write(&side, "[00:01]side").unwrap();
        assert_eq!(
            Assets::load(&source, &manual, dir.path()).origin,
            Some(manual)
        );
        assert_eq!(
            Assets::load(&source, Path::new(""), dir.path()).origin,
            Some(side)
        );
    }
}
