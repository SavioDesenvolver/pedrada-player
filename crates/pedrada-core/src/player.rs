//! Reprodução de áudio e regras de fila.
//!
//! A crate é dividida em duas partes para poder testar as decisões sem abrir
//! uma saída de som:
//!
//! - [`Playback`] guarda apenas o estado da fila (faixa atual, histórico,
//!   aleatório e repetição) e não conhece o `rodio`.
//! - [`AudioEngine`] liga esse estado ao decodificador e à saída padrão.
//!
//! O comportamento espelha o player Python: `next` manual sempre avança
//! (inclusive dando a volta), o fim natural respeita o modo de repetição e o
//! "anterior" no aleatório volta pelo histórico.

use std::fmt;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source};

use crate::config::RepeatMode;
use crate::resample::match_output_rate;
use crate::Track;

/// Eventos produzidos enquanto o motor avança sozinho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackEvent {
    /// Uma nova faixa começou a tocar.
    Started(usize),
    /// A playlist terminou (sem repetição).
    Ended,
}

/// Falhas ao abrir a saída de som ou decodificar uma faixa.
#[derive(Debug)]
pub enum AudioError {
    Device(String),
    Decode { path: String, reason: String },
    TrackNotFound(usize),
    Seek(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Device(reason) => write!(
                formatter,
                "não foi possível abrir a saída de áudio: {reason}"
            ),
            Self::Decode { path, reason } => {
                write!(formatter, "não foi possível tocar {path}: {reason}")
            }
            Self::TrackNotFound(index) => write!(formatter, "faixa {index} não existe"),
            Self::Seek(reason) => write!(formatter, "não foi possível buscar a posição: {reason}"),
        }
    }
}

impl std::error::Error for AudioError {}

pub type AudioResult<T> = Result<T, AudioError>;

/// Gerador pseudoaleatório pequeno e determinístico.
///
/// O player não precisa de qualidade criptográfica; um xorshift com semente do
/// relógio basta e evita uma dependência só para escolher a próxima faixa.
#[derive(Debug, Clone)]
struct Rng {
    state: u64,
}

impl Rng {
    fn from_clock() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::with_seed(seed)
    }

    fn with_seed(seed: u64) -> Self {
        Self { state: seed | 1 }
    }

    fn next_u64(&mut self) -> u64 {
        let mut value = self.state;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.state = value;
        value
    }

    fn below(&mut self, upper: usize) -> usize {
        debug_assert!(upper > 0);
        (self.next_u64() % upper as u64) as usize
    }
}

/// Regras de escolha da próxima faixa, separadas do estado para poderem ser
/// consultadas sem avançar (ver [`Playback::peek_next`]).
fn pick_with(
    len: usize,
    shuffle: bool,
    repeat: RepeatMode,
    rng: &mut Rng,
    current: usize,
    natural: bool,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if natural && repeat == RepeatMode::One {
        return Some(current);
    }
    if shuffle {
        if len == 1 {
            return Some(0);
        }
        // Sorteia entre as outras faixas, como o `random.choice` do Python.
        let choice = rng.below(len - 1);
        return Some(if choice >= current {
            choice + 1
        } else {
            choice
        });
    }
    if current + 1 < len {
        return Some(current + 1);
    }
    if repeat == RepeatMode::All || !natural {
        return Some(0);
    }
    None
}

/// Estado puro da fila de reprodução.
#[derive(Debug, Clone)]
pub struct Playback {
    len: usize,
    current: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
    history: Vec<usize>,
    rng: Rng,
}

impl Playback {
    pub fn new(len: usize) -> Self {
        Self {
            len,
            current: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            history: Vec::new(),
            rng: Rng::from_clock(),
        }
    }

    /// Cria uma fila com semente fixa, usada nos testes.
    #[cfg(test)]
    fn with_seed(len: usize, seed: u64) -> Self {
        Self {
            rng: Rng::with_seed(seed),
            ..Self::new(len)
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    /// Troca a lista de faixas e reinicia a fila.
    pub fn set_len(&mut self, len: usize) {
        self.len = len;
        self.current = None;
        self.history.clear();
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        self.shuffle = shuffle;
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.repeat = repeat;
    }

    /// Avança para o próximo modo: `off` → `all` → `one` → `off`.
    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.repeat = match self.repeat {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        self.repeat
    }

    /// Marca uma faixa como atual, guardando a anterior no histórico.
    pub fn select(&mut self, index: usize) -> Option<usize> {
        if index >= self.len {
            return None;
        }
        if let Some(current) = self.current {
            if current != index {
                self.remember(current);
            }
        }
        self.current = Some(index);
        Some(index)
    }

    /// Escolhe a próxima faixa sem avançar, como o `queue` do pygame.
    ///
    /// Serve para preparar a próxima faixa antes dela começar (por exemplo,
    /// enviar a capa para o Discord com antecedência). O resultado é o mesmo
    /// que a chamada seguinte de [`Self::next`] vai devolver.
    pub fn peek_next(&self, natural: bool) -> Option<usize> {
        let current = self.current?;
        // A cópia do gerador permite prever o sorteio sem consumir o estado
        // que a próxima chamada de `next` vai usar.
        let mut rng = self.rng.clone();
        pick_with(
            self.len,
            self.shuffle,
            self.repeat,
            &mut rng,
            current,
            natural,
        )
    }

    /// Escolhe a próxima faixa.
    ///
    /// `natural` é `true` no fim automático da faixa e `false` no botão
    /// "próxima". O botão sempre avança, mesmo sem repetição; o fim natural
    /// para no fim da lista quando a repetição está desligada.
    pub fn next(&mut self, natural: bool) -> Option<usize> {
        let current = self.current?;
        let index = pick_with(
            self.len,
            self.shuffle,
            self.repeat,
            &mut self.rng,
            current,
            natural,
        )?;
        self.select(index)
    }

    /// Volta uma faixa. No aleatório, desfaz o histórico.
    pub fn previous(&mut self) -> Option<usize> {
        if self.len == 0 {
            return None;
        }

        if self.shuffle {
            if let Some(index) = self.history.pop() {
                self.current = Some(index);
                return Some(index);
            }
        }

        let current = self.current.unwrap_or(0);
        let index = (current + self.len - 1) % self.len;
        self.select(index)
    }

    fn remember(&mut self, index: usize) {
        self.history.push(index);
        if self.history.len() > 200 {
            self.history.remove(0);
        }
    }
}

/// Motor de áudio: mantém um único [`Player`] do `rodio` e troca a fonte a
/// cada faixa. O dispositivo fica vivo enquanto o motor existir, e é reaberto
/// na taxa nativa de cada faixa quando o dispositivo aceita essa taxa.
pub struct AudioEngine {
    _device: MixerDeviceSink,
    player: Player,
    playback: Playback,
    tracks: Vec<Track>,
    volume: u8,
    paused: bool,
    active: bool,
    /// Taxa de amostragem atualmente aberta na saída.
    sink_rate: u32,
}

impl AudioEngine {
    /// Abre a saída padrão. Retorna erro quando não há dispositivo disponível.
    pub fn new(
        tracks: Vec<Track>,
        volume: u8,
        shuffle: bool,
        repeat: RepeatMode,
    ) -> AudioResult<Self> {
        let mut device = DeviceSinkBuilder::open_default_sink()
            .map_err(|error| AudioError::Device(error.to_string()))?;
        device.log_on_drop(false);
        let player = Player::connect_new(device.mixer());

        let mut playback = Playback::new(tracks.len());
        playback.set_shuffle(shuffle);
        playback.set_repeat(repeat);

        let mut engine = Self {
            _device: device,
            player,
            playback,
            tracks,
            volume: volume.min(100),
            paused: false,
            active: false,
            sink_rate: 0,
        };
        engine.sink_rate = engine._device.config().sample_rate().get();
        engine.apply_volume();
        Ok(engine)
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn playback(&self) -> &Playback {
        &self.playback
    }

    pub fn current_index(&self) -> Option<usize> {
        self.playback.current()
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.playback
            .current()
            .and_then(|index| self.tracks.get(index))
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        self.playback.set_shuffle(shuffle);
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.playback.set_repeat(repeat);
    }

    pub fn cycle_repeat(&mut self) -> RepeatMode {
        self.playback.cycle_repeat()
    }

    pub fn set_volume(&mut self, volume: u8) {
        self.volume = volume.min(100);
        self.apply_volume();
    }

    pub fn volume(&self) -> u8 {
        self.volume
    }

    /// Toca a faixa do índice informado, interrompendo a atual.
    pub fn play(&mut self, index: usize) -> AudioResult<()> {
        self.start(index)
    }

    /// Toca a primeira faixa disponível.
    pub fn play_first(&mut self) -> AudioResult<()> {
        self.start(0)
    }

    /// Pausa ou retoma; se nada estiver tocando, começa pela faixa atual.
    pub fn toggle(&mut self) -> AudioResult<()> {
        if self.tracks.is_empty() {
            return Ok(());
        }
        if !self.active {
            let index = self.playback.current().unwrap_or(0);
            return self.start(index);
        }
        if self.paused {
            self.player.play();
            self.paused = false;
        } else {
            self.player.pause();
            self.paused = true;
        }
        Ok(())
    }

    pub fn pause(&mut self) {
        if self.active && !self.paused {
            self.player.pause();
            self.paused = true;
        }
    }

    pub fn resume(&mut self) {
        if self.active && self.paused {
            self.player.play();
            self.paused = false;
        }
    }

    /// Próxima faixa. `natural` distingue o fim automático do botão.
    pub fn next(&mut self, natural: bool) -> AudioResult<Option<usize>> {
        match self.playback.next(natural) {
            Some(index) => {
                self.start(index)?;
                Ok(Some(index))
            }
            None => {
                self.stop_at_end();
                Ok(None)
            }
        }
    }

    pub fn previous(&mut self) -> AudioResult<Option<usize>> {
        match self.playback.previous() {
            Some(index) => {
                self.start(index)?;
                Ok(Some(index))
            }
            None => Ok(None),
        }
    }

    pub fn seek(&self, position: Duration) -> AudioResult<()> {
        let duration = self
            .current_track()
            .map(|track| track.duration)
            .unwrap_or_default();
        let target = clamp_to_duration(position, duration);
        self.player
            .try_seek(target)
            .map_err(|error| AudioError::Seek(error.to_string()))
    }

    /// Posição atual, limitada à duração conhecida da faixa.
    pub fn position(&self) -> Duration {
        let position = self.player.get_pos();
        match self.current_track() {
            Some(track) => clamp_to_duration(position, track.duration),
            None => position,
        }
    }

    /// Deve ser chamado periodicamente pela interface.
    ///
    /// Quando o `rodio` esvazia a fila sozinho, avança para a próxima faixa ou
    /// sinaliza o fim da playlist.
    pub fn update(&mut self) -> Option<PlaybackEvent> {
        if !self.active || self.paused || !self.player.empty() {
            return None;
        }

        match self.playback.next(true) {
            Some(index) => match self.start(index) {
                Ok(()) => Some(PlaybackEvent::Started(index)),
                Err(_) => {
                    self.stop_at_end();
                    Some(PlaybackEvent::Ended)
                }
            },
            None => {
                self.stop_at_end();
                Some(PlaybackEvent::Ended)
            }
        }
    }

    fn start(&mut self, index: usize) -> AudioResult<()> {
        let track = self
            .tracks
            .get(index)
            .ok_or(AudioError::TrackNotFound(index))?;
        let path = track.path.clone();

        let source = decode(&path)?;

        // Abre a saída na taxa nativa da faixa quando o dispositivo aceita;
        // se não aceitar, ressampla com filtro sinc em vez do conversor
        // linear do rodio (ver `match_output_rate`).
        self.ensure_sink_rate(source.sample_rate().get());
        let sink_rate = SampleRate::new(self.sink_rate).unwrap_or_else(|| source.sample_rate());
        let source = match_output_rate(source, sink_rate);

        // `stop` limpa a fila; `append` + `play` garante que a nova faixa
        // comece do zero mesmo se a anterior estava pausada.
        self.player.stop();
        self.player.append(source);
        self.player.play();

        self.playback.select(index);
        self.paused = false;
        self.active = true;
        self.apply_volume();
        Ok(())
    }

    /// Garante que a saída esteja aberta na taxa informada.
    ///
    /// Tocar na taxa nativa do arquivo deixa o caminho de áudio transparente,
    /// igual ao ffplay. Quando o dispositivo não aceita a taxa (comum no
    /// Windows em modo compartilhado), o builder recua para uma configuração
    /// suportada e a diferença fica por conta do filtro sinc. Se nem a
    /// reabertura for possível, mantém o dispositivo já aberto.
    fn ensure_sink_rate(&mut self, rate: u32) {
        if self.sink_rate == rate {
            return;
        }
        let Some(rate) = SampleRate::new(rate) else {
            return;
        };
        let opened = DeviceSinkBuilder::from_default_device()
            .and_then(|builder| builder.with_sample_rate(rate).open_sink_or_fallback());
        if let Ok(mut sink) = opened {
            sink.log_on_drop(false);
            self.sink_rate = sink.config().sample_rate().get();
            self.player = Player::connect_new(sink.mixer());
            self._device = sink;
            self.apply_volume();
        }
    }

    fn stop_at_end(&mut self) {
        self.player.stop();
        self.active = false;
        self.paused = false;
    }

    fn apply_volume(&self) {
        self.player.set_volume(f32::from(self.volume) / 100.0);
    }
}

/// Limita uma posição à duração da faixa somente quando ela é conhecida.
///
/// Arquivos sem metadados de duração reportam `0.0`; nesse caso a posição do
/// decodificador não pode ser zerada (isso travaria a barra de progresso).
fn clamp_to_duration(position: Duration, duration: f64) -> Duration {
    if duration > 0.0 {
        position.min(Duration::from_secs_f64(duration))
    } else {
        position
    }
}

fn decode(path: &Path) -> AudioResult<Decoder<BufReader<File>>> {
    let file = File::open(path).map_err(|error| AudioError::Decode {
        path: path.display().to_string(),
        reason: error.to_string(),
    })?;
    Decoder::try_from(BufReader::new(file)).map_err(|error| AudioError::Decode {
        path: path.display().to_string(),
        reason: error.to_string(),
    })
}

/// Duração decodificada do arquivo, útil para conferir metadados.
pub fn decoded_duration(path: impl AsRef<Path>) -> AudioResult<Duration> {
    let source = decode(path.as_ref())?;
    source.total_duration().ok_or_else(|| AudioError::Decode {
        path: path.as_ref().display().to_string(),
        reason: "duração desconhecida".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sequence(playback: &mut Playback, steps: usize, natural: bool) -> Vec<usize> {
        (0..steps).filter_map(|_| playback.next(natural)).collect()
    }

    #[test]
    fn sequential_playback_and_stop_at_end() {
        let mut playback = Playback::new(3);
        assert_eq!(playback.select(0), Some(0));
        assert_eq!(sequence(&mut playback, 2, true), vec![1, 2]);
        assert_eq!(playback.next(true), None);
        assert_eq!(playback.current(), Some(2));
    }

    #[test]
    fn manual_next_wraps_even_without_repeat() {
        let mut playback = Playback::new(3);
        playback.select(2);
        assert_eq!(playback.next(false), Some(0));
    }

    #[test]
    fn repeat_all_wraps_on_natural_end() {
        let mut playback = Playback::new(3);
        playback.set_repeat(RepeatMode::All);
        playback.select(2);
        assert_eq!(playback.next(true), Some(0));
    }

    #[test]
    fn repeat_one_keeps_the_same_track_on_natural_end() {
        let mut playback = Playback::new(3);
        playback.set_repeat(RepeatMode::One);
        playback.select(1);
        assert_eq!(playback.next(true), Some(1));
        assert_eq!(playback.current(), Some(1));
    }

    #[test]
    fn cycle_repeat_follows_python_order() {
        let mut playback = Playback::new(1);
        assert_eq!(playback.cycle_repeat(), RepeatMode::All);
        assert_eq!(playback.cycle_repeat(), RepeatMode::One);
        assert_eq!(playback.cycle_repeat(), RepeatMode::Off);
    }

    #[test]
    fn shuffle_never_repeats_the_current_track() {
        let mut playback = Playback::with_seed(5, 42);
        playback.set_shuffle(true);
        playback.select(2);

        for _ in 0..200 {
            let before = playback.current().unwrap();
            let next = playback.next(true).unwrap();
            assert_ne!(next, before);
            assert!(next < 5);
        }
    }

    #[test]
    fn shuffle_advances_the_rng_and_visits_every_track() {
        // Regressão: `Playback::pick` clonava o gerador, então o estado nunca
        // avançava e o "aleatório" ficava preso em duas faixas alternadas.
        let mut playback = Playback::with_seed(6, 0x5EED);
        playback.set_shuffle(true);
        playback.select(0);

        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..80 {
            seen.insert(playback.next(true).unwrap());
        }

        assert_eq!(seen.len(), 6, "o sorteio deve alcançar todas as faixas");
    }

    #[test]
    fn shuffle_with_a_single_track_stays_on_it() {
        let mut playback = Playback::with_seed(1, 7);
        playback.set_shuffle(true);
        playback.select(0);
        assert_eq!(playback.next(true), Some(0));
    }

    #[test]
    fn previous_uses_history_in_shuffle_mode() {
        let mut playback = Playback::with_seed(4, 9);
        playback.set_shuffle(true);
        playback.select(1);
        let next = playback.next(true).unwrap();

        assert_eq!(playback.previous(), Some(1));
        assert_eq!(playback.current(), Some(1));
        assert_eq!(playback.previous(), Some(0));
        assert_ne!(next, 1);
    }

    #[test]
    fn previous_without_shuffle_wraps_backwards() {
        let mut playback = Playback::new(3);
        playback.select(0);
        assert_eq!(playback.previous(), Some(2));
    }

    #[test]
    fn peek_next_does_not_advance() {
        let mut playback = Playback::with_seed(5, 42);
        playback.set_shuffle(true);
        playback.select(2);

        let peeked = playback.peek_next(true);
        assert_eq!(peeked, playback.peek_next(true));
        assert_eq!(playback.current(), Some(2));
        assert_eq!(playback.next(true), peeked);
    }

    #[test]
    fn peek_next_follows_the_sequential_order() {
        let mut playback = Playback::new(3);
        playback.select(0);
        assert_eq!(playback.peek_next(true), Some(1));
        assert_eq!(playback.peek_next(false), Some(1));
        assert_eq!(playback.current(), Some(0));
    }

    #[test]
    fn peek_next_is_none_without_a_current_track() {
        assert_eq!(Playback::new(3).peek_next(true), None);
    }

    #[test]
    fn history_is_bounded() {
        let mut playback = Playback::new(2);
        playback.select(0);
        for _ in 0..300 {
            playback.select(1);
            playback.select(0);
        }
        assert!(playback.history.len() <= 200);
    }

    #[test]
    fn clamps_positions_only_when_duration_is_known() {
        assert_eq!(
            clamp_to_duration(Duration::from_secs(90), 60.0),
            Duration::from_secs(60)
        );
        assert_eq!(
            clamp_to_duration(Duration::from_secs(90), 0.0),
            Duration::from_secs(90)
        );
        assert_eq!(
            clamp_to_duration(Duration::from_secs(30), 60.0),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn decodes_wav_without_opening_audio_device() {
        let root = tempfile::TempDir::new().unwrap();
        let path = root.path().join("tom.wav");
        std::fs::write(&path, test_wav(0.25)).unwrap();

        let duration = decoded_duration(&path).unwrap();

        assert!((duration.as_secs_f64() - 0.25).abs() < 0.01);
    }

    /// WAV PCM 16 bits, mono, 8 kHz, com um tom simples.
    fn test_wav(seconds: f32) -> Vec<u8> {
        let sample_rate = 8_000u32;
        let samples = (sample_rate as f32 * seconds) as u32;
        let data_len = samples * 2;
        let mut bytes = Vec::with_capacity(44 + data_len as usize);

        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
        bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());

        for index in 0..samples {
            let value = ((index as f32 * 0.05).sin() * 8_000.0) as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }
}
