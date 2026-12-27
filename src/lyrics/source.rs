use super::{LyricsDocument, MAX_DOCUMENT_BYTES};
use crate::media::{MediaSource, sidecar, tags};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, Weak, mpsc},
};

/// Smaller copies of a cover end at this edge, about what the cover beside a
/// panel's title takes on a 2× display.
const SMALLEST_COPY: u32 = 64;

#[derive(Debug)]
pub struct TrackArtwork {
    pub size: [u32; 2],
    /// The picture, followed by its smaller copies (`levels`).
    pub rgba: Vec<u8>,
}

impl TrackArtwork {
    /// Keeps the picture along with copies for smaller places, each half as
    /// large as the one before. Drawn far below its size, the picture itself
    /// would lose whole lines of a fine drawing between the samples.
    pub fn new(size: [u32; 2], mut rgba: Vec<u8>) -> Self {
        let (mut level, mut start) = (size, 0);
        while level[0].max(level[1]) > SMALLEST_COPY {
            let copy = halve(&rgba[start..], level);
            start = rgba.len();
            rgba.extend(copy);
            level = half(level);
        }
        Self { size, rgba }
    }

    /// The picture and its copies with their sizes, the largest first.
    pub fn levels(&self) -> impl Iterator<Item = ([u32; 2], &[u8])> {
        let mut rest = self.rgba.as_slice();
        std::iter::successors(Some(self.size), |&size| Some(half(size))).map_while(move |size| {
            let (level, next) = rest.split_at_checked(4 * size[0] as usize * size[1] as usize)?;
            rest = next;
            Some((size, level))
        })
    }

    fn decode(data: &[u8]) -> Option<Self> {
        if data.len() > sidecar::MAX_COVER_BYTES {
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
        Some(Self::new(
            [img.width(), img.height()],
            img.into_rgba8().into_raw(),
        ))
    }
}

/// The size of the next copy, as the levels of a GPU texture are halved.
fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|edge| (edge / 2).max(1))
}

/// Every texel is the average of those it stands for, weighted by opacity so
/// that the colour hidden under transparent ones stays hidden.
fn halve(rgba: &[u8], [width, height]: [u32; 2]) -> Vec<u8> {
    let [to_width, to_height] = half([width, height]);
    let mut out = Vec::with_capacity(4 * to_width as usize * to_height as usize);
    for y in 0..to_height {
        // An odd edge gives some texels three to stand for.
        let rows = y * height / to_height..(y + 1) * height / to_height;
        for x in 0..to_width {
            let columns = x * width / to_width..(x + 1) * width / to_width;
            let (mut colour, mut opacity, mut count) = ([0_u32; 3], 0_u32, 0_u32);
            for row in rows.clone() {
                for column in columns.clone() {
                    let at = 4 * (row as usize * width as usize + column as usize);
                    let [red, green, blue, alpha] = [0, 1, 2, 3].map(|i| u32::from(rgba[at + i]));
                    for (sum, channel) in colour.iter_mut().zip([red, green, blue]) {
                        *sum += channel * alpha;
                    }
                    opacity += alpha;
                    count += 1;
                }
            }
            let average = |sum: u32, weight: u32| {
                u8::try_from((sum + weight / 2) / weight.max(1)).unwrap_or(u8::MAX)
            };
            out.extend(colour.map(|sum| average(sum, opacity)));
            out.push(average(opacity, count));
        }
    }
    out
}

#[derive(Debug, Default)]
pub struct Assets {
    pub title: String,
    pub artist: String,
    pub lyrics: Option<LyricsDocument>,
    pub art: Option<Arc<TrackArtwork>>,
    /// Library key of the encoded bytes actually decoded by this request.
    pub art_key: Option<String>,
    pub origin: Option<PathBuf>,
    pub manual_failed: bool,
}

impl Assets {
    fn read_cover(&mut self, bytes: &[u8]) {
        if let Some(art) = TrackArtwork::decode(bytes) {
            self.art_key = Some(crate::library::cover_key(bytes));
            self.art = Some(Arc::new(art));
        }
    }

    fn embedded(&mut self, bytes: &[u8]) {
        let items = tags::items(bytes);
        for item in &items {
            if &item.atom == b"\xa9lyr" && self.lyrics.is_none() {
                self.lyrics = LyricsDocument::parse(item.data);
            } else if &item.atom == b"covr" && self.art.is_none() {
                self.read_cover(item.data);
            }
        }
        let tags = tags::Tags::from_items(&items);
        if let Some(title) = tags.title.clone() {
            self.title = title;
        }
        if let Some(artist) = tags.performer() {
            artist.clone_into(&mut self.artist);
        }
    }
    fn external(&mut self, path: PathBuf) -> Result<(), String> {
        let bytes = sidecar::read(&path, MAX_DOCUMENT_BYTES)
            .ok_or_else(|| "cannot read lyrics or file exceeds 4 MiB".to_owned())?;
        let ttml = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ttml"));
        self.lyrics = Some(LyricsDocument::read(&bytes, ttml)?);
        self.origin = Some(path);
        Ok(())
    }

    /// Deterministic project assets: do not pick up neighboring files or
    /// replace a misspelled commentary path with an embedded song lyric.
    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn for_project(
        media: Option<&MediaSource>,
        cover: Option<&Path>,
        lyrics: Option<&Path>,
    ) -> Result<Self, String> {
        let mut assets = Self::default();
        if let Some(path) = lyrics {
            assets
                .external(path.to_owned())
                .map_err(|e| format!("source.lyrics ({}): {e}", path.display()))?;
        }
        if let Some(path) = cover {
            if let Some(bytes) = sidecar::read(path, sidecar::MAX_COVER_BYTES) {
                assets.read_cover(&bytes);
            }
            if assets.art.is_none() {
                return Err(format!("source.cover: cannot decode {}", path.display()));
            }
        }
        if let Some(media) = media {
            let file = media.open()?;
            if file.is_mp4() {
                assets.embedded(&file.mp4_metadata()?.bytes);
            }
        }
        Ok(assets)
    }

    /// Separate bottom subtitle or commentary document for dual-text export.
    #[cfg(all(video_export, feature = "master-export"))]
    pub(crate) fn for_subtitles(path: &Path) -> Result<Self, String> {
        let mut assets = Self::default();
        assets
            .external(path.to_owned())
            .map_err(|e| format!("source.subtitles ({}): {e}", path.display()))?;
        Ok(assets)
    }

    pub(crate) fn load(media: &MediaSource, manual: &Path, folder: &Path) -> Self {
        let path = media.path();
        let mut assets = Self::default();
        if !manual.as_os_str().is_empty() {
            assets.manual_failed = assets.external(manual.to_owned()).is_err();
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
                for ext in ["lrc", "lrcx", "LRC", "LRCX", "ttml", "TTML", "txt", "TXT"] {
                    if assets.lyrics.is_none() {
                        let _ = assets.external(dir.join(name).with_extension(ext));
                    }
                }
            }
        }
        for name in sidecar::COVER_NAMES {
            if assets.art.is_some() {
                break;
            }
            if let Some(bytes) = sidecar::read(&path.with_file_name(name), sidecar::MAX_COVER_BYTES)
            {
                assets.read_cover(&bytes);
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
    fn smaller_copies_average_the_picture_down_to_a_small_cover() {
        // Lines one texel wide, as fine as a drawing gets.
        let size = [300, 200];
        let lines: Vec<u8> = (0..size[0] * size[1])
            .flat_map(|i| {
                if (i % size[0]) % 2 == 0 {
                    [0, 0, 0, 255]
                } else {
                    [255; 4]
                }
            })
            .collect();
        let art = TrackArtwork::new(size, lines);
        let levels: Vec<_> = art.levels().collect();
        let sizes: Vec<_> = levels.iter().map(|(size, _)| *size).collect();
        assert_eq!(sizes, [[300, 200], [150, 100], [75, 50], [37, 25]]);
        for (size, level) in &levels[1..] {
            assert_eq!(level.len(), 4 * (size[0] * size[1]) as usize);
            // Neither colour wins: every texel stands for as much of both,
            // or for three columns where the edge was odd.
            for texel in level.as_chunks::<4>().0 {
                assert!((85..=170).contains(&texel[0]) && texel[3] == 255);
            }
        }
        // A picture that is small already, and one without any pixels.
        assert_eq!(
            TrackArtwork::new([64, 40], vec![9; 10_240])
                .levels()
                .count(),
            1
        );
        let empty = TrackArtwork {
            size: [64, 40],
            rgba: Vec::new(),
        };
        assert_eq!(empty.levels().count(), 0);
    }

    #[test]
    fn a_transparent_texel_lends_its_copy_no_colour() {
        let clear = [255, 0, 255, 0];
        let copy = halve(&[[40, 80, 120, 255], clear, clear, clear].concat(), [2, 2]);
        assert_eq!(copy, [40, 80, 120, 64]);
        assert_eq!(halve(&[clear; 4].concat(), [2, 2])[3], 0);
    }

    #[test]
    fn embedded_credits_fall_back_to_the_first_nonempty_album_artist() {
        use crate::media::tags::tests::{data, moov};

        let mut items = vec![
            data(*b"aART", b" "),
            data(*b"aART", b"First"),
            data(*b"aART", b"Second"),
        ];
        let mut assets = Assets::default();
        assets.embedded(&moov(&items));
        assert_eq!(assets.artist, "First");
        items.push(data(*b"\xa9ART", b"Track artist"));
        assets.embedded(&moov(&items));
        assert_eq!(assets.artist, "Track artist");
    }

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
            let doc = if p.extension().is_some_and(|e| {
                super::super::FILE_EXTENSIONS
                    .iter()
                    .any(|ext| e.eq_ignore_ascii_case(ext))
            }) {
                counts[0] += 1;
                LyricsDocument::parse(&std::fs::read(p).unwrap()).expect("local lyrics")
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
    fn sidecar_ttml_beats_text_but_keeps_legacy_priority_and_invalid_link_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("mix.1.ac4");
        let media = MediaSource::new(&song);
        let folder = dir.path().join("lyrics");
        std::fs::create_dir(&folder).unwrap();
        let lookup = |manual: &Path| Assets::load(&media, manual, &folder);
        let document = r#"<tt><body><p begin="1s" dur="2s">one</p></body></tt>"#;
        let side = song.with_extension("ttml");
        let local = folder.join("mix.1.TTML");
        std::fs::write(&local, document).unwrap();
        let auto = Path::new("");
        // A case-insensitive volume can open the uppercase name on the
        // first lowercase probe. Compare the resolved file in either case.
        assert_eq!(
            lookup(auto).origin.unwrap().canonicalize().unwrap(),
            local.canonicalize().unwrap()
        );
        std::fs::write(song.with_extension("txt"), "fallback").unwrap();
        std::fs::write(&side, document).unwrap();
        let assets = lookup(auto);
        assert_eq!(assets.origin.as_ref(), Some(&side));
        assert_eq!(assets.lyrics.unwrap().at(1000), Some(0));
        std::fs::write(song.with_extension("lrc"), "[00:01]first").unwrap();
        assert_eq!(lookup(auto).origin, Some(song.with_extension("lrc")));
        assert_eq!(lookup(&side).origin.as_ref(), Some(&side));
        std::fs::write(&side, "a broken file").unwrap();
        let assets = lookup(&side);
        assert!(assets.manual_failed);
        assert_eq!(assets.lyrics.unwrap().lines[0].text, "first");
    }

    #[test]
    fn embedded_ttml_uses_the_same_clock_and_ignores_xml_headers() {
        let text = br#"<?xml version="1.0"?><tt><body><p begin="00:02.1" end="00:03">word</p></body></tt>"#;
        let lyric = atom(*b"\xa9lyr", &atom(*b"data", &[&[0; 8][..], text].concat()));
        let meta = atom(*b"meta", &[&[0; 4][..], &atom(*b"ilst", &lyric)].concat());
        let mut assets = Assets::default();
        assets.embedded(&atom(*b"moov", &atom(*b"udta", &meta)));
        let doc = assets.lyrics.unwrap();
        assert_eq!(doc.at(2100), Some(0));
        assert_eq!(doc.lines[0].text, "word");
        assert_eq!(doc.at(3000), None);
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
        assert_eq!(a.art_key, Some(crate::library::cover_key(pic.get_ref())));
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
