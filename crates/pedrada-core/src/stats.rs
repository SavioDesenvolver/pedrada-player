use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Duration, Local};
use rusqlite::{params, Connection};
use serde::Serialize;

use crate::Track;

/// Nomes dos dias da semana na ordem usada pelo SQLite (`0` = domingo).
pub const WEEKDAY_NAMES: [&str; 7] = ["Dom", "Seg", "Ter", "Qua", "Qui", "Sex", "Sáb"];

/// Histórico de audição persistido em SQLite.
///
/// Cada linha da tabela `plays` é uma vez em que uma faixa começou a tocar.
/// `listened_seconds` só cresce enquanto o áudio avança de verdade.
pub struct ListeningStats {
    conn: Connection,
    play_id: Option<i64>,
    listened: f64,
    pending: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatsSummary {
    pub period_days: Option<u32>,
    pub plays: u64,
    pub seconds: f64,
    pub tracks: u64,
    pub days_active: u64,
    pub first_at: Option<f64>,
    pub last_at: Option<f64>,
    pub top_tracks: Vec<TrackStat>,
    pub top_artists: Vec<ArtistStat>,
    pub top_albums: Vec<AlbumStat>,
    pub top_genres: Vec<GenreStat>,
    pub hours: Vec<HourStat>,
    pub weekdays: Vec<WeekdayStat>,
    pub daily: Vec<DailyStat>,
    pub recent: Vec<RecentPlay>,
    pub peak_hour: Option<HourStat>,
    pub peak_weekday: Option<WeekdayStat>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackStat {
    pub title: String,
    pub artist: String,
    pub plays: u64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ArtistStat {
    pub artist: String,
    pub plays: u64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlbumStat {
    pub album: String,
    pub plays: u64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GenreStat {
    pub genre: String,
    pub plays: u64,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HourStat {
    pub hour: u8,
    pub seconds: f64,
    pub plays: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeekdayStat {
    pub weekday: u8,
    pub seconds: f64,
    pub plays: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DailyStat {
    pub date: String,
    pub seconds: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecentPlay {
    pub track_path: String,
    pub title: String,
    pub artist: String,
    pub started_at: f64,
    pub listened_seconds: f64,
    pub completed: bool,
}

impl ListeningStats {
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let conn = Connection::open(path)?;
        // Várias instâncias do player podem abrir o mesmo banco. O timeout
        // faz a segunda esperar a primeira liberar em vez de falhar na hora.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS plays (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 track_path TEXT NOT NULL,
                 title TEXT NOT NULL,
                 artist TEXT NOT NULL,
                 album TEXT NOT NULL,
                 genre TEXT NOT NULL DEFAULT '',
                 started_at REAL NOT NULL,
                 ended_at REAL,
                 listened_seconds REAL NOT NULL DEFAULT 0,
                 track_duration REAL NOT NULL DEFAULT 0,
                 completed INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS idx_plays_started ON plays(started_at);",
        )?;

        // Bancos criados antes da versão 2.0 não têm a coluna de gênero.
        if !has_column(&conn, "plays", "genre")? {
            conn.execute(
                "ALTER TABLE plays ADD COLUMN genre TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }

        // Se o programa foi fechado à força, encerra sessões antigas.
        conn.execute(
            "UPDATE plays SET ended_at = started_at + listened_seconds \
             WHERE ended_at IS NULL AND started_at < ?1",
            params![now() - 3600.0],
        )?;

        Ok(Self {
            conn,
            play_id: None,
            listened: 0.0,
            pending: 0.0,
        })
    }

    pub fn start_track(&mut self, track: &Track) -> rusqlite::Result<()> {
        self.finish(false)?;
        self.conn.execute(
            "INSERT INTO plays (track_path, title, artist, album, genre, \
             started_at, listened_seconds, track_duration) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)",
            params![
                track.path.to_string_lossy(),
                track.display_title(),
                track.display_artist(),
                track.album.as_str(),
                track.genre.as_str(),
                now(),
                track.duration.max(0.0),
            ],
        )?;
        self.play_id = Some(self.conn.last_insert_rowid());
        self.listened = 0.0;
        self.pending = 0.0;
        Ok(())
    }

    pub fn add_listened(&mut self, seconds: f64) -> rusqlite::Result<()> {
        if self.play_id.is_none() || seconds <= 0.0 {
            return Ok(());
        }
        self.listened += seconds;
        self.pending += seconds;
        if self.pending >= 15.0 {
            self.flush()?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> rusqlite::Result<()> {
        let Some(play_id) = self.play_id else {
            return Ok(());
        };
        self.pending = 0.0;
        self.conn.execute(
            "UPDATE plays SET listened_seconds = ?1 WHERE id = ?2",
            params![self.listened, play_id],
        )?;
        Ok(())
    }

    pub fn finish(&mut self, completed: bool) -> rusqlite::Result<()> {
        let Some(play_id) = self.play_id else {
            return Ok(());
        };
        self.flush()?;
        self.conn.execute(
            "UPDATE plays SET ended_at = ?1, completed = ?2 WHERE id = ?3",
            params![now(), completed as i32, play_id],
        )?;
        self.play_id = None;
        self.listened = 0.0;
        self.pending = 0.0;
        Ok(())
    }

    pub fn close(mut self) -> rusqlite::Result<()> {
        self.finish(false)
    }

    /// Agrega o histórico. `None` significa todo o período.
    pub fn summary(&self, days: Option<u32>) -> rusqlite::Result<StatsSummary> {
        // `--days 0` é tratado como "todo o período" (o mesmo que o Python).
        let days = days.filter(|days| *days > 0);
        let cutoff = cutoff_timestamp(days);
        let (plays, seconds, tracks, first_at, last_at): (i64, f64, i64, Option<f64>, Option<f64>) =
            self.conn.query_row(
                &format!(
                    "SELECT COUNT(*), COALESCE(SUM(listened_seconds), 0), \
                 COUNT(DISTINCT track_path), MIN(started_at), MAX(started_at) \
                 FROM plays {}",
                    where_sql(None)
                ),
                params![cutoff],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )?;

        let days_active: i64 = self.conn.query_row(
            &format!(
                "SELECT COUNT(DISTINCT strftime('%Y-%m-%d', started_at, 'unixepoch', 'localtime')) \
                 FROM plays {}",
                where_sql(None)
            ),
            params![cutoff],
            |row| row.get(0),
        )?;

        let top_tracks = self.query_tracks(cutoff)?;
        let top_artists = self.query_artists(cutoff)?;
        let top_albums = self.query_albums(cutoff)?;
        let top_genres = self.query_genres(cutoff)?;
        let hours = self.query_hours(cutoff)?;
        let weekdays = self.query_weekdays(cutoff)?;
        let daily = self.query_daily(days)?;
        let recent = self.query_recent(cutoff)?;

        let peak_hour = peak_by(&hours, |item| item.seconds);
        let peak_weekday = peak_by(&weekdays, |item| item.seconds);

        Ok(StatsSummary {
            period_days: days,
            plays: plays.max(0) as u64,
            seconds,
            tracks: tracks.max(0) as u64,
            days_active: days_active.max(0) as u64,
            first_at,
            last_at,
            top_tracks,
            top_artists,
            top_albums,
            top_genres,
            hours,
            weekdays,
            daily,
            recent,
            peak_hour,
            peak_weekday,
        })
    }

    fn query_tracks(&self, cutoff: Option<f64>) -> rusqlite::Result<Vec<TrackStat>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT title, artist, COUNT(*) AS plays, \
             COALESCE(SUM(listened_seconds), 0) AS seconds FROM plays {} \
             GROUP BY title, artist ORDER BY seconds DESC, plays DESC LIMIT 8",
            where_sql(None)
        ))?;
        let rows = statement.query_map(params![cutoff], |row| {
            Ok(TrackStat {
                title: row.get(0)?,
                artist: row.get(1)?,
                plays: row.get::<_, i64>(2)?.max(0) as u64,
                seconds: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    fn query_artists(&self, cutoff: Option<f64>) -> rusqlite::Result<Vec<ArtistStat>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT artist, COUNT(*) AS plays, \
             COALESCE(SUM(listened_seconds), 0) AS seconds FROM plays {} \
             GROUP BY artist ORDER BY seconds DESC, plays DESC LIMIT 8",
            where_sql(None)
        ))?;
        let rows = statement.query_map(params![cutoff], |row| {
            Ok(ArtistStat {
                artist: row.get(0)?,
                plays: row.get::<_, i64>(1)?.max(0) as u64,
                seconds: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    fn query_albums(&self, cutoff: Option<f64>) -> rusqlite::Result<Vec<AlbumStat>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT album, COUNT(*) AS plays, \
             COALESCE(SUM(listened_seconds), 0) AS seconds FROM plays {} \
             GROUP BY album ORDER BY seconds DESC, plays DESC LIMIT 8",
            where_sql(Some("album <> ''"))
        ))?;
        let rows = statement.query_map(params![cutoff], |row| {
            Ok(AlbumStat {
                album: row.get(0)?,
                plays: row.get::<_, i64>(1)?.max(0) as u64,
                seconds: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    fn query_genres(&self, cutoff: Option<f64>) -> rusqlite::Result<Vec<GenreStat>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT genre, COUNT(*) AS plays, \
             COALESCE(SUM(listened_seconds), 0) AS seconds FROM plays {} \
             GROUP BY genre ORDER BY seconds DESC, plays DESC LIMIT 8",
            where_sql(Some("genre <> ''"))
        ))?;
        let rows = statement.query_map(params![cutoff], |row| {
            Ok(GenreStat {
                genre: row.get(0)?,
                plays: row.get::<_, i64>(1)?.max(0) as u64,
                seconds: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    fn query_hours(&self, cutoff: Option<f64>) -> rusqlite::Result<Vec<HourStat>> {
        let mut hours: Vec<HourStat> = (0..24)
            .map(|hour| HourStat {
                hour,
                seconds: 0.0,
                plays: 0,
            })
            .collect();

        let mut statement = self.conn.prepare(&format!(
            "SELECT CAST(strftime('%H', started_at, 'unixepoch', 'localtime') AS INTEGER), \
             COALESCE(SUM(listened_seconds), 0), COUNT(*) FROM plays {} GROUP BY 1",
            where_sql(None)
        ))?;
        let rows = statement.query_map(params![cutoff], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (hour, seconds, plays) = row?;
            if (0..24).contains(&hour) {
                hours[hour as usize] = HourStat {
                    hour: hour as u8,
                    seconds,
                    plays: plays.max(0) as u64,
                };
            }
        }
        Ok(hours)
    }

    fn query_weekdays(&self, cutoff: Option<f64>) -> rusqlite::Result<Vec<WeekdayStat>> {
        let mut weekdays: Vec<WeekdayStat> = (0..7)
            .map(|weekday| WeekdayStat {
                weekday,
                seconds: 0.0,
                plays: 0,
            })
            .collect();

        let mut statement = self.conn.prepare(&format!(
            "SELECT CAST(strftime('%w', started_at, 'unixepoch', 'localtime') AS INTEGER), \
             COALESCE(SUM(listened_seconds), 0), COUNT(*) FROM plays {} GROUP BY 1",
            where_sql(None)
        ))?;
        let rows = statement.query_map(params![cutoff], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, f64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (weekday, seconds, plays) = row?;
            if (0..7).contains(&weekday) {
                weekdays[weekday as usize] = WeekdayStat {
                    weekday: weekday as u8,
                    seconds,
                    plays: plays.max(0) as u64,
                };
            }
        }
        Ok(weekdays)
    }

    fn query_daily(&self, days: Option<u32>) -> rusqlite::Result<Vec<DailyStat>> {
        let span = if days == Some(7) { 7 } else { 14 };
        let today = Local::now().date_naive();
        let first_day = today - Duration::days(span - 1);
        let first_timestamp = first_day
            .and_hms_opt(0, 0, 0)
            .and_then(|start| start.and_local_timezone(Local).earliest())
            .map(|start| start.timestamp() as f64)
            .unwrap_or(0.0);

        let mut daily: Vec<DailyStat> = (0..span)
            .map(|offset| DailyStat {
                date: (first_day + Duration::days(offset))
                    .format("%Y-%m-%d")
                    .to_string(),
                seconds: 0.0,
            })
            .collect();

        let mut statement = self.conn.prepare(
            "SELECT strftime('%Y-%m-%d', started_at, 'unixepoch', 'localtime'), \
             COALESCE(SUM(listened_seconds), 0) FROM plays \
             WHERE started_at >= ?1 GROUP BY 1",
        )?;
        let rows = statement.query_map(params![first_timestamp], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })?;
        for row in rows {
            let (date, seconds) = row?;
            if let Some(entry) = daily.iter_mut().find(|entry| entry.date == date) {
                entry.seconds = seconds;
            }
        }
        Ok(daily)
    }

    fn query_recent(&self, cutoff: Option<f64>) -> rusqlite::Result<Vec<RecentPlay>> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT track_path, title, artist, started_at, listened_seconds, completed \
             FROM plays {} ORDER BY started_at DESC LIMIT 12",
            where_sql(None)
        ))?;
        let rows = statement.query_map(params![cutoff], |row| {
            Ok(RecentPlay {
                track_path: row.get(0)?,
                title: row.get(1)?,
                artist: row.get(2)?,
                started_at: row.get(3)?,
                listened_seconds: row.get(4)?,
                completed: row.get::<_, i64>(5)? != 0,
            })
        })?;
        rows.collect()
    }
}

impl Drop for ListeningStats {
    fn drop(&mut self) {
        // Fecha a sessão aberta mesmo se o programa for encerrado sem `close`.
        let _ = self.finish(false);
    }
}

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn where_sql(extra: Option<&str>) -> String {
    match extra {
        Some(extra) => format!("WHERE (?1 IS NULL OR started_at >= ?1) AND {extra}"),
        None => "WHERE (?1 IS NULL OR started_at >= ?1)".to_string(),
    }
}

fn cutoff_timestamp(days: Option<u32>) -> Option<f64> {
    let days = days.filter(|days| *days > 0)?;
    let today = Local::now().date_naive();
    let start = today.and_hms_opt(0, 0, 0)? - Duration::days((days - 1) as i64);
    start
        .and_local_timezone(Local)
        .earliest()
        .map(|start| start.timestamp() as f64)
}

fn peak_by<T: Clone>(items: &[T], seconds: impl Fn(&T) -> f64) -> Option<T> {
    let mut best: Option<&T> = None;
    for item in items {
        if best.is_none_or(|current| seconds(item) > seconds(current)) {
            best = Some(item);
        }
    }
    best.filter(|item| seconds(item) > 0.0).cloned()
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rusqlite::Connection;
    use tempfile::TempDir;

    use super::*;

    fn sample_track(title: &str, artist: &str, album: &str, genre: &str) -> Track {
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

    #[test]
    fn records_and_summarizes_a_play() {
        let root = TempDir::new().unwrap();
        let mut stats = ListeningStats::open(root.path().join("stats.db")).unwrap();
        let track = sample_track("Preta", "Hungria", "Atmosfera", "Rap");

        stats.start_track(&track).unwrap();
        stats.add_listened(20.0).unwrap();
        stats.finish(true).unwrap();

        let summary = stats.summary(Some(30)).unwrap();

        assert_eq!(summary.plays, 1);
        assert_eq!(summary.seconds, 20.0);
        assert_eq!(summary.tracks, 1);
        assert_eq!(summary.days_active, 1);
        assert_eq!(summary.top_tracks[0].title, "Preta");
        assert_eq!(summary.top_artists[0].artist, "Hungria");
        assert_eq!(summary.top_albums[0].album, "Atmosfera");
        assert_eq!(summary.top_genres[0].genre, "Rap");
        assert_eq!(summary.recent.len(), 1);
        assert!(summary.recent[0].completed);
        assert!(summary.peak_hour.is_some());
        assert!(summary.peak_weekday.is_some());
        assert_eq!(summary.daily.len(), 14);

        let zero_days = stats.summary(Some(0)).unwrap();
        assert_eq!(zero_days.period_days, None);
        assert_eq!(zero_days.plays, 1);
    }

    #[test]
    fn sets_a_busy_timeout_for_concurrent_instances() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("stats.db");
        let stats = ListeningStats::open(&path).unwrap();
        let timeout: i64 = stats
            .conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .unwrap();
        assert_eq!(timeout, 5000);

        // Uma segunda instância também consegue abrir e ler o mesmo banco.
        let second = ListeningStats::open(&path).unwrap();
        assert_eq!(second.summary(None).unwrap().plays, 0);
    }

    #[test]
    fn migrates_database_without_genre_column() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("stats.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE plays (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL,
                started_at REAL NOT NULL,
                ended_at REAL,
                listened_seconds REAL NOT NULL DEFAULT 0,
                track_duration REAL NOT NULL DEFAULT 0,
                completed INTEGER NOT NULL DEFAULT 0
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO plays (track_path, title, artist, album, started_at, listened_seconds) \
             VALUES ('/musicas/antiga.mp3', 'Antiga', 'Artista', 'Album', ?1, 12.0)",
            params![now()],
        )
        .unwrap();
        drop(conn);

        let stats = ListeningStats::open(&path).unwrap();
        let summary = stats.summary(None).unwrap();

        assert_eq!(summary.plays, 1);
        assert_eq!(summary.top_genres.len(), 0);
    }

    #[test]
    fn period_filter_ignores_old_plays() {
        let root = TempDir::new().unwrap();
        let path = root.path().join("stats.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE plays (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL,
                genre TEXT NOT NULL DEFAULT '',
                started_at REAL NOT NULL,
                ended_at REAL,
                listened_seconds REAL NOT NULL DEFAULT 0,
                track_duration REAL NOT NULL DEFAULT 0,
                completed INTEGER NOT NULL DEFAULT 0
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO plays (track_path, title, artist, album, started_at, listened_seconds) \
             VALUES ('/musicas/antiga.mp3', 'Antiga', 'Artista', 'Album', ?1, 10.0)",
            params![now() - 8.0 * 86_400.0],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO plays (track_path, title, artist, album, started_at, listened_seconds) \
             VALUES ('/musicas/nova.mp3', 'Nova', 'Artista', 'Album', ?1, 10.0)",
            params![now()],
        )
        .unwrap();
        drop(conn);

        let stats = ListeningStats::open(&path).unwrap();
        let recent = stats.summary(Some(7)).unwrap();
        let all = stats.summary(None).unwrap();

        assert_eq!(recent.plays, 1);
        assert_eq!(recent.top_tracks[0].title, "Nova");
        assert_eq!(all.plays, 2);
    }
}
