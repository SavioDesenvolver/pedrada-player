//! Ressamplação de alta qualidade entre a faixa e a saída de áudio.
//!
//! O conversor embutido do rodio usa interpolação linear ao subir a taxa e
//! descarta amostras ao baixar, o que emagrece os agudos e introduz ruído de
//! aliasing (rodio#584). Este módulo cobre a diferença com um filtro sinc
//! polifásico (rubato), o mesmo princípio do ffmpeg, e só entra em ação quando
//! o dispositivo não aceita a taxa nativa da faixa.

use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

/// Quadros de entrada por lote do filtro sinc.
const CHUNK_FRAMES: usize = 1024;

/// Prepara a fonte para a taxa alvo da saída.
///
/// Com taxas iguais a fonte passa direto, sem conversão nenhuma. Com taxas
/// diferentes ela é ressamplada por um filtro sinc; se a construção do filtro
/// falhar, a fonte volta intacta e o rodio faz a conversão como antes.
pub fn match_output_rate<S>(source: S, target_rate: SampleRate) -> MatchedSource<S>
where
    S: Source,
{
    if source.sample_rate().get() == target_rate.get() {
        MatchedSource::Direct(source)
    } else {
        match ResampledSource::new(source, target_rate) {
            Ok(resampled) => MatchedSource::Resampled(Box::new(resampled)),
            Err(source) => MatchedSource::Direct(source),
        }
    }
}

/// Fonte já adequada à taxa da saída.
pub enum MatchedSource<S> {
    /// Taxas coincidem: caminho transparente, amostra por amostra.
    Direct(S),
    /// Ressamplada com filtro sinc para a taxa da saída.
    Resampled(Box<ResampledSource<S>>),
}

impl<S: Source> Iterator for MatchedSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        match self {
            Self::Direct(source) => source.next(),
            Self::Resampled(source) => source.next(),
        }
    }
}

impl<S: Source> Source for MatchedSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        match self {
            Self::Direct(source) => source.current_span_len(),
            Self::Resampled(source) => source.current_span_len(),
        }
    }

    fn channels(&self) -> ChannelCount {
        match self {
            Self::Direct(source) => source.channels(),
            Self::Resampled(source) => source.channels(),
        }
    }

    fn sample_rate(&self) -> SampleRate {
        match self {
            Self::Direct(source) => source.sample_rate(),
            Self::Resampled(source) => source.sample_rate(),
        }
    }

    fn total_duration(&self) -> Option<Duration> {
        match self {
            Self::Direct(source) => source.total_duration(),
            Self::Resampled(source) => source.total_duration(),
        }
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        match self {
            Self::Direct(source) => source.try_seek(position),
            Self::Resampled(source) => source.try_seek(position),
        }
    }
}

/// Envolve uma fonte e a ressampla com filtro sinc para a taxa alvo.
pub struct ResampledSource<S> {
    source: S,
    processor: SincFixedIn<f32>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    ratio: f64,
    /// Quadros reais já lidos do decoder.
    input_frames: u64,
    /// Quadros de saída esperados no total; definido quando o decoder acaba.
    expected_frames: u64,
    /// Quadros de saída já produzidos.
    emitted_frames: u64,
    source_exhausted: bool,
    input: Vec<Vec<f32>>,
    silence: Vec<Vec<f32>>,
    output: Vec<Vec<f32>>,
    /// Próxima amostra (entrelaçada) dentro do buffer de saída.
    output_pos: usize,
    output_len: usize,
}

impl<S: Source> ResampledSource<S> {
    fn new(source: S, target_rate: SampleRate) -> Result<Self, S> {
        let channels = source.channels();
        let source_rate = source.sample_rate();
        let ratio = f64::from(target_rate.get()) / f64::from(source_rate.get());
        let parameters = SincInterpolationParameters {
            // 256 taps com corte em 95% de Nyquist: agudos preservados e
            // aliasing abaixo do audível, com custo de CPU baixo.
            sinc_len: 256,
            f_cutoff: 0.95,
            oversampling_factor: 128,
            interpolation: SincInterpolationType::Cubic,
            window: WindowFunction::BlackmanHarris2,
        };
        let Ok(processor) = SincFixedIn::<f32>::new(
            ratio,
            1.0,
            parameters,
            CHUNK_FRAMES,
            usize::from(channels.get()),
        ) else {
            return Err(source);
        };

        let silence = vec![vec![0.0; CHUNK_FRAMES]; usize::from(channels.get())];
        Ok(Self {
            // `true` devolve os buffers preenchidos com zeros e com o
            // tamanho exato que o processador espera.
            input: processor.input_buffer_allocate(true),
            output: processor.output_buffer_allocate(true),
            source,
            processor,
            channels,
            sample_rate: target_rate,
            ratio,
            input_frames: 0,
            expected_frames: u64::MAX,
            emitted_frames: 0,
            source_exhausted: false,
            silence,
            output_pos: 0,
            output_len: 0,
        })
    }

    /// Copia quadros do decoder para o buffer de entrada, por canal.
    fn pull_frames(&mut self, frames: usize) -> usize {
        let channels = usize::from(self.channels.get());
        let mut filled = 0;
        while filled < frames {
            let mut complete = true;
            for channel in 0..channels {
                match self.source.next() {
                    Some(sample) => self.input[channel][filled] = sample,
                    None => {
                        complete = false;
                        break;
                    }
                }
            }
            if !complete {
                break;
            }
            filled += 1;
        }
        self.input_frames += filled as u64;
        filled
    }

    fn take_output(&mut self) -> Option<f32> {
        let channels = usize::from(self.channels.get());
        let total = self.output_len * channels;
        if self.output_pos >= total {
            return None;
        }
        let flat = self.output_pos;
        self.output_pos += 1;
        let frame = flat / channels;
        let channel = flat % channels;
        Some(self.output[channel][frame])
    }

    /// Produz mais saída; `false` significa fim do fluxo.
    fn refill(&mut self) -> bool {
        loop {
            if !self.source_exhausted {
                let needed = self.processor.input_frames_next();
                let filled = self.pull_frames(needed);
                if filled == needed {
                    let Ok((_, written)) =
                        self.processor
                            .process_into_buffer(&self.input, &mut self.output, None)
                    else {
                        return false;
                    };
                    if self.begin_output(written) {
                        return true;
                    }
                    continue;
                }
                // O decoder acabou: congela o total esperado de quadros.
                self.source_exhausted = true;
                self.expected_frames = (self.input_frames as f64 * self.ratio).ceil() as u64
                    + self.processor.output_delay() as u64;
                if filled > 0 {
                    let partial: Vec<&[f32]> = self
                        .input
                        .iter()
                        .map(|channel| &channel[..filled])
                        .collect();
                    let Ok((_, written)) = self.processor.process_partial_into_buffer(
                        Some(&partial),
                        &mut self.output,
                        None,
                    ) else {
                        return false;
                    };
                    if self.begin_output(written) {
                        return true;
                    }
                }
                continue;
            }

            // Cauda do filtro: quadros de silêncio até completar o total
            // esperado, para que o fim da música não seja cortado antes da hora.
            if self.emitted_frames >= self.expected_frames {
                return false;
            }
            let Ok((_, written)) =
                self.processor
                    .process_into_buffer(&self.silence, &mut self.output, None)
            else {
                return false;
            };
            if !self.begin_output(written) {
                return false;
            }
            return true;
        }
    }

    /// Publica `written` quadros, respeitando o teto do fim do fluxo.
    fn begin_output(&mut self, written: usize) -> bool {
        if self.emitted_frames >= self.expected_frames || written == 0 {
            return false;
        }
        let allowed = usize::try_from(self.expected_frames - self.emitted_frames)
            .unwrap_or(written)
            .min(written);
        if allowed == 0 {
            return false;
        }
        self.emitted_frames += allowed as u64;
        self.output_len = allowed;
        self.output_pos = 0;
        true
    }
}

impl<S: Source> Iterator for ResampledSource<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        loop {
            if let Some(sample) = self.take_output() {
                return Some(sample);
            }
            if !self.refill() {
                return None;
            }
        }
    }
}

impl<S: Source> Source for ResampledSource<S> {
    fn current_span_len(&self) -> Option<usize> {
        let channels = usize::from(self.channels.get());
        let total = self.output_len * channels;
        (self.output_pos < total).then_some(total - self.output_pos)
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.source.try_seek(position)?;
        self.processor.reset();
        self.input_frames = 0;
        self.expected_frames = u64::MAX;
        self.emitted_frames = 0;
        self.source_exhausted = false;
        self.output_pos = 0;
        self.output_len = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::nz;

    /// Seno mono em uma taxa arbitrária, para testar sem placa de som.
    struct TestSine {
        rate: SampleRate,
        freq: f32,
        position: usize,
        length: usize,
    }

    impl TestSine {
        fn new(rate: SampleRate, freq: f32, length: usize) -> Self {
            Self {
                rate,
                freq,
                position: 0,
                length,
            }
        }
    }

    impl Iterator for TestSine {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            if self.position >= self.length {
                return None;
            }
            let time = self.position as f32 / self.rate.get() as f32;
            self.position += 1;
            Some((2.0 * std::f32::consts::PI * self.freq * time).sin())
        }
    }

    impl Source for TestSine {
        fn current_span_len(&self) -> Option<usize> {
            None
        }

        fn channels(&self) -> ChannelCount {
            nz!(1)
        }

        fn sample_rate(&self) -> SampleRate {
            self.rate
        }

        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs_f64(
                self.length as f64 / self.rate.get() as f64,
            ))
        }

        fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
            let frame = (position.as_secs_f64() * f64::from(self.rate.get())) as usize;
            self.position = frame.min(self.length);
            Ok(())
        }
    }

    /// Frequência estimada pelo espaçamento mediano entre cruzamentos por
    /// zero — robusta à cauda de silêncio que o filtro deixa nas pontas.
    fn dominant_frequency(samples: &[f32], rate: u32) -> f64 {
        let crossings: Vec<usize> = samples
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| pair[0] < 0.0 && pair[1] >= 0.0)
            .map(|(index, _)| index)
            .collect();
        let mut spacings: Vec<f64> = crossings
            .windows(2)
            .map(|pair| (pair[1] - pair[0]) as f64)
            .collect();
        if spacings.is_empty() {
            return 0.0;
        }
        spacings.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        f64::from(rate) / spacings[spacings.len() / 2]
    }

    fn assert_frequency(samples: &[f32], rate: u32, expected: f64) {
        let measured = dominant_frequency(samples, rate);
        assert!(
            (measured - expected).abs() <= expected * 0.02,
            "frequência medida {measured:.1} Hz, esperada ~{expected:.1} Hz"
        );
    }

    #[test]
    fn equal_rate_passes_through_untouched() {
        let source = TestSine::new(nz!(44100), 440.0, 4410);
        let matched = match_output_rate(source, nz!(44100));
        assert!(matches!(matched, MatchedSource::Direct(_)));
        let samples: Vec<f32> = matched.collect();
        assert_eq!(samples.len(), 4410);
        assert_frequency(&samples, 44100, 440.0);
    }

    #[test]
    fn upsampling_preserves_frequency_and_length() {
        let source = TestSine::new(nz!(44100), 440.0, 44100);
        let matched = match_output_rate(source, nz!(48000));
        assert!(matches!(matched, MatchedSource::Resampled(_)));
        assert_eq!(matched.sample_rate().get(), 48000);
        assert_eq!(matched.channels().get(), 1);

        let samples: Vec<f32> = matched.collect();
        let expected = 48000.0_f64;
        let tolerance = expected * 0.02;
        assert!(
            (samples.len() as f64 - expected).abs() <= tolerance,
            "comprimento {}: esperado ~{expected}",
            samples.len()
        );
        assert!(samples.iter().all(|sample| sample.is_finite()));
        assert_frequency(&samples, 48000, 440.0);
    }

    #[test]
    fn downsampling_preserves_frequency_without_aliasing() {
        let source = TestSine::new(nz!(48000), 440.0, 48000);
        let matched = match_output_rate(source, nz!(44100));
        assert!(matches!(matched, MatchedSource::Resampled(_)));

        let samples: Vec<f32> = matched.collect();
        let expected = 44100.0_f64;
        let tolerance = expected * 0.02;
        assert!(
            (samples.len() as f64 - expected).abs() <= tolerance,
            "comprimento {}: esperado ~{expected}",
            samples.len()
        );
        assert_frequency(&samples, 44100, 440.0);
    }

    #[test]
    fn seek_resets_the_filter_state() {
        let source = TestSine::new(nz!(44100), 440.0, 44100);
        let mut matched = match_output_rate(source, nz!(48000));

        let first: Vec<f32> = matched.by_ref().take(1000).collect();
        assert!(!first.is_empty());

        matched.try_seek(Duration::ZERO).unwrap();
        let restarted: Vec<f32> = matched.take(48).collect();
        // Depois do seek para o início, a saída volta a começar do primeiro
        // ciclo do seno (delay do filtro à parte, a amplitude se repete).
        assert_eq!(restarted.len(), 48);
        assert!(restarted.iter().all(|sample| sample.is_finite()));
        assert!(
            restarted[0].abs() <= 0.01,
            "início do seno: {}",
            restarted[0]
        );
    }
}
