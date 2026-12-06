//! Núcleo do Pedrada Player.
//!
//! Esta crate concentra as regras que não dependem de interface: modelo de
//! faixa, normalização de busca, leitura de metadados e varredura de pastas.
//! A ideia é que ela possa ser testada e evoluída sem abrir uma janela.

mod config;
mod cover;
mod player;
mod playlist;
mod resample;
mod scan;
mod stats;
mod text;
mod track;

pub use config::{
    config_dir, config_path, data_dir, stats_db_path, Config, RepeatMode, THEME_NAMES,
};
pub use cover::{detect_mime, find_sidecar_cover};
pub use player::{decoded_duration, AudioEngine, AudioError, AudioResult, Playback, PlaybackEvent};
pub use playlist::{FilterField, Playlist};
pub use scan::{read_track, scan_folder, AUDIO_EXTENSIONS};
pub use stats::{
    AlbumStat, ArtistStat, DailyStat, GenreStat, HourStat, ListeningStats, RecentPlay,
    StatsSummary, TrackStat, WeekdayStat, WEEKDAY_NAMES,
};
pub use text::{format_duration_long, format_time, normalize_text, parse_filename, text_bar};
pub use track::{Cover, Track};
