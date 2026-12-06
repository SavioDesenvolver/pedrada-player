use crate::text::normalize_text;
use crate::Track;

/// Campo usado pela busca da playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterField {
    #[default]
    All,
    Title,
    Artist,
    Album,
}

impl FilterField {
    pub const LABELS: [&'static str; 4] = ["Tudo", "Título", "Artista", "Álbum"];

    pub fn from_label(label: &str) -> Self {
        match label {
            "Título" => Self::Title,
            "Artista" => Self::Artist,
            "Álbum" => Self::Album,
            _ => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Tudo",
            Self::Title => "Título",
            Self::Artist => "Artista",
            Self::Album => "Álbum",
        }
    }
}

/// Playlist com busca e filtro, sem depender de interface gráfica.
#[derive(Debug, Clone)]
pub struct Playlist {
    tracks: Vec<Track>,
    query: String,
    field: FilterField,
    visible: Vec<usize>,
}

impl Playlist {
    pub fn new(tracks: Vec<Track>) -> Self {
        let mut playlist = Self {
            tracks,
            query: String::new(),
            field: FilterField::All,
            visible: Vec::new(),
        };
        playlist.refresh();
        playlist
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn field(&self) -> FilterField {
        self.field
    }

    pub fn visible_indices(&self) -> &[usize] {
        &self.visible
    }

    pub fn visible_tracks(&self) -> impl Iterator<Item = &Track> {
        self.visible
            .iter()
            .filter_map(|&index| self.tracks.get(index))
    }

    pub fn is_visible(&self, index: usize) -> bool {
        self.visible.binary_search(&index).is_ok()
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.refresh();
    }

    pub fn set_field(&mut self, field: FilterField) {
        self.field = field;
        self.refresh();
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.field = FilterField::All;
        self.refresh();
    }

    fn refresh(&mut self) {
        let query = normalize_text(self.query.trim());
        self.visible = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| Self::matches(track, &query, self.field))
            .map(|(index, _)| index)
            .collect();
    }

    fn matches(track: &Track, query: &str, field: FilterField) -> bool {
        if query.is_empty() {
            return true;
        }

        let haystack = match field {
            FilterField::Title => track.display_title().to_string(),
            FilterField::Artist => track.display_artist().to_string(),
            FilterField::Album => track.album.clone(),
            FilterField::All => format!(
                "{} {} {} {} {}",
                track.display_title(),
                track.display_artist(),
                track.album,
                track.genre,
                track
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
            ),
        };

        normalize_text(&haystack).contains(query)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn track(title: &str, artist: &str, album: &str, genre: &str) -> Track {
        Track {
            path: PathBuf::from(format!("/musicas/{title}.mp3")),
            number: Some(1),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            genre: genre.to_string(),
            duration: 200.0,
            cover: None,
            source_url: None,
        }
    }

    fn playlist() -> Playlist {
        Playlist::new(vec![
            track("Preta", "Hungria", "Atmosfera", "Rap"),
            track("Música Ação", "João Carlos", "Horizonte", "MPB"),
            track("Temporal", "Hungria", "Atmosfera", "Rap"),
        ])
    }

    #[test]
    fn starts_with_every_track_visible() {
        let playlist = playlist();
        assert_eq!(playlist.visible_indices(), &[0, 1, 2]);
        assert_eq!(playlist.visible_tracks().count(), 3);
    }

    #[test]
    fn search_is_accent_insensitive_and_global() {
        let mut playlist = playlist();
        playlist.set_query("musica acao");
        assert_eq!(playlist.visible_indices(), &[1]);

        playlist.set_query("hungria");
        assert_eq!(playlist.visible_indices(), &[0, 2]);
    }

    #[test]
    fn search_respects_the_selected_field() {
        let mut playlist = playlist();
        playlist.set_field(FilterField::Title);
        playlist.set_query("hungria");
        assert!(playlist.visible_indices().is_empty());

        playlist.set_query("preta");
        assert_eq!(playlist.visible_indices(), &[0]);

        playlist.set_field(FilterField::Album);
        playlist.set_query("atmosfera");
        assert_eq!(playlist.visible_indices(), &[0, 2]);
    }

    #[test]
    fn clear_restores_all_tracks() {
        let mut playlist = playlist();
        playlist.set_query("temporal");
        playlist.set_field(FilterField::Artist);
        playlist.clear();

        assert_eq!(playlist.query(), "");
        assert_eq!(playlist.field(), FilterField::All);
        assert_eq!(playlist.visible_indices(), &[0, 1, 2]);
    }

    #[test]
    fn visible_indices_keep_the_original_order() {
        let mut playlist = playlist();
        playlist.set_query("a");
        assert!(playlist
            .visible_indices()
            .windows(2)
            .all(|pair| pair[0] < pair[1]));
    }
}
