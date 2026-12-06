//! Testes de aceitação do binário: varredura, busca, estatísticas, migração e
//! atualização automática.
//!
//! Rodam contra o executável real (`CARGO_BIN_EXE_pedrada-app`), com fixtures
//! temporárias. O teste de atualização sobe um servidor HTTP local que imita a
//! API de releases do GitHub, sem tocar na internet.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

struct Fixture {
    directory: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("pasta temporária");
        let root = directory.path();
        let library = root.join("library");
        write_wav(
            &library
                .join("Album A")
                .join("01 - Primeira - Artista Um.wav"),
            0.4,
            440.0,
        );
        write_wav(
            &library
                .join("Album A")
                .join("02 - Segunda - Artista Um.wav"),
            0.4,
            523.25,
        );
        write_wav(
            &library
                .join("Album B")
                .join("03 - Terceira - Artista Dois.wav"),
            0.4,
            659.25,
        );
        write_wav(
            &library.join("oculta").join("04 - Oculta - Ninguem.wav"),
            0.2,
            783.99,
        );
        fs::write(library.join("notas.txt"), "não é áudio").expect("nota");

        let single = root.join("single");
        write_wav(&single.join("05 - Solta - Artista Tres.wav"), 0.4, 880.0);

        let fixture = Self { directory };
        seed_stats(&fixture.stats_db());
        seed_old_stats(&fixture.old_stats_db());
        fixture
    }

    fn root(&self) -> &Path {
        self.directory.path()
    }

    fn library(&self) -> PathBuf {
        self.root().join("library")
    }

    fn stats_db(&self) -> PathBuf {
        self.root().join("stats.db")
    }

    fn old_stats_db(&self) -> PathBuf {
        self.root().join("old-stats.db")
    }
}

/// Escreve um WAV PCM 16 bits mono com um seno curto.
fn write_wav(path: &Path, seconds: f64, frequency: f64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("criar pasta da fixture");
    }
    let rate = 8000u32;
    let samples = (rate as f64 * seconds) as u32;
    let mut data = Vec::with_capacity(samples as usize * 2);
    for index in 0..samples {
        let time = index as f64 / rate as f64;
        let value = (2.0 * std::f64::consts::PI * frequency * time).sin();
        data.extend_from_slice(&((value * 6000.0) as i16).to_le_bytes());
    }

    let mut file = Vec::with_capacity(44 + data.len());
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes()); // PCM
    file.extend_from_slice(&1u16.to_le_bytes()); // mono
    file.extend_from_slice(&rate.to_le_bytes());
    file.extend_from_slice(&(rate * 2).to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&(data.len() as u32).to_le_bytes());
    file.extend_from_slice(&data);
    fs::write(path, file).expect("escrever WAV");
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("relógio")
        .as_secs_f64()
}

fn create_plays_table(connection: &Connection, with_genre: bool) {
    let genre_column = if with_genre {
        "genre TEXT NOT NULL DEFAULT '',"
    } else {
        ""
    };
    connection
        .execute_batch(&format!(
            "CREATE TABLE plays (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL,
                {genre_column}
                started_at REAL NOT NULL,
                ended_at REAL,
                listened_seconds REAL NOT NULL DEFAULT 0,
                track_duration REAL NOT NULL DEFAULT 0,
                completed INTEGER NOT NULL DEFAULT 0
            );"
        ))
        .expect("criar tabela plays");
}

fn seed_stats(path: &Path) {
    let connection = Connection::open(path).expect("abrir banco de fixture");
    create_plays_table(&connection, true);
    let now = now();
    let rows = [
        (
            "Preta",
            "Hungria",
            "Atmosfera",
            "Rap",
            1800.0,
            now - 2.0 * 86400.0,
        ),
        (
            "Temporal",
            "Hungria",
            "Atmosfera",
            "Rap",
            900.0,
            now - 2.0 * 86400.0 - 400.0,
        ),
        (
            "Cidade Neon",
            "Luna Prado",
            "Horizonte",
            "Pop",
            600.0,
            now - 3.0 * 86400.0,
        ),
        (
            "Antiga demais",
            "Fulano",
            "Disco Velho",
            "",
            120.0,
            now - 60.0 * 86400.0,
        ),
    ];
    for (title, artist, album, genre, seconds, started) in rows {
        connection
            .execute(
                "INSERT INTO plays (track_path, title, artist, album, genre, started_at, \
                 ended_at, listened_seconds, track_duration, completed) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1)",
                params![
                    format!("/musicas/{title}.mp3"),
                    title,
                    artist,
                    album,
                    genre,
                    started,
                    started + seconds,
                    seconds,
                    seconds + 10.0
                ],
            )
            .expect("inserir audição");
    }
}

fn seed_old_stats(path: &Path) {
    let connection = Connection::open(path).expect("abrir banco antigo");
    create_plays_table(&connection, false);
    let now = now();
    connection
        .execute(
            "INSERT INTO plays (track_path, title, artist, album, started_at, ended_at, \
             listened_seconds, track_duration, completed) \
             VALUES ('/musicas/antiga.mp3', 'Antiga', 'Artista', 'Album', ?1, ?2, 12.0, 200.0, 1)",
            params![now - 100.0, now - 80.0],
        )
        .expect("inserir audição antiga");
}

// ---------------------------------------------------------------------------
// Execução e leitura de saída
// ---------------------------------------------------------------------------

fn app() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pedrada-app"))
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "processo falhou: {}\n{}",
        output.status,
        text(output)
    );
}

/// Valor de um campo do relatório de status (`Tempo ouvido .......  57 min`).
fn stat_field(output: &str, label: &str) -> String {
    output
        .lines()
        .find(|line| line.contains(label))
        .and_then(|line| line.rsplit_once(".."))
        .map(|(_, value)| value.trim().to_string())
        .unwrap_or_else(|| panic!("campo `{label}` não encontrado em:\n{output}"))
}

// ---------------------------------------------------------------------------
// Servidor de releases falso
// ---------------------------------------------------------------------------

/// Sobe um servidor local com uma release e devolve a URL da API.
fn fake_release(tag: &str, binary: &[u8], checksum: Option<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("porta local");
    let address = listener.local_addr().expect("endereço local");
    let base = format!("http://{address}");

    let (os, arch) = if cfg!(windows) {
        ("windows", "x86_64")
    } else {
        ("linux", "x86_64")
    };
    let extension = if cfg!(windows) { ".exe" } else { "" };
    let asset_name = format!("pedrada-player-{os}-{arch}{extension}");
    let checksum_name = format!("{asset_name}.sha256");
    let checksum_body = checksum.unwrap_or_else(|| {
        let digest = format!("{:x}", Sha256::digest(binary));
        format!("{digest}  {asset_name}")
    });

    let release_json = format!(
        r#"{{
            "tag_name": "{tag}",
            "body": "Notas de teste da versão {tag}.",
            "assets": [
                {{"name": "{asset_name}", "browser_download_url": "{base}/{asset_name}", "size": {size}}},
                {{"name": "{checksum_name}", "browser_download_url": "{base}/{checksum_name}", "size": {checksum_size}}}
            ]
        }}"#,
        size = binary.len(),
        checksum_size = checksum_body.len()
    );

    let served_binary = binary.to_vec();
    let asset_path = format!("/{asset_name}");
    let checksum_path = format!("/{checksum_name}");
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                continue;
            };
            let mut request = [0u8; 4096];
            let Ok(read) = stream.read(&mut request) else {
                continue;
            };
            let request = String::from_utf8_lossy(&request[..read]);
            let path = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");

            let response = if path == "/release.json" {
                (200, "application/json", release_json.as_bytes().to_vec())
            } else if path == asset_path {
                (200, "application/octet-stream", served_binary.clone())
            } else if path == checksum_path {
                (200, "text/plain", checksum_body.as_bytes().to_vec())
            } else {
                (404, "text/plain", b"nao encontrado".to_vec())
            };

            let (status, content_type, body) = response;
            let header = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&body);
        }
    });

    format!("{base}/release.json")
}

// ---------------------------------------------------------------------------
// Testes
// ---------------------------------------------------------------------------

#[test]
fn version_and_help_are_consistent() {
    let version = app().arg("--version").output().expect("executar --version");
    assert_success(&version);
    let version = text(&version);
    let expected = env!("CARGO_PKG_VERSION");
    assert!(
        version.contains(expected),
        "versão esperada {expected} em:\n{version}"
    );

    let help = app().arg("--help").output().expect("executar --help");
    assert_success(&help);
    let help = text(&help);
    assert!(help.contains("--update"));
    assert!(help.contains("--check-update"));
}

#[test]
fn scans_library_recursively() {
    let fixture = Fixture::new();
    let output = app()
        .arg(fixture.library())
        .output()
        .expect("executar varredura");
    assert_success(&output);
    let output = text(&output);

    assert!(output.contains("Faixas: 4"), "{output}");
    for title in ["Primeira", "Segunda", "Terceira", "Oculta"] {
        assert!(output.contains(title), "faltou {title} em:\n{output}");
    }
    assert!(!output.contains("notas.txt"));
}

#[test]
fn no_recursive_option_limits_depth() {
    let fixture = Fixture::new();
    let output = app()
        .arg(fixture.library())
        .arg("--no-recursive")
        .output()
        .expect("executar varredura não recursiva");
    assert_success(&output);
    let output = text(&output);

    assert!(
        output.contains("Faixas: 0"),
        "esperava 0 faixas na raiz:\n{output}"
    );
}

#[test]
fn no_recursive_option_still_finds_root_tracks() {
    let fixture = Fixture::new();
    let output = app()
        .arg(fixture.root().join("single"))
        .arg("--no-recursive")
        .output()
        .expect("executar varredura não recursiva com faixa na raiz");
    assert_success(&output);
    let output = text(&output);

    assert!(output.contains("Faixas: 1"), "{output}");
    assert!(output.contains("Solta"), "{output}");
}

#[test]
fn json_listing_is_valid_and_complete() {
    let fixture = Fixture::new();
    let output = app()
        .arg(fixture.root().join("single"))
        .arg("--json")
        .output()
        .expect("executar listagem JSON");
    assert_success(&output);

    let tracks: Vec<serde_json::Value> =
        serde_json::from_slice(&output.stdout).expect("JSON válido");
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0]["title"], "Solta");
    assert_eq!(tracks[0]["artist"], "Artista Tres");
    assert_eq!(tracks[0]["number"], 5);
}

#[test]
fn search_ignores_case_and_accents() {
    let fixture = Fixture::new();
    let output = app()
        .arg(fixture.library())
        .arg("--search")
        .arg("ARTISTA UM")
        .output()
        .expect("executar busca");
    assert_success(&output);
    let output = text(&output);
    assert!(output.contains("Faixas: 2"), "{output}");
    assert!(output.contains("Primeira"));
    assert!(output.contains("Segunda"));
    assert!(!output.contains("Terceira"));
}

#[test]
fn status_reports_seeded_totals() {
    let fixture = Fixture::new();
    let output = app()
        .arg("--stats")
        .arg(fixture.stats_db())
        .output()
        .expect("executar status");
    assert_success(&output);
    let output = text(&output);

    assert_eq!(stat_field(&output, "Músicas iniciadas"), "4");
    assert_eq!(stat_field(&output, "Tempo ouvido"), "57 min");
    assert_eq!(stat_field(&output, "Faixas diferentes"), "4");
    assert!(output.contains("Preta"));
    assert!(output.contains("Rap"));
}

#[test]
fn status_filters_by_period() {
    let fixture = Fixture::new();
    let output = app()
        .arg("--stats")
        .arg(fixture.stats_db())
        .arg("--days")
        .arg("7")
        .output()
        .expect("executar status com período");
    assert_success(&output);
    let output = text(&output);

    assert_eq!(stat_field(&output, "Músicas iniciadas"), "3");
    assert_eq!(stat_field(&output, "Tempo ouvido"), "55 min");
    assert!(!output.contains("Antiga demais"), "{output}");
}

#[test]
fn old_database_gains_genre_column() {
    let fixture = Fixture::new();
    let output = app()
        .arg("--stats")
        .arg(fixture.old_stats_db())
        .output()
        .expect("executar status em banco antigo");
    assert_success(&output);
    assert_eq!(stat_field(&text(&output), "Músicas iniciadas"), "1");

    let connection = Connection::open(fixture.old_stats_db()).expect("reabrir banco");
    let columns: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('plays') WHERE name = 'genre'",
            [],
            |row| row.get(0),
        )
        .expect("consultar colunas");
    assert_eq!(columns, 1, "a migração deve criar a coluna genre");
}

#[test]
fn update_check_reports_newer_version() {
    let api_url = fake_release("v9.9.9", b"binario novo", None);
    let output = app()
        .arg("--check-update")
        .env("PEDRADA_UPDATE_API", &api_url)
        .output()
        .expect("executar --check-update");
    assert_success(&output);
    let output = text(&output);
    assert!(
        output.contains("Atualização disponível: v9.9.9"),
        "{output}"
    );
    assert!(output.contains("--update"));
}

#[test]
fn update_check_reports_up_to_date() {
    let api_url = fake_release(&format!("v{}", env!("CARGO_PKG_VERSION")), b"atual", None);
    let output = app()
        .arg("--check-update")
        .env("PEDRADA_UPDATE_API", &api_url)
        .output()
        .expect("executar --check-update");
    assert_success(&output);
    assert!(text(&output).contains("já está na versão mais recente"));
}

#[cfg(unix)]
#[test]
fn update_installs_binary_after_checksum() {
    let binary = b"binario novo 9.9.9";
    let api_url = fake_release("v9.9.9", binary, None);
    let fixture = Fixture::new();
    let target = fixture.root().join("pedrada-player-test");
    fs::write(&target, b"binario antigo").expect("binário antigo");

    let output = app()
        .arg("--update")
        .env("PEDRADA_UPDATE_API", &api_url)
        .env("PEDRADA_UPDATE_TARGET", &target)
        .env("PEDRADA_UPDATE_NO_RESTART", "1")
        .output()
        .expect("executar --update");
    assert_success(&output);
    let output = text(&output);
    assert!(output.contains("Atualizado para v9.9.9"), "{output}");
    assert_eq!(
        fs::read(&target).expect("ler binário novo"),
        binary,
        "o binário deve ser substituído pelo conteúdo baixado"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&target)
            .expect("metadados")
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111, "o binário deve ficar executável");
    }
}

#[cfg(unix)]
#[test]
fn update_rejects_corrupted_checksum() {
    let wrong = "0".repeat(64);
    let release = fake_release("v9.9.9", b"binario novo", Some(format!("{wrong}  arquivo")));
    let fixture = Fixture::new();
    let target = fixture.root().join("pedrada-player-test");
    fs::write(&target, b"binario antigo").expect("binário antigo");

    let output = app()
        .arg("--update")
        .env("PEDRADA_UPDATE_API", &release)
        .env("PEDRADA_UPDATE_TARGET", &target)
        .env("PEDRADA_UPDATE_NO_RESTART", "1")
        .output()
        .expect("executar --update");
    assert!(!output.status.success(), "o checksum errado deve falhar");
    assert!(
        text(&output).contains("checksum não confere"),
        "{}",
        text(&output)
    );
    assert_eq!(
        fs::read(&target).expect("ler binário antigo"),
        b"binario antigo",
        "o executável não pode ser trocado quando o checksum falha"
    );
}
