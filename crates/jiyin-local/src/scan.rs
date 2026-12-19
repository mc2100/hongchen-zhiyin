//! Finding the files in the listener's folders, reading what their tags say,
//! and keeping their pictures. Mirrors MyGo Music's `scan.go`, with `lofty`
//! where MyGo reads the formats itself; the index and cover names are the
//! same, so a library carries over.

use crate::catalog::Entry;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Changes when what is kept of a file does, so all are read again.
pub const INDEX_VERSION: u32 = 3;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct IndexFile {
    pub version: u32,
    #[serde(default)]
    pub tracks: Vec<Entry>,
}

/// A file a walk came across.
#[derive(Debug, Clone)]
pub struct Found {
    pub path: PathBuf,
    pub size: u64,
    pub modified: i64,
    pub sidecar: Option<PathBuf>,
}

/// Reads `index.json`, leaving out what is no longer in the folders.
pub fn load_index(data_dir: &Path, folders: &[String]) -> Vec<Entry> {
    let Ok(text) = fs::read(data_dir.join("index.json")) else {
        return Vec::new();
    };
    let Ok(index) = serde_json::from_slice::<IndexFile>(&text) else {
        return Vec::new();
    };
    if index.version != INDEX_VERSION {
        return Vec::new();
    }
    index
        .tracks
        .into_iter()
        .filter(|entry| folders.iter().any(|folder| within(&entry.path, folder)))
        .collect()
}

pub fn save_index(data_dir: &Path, entries: &HashMap<String, Entry>) {
    let mut tracks: Vec<&Entry> = entries.values().collect();
    tracks.sort_by(|a, b| a.path.cmp(&b.path));
    let index = IndexFile {
        version: INDEX_VERSION,
        tracks: tracks.into_iter().cloned().collect(),
    };
    if let Ok(text) = serde_json::to_vec(&index) {
        let _ = write_atomic(&data_dir.join("index.json"), &text);
    }
}

/// Whether `path` is `folder` or below it.
pub fn within(path: &str, folder: &str) -> bool {
    let path = Path::new(path);
    let folder = Path::new(folder);
    path.strip_prefix(folder).is_ok()
}

/// Finds the music in `folders`, and the picture beside it if any. Hidden
/// files and folders are left out; a folder chosen may be hidden or a link.
pub fn walk(folders: &[String]) -> Vec<Found> {
    let mut files: Vec<Found> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut sidecars: HashMap<PathBuf, (usize, PathBuf)> = HashMap::new();
    for folder in folders {
        let root = PathBuf::from(folder);
        let walker = walkdir::WalkDir::new(&root)
            .follow_links(true)
            .into_iter()
            .filter_entry(|entry| {
                if entry.depth() == 0 {
                    return true;
                }
                !entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with('.')
            });
        for entry in walker.flatten() {
            let path = entry.path().to_path_buf();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if entry.file_type().is_dir() {
                continue;
            }
            if let Some(rank) = sidecar_rank(&name) {
                let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let better = sidecars
                    .get(&dir)
                    .map(|(have, _)| rank < *have)
                    .unwrap_or(true);
                if better {
                    sidecars.insert(dir, (rank, path));
                }
                continue;
            }
            if !is_audio(&name) {
                continue;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() || meta.len() == 0 {
                continue;
            }
            let modified = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as i64)
                .unwrap_or(0);
            files.push(Found {
                path,
                size: meta.len(),
                modified,
                sidecar: None,
            });
        }
    }
    for file in &mut files {
        if let Some(dir) = file.path.parent() {
            if let Some((_, sidecar)) = sidecars.get(dir) {
                file.sidecar = Some(sidecar.clone());
            }
        }
    }
    files
}

fn is_audio(name: &str) -> bool {
    matches!(
        Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "aac"
    )
}

/// How much a file's name makes it a folder's cover, lowest first, or none.
fn sidecar_rank(name: &str) -> Option<usize> {
    let lower = name.to_ascii_lowercase();
    let ext = Path::new(&lower).extension()?.to_str()?;
    let ext_rank = match ext {
        "jpg" => 0,
        "jpeg" => 1,
        "png" => 2,
        _ => return None,
    };
    let stem = lower.trim_end_matches(&format!(".{ext}"));
    let name_rank = match stem {
        "cover" => 0,
        "folder" => 1,
        "front" => 2,
        "album" => 3,
        _ => return None,
    };
    Some(name_rank * 3 + ext_rank)
}

/// Reads what is known of a file, as far as there is any.
pub fn read_entry(found: &Found, cover_dir: &Path) -> Entry {
    let mut entry = Entry {
        path: found.path.to_string_lossy().to_string(),
        size: found.size,
        modified: found.modified,
        sidecar: found
            .sidecar
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        ..Entry::default()
    };
    if let Some(tags) = read_tags(&found.path) {
        entry.title = tags.title;
        entry.artist = tags.artist;
        entry.album = tags.album;
        entry.album_artist = tags.album_artist;
        entry.year = tags.year;
        entry.track = tags.track;
        entry.disc = tags.disc;
        entry.duration = tags.duration;
        entry.gain = tags.gain;
        entry.peak = tags.peak;
        if let Some(picture) = tags.picture {
            entry.cover = keep_cover(cover_dir, &picture);
        }
    }
    if entry.title.is_empty() {
        let (title, artist) = name_of_file(&found.path);
        entry.title = title;
        if entry.artist.is_empty() {
            entry.artist = artist;
        }
    }
    entry
}

/// What a file's tags say.
#[derive(Debug, Default)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: i64,
    pub track: i64,
    pub disc: i64,
    pub duration: i64,
    pub gain: f64,
    pub peak: f64,
    pub lyrics: String,
    pub picture: Option<Vec<u8>>,
}

/// Reads a file's tags, and nothing if it can't make them out.
pub fn read_tags(path: &Path) -> Option<Tags> {
    use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};
    use lofty::tag::ItemKey;

    let tagged = lofty::read_from_path(path).ok()?;
    let mut tags = Tags {
        duration: tagged.properties().duration().as_millis() as i64,
        ..Tags::default()
    };
    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Some(tags);
    };
    let text = |value: Option<std::borrow::Cow<'_, str>>| {
        value
            .map(|v| clean_tag(&v))
            .unwrap_or_default()
    };
    tags.title = text(tag.title());
    tags.artist = text(tag.artist());
    tags.album = text(tag.album());
    tags.album_artist = tag
        .get_string(&ItemKey::AlbumArtist)
        .map(clean_tag)
        .unwrap_or_default();
    tags.track = tag.track().unwrap_or(0) as i64;
    tags.disc = tag
        .get_string(&ItemKey::DiscNumber)
        .and_then(|s| s.split('/').next().and_then(|n| n.trim().parse().ok()))
        .unwrap_or(0);
    tags.year = tag
        .year()
        .map(|y| y as i64)
        .or_else(|| {
            tag.get_string(&ItemKey::RecordingDate)
                .filter(|s| s.len() >= 4)
                .and_then(|s| s[..4].parse().ok())
        })
        .unwrap_or(0);
    tags.gain = tag
        .get_string(&ItemKey::ReplayGainTrackGain)
        .and_then(parse_gain)
        .unwrap_or(0.0);
    tags.peak = tag
        .get_string(&ItemKey::ReplayGainTrackPeak)
        .and_then(parse_gain)
        .unwrap_or(0.0);
    tags.lyrics = tag
        .get_string(&ItemKey::Lyrics)
        .map(decode_legacy)
        .unwrap_or_default();
    tags.picture = tag.pictures().first().map(|pic| pic.data().to_vec());
    Some(tags)
}

/// A tag's text, decoded and trimmed of what pads it, as `cleanTag` in MyGo's
/// `scan.go` reads it.
fn clean_tag(text: &str) -> String {
    decode_legacy(text)
        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

/// Undoes text a tag library read in the wrong encoding, as `decodeLegacy` in
/// MyGo's `scan.go` does. ID3 has no way to say GBK, so Chinese taggers wrote
/// it where ISO-8859-1 belongs, and the library hands it back a rune a byte;
/// some taggers wrote UTF-8 there too. A byte that's ASCII after a high one is
/// taken for Latin-1, for "Motörhead" not to turn Chinese: GB2312, which
/// nearly every such tag keeps to, has both bytes high.
pub fn decode_legacy(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut high = false;
    for ch in text.chars() {
        if ch as u32 > 0xFF {
            return text.to_string();
        }
        if ch as u32 >= 0x80 {
            high = true;
        }
        bytes.push(ch as u8);
    }
    if !high {
        return text.to_string();
    }
    if let Ok(utf8) = std::str::from_utf8(&bytes) {
        return utf8.to_string();
    }
    if gbk_pairs(&bytes) {
        let (decoded, _, had_errors) = encoding_rs::GBK.decode(&bytes);
        if !had_errors && !decoded.contains('\u{fffd}') && !decoded.is_empty() {
            return decoded.into_owned();
        }
    }
    // Latin-1 after all.
    bytes.iter().map(|&b| b as char).collect()
}

/// Tells whether every high byte of `bytes` is in a pair of two, as
/// `gbkPairs` in MyGo's `scan.go` does.
fn gbk_pairs(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] < 0x80 {
            i += 1;
            continue;
        }
        if bytes[i] == 0x80
            || bytes[i] == 0xFF
            || i + 1 == bytes.len()
            || bytes[i + 1] < 0x80
            || bytes[i + 1] == 0xFF
        {
            return false;
        }
        i += 2;
    }
    true
}

/// Reads a box of an MP4, at `at`, within `end`, called `want`, answering
/// where its body starts and ends, as `mp4` walks a file's boxes.
fn mp4_child(file: &mut fs::File, mut at: u64, end: u64, want: &[u8; 4]) -> Option<(u64, u64)> {
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 8];
        file.read_exact(&mut head).ok()?;
        let mut size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as u64;
        let kind = [head[4], head[5], head[6], head[7]];
        let mut header = 8u64;
        if size == 1 {
            let mut large = [0u8; 8];
            file.read_exact(&mut large).ok()?;
            size = u64::from_be_bytes(large);
            header = 16;
        } else if size == 0 {
            size = end - at;
        }
        if size < header || at + size > end {
            return None;
        }
        if &kind == want {
            return Some((at + header, at + size));
        }
        at += size;
    }
    None
}

/// Says whether an `.m4a`'s sound track is ALAC or FLAC, which are lossless,
/// as `m4aTrack` and `lossless` in MyGo's `formats.go` say it.
pub fn m4a_lossless(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let Ok(size) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    let Some((mut moov, moov_end)) = mp4_child(&mut file, 0, size, b"moov") else {
        return false;
    };
    while let Some((trak, trak_end)) = mp4_child(&mut file, moov, moov_end, b"trak") {
        moov = trak_end;
        let Some((mdia, mdia_end)) = mp4_child(&mut file, trak, trak_end, b"mdia") else {
            continue;
        };
        let Some((hdlr, _)) = mp4_child(&mut file, mdia, mdia_end, b"hdlr") else {
            continue;
        };
        let mut handler = [0u8; 4];
        if file.seek(SeekFrom::Start(hdlr + 8)).is_err()
            || file.read_exact(&mut handler).is_err()
            || &handler != b"soun"
        {
            continue;
        }
        let Some((minf, minf_end)) = mp4_child(&mut file, mdia, mdia_end, b"minf") else {
            return false;
        };
        let Some((stbl, stbl_end)) = mp4_child(&mut file, minf, minf_end, b"stbl") else {
            return false;
        };
        let Some((stsd, _)) = mp4_child(&mut file, stbl, stbl_end, b"stsd") else {
            return false;
        };
        // The sample description's count, then its first entry: size and codec.
        let mut entry = [0u8; 8];
        if file.seek(SeekFrom::Start(stsd + 8)).is_err() || file.read_exact(&mut entry).is_err() {
            return false;
        }
        let codec = [entry[4], entry[5], entry[6], entry[7]];
        return &codec == b"alac" || &codec == b"fLaC";
    }
    false
}

/// Reads the number of "-6.5 dB".
fn parse_gain(text: &str) -> Option<f64> {
    let text = text
        .trim()
        .trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace());
    let value: f64 = text.parse().ok()?;
    if value.is_nan() || value.is_infinite() {
        None
    } else {
        Some(value)
    }
}

/// Makes a title of a file's name, and an artist if it reads "Artist - Title".
/// "01 - Title" names no artist.
pub fn name_of_file(path: &Path) -> (String, String) {
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let Some((before, after)) = name.split_once(" - ") else {
        return (name, String::new());
    };
    let before = before.trim();
    let after = after.trim();
    if before.is_empty() || after.is_empty() {
        return (name, String::new());
    }
    if before
        .chars()
        .all(|c| c.is_numeric() || c == '.' || c == ' ')
    {
        return (name, String::new());
    }
    (after.to_string(), before.to_string())
}

/// Keeps a picture under what's in it, for a whole album's copies to be one
/// file. Answers its path, or nothing if it isn't a picture the app shows.
pub fn keep_cover(cover_dir: &Path, data: &[u8]) -> String {
    let Some(ext) = cover_ext(data) else {
        return String::new();
    };
    let mut hasher = Sha256::new();
    hasher.update(data);
    let sum = hasher.finalize();
    let name = format!("{}.{ext}", hex8(&sum[..8]));
    let path = cover_dir.join(name);
    if path.is_file() {
        return path.to_string_lossy().to_string();
    }
    if write_atomic(&path, data).is_err() {
        return String::new();
    }
    path.to_string_lossy().to_string()
}

fn hex8(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Goes by what the picture holds, since taggers often say wrong.
pub fn cover_ext(data: &[u8]) -> Option<&'static str> {
    if data.len() < 12 {
        return None;
    }
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("jpg");
    }
    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some("png");
    }
    if &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

/// Says whether a file is an mp3, flac, ogg, wav, m4a or aac: by what it holds
/// if that tells, and else by its name.
pub fn file_type(path: &Path) -> &'static str {
    let mut head = [0u8; 12];
    let read = fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head).or_else(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                Ok(())
            } else {
                Err(e)
            }
        }));
    if read.is_ok() {
        if &head[4..8] == b"ftyp" {
            return "m4a";
        }
        if (&head[..4] == b"RIFF" || &head[..4] == b"RF64") && &head[8..12] == b"WAVE" {
            return "wav";
        }
        if &head[..4] == b"fLaC" {
            return "flac";
        }
        if &head[..4] == b"OggS" {
            return "ogg";
        }
        if head[0] == 0xff && head[1] & 0xf6 == 0xf0 {
            return "aac";
        }
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "flac" => "flac",
        "ogg" | "oga" => "ogg",
        "wav" => "wav",
        "m4a" => "m4a",
        "aac" => "aac",
        _ => "mp3",
    }
}

/// Writes a file whole or not at all: to another name beside it, then over it.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = path.with_extension(format!(
        "{}.{}.tmp",
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or(""),
        std::process::id()
    ));
    {
        let mut file = fs::File::create(&part)?;
        file.write_all(data)?;
        file.sync_all()?;
    }
    fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_titles_and_artists_from_files() {
        assert_eq!(
            name_of_file(Path::new("/music/Artist - Song.mp3")),
            ("Song".into(), "Artist".into())
        );
        assert_eq!(
            name_of_file(Path::new("/music/01 - Song.mp3")),
            ("01 - Song".into(), String::new())
        );
        assert_eq!(
            name_of_file(Path::new("/music/Song.mp3")),
            ("Song".into(), String::new())
        );
    }

    #[test]
    fn ranks_folder_covers() {
        assert_eq!(sidecar_rank("cover.jpg"), Some(0));
        assert_eq!(sidecar_rank("folder.png"), Some(5));
        assert_eq!(sidecar_rank("other.jpg"), None);
    }

    #[test]
    fn legacy_tags_read_as_what_was_written() {
        // GBK read as Latin-1, a rune a byte, comes back as Chinese.
        assert_eq!(decode_legacy("\u{d5}\u{d4}\u{c0}\u{d7}"), "赵雷");
        // UTF-8 read as Latin-1 comes back as itself.
        assert_eq!(decode_legacy("\u{e4}\u{bd}\u{a0}"), "你");
        // Latin-1 with an ASCII byte after a high one is no Chinese.
        assert_eq!(decode_legacy("Mot\u{f6}rhead"), "Motörhead");
        // Text already whole stays as it is.
        assert_eq!(decode_legacy("周杰伦"), "周杰伦");
        assert_eq!(decode_legacy("Plain"), "Plain");
        assert_eq!(clean_tag("  赵雷 \0"), "赵雷");
    }

    #[test]
    fn m4a_tells_alac_and_flac_from_aac() {
        fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(body);
            out
        }
        fn m4a(codec: &[u8; 4]) -> Vec<u8> {
            let mut hdlr = vec![0u8; 8];
            hdlr.extend_from_slice(b"soun");
            hdlr.extend_from_slice(&[0u8; 12]);
            let mut stsd = vec![0u8; 4];
            stsd.extend_from_slice(&1u32.to_be_bytes());
            stsd.extend_from_slice(&(16u32).to_be_bytes());
            stsd.extend_from_slice(codec);
            stsd.extend_from_slice(&[0u8; 4]);
            let mdia = atom(
                b"mdia",
                &[
                    atom(b"hdlr", &hdlr),
                    atom(b"minf", &atom(b"stbl", &atom(b"stsd", &stsd))),
                ]
                .concat(),
            );
            atom(b"moov", &atom(b"trak", &mdia))
        }
        for (codec, lossless) in [(b"alac", true), (b"fLaC", true), (b"mp4a", false)] {
            let path = std::env::temp_dir().join(format!(
                "jiyin-scan-{}-{codec:?}.m4a",
                std::process::id()
            ));
            std::fs::write(&path, m4a(codec)).unwrap();
            assert_eq!(m4a_lossless(&path), lossless, "codec {codec:?}");
            let _ = std::fs::remove_file(&path);
        }
    }
}
