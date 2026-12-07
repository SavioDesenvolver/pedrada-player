use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use pedrada_core::{
    format_duration_long, format_time, scan_folder, text_bar, AudioEngine, FilterField,
    ListeningStats, PlaybackEvent, Playlist, RepeatMode, StatsSummary, WEEKDAY_NAMES,
};

mod discord;
mod engine;
mod gui;
mod updater;

pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Marcado pelo tratador de Ctrl+C para encerrar o `--play` com limpeza.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
fn install_interrupt_handler() {
    extern "C" fn handle(_signal: libc::c_int) {
        INTERRUPTED.store(true, Ordering::SeqCst);
    }

    for signal in [libc::SIGINT, libc::SIGTERM] {
        // `signal` basta para um app de terminal; o tratador só troca um
        // atômico, operação segura dentro de um sinal.
        unsafe {
            libc::signal(signal, handle as *const () as libc::sighandler_t);
        }
    }
}

#[cfg(windows)]
fn install_interrupt_handler() {
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

    unsafe extern "system" fn handle(_event: u32) -> i32 {
        INTERRUPTED.store(true, Ordering::SeqCst);
        1
    }

    unsafe {
        SetConsoleCtrlHandler(Some(handle), 1);
    }
}

struct FolderOptions {
    recursive: bool,
    json: bool,
    search: Option<String>,
    field: FilterField,
    play: bool,
    volume: u8,
    shuffle: bool,
    repeat: RepeatMode,
    record: Option<PathBuf>,
}

fn main() {
    let mut folder: Option<PathBuf> = None;
    let mut stats_db: Option<PathBuf> = None;
    let mut status = false;
    let mut days: Option<u32> = None;
    let mut search: Option<String> = None;
    let mut field = FilterField::All;
    let mut json = false;
    let mut recursive = true;
    let mut play = false;
    let mut gui = false;
    let mut volume = 80u8;
    let mut shuffle = false;
    let mut repeat = RepeatMode::Off;
    let mut record: Option<PathBuf> = None;
    let mut check_update = false;
    let mut update = false;

    let mut args = env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--version" | "-V" => {
                println!("Pedrada Player {APP_VERSION}");
                return;
            }
            "--json" => json = true,
            "--check-update" => check_update = true,
            "--update" => update = true,
            "--no-recursive" => recursive = false,
            "--play" => play = true,
            "--gui" => gui = true,
            "--shuffle" => shuffle = true,
            "--volume" => match args.next().and_then(|value| value.parse::<u8>().ok()) {
                Some(value) => volume = value.min(100),
                None => {
                    eprintln!("--volume exige um número de 0 a 100");
                    process::exit(2);
                }
            },
            "--repeat" => match args.next() {
                Some(value) => repeat = RepeatMode::parse(&value),
                None => {
                    eprintln!("--repeat exige off, all ou one");
                    process::exit(2);
                }
            },
            "--record" => match args.next() {
                Some(path) => record = Some(PathBuf::from(path)),
                None => {
                    eprintln!("--record exige o caminho do banco de estatísticas");
                    process::exit(2);
                }
            },
            "--stats" => match args.next() {
                Some(path) => stats_db = Some(PathBuf::from(path)),
                None => {
                    eprintln!("--stats exige o caminho do banco");
                    process::exit(2);
                }
            },
            "--status" => status = true,
            "--days" => match args.next().and_then(|value| value.parse().ok()) {
                Some(value) => days = Some(value),
                None => {
                    eprintln!("--days exige um número inteiro");
                    process::exit(2);
                }
            },
            "--search" => match args.next() {
                Some(value) => search = Some(value),
                None => {
                    eprintln!("--search exige um texto");
                    process::exit(2);
                }
            },
            "--field" => match args.next() {
                Some(value) => field = FilterField::from_label(&value),
                None => {
                    eprintln!("--field exige Tudo, Título, Artista ou Álbum");
                    process::exit(2);
                }
            },
            "--help" | "-h" => {
                print_usage();
                return;
            }
            _ if argument.starts_with('-') => {
                eprintln!("Opção desconhecida: {argument}");
                print_usage();
                process::exit(2);
            }
            _ => folder = Some(PathBuf::from(argument)),
        }
    }

    if check_update {
        check_for_updates();
        return;
    }

    if update {
        install_update();
        return;
    }

    if status {
        show_stats(&pedrada_core::stats_db_path(), days, json);
        return;
    }

    if let Some(path) = stats_db {
        show_stats(&path, days, json);
        return;
    }

    if gui || folder.is_none() {
        // Sem pasta informada, abre a biblioteca padrão `pedrada_downloads`
        // ao lado do executável, como o player Python faz.
        let folder = folder.or_else(default_music_folder);
        if let Err(error) = gui::run(folder) {
            eprintln!("Não foi possível abrir a interface: {error}");
            process::exit(1);
        }
        return;
    }

    let folder = folder.expect("pasta informada");
    show_folder(
        &folder,
        FolderOptions {
            recursive,
            json,
            search,
            field,
            play,
            volume,
            shuffle,
            repeat,
            record,
        },
    );
}

/// Consulta o GitHub e informa se há uma versão nova.
fn check_for_updates() {
    println!("Pedrada Player {APP_VERSION}");
    match updater::check() {
        Ok(Some(release)) => {
            println!(
                "Atualização disponível: {} (versão atual {APP_VERSION}).\n{}",
                release.tag,
                release.notes.trim()
            );
            println!("Use `--update` para instalar.");
        }
        Ok(None) => println!("Você já está na versão mais recente."),
        Err(error) => {
            eprintln!("Não foi possível verificar atualizações: {error}");
            process::exit(1);
        }
    }
}

/// Baixa e instala a release mais recente publicada no GitHub.
fn install_update() {
    println!("Verificando atualizações do Pedrada Player…");
    let release = match updater::check() {
        Ok(Some(release)) => release,
        Ok(None) => {
            println!("Você já está na versão mais recente ({APP_VERSION}).");
            return;
        }
        Err(error) => {
            eprintln!("Não foi possível verificar atualizações: {error}");
            process::exit(1);
        }
    };

    println!("Baixando {}…", release.tag);
    match updater::install(&release) {
        Ok(outcome) => {
            println!(
                "Atualizado para {}.\n{}",
                release.tag,
                match outcome {
                    updater::InstallOutcome::Replaced => "Reinicie o app para usar a versão nova.",
                    updater::InstallOutcome::Scheduled =>
                        "O app será reiniciado quando esta janela fechar.",
                }
            );
        }
        Err(error) => {
            eprintln!("Falha ao atualizar: {error}");
            process::exit(1);
        }
    }
}

/// Pasta `pedrada_downloads` ao lado do executável, quando ela existe.
///
/// É o mesmo padrão do player Python: um executável portátil pode viajar com
/// a biblioteca ao lado, e a pasta só é aberta quando realmente existe.
fn default_music_folder() -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let folder = executable.parent()?.join("pedrada_downloads");
    folder.is_dir().then_some(folder)
}

fn show_folder(folder: &PathBuf, options: FolderOptions) {
    let mut playlist = Playlist::new(scan_folder(folder, options.recursive));
    playlist.set_field(options.field);
    if let Some(search) = options.search.as_deref() {
        playlist.set_query(search);
    }

    if options.play {
        play_playlist(playlist, &options);
        return;
    }

    if options.json {
        print_json(&playlist.visible_tracks().collect::<Vec<_>>());
        return;
    }

    println!("Pasta: {}", folder.display());
    if let Some(search) = options.search.as_deref() {
        println!("Busca: \"{search}\" · {}", options.field.label());
    }

    let total_seconds: f64 = playlist.visible_tracks().map(|track| track.duration).sum();
    println!(
        "Faixas: {} · duração total: {}",
        playlist.visible_tracks().count(),
        format_duration_long(total_seconds)
    );

    if playlist.visible_tracks().next().is_none() {
        println!("Nenhuma faixa encontrada.");
        return;
    }

    for track in playlist.visible_tracks() {
        let number = track
            .number
            .map(|number| format!("{number:02} · "))
            .unwrap_or_default();
        println!(
            "{number}{} — {} ({})",
            track.display_title(),
            track.display_artist(),
            format_time(track.duration)
        );
    }
}

fn show_stats(path: &PathBuf, days: Option<u32>, json: bool) {
    let stats = match ListeningStats::open(path) {
        Ok(stats) => stats,
        Err(error) => {
            eprintln!("Não foi possível abrir {}: {error}", path.display());
            process::exit(1);
        }
    };

    let summary = match stats.summary(days) {
        Ok(summary) => summary,
        Err(error) => {
            eprintln!("Não foi possível ler as estatísticas: {error}");
            process::exit(1);
        }
    };

    if json {
        print_json(&summary);
    } else {
        print_stats(&summary);
    }
}

/// Relatório de audição no terminal, no mesmo formato do player Python.
fn print_stats(summary: &StatsSummary) {
    let period = summary
        .period_days
        .map(|days| format!("últimos {days} dias"))
        .unwrap_or_else(|| "todo o período".to_string());

    println!();
    println!("  PEDRADA PLAYER · STATUS — {period}");
    println!("  {}", "─".repeat(58));
    if summary.plays == 0 {
        println!("  Nenhuma música registrada ainda. Toque algo no player primeiro.");
        println!();
        return;
    }

    println!(
        "  Tempo ouvido ....... {:>14}",
        format_duration_long(summary.seconds)
    );
    println!("  Músicas iniciadas .. {:>14}", summary.plays);
    println!("  Faixas diferentes .. {:>14}", summary.tracks);
    println!("  Dias com audição ... {:>14}", summary.days_active);
    if let Some(first_at) = summary.first_at {
        let first = chrono::DateTime::from_timestamp(first_at as i64, 0)
            .map(|date| {
                date.with_timezone(&chrono::Local)
                    .format("%d/%m/%Y %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| "--".to_string());
        println!("  Primeiro registro .. {first:>14}");
    }

    print_top_tracks(summary);
    print_top_artists(summary);
    print_top_albums(summary);
    print_top_genres(summary);
    print_hours(summary);
    print_weekdays(summary);
    print_recent(summary);
}

fn print_top_tracks(summary: &StatsSummary) {
    println!("\n  MÚSICAS MAIS OUVIDAS");
    if summary.top_tracks.is_empty() {
        println!("  (sem dados)");
        return;
    }
    let maximum = summary.top_tracks[0].seconds.max(1.0);
    for (position, track) in summary.top_tracks.iter().enumerate() {
        println!("  {:>2}. {} — {}", position + 1, track.title, track.artist);
        println!(
            "      {}× · {}  {}",
            track.plays,
            format_duration_long(track.seconds),
            text_bar(track.seconds, maximum, 18)
        );
    }
}

fn print_top_artists(summary: &StatsSummary) {
    println!("\n  ARTISTAS MAIS OUVIDOS");
    if summary.top_artists.is_empty() {
        println!("  (sem dados)");
        return;
    }
    let maximum = summary.top_artists[0].seconds.max(1.0);
    for (position, artist) in summary.top_artists.iter().enumerate() {
        println!(
            "  {:>2}. {}  {}  {}",
            position + 1,
            artist.artist,
            format_duration_long(artist.seconds),
            text_bar(artist.seconds, maximum, 18)
        );
    }
}

fn print_top_albums(summary: &StatsSummary) {
    println!("\n  ÁLBUNS MAIS OUVIDOS");
    if summary.top_albums.is_empty() {
        println!("  (sem dados)");
        return;
    }
    let maximum = summary.top_albums[0].seconds.max(1.0);
    for (position, album) in summary.top_albums.iter().enumerate() {
        println!(
            "  {:>2}. {}  {}  {}",
            position + 1,
            album.album,
            format_duration_long(album.seconds),
            text_bar(album.seconds, maximum, 18)
        );
    }
}

fn print_top_genres(summary: &StatsSummary) {
    println!("\n  GÊNEROS MAIS OUVIDOS");
    if summary.top_genres.is_empty() {
        println!("  (sem dados)");
        return;
    }
    let maximum = summary.top_genres[0].seconds.max(1.0);
    for (position, genre) in summary.top_genres.iter().enumerate() {
        println!(
            "  {:>2}. {}  {}  {}",
            position + 1,
            genre.genre,
            format_duration_long(genre.seconds),
            text_bar(genre.seconds, maximum, 18)
        );
    }
}

fn print_hours(summary: &StatsSummary) {
    println!("\n  HORÁRIOS EM QUE VOCÊ MAIS OUVE");
    if let Some(peak) = &summary.peak_hour {
        println!(
            "  Pico: {:02}h com {}",
            peak.hour,
            format_duration_long(peak.seconds)
        );
    }
    let maximum = summary
        .hours
        .iter()
        .map(|hour| hour.seconds)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    for hour in &summary.hours {
        if hour.seconds > 0.0 {
            println!(
                "  {:02}h  {}  {}",
                hour.hour,
                text_bar(hour.seconds, maximum, 28),
                format_duration_long(hour.seconds)
            );
        }
    }
}

fn print_weekdays(summary: &StatsSummary) {
    println!("\n  DIAS DA SEMANA");
    if let Some(peak) = &summary.peak_weekday {
        println!("  Pico: {}", WEEKDAY_NAMES[peak.weekday as usize]);
    }
    let maximum = summary
        .weekdays
        .iter()
        .map(|weekday| weekday.seconds)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    for weekday in &summary.weekdays {
        println!(
            "  {:<3}  {}  {}",
            WEEKDAY_NAMES[weekday.weekday as usize],
            text_bar(weekday.seconds, maximum, 28),
            format_duration_long(weekday.seconds)
        );
    }
}

fn print_recent(summary: &StatsSummary) {
    println!("\n  HISTÓRICO RECENTE");
    for item in &summary.recent {
        let when = chrono::DateTime::from_timestamp(item.started_at as i64, 0)
            .map(|date| {
                date.with_timezone(&chrono::Local)
                    .format("%d/%m %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| "--".to_string());
        println!(
            "  {}  {} — {}  ({})",
            when,
            item.title,
            item.artist,
            format_duration_long(item.listened_seconds)
        );
    }
    println!();
}

fn print_json(value: &impl serde::Serialize) {
    match serde_json::to_string_pretty(value) {
        Ok(text) => println!("{text}"),
        Err(error) => {
            eprintln!("Não foi possível gerar o JSON: {error}");
            process::exit(1);
        }
    }
}

fn play_playlist(playlist: Playlist, options: &FolderOptions) {
    let tracks: Vec<_> = playlist.visible_tracks().cloned().collect();
    if tracks.is_empty() {
        println!("Nenhuma faixa encontrada.");
        return;
    }

    let total = tracks.len();
    let mut engine = match AudioEngine::new(tracks, options.volume, options.shuffle, options.repeat)
    {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("{error}");
            process::exit(1);
        }
    };

    let mut stats = match options.record.as_deref() {
        Some(path) => match ListeningStats::open(path) {
            Ok(stats) => Some(stats),
            Err(error) => {
                eprintln!("Não foi possível abrir {}: {error}", path.display());
                process::exit(1);
            }
        },
        None => None,
    };

    if let Err(error) = engine.play_first() {
        eprintln!("{error}");
        process::exit(1);
    }
    begin_stats_session(stats.as_mut(), &engine);

    println!(
        "Tocando {total} faixa(s) · volume {}% · aleatório {} · repetição {}",
        options.volume,
        if options.shuffle {
            "ligado"
        } else {
            "desligado"
        },
        options.repeat.label()
    );
    print_now_playing(&engine);

    install_interrupt_handler();
    let mut last_position = 0.0;
    loop {
        if INTERRUPTED.load(Ordering::Relaxed) {
            if let Some(stats) = stats.as_mut() {
                let _ = stats.finish(false);
            }
            println!("\nInterrompido. Estatísticas salvas.");
            break;
        }

        if let Some(event) = engine.update() {
            println!();
            if let Some(stats) = stats.as_mut() {
                let _ = stats.finish(true);
            }

            match event {
                PlaybackEvent::Started(_) => {
                    begin_stats_session(stats.as_mut(), &engine);
                    last_position = 0.0;
                    print_now_playing(&engine);
                }
                PlaybackEvent::Ended => {
                    println!("Fim da playlist.");
                    break;
                }
            }
        }

        let position = engine.position().as_secs_f64();
        if let Some(stats) = stats.as_mut() {
            let delta = position - last_position;
            // Ignora saltos e travadas, como o `_tick` do Python.
            if delta > 0.0 && delta <= 1.5 {
                let _ = stats.add_listened(delta);
            }
        }
        last_position = position;

        let duration = engine
            .current_track()
            .map(|track| track.duration)
            .unwrap_or(0.0);
        print!(
            "\r  {} / {}  ",
            format_time(position),
            format_time(duration)
        );
        let _ = io::stdout().flush();

        thread::sleep(Duration::from_millis(200));
    }
}

fn begin_stats_session(stats: Option<&mut ListeningStats>, engine: &AudioEngine) {
    let Some(stats) = stats else {
        return;
    };
    if let Some(track) = engine.current_track() {
        let _ = stats.start_track(track);
    }
}

fn print_now_playing(engine: &AudioEngine) {
    if let Some(track) = engine.current_track() {
        let number = track
            .number
            .map(|number| format!("{number:02} · "))
            .unwrap_or_default();
        println!(
            "▶ {number}{} — {}",
            track.display_title(),
            track.display_artist()
        );
    }
}

fn print_usage() {
    println!("Pedrada Player {APP_VERSION}");
    println!();
    println!("Uso:");
    println!("  pedrada-app [--gui] [pasta]");
    println!("  pedrada-app <pasta> [--search <texto>] [--field <campo>] [--json]");
    println!("  pedrada-app <pasta> --play [--volume <0-100>] [--shuffle] [--repeat <modo>]");
    println!("  pedrada-app --stats <banco> [--days <n>] [--json]");
    println!("  pedrada-app --status [--days <n>] [--json]");
    println!();
    println!("Opções:");
    println!("  --gui           abre a interface gráfica (padrão sem pasta)");
    println!("  --search <texto> busca por título, artista ou álbum");
    println!("  --field <campo>  Tudo, Título, Artista ou Álbum");
    println!("  --play          toca as faixas encontradas");
    println!("  --volume <0-100> volume inicial (padrão: 80)");
    println!("  --shuffle       começa no modo aleatório");
    println!("  --repeat <modo> off, all ou one (padrão: off)");
    println!("  --record <banco> grava o histórico de audição durante o --play");
    println!("  --json          imprime em JSON");
    println!("  --no-recursive  lê apenas a pasta informada");
    println!("  --stats <banco> mostra as estatísticas de audição");
    println!("  --status        usa o banco padrão (~/.local/share/pedrada-player/stats.db)");
    println!("  --days <n>      filtra as estatísticas pelos últimos N dias");
    println!("  --check-update  verifica se há versão nova no GitHub");
    println!("  --update        baixa e instala a versão mais recente");
    println!("  --version       mostra a versão");
    println!("  --help          mostra esta ajuda");
}
