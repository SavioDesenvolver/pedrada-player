use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Paletas disponíveis, na mesma ordem do player Python.
pub const THEME_NAMES: [&str; 4] = ["Pedra", "Meia-noite", "Neon", "Claro"];

/// Modo de repetição salvo na configuração.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::All => "all",
            Self::One => "one",
        }
    }

    /// Interpreta `off`, `all` ou `one`; qualquer outro valor vira `off`.
    pub fn parse(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "all" | "tudo" => Self::All,
            "one" | "uma" => Self::One,
            _ => Self::Off,
        }
    }
}

/// Preferências do jogador, compatíveis com o `config.json` do Python.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: String,
    pub volume: u8,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    /// Versão que o usuário escolheu não instalar (aviso automático silenciado).
    pub ignored_version: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "Pedra".to_string(),
            volume: 80,
            shuffle: false,
            repeat: RepeatMode::Off,
            ignored_version: None,
        }
    }
}

impl Config {
    /// Corrige valores fora da faixa aceita, como o player Python faz ao abrir.
    pub fn normalized(mut self) -> Self {
        self.volume = self.volume.min(100);
        if !THEME_NAMES.contains(&self.theme.as_str()) {
            self.theme = "Pedra".to_string();
        }
        self.ignored_version = self
            .ignored_version
            .map(|version| version.trim().to_string())
            .filter(|version| !version.is_empty());
        self
    }

    /// Carrega o arquivo; qualquer erro resulta na configuração padrão.
    pub fn load(path: impl AsRef<Path>) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Self>(&text).ok())
            .unwrap_or_default()
            .normalized()
    }

    /// Salva de forma atômica, criando a pasta quando necessário.
    pub fn save(&self, path: impl AsRef<Path>) -> io::Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("tmp");
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(&temporary, text)?;
        fs::rename(temporary, path)
    }
}

/// Pasta de configuração: `~/.config/pedrada-player` no Linux e
/// `%APPDATA%\pedrada-player` no Windows.
pub fn config_dir() -> PathBuf {
    let base = if cfg!(windows) {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."))
    };

    base.join("pedrada-player")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Pasta de dados: `~/.local/share/pedrada-player` no Linux e
/// `%LOCALAPPDATA%\pedrada-player` no Windows.
pub fn data_dir() -> PathBuf {
    let base = if cfg!(windows) {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| env::var_os("USERPROFILE").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
            .unwrap_or_else(|| PathBuf::from("."))
    };

    base.join("pedrada-player")
}

/// Caminho do banco de estatísticas, respeitando `PEDRADA_STATS_DB` como o
/// player Python.
pub fn stats_db_path() -> PathBuf {
    env::var_os("PEDRADA_STATS_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir().join("stats.db"))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn defaults_match_the_python_player() {
        let config = Config::default();
        assert_eq!(config.theme, "Pedra");
        assert_eq!(config.volume, 80);
        assert!(!config.shuffle);
        assert_eq!(config.repeat, RepeatMode::Off);
        assert_eq!(config.ignored_version, None);
    }

    #[test]
    fn loads_missing_fields_and_clamps_volume() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("config.json");
        fs::write(&path, r#"{"theme":"Neon","volume":180}"#).unwrap();

        let config = Config::load(&path);

        assert_eq!(config.theme, "Neon");
        assert_eq!(config.volume, 100);
        assert!(!config.shuffle);
        assert_eq!(config.repeat, RepeatMode::Off);
    }

    #[test]
    fn invalid_theme_falls_back_to_pedra() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("config.json");
        fs::write(&path, r#"{"theme":"Inventado","volume":40}"#).unwrap();

        let config = Config::load(&path);

        assert_eq!(config.theme, "Pedra");
        assert_eq!(config.volume, 40);
    }

    #[test]
    fn saves_and_loads_roundtrip() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("nested/config.json");
        let config = Config {
            theme: "Claro".to_string(),
            volume: 55,
            shuffle: true,
            repeat: RepeatMode::All,
            ignored_version: Some("v2.2.0".to_string()),
        };

        config.save(&path).unwrap();
        let loaded = Config::load(&path);

        assert_eq!(loaded, config);
        assert!(path.exists());
    }

    #[test]
    fn normalizes_an_empty_ignored_version() {
        let config = Config {
            ignored_version: Some("   ".to_string()),
            ..Config::default()
        }
        .normalized();

        assert_eq!(config.ignored_version, None);
    }
}
