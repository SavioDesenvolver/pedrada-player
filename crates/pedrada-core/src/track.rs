use std::path::{Path, PathBuf};

use serde::Serialize;

/// Capa de uma faixa, mantida como bytes para a interface decidir como exibir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cover {
    #[serde(skip)]
    pub data: Vec<u8>,
    pub mime: String,
}

/// Uma faixa de áudio carregada a partir de uma pasta local.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Track {
    pub path: PathBuf,
    pub number: Option<u32>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<Cover>,
    /// Link de origem lido das tags, usado no botão do Discord.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
}

impl Track {
    /// Título para exibição, com fallback para o nome do arquivo.
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            self.path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Faixa sem título")
        } else {
            &self.title
        }
    }

    /// Artista para exibição, com fallback amigável.
    pub fn display_artist(&self) -> &str {
        if self.artist.trim().is_empty() {
            "Artista desconhecido"
        } else {
            &self.artist
        }
    }

    /// Pasta que contém a faixa, usada para agrupar a biblioteca.
    pub fn parent(&self) -> Option<&Path> {
        self.path.parent()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track() -> Track {
        Track {
            path: PathBuf::from("/musicas/faixa.mp3"),
            number: None,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            genre: String::new(),
            duration: 0.0,
            cover: None,
            source_url: None,
        }
    }

    #[test]
    fn display_fallbacks() {
        let track = sample_track();
        assert_eq!(track.display_title(), "faixa");
        assert_eq!(track.display_artist(), "Artista desconhecido");
    }

    #[test]
    fn display_uses_tags_when_present() {
        let mut track = sample_track();
        track.title = "Título real".into();
        track.artist = "Artista real".into();
        assert_eq!(track.display_title(), "Título real");
        assert_eq!(track.display_artist(), "Artista real");
    }
}
