use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process;
use std::thread;
use std::time::Duration;

use pedrada_core::{
    format_duration_long, format_time, scan_folder, AudioEngine, FilterField, ListeningStats,
    PlaybackEvent, Playlist, RepeatMode, StatsSummary, WEEKDAY_NAMES,
};

mod discord;
mod gui;

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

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

    let mut args = env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--version" | "-V" => {
                println!("Pedrada Player (Rust) {APP_VERSION}");
                return;
            }
            "--json" => json = true,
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

    if status {
        show_stats(&pedrada_core::stats_db_path(), days, json);
        return;
    }

    if let Some(path) = stats_db {
        show_stats(&path, days, json);
        return;
    }

    if gui || folder.is_none() {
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

fn print_stats(summary: &StatsSummary) {
    let period = summary
        .period_days
        .map(|days| format!("últimos {days} dias"))
        .unwrap_or_else(|| "todo o período".to_string());

    println!("Status de audição ({period})");
    println!("Tempo ouvido: {}", format_duration_long(summary.seconds));
    println!("Músicas iniciadas: {}", summary.plays);
    println!("Faixas diferentes: {}", summary.tracks);
    println!("Dias ativos: {}", summary.days_active);

    if let Some(peak) = &summary.peak_hour {
        println!("Horário de pico: {:02}h", peak.hour);
    }
    if let Some(peak) = &summary.peak_weekday {
        println!("Dia de pico: {}", WEEKDAY_NAMES[peak.weekday as usize]);
    }

    print_top_tracks(summary);
    print_top_artists(summary);
    print_top_albums(summary);
    print_top_genres(summary);
}

fn print_top_tracks(summary: &StatsSummary) {
    if summary.top_tracks.is_empty() {
        return;
    }
    println!("\nMúsicas mais ouvidas:");
    for (index, track) in summary.top_tracks.iter().take(5).enumerate() {
        println!(
            "{}. {} — {} ({}× · {})",
            index + 1,
            track.title,
            track.artist,
            track.plays,
            format_duration_long(track.seconds)
        );
    }
}

fn print_top_artists(summary: &StatsSummary) {
    if summary.top_artists.is_empty() {
        return;
    }
    println!("\nArtistas mais ouvidos:");
    for (index, artist) in summary.top_artists.iter().take(5).enumerate() {
        println!(
            "{}. {} ({}× · {})",
            index + 1,
            artist.artist,
            artist.plays,
            format_duration_long(artist.seconds)
        );
    }
}

fn print_top_albums(summary: &StatsSummary) {
    if summary.top_albums.is_empty() {
        return;
    }
    println!("\nÁlbuns mais ouvidos:");
    for (index, album) in summary.top_albums.iter().take(5).enumerate() {
        println!(
            "{}. {} ({}× · {})",
            index + 1,
            album.album,
            album.plays,
            format_duration_long(album.seconds)
        );
    }
}

fn print_top_genres(summary: &StatsSummary) {
    if summary.top_genres.is_empty() {
        return;
    }
    println!("\nGêneros mais ouvidos:");
    for (index, genre) in summary.top_genres.iter().take(5).enumerate() {
        println!(
            "{}. {} ({}× · {})",
            index + 1,
            genre.genre,
            genre.plays,
            format_duration_long(genre.seconds)
        );
    }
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

    let mut last_position = 0.0;
    loop {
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
    println!("Pedrada Player (Rust) {APP_VERSION}");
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
    println!("  --version       mostra a versão");
    println!("  --help          mostra esta ajuda");
}
