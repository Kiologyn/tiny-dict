use anyhow::{Context, Result, anyhow, ensure};
use cpal::{FromSample, Sample, SizedSample, traits::*};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::*,
    },
};
use tinyasr::{Event, Models, Session, Word};

fn unpack(dir: &Path, file: &str, hash: &str) -> Result<Vec<u8>> {
    let data = std::fs::read(dir.join(file)).with_context(|| format!("Нет файла {file}"))?;
    ensure!(
        format!("{:x}", Sha256::digest(&data)) == hash,
        "Повреждён файл {file}"
    );
    let mut result = Vec::new();
    GzDecoder::new(&data[..]).read_to_end(&mut result)?;
    Ok(result)
}

pub struct Engine {
    models: Models,
    lid: tinyasr::lid::Model,
}
impl Engine {
    pub fn load(dir: &Path) -> Result<Self> {
        let asr = unpack(
            dir,
            "en-ru-uk.tzf.gz",
            "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
        )?;
        let vad = unpack(
            dir,
            "silero_vad.onnx.gz",
            "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
        )?;
        let mut models = Models::load(tinyasr::Files {
            asr: &asr,
            vad: &vad,
        })
        .map_err(|e| anyhow!("{e}"))?;
        models.set_threads(std::thread::available_parallelism().map_or(1, |v| v.get().min(4)));
        let bytes = unpack(
            dir,
            "tinylid.bin.gz",
            "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
        )?;
        let mut lid = tinyasr::lid::Model::from_bytes(&bytes).map_err(|e| anyhow!("{e}"))?;
        lid.set_vad(&vad).map_err(|e| anyhow!("{e}"))?;
        Ok(Self { models, lid })
    }
    pub fn start(&mut self, language: &str, initial: &[f32]) -> Result<Decoder<'_>> {
        let detected;
        let lang = if language == "auto" {
            detected = self
                .lid
                .detect(initial, &self.models.langs())
                .map_or("ru".into(), |(l, _)| l);
            &detected
        } else {
            language
        };
        let session =
            Session::new(&self.models, lang, Default::default()).map_err(|e| anyhow!(e))?;
        Ok(Decoder {
            session,
            stable: String::new(),
            partial: String::new(),
        })
    }
}
pub struct Decoder<'a> {
    session: Session<'a>,
    stable: String,
    partial: String,
}
fn append(text: &mut String, words: Vec<Word>) {
    for w in words {
        if !w.join && !text.is_empty() {
            text.push(' ')
        }
        text.push_str(&w.text)
    }
}
impl Decoder<'_> {
    fn apply(&mut self, events: Vec<Event>) {
        for event in events {
            match event {
                Event::Commit(words) => {
                    append(&mut self.stable, words);
                    self.partial.clear()
                }
                Event::Replace(words) => {
                    self.stable.clear();
                    append(&mut self.stable, words);
                    self.partial.clear()
                }
                Event::Partial { open, tail } => {
                    self.partial.clone_from(&self.stable);
                    append(&mut self.partial, open);
                    append(&mut self.partial, tail);
                }
                Event::Eou { .. } => (),
            }
        }
    }
    pub fn push(&mut self, x: &[f32]) -> &str {
        let ev = self.session.push(x);
        self.apply(ev);
        if self.partial.is_empty() {
            &self.stable
        } else {
            &self.partial
        }
    }
    pub fn finish(mut self) -> String {
        let ev = self.session.finish();
        self.apply(ev);
        self.stable
    }
}

pub fn devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|list| list.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

// Weighted integration over each output sample interval. Carry the fractional
// input frame across WASAPI packets, including at 44.1 kHz.
#[derive(Default)]
struct Mono {
    filled: u32,
    total: f32,
}
impl Mono {
    fn convert<T: Sample>(&mut self, data: &[T], channels: usize, rate: u32) -> Vec<f32>
    where
        f32: FromSample<T>,
    {
        let mut out = Vec::with_capacity(data.len() / channels * 16000 / rate as usize + 1);
        for frame in data.chunks_exact(channels) {
            let value = frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32;
            let mut left = 16000;
            while left > 0 {
                let part = left.min(rate - self.filled);
                self.total += value * part as f32;
                left -= part;
                self.filled += part;
                if self.filled == rate {
                    out.push(self.total / rate as f32);
                    *self = Self::default()
                }
            }
        }
        out
    }
}
pub struct Mic {
    pub stream: cpal::Stream,
    pub rx: Receiver<Vec<f32>>,
    pub failed: Arc<AtomicBool>,
}
impl Mic {
    pub fn open(name: &str) -> Result<Self> {
        let host = cpal::default_host();
        let d = if name.is_empty() {
            host.default_input_device()
        } else {
            host.input_devices()?
                .find(|d| d.name().as_deref().ok() == Some(name))
        }
        .context("Микрофон не найден")?;
        let cfg = d.default_input_config()?;
        match cfg.sample_format() {
            cpal::SampleFormat::F32 => Self::build::<f32>(d, cfg.into()),
            cpal::SampleFormat::I16 => Self::build::<i16>(d, cfg.into()),
            cpal::SampleFormat::I32 => Self::build::<i32>(d, cfg.into()),
            cpal::SampleFormat::U16 => Self::build::<u16>(d, cfg.into()),
            other => anyhow::bail!("Формат микрофона: {other}"),
        }
    }
    fn build<T: SizedSample>(d: cpal::Device, c: cpal::StreamConfig) -> Result<Self>
    where
        f32: FromSample<T>,
    {
        let (tx, rx) = sync_channel(256);
        let failed = Arc::new(AtomicBool::new(false));
        let (overflow, error) = (failed.clone(), failed.clone());
        let mut mono = Mono::default();
        let stream = d.build_input_stream(
            &c,
            move |data: &[T], _| {
                if !crate::HELD.load(Ordering::Acquire)
                    || crate::CANCEL.load(Ordering::Acquire)
                    || crate::INTERRUPTED.load(Ordering::Acquire)
                {
                    return;
                }
                let samples = mono.convert(data, c.channels as usize, c.sample_rate.0);
                let rms = (samples.iter().map(|x| x * x).sum::<f32>()
                    / samples.len().max(1) as f32)
                    .sqrt();
                crate::LEVEL.store(
                    ((rms * 12.).sqrt() * 100.).min(100.) as u32,
                    Ordering::Relaxed,
                );
                if tx.try_send(samples).is_err() {
                    overflow.store(true, Ordering::Release)
                }
            },
            move |_| error.store(true, Ordering::Release),
            None,
        )?;
        stream.play()?;
        Ok(Self { stream, rx, failed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_packets() {
        let mut m = Mono::default();
        let samples: Vec<_> = vec![0.25f32; 88200]
            .chunks(126)
            .flat_map(|x| m.convert(x, 2, 44100))
            .collect();
        assert_eq!(samples.len(), 16000);
        assert!(samples.iter().all(|v| *v == 0.25))
    }
    #[test]
    #[ignore = "requires local model files"]
    fn local_asr() {
        let mut engine = Engine::load(Path::new(".")).unwrap();
        for lang in ["ru", "uk", "en", "auto"] {
            let mut d = engine.start(lang, &[0.; 24000]).unwrap();
            d.push(&[0.; 32000]);
            assert!(d.finish().is_empty())
        }
        for (file, lang, expected) in [
            ("test.raw", "en", "hello"),
            ("russian.raw", "ru", "привет"),
            ("russian.raw", "auto", "привет"),
        ] {
            let Ok(bytes) = std::fs::read(file) else {
                continue;
            };
            let x: Vec<_> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| i16::from_le_bytes(*p) as f32 / 32768.)
                .collect();
            let mut d = engine.start(lang, &x[..x.len().min(32000)]).unwrap();
            let mut live = false;
            for block in x.chunks(1600) {
                live |= !d.push(block).is_empty()
            }
            let text = d.finish();
            println!("{text}");
            assert!(live && text.to_lowercase().contains(expected))
        }
    }
}
