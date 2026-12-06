use std::borrow::Cow;
use std::path::Path;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use walkdir::{DirEntry, WalkDir};

use crate::cover::{detect_mime, find_sidecar_cover};
use crate::text::parse_filename;
use crate::track::{Cover, Track};

/// Extensões reconhecidas pelo player.
///
/// Opus fica de fora porque o rodio/symphonia ainda não traz um decodificador
/// Opus: listar `.opus` só levaria a um erro na hora de tocar.
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "m4a", "wav", "ogg", "flac"];

/// Lê uma faixa usando as tags quando disponíveis e o nome do arquivo como fallback.
pub fn read_track(path: impl AsRef<Path>) -> Track {
    let path = path.as_ref().to_path_buf();
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let (number, fallback_title, fallback_artist) = parse_filename(filename);

    let mut title = fallback_title;
    let mut artist = fallback_artist;
    let mut album = String::new();
    let mut genre = String::new();
    let mut duration = 0.0;
    let mut embedded_cover = None;
    let mut source_url = None;

    if let Ok(tagged_file) = Probe::open(&path).and_then(|probe| probe.read()) {
        if let Some(tag) = tagged_file
            .primary_tag()
            .or_else(|| tagged_file.first_tag())
        {
            title = tag_value(tag.title()).unwrap_or(title);
            artist = tag_value(tag.artist()).unwrap_or(artist);
            album = tag_value(tag.album()).unwrap_or_default();
            genre = tag_value(tag.genre()).unwrap_or_default();
            source_url = tag_url(tag);

            if let Some(picture) = tag.pictures().first() {
                let data = picture.data().to_vec();
                if !data.is_empty() {
                    embedded_cover = Some(Cover {
                        mime: detect_mime(&data).to_string(),
                        data,
                    });
                }
            }
        }

        duration = tagged_file.properties().duration().as_secs_f64();
    }

    let cover = embedded_cover.or_else(|| find_sidecar_cover(&path));

    Track {
        path,
        number,
        title,
        artist,
        album,
        genre,
        duration,
        cover,
        source_url,
    }
}

/// Lê a pasta (e subpastas) agrupando as faixas por diretório.
pub fn scan_folder(folder: impl AsRef<Path>, recursive: bool) -> Vec<Track> {
    let root = folder.as_ref();
    let max_depth = if recursive { usize::MAX } else { 1 };

    let walker = WalkDir::new(root)
        .min_depth(1)
        .max_depth(max_depth)
        .into_iter()
        .filter_entry(is_visible);

    let mut tracks: Vec<Track> = walker
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file() && is_audio_file(entry.path()))
        .map(|entry| read_track(entry.into_path()))
        .collect();

    tracks.sort_by_cached_key(|track| {
        (
            parent_key(&track.path),
            track.number.is_none(),
            track.number.unwrap_or(10_000),
            file_name_key(&track.path),
        )
    });

    tracks
}

fn is_visible(entry: &DirEntry) -> bool {
    entry.depth() == 0 || !entry.file_name().to_string_lossy().starts_with('.')
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
        .unwrap_or(false)
}

fn parent_key(path: &Path) -> String {
    path.parent()
        .map(|parent| parent.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn file_name_key(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn tag_value(value: Option<Cow<'_, str>>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Link de origem opcional, lido das mesmas tags que o player Python usa.
fn tag_url(tag: &lofty::tag::Tag) -> Option<String> {
    use lofty::tag::ItemKey;

    let known = [ItemKey::TrackArtistUrl, ItemKey::PodcastUrl];
    known
        .iter()
        .filter_map(|key| tag.get_string(*key))
        .find_map(extract_url)
        .or_else(|| {
            tag.items()
                .filter_map(|item| item.value().text())
                .find_map(extract_url)
        })
}

fn extract_url(text: &str) -> Option<String> {
    let start = text.find("https://").or_else(|| text.find("http://"))?;
    let rest = &text[start..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, b"").unwrap();
    }

    #[test]
    fn scan_is_recursive_and_ignores_hidden_and_non_audio() {
        let root = TempDir::new().unwrap();
        touch(&root.path().join("01 - Primeira - Artista.mp3"));
        touch(&root.path().join("02 - Segunda - Artista.mp3"));
        touch(&root.path().join("Album B/01 - Terceira - Outro.flac"));
        touch(&root.path().join("Album B/02 - Opus - Sem codec.opus"));
        touch(&root.path().join(".oculta/01 - Oculta - Ninguem.mp3"));
        touch(&root.path().join("notas.txt"));

        let tracks = scan_folder(root.path(), true);

        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].display_title(), "Primeira");
        assert_eq!(tracks[1].display_title(), "Segunda");
        assert_eq!(tracks[2].display_title(), "Terceira");
        assert_eq!(tracks[2].display_artist(), "Outro");
        assert_eq!(tracks[0].number, Some(1));
    }

    #[test]
    fn scan_can_be_non_recursive() {
        let root = TempDir::new().unwrap();
        touch(&root.path().join("01 - Primeira - Artista.mp3"));
        touch(&root.path().join("Album B/01 - Terceira - Outro.flac"));

        let tracks = scan_folder(root.path(), false);

        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].display_title(), "Primeira");
    }

    #[test]
    fn read_track_uses_sidecar_cover() {
        let root = TempDir::new().unwrap();
        let audio = root.path().join("01 - Faixa - Artista.mp3");
        touch(&audio);
        fs::write(
            root.path().join("cover.jpg"),
            [0xFF, 0xD8, 0xFF, 0xE0, 0x00],
        )
        .unwrap();

        let track = read_track(&audio);
        let cover = track.cover.expect("capa lateral encontrada");

        assert_eq!(cover.mime, "image/jpeg");
        assert_eq!(cover.data[0], 0xFF);
    }

    #[test]
    fn read_track_falls_back_to_filename() {
        let root = TempDir::new().unwrap();
        let audio = root
            .path()
            .join("07 - Faixa Sem Tag - Artista Desconhecido.ogg");
        touch(&audio);

        let track = read_track(&audio);

        assert_eq!(track.number, Some(7));
        assert_eq!(track.title, "Faixa Sem Tag");
        assert_eq!(track.artist, "Artista Desconhecido");
        assert_eq!(track.duration, 0.0);
        assert!(track.cover.is_none());
        assert!(track.source_url.is_none());
    }

    #[test]
    fn extracts_http_links_from_tags() {
        assert_eq!(
            extract_url("ouça em https://exemplo.com/faixa?x=1 agora").as_deref(),
            Some("https://exemplo.com/faixa?x=1")
        );
        assert_eq!(
            extract_url("http://exemplo.test/musica").as_deref(),
            Some("http://exemplo.test/musica")
        );
        assert!(extract_url("sem link").is_none());
    }
}
