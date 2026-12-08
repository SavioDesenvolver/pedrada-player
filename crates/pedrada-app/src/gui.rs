//! Interface gráfica do Pedrada Player em Rust.
//!
//! A janela reproduz o layout do player Python: coluna única de 520×820,
//! cabeçalho com Pasta/Status/tema, busca arredondada, capa grande, controles
//! e playlist. O desenho é feito manualmente com `egui` para manter as mesmas
//! medidas, cores e espaçamentos do CustomTkinter.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontFamily, FontId, Id, Margin, Rect, Response, Sense,
    Stroke, UiBuilder, Vec2,
};
use pedrada_core::{
    config_path, format_duration_long, format_time, scan_folder, stats_db_path, AudioEngine,
    Config, FilterField, ListeningStats, PlaybackEvent, Playlist, RepeatMode, StatsSummary,
    THEME_NAMES, WEEKDAY_NAMES,
};

use crate::discord::{self, Activity, CoverUploader, DiscordRpc};
use crate::engine::EngineHandle;
use crate::updater::{self, Updater};
use crate::APP_VERSION;

const COVER_SIZE: f32 = 280.0;
const COVER_RADIUS: f32 = 22.0;
const INNER_COVER: f32 = 272.0;
const WINDOW_WIDTH: f32 = 520.0;
const WINDOW_HEIGHT: f32 = 820.0;
const WINDOW_MIN_WIDTH: f32 = 430.0;
const WINDOW_MIN_HEIGHT: f32 = 680.0;

// O CustomTkinter usa tamanhos em pixels (não em pontos), então mantemos os
// mesmos valores do player Python.
const FONT_9: f32 = 9.0;
const FONT_10: f32 = 10.0;
const FONT_11: f32 = 11.0;
const FONT_12: f32 = 12.0;
const FONT_13: f32 = 13.0;
const FONT_16: f32 = 16.0;
const FONT_17: f32 = 17.0;
const FONT_20: f32 = 20.0;
const FONT_22: f32 = 22.0;
const FONT_24: f32 = 24.0;

/// Paleta de um tema, com as mesmas cores do player Python.
#[derive(Clone, Copy)]
struct Palette {
    bg: Color32,
    panel: Color32,
    hover: Color32,
    accent: Color32,
    accent_dark: Color32,
    text: Color32,
    muted: Color32,
    track: Color32,
    scroll: Color32,
    scroll_hover: Color32,
    row_active: Color32,
    dot_off: Color32,
}

fn palette(name: &str) -> Palette {
    let (
        bg,
        panel,
        hover,
        accent,
        accent_dark,
        text,
        muted,
        track,
        scroll,
        scroll_hover,
        row_active,
        _on_accent,
        dot_off,
    ) = match name {
        "Meia-noite" => (
            "#0b1020", "#141b2e", "#1e2942", "#4f8cff", "#3a6fd8", "#e6ecff", "#8b97b8", "#253252",
            "#253252", "#33446b", "#17294a", "#07101f", "#64748b",
        ),
        "Neon" => (
            "#120a1f", "#1c1030", "#2a1846", "#b45cff", "#9340e0", "#f2e9ff", "#a08cb8", "#33204f",
            "#33204f", "#4a2f6e", "#2b1547", "#120a1f", "#7c6a8f",
        ),
        "Claro" => (
            "#eef1f5", "#ffffff", "#e3e8ef", "#0f9d58", "#0b7c45", "#1a1f26", "#5f6b7a", "#d7dee8",
            "#d7dee8", "#b9c4d2", "#dff3e7", "#04120a", "#9aa5b1",
        ),
        _ => (
            "#0e1116", "#161a21", "#20262f", "#1db954", "#17a347", "#e8eaed", "#8a919c", "#2a313b",
            "#2a313b", "#3a424e", "#1d2a22", "#06130a", "#6b7280",
        ),
    };

    Palette {
        bg: color(bg),
        panel: color(panel),
        hover: color(hover),
        accent: color(accent),
        accent_dark: color(accent_dark),
        text: color(text),
        muted: color(muted),
        track: color(track),
        scroll: color(scroll),
        scroll_hover: color(scroll_hover),
        row_active: color(row_active),
        dot_off: color(dot_off),
    }
}

fn color(hex: &str) -> Color32 {
    let hex = hex.trim_start_matches('#');
    let channel = |start: usize| u8::from_str_radix(&hex[start..start + 2], 16).unwrap_or(0);
    Color32::from_rgb(channel(0), channel(2), channel(4))
}

fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("bold")))
}

/// Texto claro ou escuro para ficar legível sobre a cor de acento.
fn readable_text(value: Color32) -> Color32 {
    let red = value.r() as f32 / 255.0;
    let green = value.g() as f32 / 255.0;
    let blue = value.b() as f32 / 255.0;
    let luminance = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    if luminance > 0.55 {
        color("#0b0b0b")
    } else {
        Color32::WHITE
    }
}

fn darken(color: Color32, factor: f32) -> Color32 {
    Color32::from_rgb(
        (color.r() as f32 * factor) as u8,
        (color.g() as f32 * factor) as u8,
        (color.b() as f32 * factor) as u8,
    )
}

fn rgb_to_hsv(red: f32, green: f32, blue: f32) -> (f32, f32, f32) {
    let maximum = red.max(green).max(blue);
    let minimum = red.min(green).min(blue);
    let delta = maximum - minimum;
    let hue = if delta <= f32::EPSILON {
        0.0
    } else if maximum == red {
        ((green - blue) / delta).rem_euclid(6.0) / 6.0
    } else if maximum == green {
        ((blue - red) / delta + 2.0) / 6.0
    } else {
        ((red - green) / delta + 4.0) / 6.0
    };
    let saturation = if maximum <= f32::EPSILON {
        0.0
    } else {
        delta / maximum
    };
    (hue, saturation, maximum)
}

fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> (f32, f32, f32) {
    let sector = (hue * 6.0).rem_euclid(6.0);
    let index = sector.floor();
    let fraction = sector - index;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - saturation * fraction);
    let t = value * (1.0 - saturation * (1.0 - fraction));
    match index as i32 {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        _ => (value, p, q),
    }
}

/// Cor de destaque extraída da capa, igual ao `dominant_color` do Python.
fn dominant_accent(image: &image::DynamicImage) -> Option<Color32> {
    let small = image.resize_exact(32, 32, image::imageops::FilterType::Lanczos3);
    let rgb = small.to_rgb8();
    let mut best: Option<(f32, f32, f32)> = None;
    let mut best_score = -1.0;

    for pixel in rgb.pixels() {
        let [red, green, blue] = pixel.0;
        let (hue, saturation, value) = rgb_to_hsv(
            red as f32 / 255.0,
            green as f32 / 255.0,
            blue as f32 / 255.0,
        );
        let score = saturation * value;
        if score > best_score {
            best = Some((hue, saturation, value));
            best_score = score;
        }
    }

    let (hue, saturation, value) = best?;
    let (red, green, blue) = hsv_to_rgb(hue, saturation.clamp(0.55, 0.85), value.clamp(0.70, 0.95));
    Some(Color32::from_rgb(
        (red * 255.0) as u8,
        (green * 255.0) as u8,
        (blue * 255.0) as u8,
    ))
}

/// Carrega fontes do sistema para chegar perto da Segoe UI usada no Python.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let candidates: [(&str, &[&str]); 4] = [
        (
            "regular",
            &[
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "C:\\Windows\\Fonts\\segoeui.ttf",
                "/System/Library/Fonts/Supplemental/Arial.ttf",
            ],
        ),
        (
            "bold",
            &[
                "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "C:\\Windows\\Fonts\\segoeuib.ttf",
                "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            ],
        ),
        (
            "symbols",
            &[
                "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "C:\\Windows\\Fonts\\seguisym.ttf",
            ],
        ),
        (
            "mono",
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "C:\\Windows\\Fonts\\consola.ttf",
            ],
        ),
    ];

    for (name, paths) in candidates {
        if let Some(data) = paths.iter().find_map(|path| std::fs::read(path).ok()) {
            fonts
                .font_data
                .insert(name.to_string(), Arc::new(egui::FontData::from_owned(data)));
        }
    }

    let defaults = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut proportional = Vec::new();
    for name in ["regular", "symbols", "mono"] {
        if fonts.font_data.contains_key(name) {
            proportional.push(name.to_string());
        }
    }
    proportional.extend(defaults.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Proportional, proportional.clone());

    let mut bold_family = Vec::new();
    for name in ["bold", "regular", "symbols", "mono"] {
        if fonts.font_data.contains_key(name) {
            bold_family.push(name.to_string());
        }
    }
    bold_family.extend(defaults);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("bold")), bold_family);

    ctx.set_fonts(fonts);
}

/// Estado da janela.
struct PedradaApp {
    folder: Option<PathBuf>,
    playlist: Playlist,
    engine: Option<EngineHandle>,
    audio_error: Option<String>,

    current: Option<usize>,
    search: String,
    field: FilterField,
    volume: u8,
    shuffle: bool,
    repeat: RepeatMode,
    theme: String,
    accent: Color32,

    cover_for: Option<usize>,
    cover: Option<egui::TextureHandle>,

    stats: Option<ListeningStats>,
    stats_summary: Option<StatsSummary>,
    stats_days: Option<u32>,
    stats_open: bool,
    stats_error: Option<String>,

    discord: DiscordRpc,
    uploader: CoverUploader,
    upload_ready: Receiver<String>,

    updater: Updater,
    /// Janela de aviso de atualização aberta.
    update_prompt: bool,
    /// Release já dispensada pelo usuário nesta execução.
    update_dismissed: Option<String>,
    /// Versão que o usuário pediu para não avisar automaticamente.
    ignored_version: Option<String>,

    /// Varredura de biblioteca em andamento (pasta e faixas ao terminar).
    scan_rx: Option<Receiver<(PathBuf, Vec<pedrada_core::Track>)>>,
    scanning_folder: Option<PathBuf>,

    last_position: f64,
}

impl PedradaApp {
    fn new(cc: &eframe::CreationContext<'_>, initial_folder: Option<PathBuf>) -> Self {
        let config = Config::load(config_path());
        let stats = ListeningStats::open(stats_db_path());
        let stats_error = stats.as_ref().err().map(|error| error.to_string());
        let (uploader, upload_ready) = CoverUploader::new();

        let mut app = Self {
            folder: None,
            playlist: Playlist::new(Vec::new()),
            engine: None,
            audio_error: None,
            current: None,
            search: String::new(),
            field: FilterField::All,
            volume: config.volume,
            shuffle: config.shuffle,
            repeat: config.repeat,
            accent: palette(&config.theme).accent,
            theme: config.theme,
            cover_for: None,
            cover: None,
            stats: stats.ok(),
            stats_summary: None,
            stats_days: Some(30),
            stats_open: false,
            stats_error,
            discord: DiscordRpc::new(),
            uploader,
            upload_ready,
            updater: Updater::new(),
            update_prompt: false,
            update_dismissed: None,
            ignored_version: config.ignored_version.clone(),
            scan_rx: None,
            scanning_folder: None,
            last_position: 0.0,
        };

        install_fonts(&cc.egui_ctx);
        app.apply_theme(&cc.egui_ctx);

        // Atalho de desenvolvimento para abrir o painel de status direto.
        if std::env::var("PEDRADA_GUI_STATUS").is_ok() {
            app.stats_open = true;
            app.refresh_stats();
        }

        if let Some(folder) = initial_folder {
            app.open_folder(folder);
        }
        app
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let palette = palette(&self.theme);
        let mut visuals = if self.theme == "Claro" {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };

        visuals.panel_fill = palette.bg;
        visuals.window_fill = palette.bg;
        visuals.extreme_bg_color = palette.panel;
        visuals.faint_bg_color = palette.panel;
        visuals.override_text_color = Some(palette.text);
        visuals.hyperlink_color = palette.accent;
        visuals.selection.bg_fill = palette.row_active;
        visuals.selection.stroke = Stroke::new(1.0, palette.accent);
        visuals.text_cursor.stroke = Stroke::new(1.5, palette.text);
        visuals.window_stroke = Stroke::NONE;

        visuals.widgets.noninteractive.bg_fill = palette.bg;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.muted);
        visuals.widgets.inactive.bg_fill = palette.panel;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text);
        visuals.widgets.hovered.bg_fill = palette.hover;
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.text);
        visuals.widgets.active.bg_fill = palette.accent_dark;
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, palette.text);

        ctx.set_visuals(visuals);
    }

    /// Inicia a varredura da pasta em segundo plano.
    ///
    /// Ler as tags de uma biblioteca grande pode levar segundos; antes isso
    /// travava a janela inteira. A interface mostra o estado de carregamento e
    /// aplica o resultado quando a thread termina.
    fn open_folder(&mut self, folder: PathBuf) {
        let (sender, receiver) = mpsc::channel();
        let path = folder.clone();
        let spawned = thread::Builder::new()
            .name("library-scan".to_string())
            .spawn(move || {
                let tracks = scan_folder(&path, true);
                let _ = sender.send((path, tracks));
            });

        match spawned {
            Ok(_) => {
                self.scanning_folder = Some(folder);
                self.scan_rx = Some(receiver);
            }
            Err(_) => {
                // Sem thread disponível: faz a leitura na hora para não perder
                // o pedido do usuário.
                self.scanning_folder = None;
                self.scan_rx = None;
                let tracks = scan_folder(&folder, true);
                self.apply_scan(folder, tracks);
            }
        }
    }

    fn poll_scan(&mut self) {
        let Some(receiver) = &self.scan_rx else {
            return;
        };
        match receiver.try_recv() {
            Ok((folder, tracks)) => {
                self.scan_rx = None;
                self.scanning_folder = None;
                self.apply_scan(folder, tracks);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.scan_rx = None;
                self.scanning_folder = None;
            }
        }
    }

    fn apply_scan(&mut self, folder: PathBuf, tracks: Vec<pedrada_core::Track>) {
        if tracks.is_empty() {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Sem músicas")
                .set_description("Nenhum arquivo de áudio compatível foi encontrado.")
                .show();
            return;
        }

        self.finish_stats(self.track_completed());
        self.engine = None;
        self.current = None;
        self.playlist = Playlist::new(tracks);
        self.folder = Some(folder);
        self.search.clear();
        self.field = FilterField::All;
        self.playlist.set_field(self.field);
        self.cover = None;
        self.cover_for = None;
        self.audio_error = None;
        self.last_position = 0.0;
        self.play_index(0);
    }

    fn ensure_engine(&mut self) {
        if self.engine.is_some() || self.playlist.tracks().is_empty() {
            return;
        }

        // O motor só precisa de caminho e duração; descarta as capas para não
        // duplicar os bytes da biblioteca inteira.
        let mut tracks = self.playlist.tracks().to_vec();
        for track in &mut tracks {
            track.cover = None;
        }

        match AudioEngine::new(tracks, self.volume, self.shuffle, self.repeat) {
            Ok(engine) => {
                self.engine = Some(EngineHandle::new(engine));
                self.audio_error = None;
            }
            Err(error) => self.audio_error = Some(error.to_string()),
        }
    }

    fn play_index(&mut self, index: usize) {
        if index >= self.playlist.tracks().len() {
            return;
        }

        let completed = self.track_completed();
        self.finish_stats(completed);
        self.ensure_engine();

        let result = match self.engine.as_ref() {
            Some(engine) => engine.lock().play(index),
            None => return,
        };
        match result {
            Ok(()) => {
                self.current = Some(index);
                self.begin_stats(index);
                self.last_position = 0.0;
                self.update_rpc();
                self.prewarm_next_cover();
            }
            Err(error) => self.audio_error = Some(error.to_string()),
        }
    }

    fn toggle_playback(&mut self) {
        self.ensure_engine();
        if self.engine.is_none() {
            return;
        }

        let active = self
            .engine
            .as_ref()
            .map(|engine| engine.lock().is_active())
            .unwrap_or(false);
        if !active {
            let index = self
                .current
                .or_else(|| self.playlist.visible_indices().first().copied())
                .unwrap_or(0);
            self.play_index(index);
            return;
        }

        let was_paused = self
            .engine
            .as_ref()
            .map(|engine| engine.lock().is_paused())
            .unwrap_or(false);
        let result = match self.engine.as_ref() {
            Some(engine) => engine.lock().toggle(),
            None => return,
        };
        if let Err(error) = result {
            self.audio_error = Some(error.to_string());
            return;
        }
        if !was_paused {
            if let Some(stats) = self.stats.as_mut() {
                let _ = stats.flush();
            }
        }
        self.update_rpc();
    }

    fn next_manual(&mut self) {
        self.ensure_engine();
        let completed = self.track_completed();
        self.finish_stats(completed);

        let result = match self.engine.as_ref() {
            Some(engine) => engine.lock().next(false),
            None => return,
        };
        match result {
            Ok(Some(index)) => {
                self.current = Some(index);
                self.begin_stats(index);
                self.last_position = 0.0;
                self.update_rpc();
                self.prewarm_next_cover();
            }
            Ok(None) => {}
            Err(error) => self.audio_error = Some(error.to_string()),
        }
    }

    fn previous_manual(&mut self) {
        self.ensure_engine();
        let completed = self.track_completed();
        self.finish_stats(completed);

        let result = match self.engine.as_ref() {
            Some(engine) => engine.lock().previous(),
            None => return,
        };
        match result {
            Ok(Some(index)) => {
                self.current = Some(index);
                self.begin_stats(index);
                self.last_position = 0.0;
                self.update_rpc();
                self.prewarm_next_cover();
            }
            Ok(None) => {}
            Err(error) => self.audio_error = Some(error.to_string()),
        }
    }

    fn poll_engine(&mut self) {
        // A thread de áudio avança as faixas sozinha; aqui só aplicamos os
        // eventos pendentes. A chamada direta a `update` é uma reserva para o
        // caso raro de a thread não ter sido criada.
        while let Some(event) = self.engine.as_ref().and_then(EngineHandle::poll) {
            self.apply_playback_event(event);
        }
        let fallback = self
            .engine
            .as_ref()
            .and_then(|engine| engine.lock().update());
        if let Some(event) = fallback {
            self.apply_playback_event(event);
        }
    }

    fn apply_playback_event(&mut self, event: PlaybackEvent) {
        match event {
            PlaybackEvent::Started(index) => {
                // Um evento pode ter ficado na fila enquanto o usuário trocava
                // de faixa manualmente; nesse caso o motor já está em outra.
                let current = self
                    .engine
                    .as_ref()
                    .and_then(|engine| engine.lock().current_index());
                if current != Some(index) {
                    return;
                }
                let completed = self.track_completed();
                self.finish_stats(completed);
                self.current = Some(index);
                self.begin_stats(index);
                self.last_position = 0.0;
                self.update_rpc();
                self.prewarm_next_cover();
            }
            PlaybackEvent::Ended => {
                let active = self
                    .engine
                    .as_ref()
                    .is_some_and(|engine| engine.lock().is_active());
                if active {
                    return;
                }
                let completed = self.track_completed();
                self.finish_stats(completed);
                self.update_rpc();
            }
        }
    }

    fn tick_stats(&mut self) {
        let Some(engine) = self.engine.as_ref() else {
            return;
        };
        let (active, paused, position) = {
            let engine = engine.lock();
            (
                engine.is_active(),
                engine.is_paused(),
                engine.position().as_secs_f64(),
            )
        };
        if !active || paused {
            return;
        }

        if let Some(stats) = self.stats.as_mut() {
            let delta = position - self.last_position;
            if delta > 0.0 && delta <= 1.5 {
                let _ = stats.add_listened(delta);
            }
        }
        self.last_position = position;
    }

    fn begin_stats(&mut self, index: usize) {
        let Some(stats) = self.stats.as_mut() else {
            return;
        };
        if let Some(track) = self.playlist.tracks().get(index) {
            let _ = stats.start_track(track);
        }
    }

    fn finish_stats(&mut self, completed: bool) {
        if let Some(stats) = self.stats.as_mut() {
            let _ = stats.finish(completed);
        }
        self.last_position = 0.0;
    }

    fn track_completed(&self) -> bool {
        let Some(track) = self
            .current
            .and_then(|index| self.playlist.tracks().get(index))
        else {
            return false;
        };
        track.duration > 0.0 && self.last_position >= track.duration * 0.9
    }

    fn refresh_stats(&mut self) {
        if self.stats.is_none() {
            match ListeningStats::open(stats_db_path()) {
                Ok(stats) => {
                    self.stats = Some(stats);
                    self.stats_error = None;
                }
                Err(error) => {
                    self.stats_error = Some(error.to_string());
                    return;
                }
            }
        }

        if let Some(stats) = self.stats.as_mut() {
            let _ = stats.flush();
            match stats.summary(self.stats_days) {
                Ok(summary) => {
                    self.stats_summary = Some(summary);
                    self.stats_error = None;
                }
                Err(error) => self.stats_error = Some(error.to_string()),
            }
        }
    }

    fn save_config(&self) {
        let config = Config {
            theme: self.theme.clone(),
            volume: self.volume,
            shuffle: self.shuffle,
            repeat: self.repeat,
            ignored_version: self.ignored_version.clone(),
        };
        let _ = config.save(config_path());
    }

    fn set_theme(&mut self, name: &str) {
        let chosen = if THEME_NAMES.contains(&name) {
            name
        } else {
            "Pedra"
        };
        if self.theme == chosen {
            return;
        }
        self.theme = chosen.to_string();
        if self.current.is_none() {
            self.accent = palette(&self.theme).accent;
        }
        // Recalcula o acento da capa com a nova paleta de fallback.
        self.cover_for = None;
        self.save_config();
    }

    fn refresh_cover(&mut self, ctx: &egui::Context) {
        if self.cover_for == self.current {
            return;
        }
        self.cover_for = self.current;
        self.cover = None;

        let theme_palette = palette(&self.theme);
        let Some(track) = self
            .current
            .and_then(|index| self.playlist.tracks().get(index))
        else {
            self.accent = theme_palette.accent;
            return;
        };
        let Some(cover) = track.cover.as_ref() else {
            self.accent = theme_palette.accent;
            return;
        };

        let Ok(image) = image::load_from_memory(&cover.data) else {
            self.accent = theme_palette.accent;
            return;
        };

        self.accent = dominant_accent(&image).unwrap_or(theme_palette.accent);
        let rgba = image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        self.cover =
            Some(ctx.load_texture("capa-da-faixa", color_image, egui::TextureOptions::LINEAR));
    }

    fn current_track(&self) -> Option<&pedrada_core::Track> {
        self.current
            .and_then(|index| self.playlist.tracks().get(index))
    }

    /// Atualiza o Rich Presence a partir do estado atual do player.
    fn update_rpc(&mut self) {
        let Some(engine) = self.engine.as_ref() else {
            self.discord.set_activity(None);
            return;
        };
        let Some(track) = self.current_track() else {
            self.discord.set_activity(None);
            return;
        };
        let (active, paused, position) = {
            let engine = engine.lock();
            (
                engine.is_active(),
                engine.is_paused(),
                engine.position().as_secs_f64(),
            )
        };
        if !active {
            self.discord.set_activity(None);
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let started = now - position as i64;

        let mut state = track.display_artist().to_string();
        if !track.album.is_empty() {
            state.push_str(" • ");
            state.push_str(&track.album);
        }
        if paused {
            state.push_str(" • Pausado");
        }

        let cover_url = self.discord_cover_url(track);
        let activity = Activity {
            details: track.display_title().to_string(),
            state,
            started: if paused { None } else { Some(started) },
            ends: if paused {
                None
            } else {
                Some(started + track.duration.max(1.0) as i64)
            },
            large_image: cover_url,
            large_text: format!("{} — {}", track.display_title(), track.display_artist()),
            button_label: track
                .source_url
                .as_ref()
                .map(|_| "Abrir música".to_string()),
            button_url: track.source_url.clone(),
        };
        self.discord.set_activity(Some(activity));
    }

    /// Envia a capa da próxima faixa em segundo plano.
    ///
    /// Igual ao `_queue_next_track` do player Python: quando a faixa troca,
    /// a URL já existe e o Discord mostra a capa nova de imediato.
    fn prewarm_next_cover(&mut self) {
        let Some(next) = self
            .engine
            .as_ref()
            .and_then(|engine| engine.lock().playback().peek_next(true))
        else {
            return;
        };
        let Some(track) = self.playlist.tracks().get(next) else {
            return;
        };
        let Some(name) = discord::export_cover(track) else {
            return;
        };
        self.uploader.request(&name);
    }

    /// URL pública da capa; dispara o envio quando ainda não houver uma.
    fn discord_cover_url(&self, track: &pedrada_core::Track) -> Option<String> {
        let name = discord::export_cover(track)?;
        if let Some(base) = discord::public_cover_base() {
            return Some(format!("{base}/{name}"));
        }
        if let Some(url) = self.uploader.get(&name) {
            return Some(url);
        }
        self.uploader.request(&name);
        None
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (space, right, left) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::Space),
                input.key_pressed(egui::Key::ArrowRight),
                input.key_pressed(egui::Key::ArrowLeft),
            )
        });
        if space {
            self.toggle_playback();
        }
        if right {
            self.next_manual();
        }
        if left {
            self.previous_manual();
        }
    }

    fn main_window(&mut self, ui: &mut egui::Ui) {
        let palette = palette(&self.theme);
        let full = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(full, 0.0, palette.bg);

        let center = full.center().x;
        let left = full.left();
        let right = full.right();
        let top = full.top();
        let width = full.width();

        // Cabeçalho: Pasta, Status e seletor de tema.
        let header_y = top + 14.0;
        let pasta = paint_button(
            ui,
            "pasta",
            Rect::from_min_size(egui::pos2(left + 18.0, header_y), Vec2::new(140.0, 36.0)),
            "▣  Pasta",
            palette.panel,
            palette.hover,
            palette.text,
            bold(FONT_11),
            11.0,
        );
        if pasta.clicked() {
            if let Some(folder) = rfd::FileDialog::new()
                .set_title("Escolha a pasta com as músicas")
                .pick_folder()
            {
                self.open_folder(folder);
            }
        }

        let status = paint_button(
            ui,
            "status",
            Rect::from_min_size(egui::pos2(left + 165.0, header_y), Vec2::new(140.0, 36.0)),
            "▤  Status",
            palette.panel,
            palette.hover,
            palette.text,
            bold(FONT_11),
            11.0,
        );
        if status.clicked() {
            self.stats_open = true;
            self.refresh_stats();
        }

        let theme_rect = Rect::from_min_size(
            egui::pos2(right - 18.0 - 104.0, header_y),
            Vec2::new(104.0, 36.0),
        );
        let theme_items: Vec<&str> = THEME_NAMES.to_vec();
        if let Some(index) = dropdown(
            ui,
            "tema",
            &self.theme,
            theme_rect,
            &theme_items,
            &palette,
            palette.text,
            FONT_10,
        ) {
            let name = THEME_NAMES[index];
            self.set_theme(name);
        }

        // Linha de informações: pasta e estado do Discord.
        let info_y = top + 69.5;
        let folder_text = if let Some(folder) = &self.scanning_folder {
            let name = folder
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("pasta");
            format!("Lendo {name}…")
        } else {
            match &self.folder {
                Some(folder) => {
                    let name = folder
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("Pasta");
                    format!("{name} · {} faixas", self.playlist.tracks().len())
                }
                None => "Nenhuma pasta selecionada".to_string(),
            }
        };
        painter.text(
            egui::pos2(left + 18.0, info_y),
            Align2::LEFT_CENTER,
            folder_text,
            regular(FONT_10),
            palette.muted,
        );

        let rpc_status = self.discord.status();
        let rpc_text = rpc_status.message;
        let rpc_galley = painter.layout_no_wrap(rpc_text.clone(), regular(FONT_9), palette.muted);
        let rpc_x = right - 18.0 - rpc_galley.size().x;
        painter.text(
            egui::pos2(rpc_x, info_y),
            Align2::LEFT_CENTER,
            rpc_text,
            regular(FONT_9),
            palette.muted,
        );
        painter.circle_filled(
            egui::pos2(rpc_x - 8.0, info_y),
            4.0,
            if rpc_status.connected {
                palette.accent
            } else {
                palette.dot_off
            },
        );

        // Barra de busca arredondada.
        let search_rect = Rect::from_min_size(
            egui::pos2(left + 18.0, top + 89.0),
            Vec2::new(width - 36.0, 40.0),
        );
        painter.rect_filled(search_rect, 12.0, palette.panel);

        let clear_rect = Rect::from_min_size(
            egui::pos2(search_rect.right() - 7.0 - 26.0, search_rect.top() + 7.0),
            Vec2::new(26.0, 26.0),
        );
        let filter_rect = Rect::from_min_size(
            egui::pos2(clear_rect.left() - 2.0 - 82.0, search_rect.top() + 5.0),
            Vec2::new(82.0, 30.0),
        );
        let entry_rect = Rect::from_min_max(
            egui::pos2(search_rect.left() + 10.0, search_rect.top() + 2.0),
            egui::pos2(filter_rect.left(), search_rect.bottom() - 2.0),
        );

        let search_id = Id::unique("pedrada-busca");
        let search_response = ui.put(
            entry_rect,
            egui::TextEdit::singleline(&mut self.search)
                .id(search_id)
                .font(regular(FONT_11))
                .text_color(palette.text)
                .frame(egui::Frame::new().fill(Color32::TRANSPARENT))
                .margin(Margin::symmetric(0, 0))
                .desired_width(entry_rect.width()),
        );
        if search_response.changed() {
            self.playlist.set_query(&self.search);
        }
        if self.search.is_empty() {
            painter.text(
                egui::pos2(entry_rect.left(), entry_rect.center().y),
                Align2::LEFT_CENTER,
                "Buscar música, artista ou álbum",
                regular(FONT_11),
                palette.muted,
            );
        }

        let filter_items: Vec<&str> = FilterField::LABELS.to_vec();
        if let Some(index) = dropdown(
            ui,
            "filtro",
            self.field.label(),
            filter_rect,
            &filter_items,
            &palette,
            palette.muted,
            FONT_10,
        ) {
            self.field = FilterField::from_label(filter_items[index]);
            self.playlist.set_field(self.field);
        }

        let clear = paint_button(
            ui,
            "limpar",
            clear_rect,
            "✕",
            Color32::TRANSPARENT,
            palette.hover,
            palette.muted,
            regular(FONT_11),
            8.0,
        );
        if clear.clicked() {
            self.search.clear();
            self.field = FilterField::All;
            self.playlist.clear();
        }

        // Capa.
        let cover_frame = Rect::from_min_size(
            egui::pos2(center - COVER_SIZE / 2.0, top + 139.0),
            Vec2::splat(COVER_SIZE),
        );
        painter.rect_filled(cover_frame, COVER_RADIUS, palette.panel);
        let cover_inner = Rect::from_center_size(cover_frame.center(), Vec2::splat(INNER_COVER));
        if let Some(cover) = &self.cover {
            ui.put(
                cover_inner,
                egui::Image::new(cover)
                    .fit_to_exact_size(Vec2::splat(INNER_COVER))
                    .corner_radius(COVER_RADIUS),
            );
        } else {
            painter.text(
                cover_inner.center(),
                Align2::CENTER_CENTER,
                "♪",
                regular(28.0),
                palette.scroll_hover,
            );
        }

        // Título, artista e número da faixa.
        let title = self
            .current_track()
            .map(|track| track.display_title().to_string())
            .unwrap_or_else(|| "Escolha uma pasta".to_string());
        let artist = self
            .current_track()
            .map(|track| track.display_artist().to_string())
            .unwrap_or_default();
        let number_label = self.current.and_then(|index| {
            self.playlist.tracks().get(index).map(|track| {
                let number = track.number.unwrap_or(index as u32 + 1);
                format!("FAIXA {number:02} DE {:02}", self.playlist.tracks().len())
            })
        });

        let wrap_width = (width - 70.0).clamp(120.0, 450.0);
        let mut y = top + 435.0;
        let title_galley = painter.layout(title, bold(FONT_17), palette.text, wrap_width);
        painter.galley(
            egui::pos2(center - title_galley.size().x / 2.0, y),
            title_galley.clone(),
            palette.text,
        );
        y += title_galley.size().y + 7.0;

        let artist_galley = painter.layout(artist, regular(FONT_12), self.accent, wrap_width);
        painter.galley(
            egui::pos2(center - artist_galley.size().x / 2.0, y),
            artist_galley.clone(),
            self.accent,
        );
        y += artist_galley.size().y + 16.0;

        if let Some(number_label) = &number_label {
            let galley = painter.layout_no_wrap(number_label.clone(), bold(FONT_9), palette.muted);
            painter.galley(
                egui::pos2(center - galley.size().x / 2.0, y),
                galley.clone(),
                palette.muted,
            );
            y += galley.size().y;
        } else {
            y += FONT_9 * 1.2;
        }

        // Progresso.
        let progress_y = y + 13.0;
        let duration = self
            .current_track()
            .map(|track| track.duration.max(0.0))
            .unwrap_or(0.0);
        let mut position = self
            .engine
            .as_ref()
            .map(|engine| engine.lock().position().as_secs_f64())
            .unwrap_or(0.0);
        let progress_rect = Rect::from_min_size(
            egui::pos2(left + 24.0, progress_y),
            Vec2::new(width - 48.0, 14.0),
        );
        let progress = slider(
            ui,
            "progresso",
            progress_rect,
            &mut position,
            0.0,
            duration.max(1.0),
            self.accent,
            darken(self.accent, 0.82),
            palette.track,
            7.0,
            7.0,
        );
        if progress.changed() {
            if let Some(engine) = self.engine.as_ref() {
                let _ = engine.lock().seek(Duration::from_secs_f64(position));
            }
            self.last_position = position;
            self.update_rpc();
        }

        // Linha de tempo e volume.
        let time_center = progress_y + 34.0;
        painter.text(
            egui::pos2(left + 26.0, time_center),
            Align2::LEFT_CENTER,
            format!("{} / {}", format_time(position), format_time(duration)),
            regular(FONT_9),
            palette.muted,
        );

        let volume_label = format!("Vol {}%", self.volume);
        let volume_galley = painter.layout_no_wrap(volume_label, regular(FONT_9), palette.muted);
        let volume_label_x = right - 26.0 - volume_galley.size().x;
        painter.galley(
            egui::pos2(volume_label_x, time_center - volume_galley.size().y / 2.0),
            volume_galley.clone(),
            palette.muted,
        );

        let volume_rect = Rect::from_center_size(
            egui::pos2(volume_label_x - 8.0 - 52.0, time_center),
            Vec2::new(104.0, 10.0),
        );
        let mut volume = f64::from(self.volume);
        let volume_response = slider(
            ui,
            "volume",
            volume_rect,
            &mut volume,
            0.0,
            100.0,
            self.accent,
            darken(self.accent, 0.82),
            palette.track,
            5.0,
            0.0,
        );
        if volume_response.changed() {
            self.volume = volume.round().clamp(0.0, 100.0) as u8;
            if let Some(engine) = self.engine.as_ref() {
                engine.lock().set_volume(self.volume);
            }
        }
        if volume_response.drag_stopped() {
            self.save_config();
        }

        // Controles de reprodução.
        let controls_y = time_center + 21.0;
        let control_center = egui::pos2(center, controls_y + 32.0);

        let shuffle_active = self.shuffle;
        let shuffle = paint_button(
            ui,
            "aleatorio",
            Rect::from_center_size(
                egui::pos2(control_center.x - 164.0, control_center.y),
                Vec2::splat(40.0),
            ),
            "⇄",
            if shuffle_active {
                palette.row_active
            } else {
                Color32::TRANSPARENT
            },
            palette.hover,
            if shuffle_active {
                self.accent
            } else {
                palette.muted
            },
            regular(FONT_16),
            20.0,
        );
        if shuffle.clicked() {
            self.shuffle = !self.shuffle;
            if let Some(engine) = self.engine.as_ref() {
                engine.lock().set_shuffle(self.shuffle);
            }
            self.save_config();
        }

        let previous = paint_button(
            ui,
            "anterior",
            Rect::from_center_size(
                egui::pos2(control_center.x - 98.0, control_center.y),
                Vec2::splat(44.0),
            ),
            "⏮",
            Color32::TRANSPARENT,
            palette.hover,
            palette.text,
            regular(FONT_16),
            22.0,
        );
        if previous.clicked() {
            self.previous_manual();
        }

        let paused = self
            .engine
            .as_ref()
            .map(|engine| {
                let engine = engine.lock();
                engine.is_paused() || !engine.is_active()
            })
            .unwrap_or(true);
        let play_label = if paused { "▶" } else { "❚❚" };
        let play = paint_button(
            ui,
            "tocar",
            Rect::from_center_size(
                egui::pos2(control_center.x - 1.0, control_center.y),
                Vec2::new(106.0, 64.0),
            ),
            play_label,
            self.accent,
            darken(self.accent, 0.82),
            readable_text(self.accent),
            bold(FONT_24),
            32.0,
        );
        if play.clicked() {
            self.toggle_playback();
        }

        let next = paint_button(
            ui,
            "proxima",
            Rect::from_center_size(
                egui::pos2(control_center.x + 96.0, control_center.y),
                Vec2::splat(44.0),
            ),
            "⏭",
            Color32::TRANSPARENT,
            palette.hover,
            palette.text,
            regular(FONT_16),
            22.0,
        );
        if next.clicked() {
            self.next_manual();
        }

        let repeat_active = self.repeat != RepeatMode::Off;
        let repeat_label = if self.repeat == RepeatMode::One {
            "↻¹"
        } else {
            "↻"
        };
        let repeat = paint_button(
            ui,
            "repetir",
            Rect::from_center_size(
                egui::pos2(control_center.x + 165.0, control_center.y),
                Vec2::splat(40.0),
            ),
            repeat_label,
            if repeat_active {
                palette.row_active
            } else {
                Color32::TRANSPARENT
            },
            palette.hover,
            if repeat_active {
                self.accent
            } else {
                palette.muted
            },
            regular(FONT_16),
            20.0,
        );
        if repeat.clicked() {
            self.repeat = match self.repeat {
                RepeatMode::Off => RepeatMode::All,
                RepeatMode::All => RepeatMode::One,
                RepeatMode::One => RepeatMode::Off,
            };
            if let Some(engine) = self.engine.as_ref() {
                engine.lock().set_repeat(self.repeat);
            }
            self.save_config();
        }

        // Playlist.
        let playlist_y = controls_y + 64.0 + 8.0;
        let playlist_rect = Rect::from_min_max(
            egui::pos2(left + 18.0, playlist_y),
            egui::pos2(right - 18.0, full.bottom() - 14.0),
        );
        painter.rect_filled(playlist_rect, 16.0, palette.panel);

        let inner = Rect::from_min_max(
            egui::pos2(playlist_rect.left() + 16.0, playlist_rect.top() + 14.0),
            egui::pos2(playlist_rect.right() - 6.0, playlist_rect.bottom() - 10.0),
        );
        let indices = self.playlist.visible_indices().to_vec();

        let mut clicked = None;
        {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(inner);
            child.spacing_mut().item_spacing = Vec2::ZERO;
            child.spacing_mut().scroll.floating = false;
            child.spacing_mut().scroll.bar_width = 8.0;
            child.spacing_mut().scroll.bar_inner_margin = 5.0;
            child.spacing_mut().scroll.bar_outer_margin = 0.0;
            child.spacing_mut().scroll.content_margin = Margin::ZERO;
            child.spacing_mut().scroll.foreground_color = false;
            child.style_mut().visuals.widgets.inactive.bg_fill = palette.scroll;
            child.style_mut().visuals.widgets.hovered.bg_fill = palette.scroll_hover;
            child.style_mut().visuals.widgets.active.bg_fill = palette.scroll_hover;
            child.style_mut().visuals.extreme_bg_color = palette.panel;

            if indices.is_empty() {
                child.add_space(30.0);
                let galley = child.painter().layout_no_wrap(
                    "Nenhuma faixa encontrada.".to_string(),
                    regular(FONT_12),
                    palette.muted,
                );
                let x = inner.center().x - galley.size().x / 2.0;
                child
                    .painter()
                    .galley(egui::pos2(x, child.cursor().top()), galley, palette.muted);
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(&mut child, 35.0, indices.len(), |ui, range| {
                        for &index in &indices[range] {
                            let Some(track) = self.playlist.tracks().get(index) else {
                                continue;
                            };
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 35.0),
                                Sense::click(),
                            );
                            let active = self.current == Some(index);
                            let fill = if active {
                                palette.row_active
                            } else if response.hovered() {
                                palette.hover
                            } else {
                                Color32::TRANSPARENT
                            };
                            if fill != Color32::TRANSPARENT {
                                ui.painter().rect_filled(rect, 9.0, fill);
                            }

                            let prefix = track
                                .number
                                .map(|number| format!("{number:02} · "))
                                .unwrap_or_default();
                            let mut label = format!("{prefix}{}", track.display_title());
                            if !track.artist.is_empty() {
                                label.push_str("   —   ");
                                label.push_str(track.display_artist());
                            }
                            let color = if active { self.accent } else { palette.text };
                            let galley =
                                ui.painter().layout_no_wrap(label, regular(FONT_11), color);
                            ui.painter().with_clip_rect(rect).galley(
                                egui::pos2(
                                    rect.left() + 10.0,
                                    rect.center().y - galley.size().y / 2.0,
                                ),
                                galley,
                                color,
                            );
                            if response.clicked() {
                                clicked = Some(index);
                            }
                        }
                    });
            }
        }

        if let Some(index) = clicked {
            self.play_index(index);
        }

        if let Some(error) = &self.audio_error {
            painter.text(
                egui::pos2(center, full.bottom() - 4.0),
                Align2::CENTER_BOTTOM,
                error,
                regular(FONT_9),
                Color32::from_rgb(220, 90, 90),
            );
        }

        // Tirar o foco da busca ao clicar fora dela, para os atalhos voltarem.
        let clicked_outside = ui.input(|input| {
            input.pointer.any_click()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|position| !entry_rect.contains(position))
        });
        if clicked_outside {
            ui.ctx()
                .memory_mut(|memory| memory.surrender_focus(search_id));
        }
    }

    /// Painel de estatísticas em uma janela egui dentro do mesmo viewport.
    ///
    /// Antes era uma janela nativa extra (`show_viewport_immediate`), que no
    /// Windows sofre com piscadas, foco briguento e travete no redimensionar.
    /// Uma `egui::Window` comum tem o mesmo visual em todas as plataformas.
    fn stats_window(&mut self, ctx: &egui::Context) {
        if !self.stats_open {
            return;
        }

        let palette = palette(&self.theme);
        let accent = self.accent;
        let summary = self.stats_summary.clone();
        let error = self.stats_error.clone();
        let days = self.stats_days;
        let mut action: Option<Option<u32>> = None;
        let mut refresh = false;
        let mut check_update = false;
        let mut open = true;

        egui::Window::new("Pedrada Player · Status")
            .open(&mut open)
            .default_size([820.0, 860.0])
            .min_width(620.0)
            .min_height(560.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                ui.painter().rect_filled(full, 0.0, palette.bg);

                // Cabeçalho: título, seletor de período e atualizar.
                ui.painter().text(
                    egui::pos2(full.left() + 20.0, full.top() + 19.0),
                    Align2::LEFT_TOP,
                    "Status de audição",
                    bold(FONT_20),
                    palette.text,
                );

                let refresh_rect = Rect::from_min_size(
                    egui::pos2(full.right() - 20.0 - 36.0, full.top() + 16.0),
                    Vec2::new(36.0, 32.0),
                );
                if paint_button(
                    ui,
                    "atualizar-status",
                    refresh_rect,
                    "↻",
                    palette.panel,
                    palette.hover,
                    palette.text,
                    regular(15.0),
                    10.0,
                )
                .clicked()
                {
                    refresh = true;
                }

                // Verificação manual de atualização, à esquerda do período.
                let update_rect = Rect::from_min_size(
                    egui::pos2(full.left() + 222.0, full.top() + 16.0),
                    Vec2::new(168.0, 32.0),
                );
                if paint_button(
                    ui,
                    "verificar-atualizacao",
                    update_rect,
                    "⟳  Verificar atualização",
                    palette.panel,
                    palette.hover,
                    palette.text,
                    regular(FONT_10),
                    8.0,
                )
                .clicked()
                {
                    check_update = true;
                }

                let segment_rect = Rect::from_min_size(
                    egui::pos2(refresh_rect.left() - 8.0 - 136.0, full.top() + 16.0),
                    Vec2::new(136.0, 32.0),
                );
                ui.painter().rect_filled(segment_rect, 8.0, palette.panel);
                let periods: [(&str, Option<u32>); 3] =
                    [("7 dias", Some(7)), ("30 dias", Some(30)), ("Tudo", None)];
                let segment_width = segment_rect.width() / 3.0;
                for (index, (label, period_days)) in periods.iter().enumerate() {
                    let rect = Rect::from_min_size(
                        egui::pos2(
                            segment_rect.left() + segment_width * index as f32,
                            segment_rect.top(),
                        ),
                        Vec2::new(segment_width, segment_rect.height()),
                    );
                    let response =
                        ui.interact(rect, ui.scope_id().with(("periodo", index)), Sense::click());
                    let selected = days == *period_days;
                    let fill = if selected {
                        if response.hovered() {
                            palette.accent_dark
                        } else {
                            palette.accent
                        }
                    } else if response.hovered() {
                        palette.hover
                    } else {
                        palette.panel
                    };
                    if selected {
                        let fill_rect = Rect::from_min_max(
                            egui::pos2(rect.left() + 1.0, rect.top() + 5.0),
                            egui::pos2(rect.right() - 1.0, rect.bottom() - 5.0),
                        );
                        ui.painter().rect_filled(fill_rect, 6.0, fill);
                    }
                    let text_color = palette.text;
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        *label,
                        regular(FONT_11),
                        text_color,
                    );
                    if response.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if response.clicked() {
                        action = Some(*period_days);
                    }
                }

                let period_text = match days {
                    Some(days) => {
                        format!("Resumo de últimos {days} dias · dados salvos localmente")
                    }
                    None => "Resumo de todo o período · dados salvos localmente".to_string(),
                };
                ui.painter().text(
                    egui::pos2(full.left() + 22.0, full.top() + 59.0),
                    Align2::LEFT_TOP,
                    period_text,
                    regular(FONT_11),
                    palette.muted,
                );

                // Corpo rolável.
                let body_rect = Rect::from_min_max(
                    egui::pos2(full.left() + 14.0, full.top() + 92.0),
                    egui::pos2(full.right() - 18.0, full.bottom() - 14.0),
                );
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .max_rect(body_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                body.set_clip_rect(body_rect);
                body.spacing_mut().item_spacing = Vec2::ZERO;
                body.spacing_mut().scroll.floating = false;
                body.spacing_mut().scroll.bar_width = 8.0;
                body.spacing_mut().scroll.bar_inner_margin = 5.0;
                body.spacing_mut().scroll.bar_outer_margin = 0.0;
                body.spacing_mut().scroll.content_margin = Margin::ZERO;
                body.spacing_mut().scroll.foreground_color = false;
                body.spacing_mut().indent = 6.0;
                body.style_mut().visuals.widgets.inactive.bg_fill = palette.scroll;
                body.style_mut().visuals.widgets.hovered.bg_fill = palette.scroll_hover;
                body.style_mut().visuals.widgets.active.bg_fill = palette.scroll_hover;
                body.style_mut().visuals.extreme_bg_color = palette.bg;

                let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if let Some(offset) = std::env::var("PEDRADA_GUI_STATUS_SCROLL")
                    .ok()
                    .and_then(|value| value.parse::<f32>().ok())
                {
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                scroll.show(&mut body, |ui| {
                    ui.add_space(4.0);
                    ui.indent("status-conteudo", |ui| {
                        if let Some(error) = &error {
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(error)
                                    .color(Color32::from_rgb(220, 90, 90))
                                    .size(FONT_11),
                            );
                            return;
                        }
                        let Some(summary) = &summary else {
                            ui.add_space(60.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new("Abra para carregar as estatísticas.")
                                        .color(palette.muted)
                                        .size(FONT_12),
                                );
                            });
                            return;
                        };

                        if summary.plays == 0 {
                            ui.add_space(90.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "Nenhuma música registrada neste período ainda.\n\
                                         Toque alguma faixa e volte aqui.",
                                    )
                                    .color(palette.muted)
                                    .size(FONT_13),
                                );
                            });
                            return;
                        }

                        stats_cards(ui, summary, &palette, accent);
                        ranked_tracks(ui, summary, &palette, accent);
                        ranked_artists(ui, summary, &palette, accent);
                        ranked_albums(ui, summary, &palette, accent);
                        ranked_genres(ui, summary, &palette, accent);
                        hours_section(ui, summary, &palette, accent);
                        weekdays_section(ui, summary, &palette, accent);
                        daily_section(ui, summary, &palette, accent);
                        recent_section(ui, summary, &palette);
                        ui.add_space(16.0);
                    });
                });
            });

        if !open {
            self.stats_open = false;
        }
        if check_update {
            self.updater.check_now();
            self.update_prompt = true;
            self.update_dismissed = None;
        }
        if let Some(days) = action {
            self.stats_days = days;
            self.refresh_stats();
        } else if refresh {
            self.refresh_stats();
        }
    }

    /// Verifica eventos do atualizador e abre o aviso quando há versão nova.
    fn poll_updater(&mut self, ctx: &egui::Context) {
        if self.updater.poll() {
            ctx.request_repaint();
        }
        if let Some(outcome) = self.updater.take_outcome() {
            // `restart_after` encerra o processo com `exit`, que não executa
            // `on_exit`; grava a sessão de audição antes de sair.
            if std::env::var_os("PEDRADA_UPDATE_NO_RESTART").is_none() {
                let completed = self.track_completed();
                self.finish_stats(completed);
                self.save_config();
            }
            updater::restart_after(outcome);
        }
        if let Some(release) = &self.updater.release {
            let ignored = self.ignored_version.as_deref() == Some(release.tag.as_str());
            if !ignored && self.update_dismissed.as_deref() != Some(release.tag.as_str()) {
                self.update_prompt = true;
            }
        }
    }

    /// Janela de atualização: progresso, notas da versão e botão de instalar.
    fn update_window(&mut self, ctx: &egui::Context) {
        if !self.update_prompt {
            return;
        }

        let palette = palette(&self.theme);
        let accent = self.accent;
        let release = self.updater.release.clone();
        let busy = self.updater.busy;
        let failed = self.updater.failed;
        let message = self.updater.message.clone();
        let progress = self.updater.progress;
        let mut open = true;
        let mut install = false;
        let mut dismiss = false;
        let mut ignore = false;

        egui::Window::new("Atualização do Pedrada Player")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.visuals_mut().override_text_color = Some(palette.text);
                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new(message.clone().unwrap_or_default())
                                .color(palette.text)
                                .size(FONT_12),
                        );
                    });
                    if let Some((downloaded, total)) = progress.filter(|(_, total)| *total > 0) {
                        let ratio = (downloaded as f32 / total as f32).clamp(0.0, 1.0);
                        ui.add_space(8.0);
                        ui.add(
                            egui::ProgressBar::new(ratio)
                                .desired_width(420.0)
                                .text(format!(
                                    "{} / {}",
                                    format_bytes(downloaded),
                                    format_bytes(total)
                                )),
                        );
                    }
                    return;
                }

                if let Some(release) = &release {
                    ui.label(
                        egui::RichText::new(format!("Versão {} disponível", release.tag))
                            .strong()
                            .size(18.0)
                            .color(accent),
                    );
                    ui.label(
                        egui::RichText::new(format!("Você está na versão {APP_VERSION}."))
                            .color(palette.muted)
                            .size(FONT_11),
                    );
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let notes = release.notes.trim();
                            ui.label(
                                egui::RichText::new(if notes.is_empty() {
                                    "Sem notas de versão."
                                } else {
                                    notes
                                })
                                .size(FONT_11),
                            );
                        });
                    ui.add_space(12.0);
                    if failed {
                        if let Some(message) = &message {
                            ui.label(
                                egui::RichText::new(message)
                                    .color(Color32::from_rgb(220, 90, 90))
                                    .size(FONT_10),
                            );
                            ui.add_space(6.0);
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Atualizar agora").clicked() {
                            install = true;
                        }
                        if ui.button("Ignorar esta versão").clicked() {
                            ignore = true;
                        }
                        if ui.button("Depois").clicked() {
                            dismiss = true;
                        }
                    });
                } else {
                    ui.label(
                        egui::RichText::new(message.clone().unwrap_or_default())
                            .color(if failed {
                                Color32::from_rgb(220, 90, 90)
                            } else {
                                palette.text
                            })
                            .size(FONT_12),
                    );
                    ui.add_space(10.0);
                    if ui.button("Fechar").clicked() {
                        dismiss = true;
                    }
                }
            });

        if install {
            if let Some(release) = release {
                self.updater.install(release);
            }
        }
        if ignore {
            if let Some(release) = &self.updater.release {
                self.ignored_version = Some(release.tag.clone());
                self.save_config();
            }
            self.update_prompt = false;
        }
        if dismiss || !open {
            self.update_prompt = false;
            if let Some(release) = &self.updater.release {
                self.update_dismissed = Some(release.tag.clone());
            }
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let bytes = bytes as f64;
    if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.0} KB", bytes / KB)
    } else {
        format!("{} B", bytes as u64)
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_button(
    ui: &mut egui::Ui,
    id_salt: &str,
    rect: Rect,
    text: &str,
    fill: Color32,
    hover: Color32,
    text_color: Color32,
    font: FontId,
    radius: f32,
) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(("botao", id_salt)), Sense::click());
    let background = if response.hovered() { hover } else { fill };
    if background != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, radius, background);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, text_color);
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

#[allow(clippy::too_many_arguments)]
fn dropdown(
    ui: &mut egui::Ui,
    id_salt: &str,
    label: &str,
    rect: Rect,
    items: &[&str],
    palette: &Palette,
    text_color: Color32,
    font_size: f32,
) -> Option<usize> {
    let response = ui.interact(rect, ui.scope_id().with(("menu", id_salt)), Sense::click());
    let background = if response.hovered() {
        palette.hover
    } else {
        palette.panel
    };
    ui.painter().rect_filled(rect, 10.0, background);
    ui.painter().text(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        regular(font_size),
        text_color,
    );

    let arrow_x = rect.right() - 18.0;
    let arrow_y = rect.center().y;
    let stroke = Stroke::new(1.5, text_color);
    ui.painter().line_segment(
        [
            egui::pos2(arrow_x - 4.0, arrow_y - 2.0),
            egui::pos2(arrow_x, arrow_y + 2.0),
        ],
        stroke,
    );
    ui.painter().line_segment(
        [
            egui::pos2(arrow_x, arrow_y + 2.0),
            egui::pos2(arrow_x + 4.0, arrow_y - 2.0),
        ],
        stroke,
    );

    let mut chosen = None;
    egui::Popup::menu(&response)
        .width(rect.width())
        .gap(2.0)
        .frame(
            egui::Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::NONE)
                .inner_margin(4.0)
                .corner_radius(10.0),
        )
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for (index, item) in items.iter().enumerate() {
                let (item_rect, item_response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                if item_response.hovered() {
                    ui.painter().rect_filled(item_rect, 7.0, palette.hover);
                }
                ui.painter().text(
                    egui::pos2(item_rect.left() + 10.0, item_rect.center().y),
                    Align2::LEFT_CENTER,
                    *item,
                    regular(font_size),
                    palette.text,
                );
                if item_response.clicked() {
                    chosen = Some(index);
                }
            }
        });
    chosen
}

#[allow(clippy::too_many_arguments)]
fn slider(
    ui: &mut egui::Ui,
    id_salt: &str,
    rect: Rect,
    value: &mut f64,
    minimum: f64,
    maximum: f64,
    accent: Color32,
    accent_dark: Color32,
    track: Color32,
    handle_radius: f32,
    rail_inset: f32,
) -> Response {
    let mut response = ui.interact(
        rect,
        ui.scope_id().with(("slider", id_salt)),
        Sense::click_and_drag(),
    );

    let rail = Rect::from_min_max(
        egui::pos2(rect.left() + rail_inset, rect.center().y - 1.0),
        egui::pos2(rect.right() - rail_inset, rect.center().y + 1.0),
    );

    if (response.clicked() || response.dragged()) && maximum > minimum {
        if let Some(pointer) = response.interact_pointer_pos() {
            let ratio = ((pointer.x - rail.left()) / rail.width().max(1.0)).clamp(0.0, 1.0);
            let new_value = minimum + (maximum - minimum) * f64::from(ratio);
            if (new_value - *value).abs() > f64::EPSILON {
                *value = new_value;
                response.mark_changed();
            }
        }
    }

    let ratio = if maximum > minimum {
        ((*value - minimum) / (maximum - minimum)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let handle_x = rail.left() + rail.width() * ratio;

    ui.painter().rect_filled(rail, 1.0, track);
    if handle_x > rail.left() {
        ui.painter().rect_filled(
            Rect::from_min_max(rail.left_top(), egui::pos2(handle_x, rail.bottom())),
            1.0,
            accent,
        );
    }
    let handle_color = if response.hovered() || response.dragged() {
        accent_dark
    } else {
        accent
    };
    ui.painter().circle_filled(
        egui::pos2(handle_x, rect.center().y),
        handle_radius,
        handle_color,
    );

    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

fn stat_card(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &str,
    value: &str,
    hint: &str,
    palette: &Palette,
    accent: Color32,
) {
    let painter = ui.painter();
    painter.rect_filled(rect, 14.0, palette.panel);
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.top() + 22.0),
        Align2::LEFT_CENTER,
        label,
        regular(FONT_10),
        palette.muted,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.top() + 54.0),
        Align2::LEFT_CENTER,
        value,
        bold(FONT_22),
        accent,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.top() + 83.0),
        Align2::LEFT_CENTER,
        hint,
        regular(FONT_9),
        palette.muted,
    );
}

fn stats_cards(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    let width = ui.available_width();
    let average = summary.seconds / summary.days_active.max(1) as f64;
    let metrics = [
        (
            "Tempo ouvido",
            format_duration_long(summary.seconds),
            "no período",
        ),
        (
            "Músicas iniciadas",
            summary.plays.to_string(),
            "reproduções registradas",
        ),
        (
            "Faixas diferentes",
            summary.tracks.to_string(),
            "títulos distintos",
        ),
        (
            "Média por dia ativo",
            format_duration_long(average),
            "tempo de áudio",
        ),
    ];

    ui.add_space(8.0);
    // O CustomTkinter distribui o espaço extra do grid igualmente, mas as
    // colunas partem de larguras mínimas diferentes (textos dos cards).
    let left_base = 110.0;
    let right_base = 132.0;
    let share = ((width - left_base - right_base) / 2.0).max(0.0);
    let left_width = (left_base + share - 6.0).max(0.0);
    let right_width = (right_base + share - 6.0).max(0.0);
    for row in 0..2 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let left_index = row * 2;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(left_width, 107.0), Sense::hover());
            let (label, value, hint) = &metrics[left_index];
            stat_card(ui, rect, label, value, hint, palette, accent);
            ui.add_space(12.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(right_width, 107.0), Sense::hover());
            let (label, value, hint) = &metrics[left_index + 1];
            stat_card(ui, rect, label, value, hint, palette, accent);
        });
        ui.add_space(if row == 0 { 8.0 } else { 4.0 });
    }
}

fn section_title(ui: &mut egui::Ui, title: &str, hint: &str, palette: &Palette) {
    ui.add_space(16.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        title,
        bold(FONT_13),
        palette.text,
    );
    if !hint.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            hint,
            regular(FONT_10),
            palette.muted,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn ranked_item(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: Option<&str>,
    title_bold: bool,
    plays: u64,
    seconds: f64,
    maximum: f64,
    palette: &Palette,
    accent: Color32,
) {
    ui.add_space(5.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        title,
        if title_bold {
            bold(FONT_12)
        } else {
            regular(FONT_12)
        },
        palette.text,
    );
    painter.text(
        egui::pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{plays}× · {}", format_duration_long(seconds)),
        regular(FONT_10),
        palette.muted,
    );
    if let Some(subtitle) = subtitle {
        let (subtitle_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
        ui.painter().text(
            egui::pos2(subtitle_rect.left(), subtitle_rect.center().y),
            Align2::LEFT_CENTER,
            subtitle,
            regular(FONT_10),
            palette.muted,
        );
    }

    ui.add_space(2.0);
    let (bar_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(bar_rect, 2.5, palette.track);
    let ratio = if maximum > 0.0 {
        (seconds / maximum).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    if ratio > 0.0 {
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, Vec2::new(bar_rect.width() * ratio, 5.0)),
            2.5,
            accent,
        );
    }
    ui.add_space(2.0);
}

fn ranked_tracks(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    section_title(ui, "Músicas mais ouvidas", "", palette);
    let maximum = summary
        .top_tracks
        .iter()
        .map(|item| item.seconds)
        .fold(0.0, f64::max)
        .max(1.0);
    for (position, item) in summary.top_tracks.iter().enumerate() {
        ranked_item(
            ui,
            &format!("{}. {}", position + 1, item.title),
            Some(&item.artist),
            true,
            item.plays,
            item.seconds,
            maximum,
            palette,
            accent,
        );
    }
}

fn ranked_artists(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    section_title(ui, "Artistas mais ouvidos", "", palette);
    let maximum = summary
        .top_artists
        .iter()
        .map(|item| item.seconds)
        .fold(0.0, f64::max)
        .max(1.0);
    for item in &summary.top_artists {
        ranked_item(
            ui,
            &item.artist,
            None,
            false,
            item.plays,
            item.seconds,
            maximum,
            palette,
            accent,
        );
    }
}

fn ranked_albums(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    section_title(ui, "Álbuns mais ouvidos", "", palette);
    if summary.top_albums.is_empty() {
        empty_section(ui, palette);
        return;
    }
    let maximum = summary
        .top_albums
        .iter()
        .map(|item| item.seconds)
        .fold(0.0, f64::max)
        .max(1.0);
    for item in &summary.top_albums {
        ranked_item(
            ui,
            &item.album,
            None,
            false,
            item.plays,
            item.seconds,
            maximum,
            palette,
            accent,
        );
    }
}

fn ranked_genres(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    section_title(ui, "Gêneros mais ouvidos", "", palette);
    if summary.top_genres.is_empty() {
        empty_section(ui, palette);
        return;
    }
    let maximum = summary
        .top_genres
        .iter()
        .map(|item| item.seconds)
        .fold(0.0, f64::max)
        .max(1.0);
    for item in &summary.top_genres {
        ranked_item(
            ui,
            &item.genre,
            None,
            false,
            item.plays,
            item.seconds,
            maximum,
            palette,
            accent,
        );
    }
}

fn empty_section(ui: &mut egui::Ui, palette: &Palette) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        "Ainda sem dados para este período.",
        regular(FONT_10),
        palette.muted,
    );
}

fn chart(
    ui: &mut egui::Ui,
    values: &[f64],
    labels: &[String],
    label_step: usize,
    palette: &Palette,
    accent: Color32,
) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 150.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, palette.panel);
    let left = rect.left() + 10.0;
    let right = rect.right() - 10.0;
    let top = rect.top() + 18.0;
    let bottom = rect.bottom() - 22.0;
    let maximum = values.iter().copied().fold(0.0, f64::max).max(1.0);
    let slot = (right - left) / values.len().max(1) as f32;
    let bar_width = (slot * 0.6).max(2.0);

    for (index, value) in values.iter().enumerate() {
        let x = left + index as f32 * slot + (slot - bar_width) / 2.0;
        let height = (bottom - top) * (*value / maximum) as f32;
        if height > 0.0 {
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(x, bottom - height),
                    egui::pos2(x + bar_width, bottom),
                ),
                0.0,
                accent,
            );
        }
        if index % label_step == 0 {
            if let Some(label) = labels.get(index) {
                ui.painter().text(
                    egui::pos2(x + bar_width / 2.0, rect.bottom() - 8.0),
                    Align2::CENTER_CENTER,
                    label,
                    regular(8.0),
                    palette.muted,
                );
            }
        }
    }

    if maximum > 1.0 {
        ui.painter().text(
            egui::pos2(right, rect.top() + 8.0),
            Align2::RIGHT_TOP,
            format_duration_long(maximum),
            regular(8.0),
            palette.muted,
        );
    }
}

fn hours_section(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    let hint = summary
        .peak_hour
        .as_ref()
        .map(|peak| {
            format!(
                "Pico: {:02}h · {}",
                peak.hour,
                format_duration_long(peak.seconds)
            )
        })
        .unwrap_or_default();
    section_title(ui, "Horários em que você mais ouve", &hint, palette);
    let values: Vec<f64> = summary.hours.iter().map(|item| item.seconds).collect();
    let labels: Vec<String> = (0..24).map(|hour| format!("{hour}h")).collect();
    chart(ui, &values, &labels, 3, palette, accent);
}

fn weekdays_section(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    let hint = summary
        .peak_weekday
        .as_ref()
        .map(|peak| format!("Pico: {}", WEEKDAY_NAMES[peak.weekday as usize]))
        .unwrap_or_default();
    section_title(ui, "Dias da semana", &hint, palette);
    let values: Vec<f64> = summary.weekdays.iter().map(|item| item.seconds).collect();
    let labels: Vec<String> = WEEKDAY_NAMES.iter().map(|name| name.to_string()).collect();
    chart(ui, &values, &labels, 1, palette, accent);
}

fn daily_section(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette, accent: Color32) {
    section_title(
        ui,
        &format!("Últimos {} dias", summary.daily.len()),
        "",
        palette,
    );
    let values: Vec<f64> = summary.daily.iter().map(|item| item.seconds).collect();
    let labels: Vec<String> = summary
        .daily
        .iter()
        .map(|item| {
            chrono::NaiveDate::parse_from_str(&item.date, "%Y-%m-%d")
                .map(|date| date.format("%d/%m").to_string())
                .unwrap_or_else(|_| item.date.clone())
        })
        .collect();
    let step = if values.len() > 7 { 2 } else { 1 };
    chart(ui, &values, &labels, step, palette, accent);
}

fn recent_section(ui: &mut egui::Ui, summary: &StatsSummary, palette: &Palette) {
    section_title(ui, "Histórico recente", "", palette);
    for item in &summary.recent {
        ui.add_space(2.0);
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::hover());
        ui.painter().rect_filled(rect, 8.0, palette.panel);
        let when = chrono::DateTime::from_timestamp(item.started_at as i64, 0)
            .map(|date| {
                date.with_timezone(&chrono::Local)
                    .format("%d/%m %H:%M")
                    .to_string()
            })
            .unwrap_or_else(|| "--".to_string());
        ui.painter().text(
            egui::pos2(rect.left() + 52.0, rect.center().y),
            Align2::CENTER_CENTER,
            when,
            regular(FONT_9),
            palette.muted,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 98.0, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{} — {}", item.title, item.artist),
            regular(FONT_10),
            palette.text,
        );
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            format_duration_long(item.listened_seconds),
            regular(FONT_9),
            palette.muted,
        );
        ui.add_space(2.0);
    }
}

impl eframe::App for PedradaApp {
    /// Trabalho que não desenha nada.
    ///
    /// O `eframe` pode chamar apenas `logic` quando a janela está minimizada ou
    /// coberta — justamente o caso em que o player precisa continuar trocando
    /// de faixa. Por isso a reprodução, as estatísticas e o atualizador ficam
    /// aqui, e não dentro de `ui`.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_scan();
        self.poll_engine();
        self.tick_stats();
        self.poll_updater(ctx);

        // Quando o upload de uma capa termina, o RPC é atualizado com a URL.
        let mut uploaded = false;
        while self.upload_ready.try_recv().is_ok() {
            uploaded = true;
        }
        if uploaded {
            self.update_rpc();
        }

        if self.updater.periodic_due() {
            self.updater.check_periodic();
            ctx.request_repaint();
        }

        // Mantém a verificação de fim de faixa ativa mesmo quando a janela não
        // está em primeiro plano (janela coberta, minimizada ou sem foco).
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_theme(&ctx);
        self.refresh_cover(&ctx);
        self.handle_keys(&ctx);

        self.main_window(ui);
        self.stats_window(&ctx);
        self.update_window(&ctx);
    }

    /// Finaliza a sessão de audição em aberto ao fechar a janela.
    ///
    /// Sem isso, os últimos segundos (e o `ended_at` da faixa) só seriam
    /// gravados na próxima abertura ou depois de 15 s de escuta.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let completed = self.track_completed();
        self.finish_stats(completed);
        self.save_config();
        self.discord.set_activity(None);
    }
}

/// Abre a janela principal.
pub fn run(initial_folder: Option<PathBuf>) -> eframe::Result {
    let title = format!("Pedrada Player {APP_VERSION}");
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([WINDOW_WIDTH, WINDOW_HEIGHT])
        .with_min_inner_size([WINDOW_MIN_WIDTH, WINDOW_MIN_HEIGHT])
        .with_title(title.clone());
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| Ok(Box::new(PedradaApp::new(cc, initial_folder)))),
    )
}

/// Ícone da janela, usando a mesma marca do aplicativo Android.
fn window_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/logo.png"
    ));
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    }))
}

#[cfg(test)]
mod tests {
    use super::format_bytes;

    #[test]
    fn formats_download_sizes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024), "3.0 MB");
    }
}
