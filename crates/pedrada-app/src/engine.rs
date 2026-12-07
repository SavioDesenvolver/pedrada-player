//! Ponte entre a interface e o motor de áudio.
//!
//! A troca automática de faixa não pode depender dos quadros da interface. No
//! Windows, quando a janela está minimizada ou coberta, o `eframe` pode rodar
//! apenas `App::logic` (ou até parar de repintar), e o áudio ficaria parado no
//! fim da faixa. Uma thread própria verifica o fim da faixa a cada 50 ms e
//! entrega os eventos para a interface.
//!
//! A interface continua podendo usar o motor normalmente: o `Mutex` serializa o
//! acesso entre a thread de áudio e o desenho da janela.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use pedrada_core::{AudioEngine, PlaybackEvent};

/// Intervalo de verificação do fim da faixa. O mesmo usado pela interface
/// antes, para a transição continuar parecendo imediata.
const TICK: Duration = Duration::from_millis(50);

/// Motor de áudio compartilhado com a thread que avança as faixas.
pub struct EngineHandle {
    engine: Arc<Mutex<AudioEngine>>,
    events: Receiver<PlaybackEvent>,
    stop: Arc<AtomicBool>,
    ticker: Option<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn new(engine: AudioEngine) -> Self {
        let engine = Arc::new(Mutex::new(engine));
        let (sender, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));

        let ticker = {
            let engine = Arc::clone(&engine);
            let stop = Arc::clone(&stop);
            thread::Builder::new()
                .name("audio-ticker".to_string())
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let event = {
                            let mut engine = lock(&engine);
                            engine.update()
                        };
                        if let Some(event) = event {
                            if sender.send(event).is_err() {
                                break;
                            }
                        }
                        thread::sleep(TICK);
                    }
                })
                .ok()
        };

        Self {
            engine,
            events,
            stop,
            ticker,
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, AudioEngine> {
        lock(&self.engine)
    }

    /// Evento produzido pela thread de áudio desde a última consulta.
    pub fn poll(&self) -> Option<PlaybackEvent> {
        self.events.try_recv().ok()
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(ticker) = self.ticker.take() {
            let _ = ticker.join();
        }
    }
}

/// Um `Mutex` envenenado não deve derrubar o player: o estado do áudio continua
/// consistente o bastante para seguir tocando.
fn lock(engine: &Mutex<AudioEngine>) -> MutexGuard<'_, AudioEngine> {
    engine
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pedrada_core::Track;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    /// Regressão do bug em que a faixa só avançava com a janela em primeiro
    /// plano. Precisa de uma saída de áudio; roda com `cargo test -- --ignored`.
    #[test]
    #[ignore = "precisa de uma saída de áudio disponível"]
    fn advances_without_the_interface() {
        let dir = tempfile::TempDir::new().unwrap();
        let first = dir.path().join("primeira.wav");
        let second = dir.path().join("segunda.wav");
        write_wav(&first, 0.3);
        write_wav(&second, 0.3);

        let engine = AudioEngine::new(
            vec![track(first), track(second)],
            50,
            false,
            pedrada_core::RepeatMode::Off,
        )
        .expect("saída de áudio");
        let handle = EngineHandle::new(engine);
        handle
            .lock()
            .play_first()
            .expect("iniciar a primeira faixa");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut advanced = false;
        while Instant::now() < deadline {
            if matches!(handle.poll(), Some(PlaybackEvent::Started(1))) {
                advanced = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        assert!(
            advanced,
            "a thread de áudio deve avançar sozinha quando a faixa termina"
        );
    }

    fn track(path: PathBuf) -> Track {
        Track {
            path,
            number: None,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            genre: String::new(),
            duration: 0.3,
            cover: None,
            source_url: None,
        }
    }

    /// WAV PCM 16 bits, mono, 8 kHz, tom simples.
    fn write_wav(path: &Path, seconds: f32) {
        let sample_rate = 8_000u32;
        let samples = (sample_rate as f32 * seconds) as u32;
        let data_len = samples * 2;
        let mut bytes = Vec::with_capacity(44 + data_len as usize);

        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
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
        std::fs::write(path, bytes).unwrap();
    }
}
