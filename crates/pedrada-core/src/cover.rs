use std::fs;
use std::path::Path;

use crate::track::Cover;

/// Descobre o tipo da imagem pela assinatura dos bytes, sem depender da extensão.
pub fn detect_mime(data: &[u8]) -> &'static str {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "image/webp"
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        "image/gif"
    } else if data.starts_with(b"BM") {
        "image/bmp"
    } else {
        "application/octet-stream"
    }
}

/// Fallback local para quando a música não tem capa embutida.
///
/// A ordem segue o player Python: primeiro arquivos com o mesmo nome da faixa,
/// depois `cover.jpg`, `folder.jpg` e `cover.png` na pasta.
pub fn find_sidecar_cover(audio_path: &Path) -> Option<Cover> {
    let mut candidates: Vec<_> = ["webp", "jpg", "jpeg", "png"]
        .into_iter()
        .map(|extension| audio_path.with_extension(extension))
        .collect();

    if let Some(parent) = audio_path.parent() {
        candidates.extend(
            ["cover.jpg", "folder.jpg", "cover.png"]
                .into_iter()
                .map(|name| parent.join(name)),
        );
    }

    for candidate in candidates {
        let Ok(data) = fs::read(&candidate) else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        return Some(Cover {
            mime: detect_mime(&data).to_string(),
            data,
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_image_signatures() {
        assert_eq!(detect_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(detect_mime(b"\x89PNG\r\n\x1a\nrest"), "image/png");
        assert_eq!(detect_mime(b"RIFF1234WEBP"), "image/webp");
        assert_eq!(detect_mime(b"GIF89a..."), "image/gif");
        assert_eq!(detect_mime(b"BM...."), "image/bmp");
        assert_eq!(detect_mime(b"unknown"), "application/octet-stream");
    }
}
