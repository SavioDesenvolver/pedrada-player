use std::path::Path;

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Minúsculas e sem acentos, para busca tolerante a digitação.
pub fn normalize_text(text: &str) -> String {
    text.to_lowercase()
        .nfkd()
        .filter(|character| !is_combining_mark(*character))
        .collect()
}

/// Fallback para arquivos sem tags: `01 - Título - Artista.mp3`.
pub fn parse_filename(filename: &str) -> (Option<u32>, String, String) {
    let base = Path::new(filename)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(filename);

    let (number, rest) = match split_track_number(base) {
        Some((number, rest)) => (Some(number), rest),
        None => (None, base),
    };

    let (title, artist) = split_title_artist(rest);
    (number, title, artist)
}

fn split_track_number(base: &str) -> Option<(u32, &str)> {
    let mut digits_end = 0;
    let mut digits = 0;

    for (index, character) in base.char_indices() {
        if character.is_ascii_digit() && digits < 3 {
            digits += 1;
            digits_end = index + character.len_utf8();
        } else {
            break;
        }
    }

    if digits == 0 {
        return None;
    }

    let rest = &base[digits_end..];
    let trimmed = rest.trim_start_matches(['-', '_', '.', ' ']);
    if trimmed.len() == rest.len() {
        return None;
    }

    let number = base[..digits_end].parse().ok()?;
    Some((number, trimmed))
}

fn split_title_artist(rest: &str) -> (String, String) {
    let split = rest.rsplit_once(" - ").or_else(|| rest.rsplit_once('-'));

    match split {
        Some((title, artist)) => (title.trim().to_string(), artist.trim().to_string()),
        None => (rest.trim().to_string(), String::new()),
    }
}

/// Formata segundos como `m:ss`, igual ao player Python.
pub fn format_time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Formata segundos para o painel de status (ex.: `2 h 07 min`).
pub fn format_duration_long(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;

    if hours > 0 {
        format!("{hours} h {minutes:02} min")
    } else if minutes > 0 {
        format!("{minutes} min")
    } else {
        format!("{secs} s")
    }
}

/// Barra de texto do relatório de terminal, igual à do player Python.
pub fn text_bar(value: f64, maximum: f64, width: usize) -> String {
    if maximum <= 0.0 {
        return "·".repeat(width);
    }
    let filled = ((width as f64 * value / maximum).round() as usize).clamp(0, width);
    format!("{}{}", "█".repeat(filled), "·".repeat(width - filled))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_removes_accents_and_case() {
        assert_eq!(normalize_text("Música AÇÃO"), "musica acao");
        assert_eq!(normalize_text("João Carlos"), "joao carlos");
    }

    #[test]
    fn parse_numbered_filename() {
        let (number, title, artist) = parse_filename("01 - Título - Artista.mp3");
        assert_eq!(number, Some(1));
        assert_eq!(title, "Título");
        assert_eq!(artist, "Artista");
    }

    #[test]
    fn parse_numbered_filename_with_dot() {
        let (number, title, artist) = parse_filename("07. Faixa.mp3");
        assert_eq!(number, Some(7));
        assert_eq!(title, "Faixa");
        assert_eq!(artist, "");
    }

    #[test]
    fn parse_filename_without_number() {
        let (number, title, artist) = parse_filename("sem-numero.mp3");
        assert_eq!(number, None);
        assert_eq!(title, "sem");
        assert_eq!(artist, "numero");
    }

    #[test]
    fn format_time_matches_player() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(9.9), "0:09");
        assert_eq!(format_time(214.0), "3:34");
    }

    #[test]
    fn format_duration_long_matches_player() {
        assert_eq!(format_duration_long(30.0), "30 s");
        assert_eq!(format_duration_long(180.0), "3 min");
        assert_eq!(format_duration_long(7620.0), "2 h 07 min");
    }

    #[test]
    fn text_bar_matches_player() {
        assert_eq!(text_bar(30.0, 60.0, 10), "█████·····");
        assert_eq!(text_bar(60.0, 60.0, 4), "████");
        assert_eq!(text_bar(0.0, 60.0, 3), "···");
        // Sem máximo conhecido, a barra fica toda apagada.
        assert_eq!(text_bar(10.0, 0.0, 5), "·····");
        // Valores fora da faixa não estouram a largura.
        assert_eq!(text_bar(120.0, 60.0, 4), "████");
        assert_eq!(text_bar(-5.0, 60.0, 4), "····");
    }
}
