use std::{fs::OpenOptions, io::BufWriter, path::Path};

use anyhow::{Context, Result, bail, ensure};
use echo_protocol::{AudioFormat, MAX_INPUT_SECONDS};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

pub(super) fn load_audio(path: Option<&Path>) -> Result<(AudioFormat, Vec<u8>)> {
    let Some(path) = path else {
        let format = AudioFormat::Pcm16Mono16000;
        let samples = (0..format.rate() / 4)
            .flat_map(|n| {
                let angle = std::f64::consts::TAU * 440.0 * f64::from(n) / f64::from(format.rate());
                ((angle.sin() * 2_000.0) as i16).to_le_bytes()
            })
            .collect();
        return Ok((format, samples));
    };
    let mut reader =
        WavReader::open(path).with_context(|| format!("open WAV at {}", path.display()))?;
    let spec = reader.spec();
    ensure!(
        spec.channels == 1 && spec.bits_per_sample == 16 && spec.sample_format == SampleFormat::Int,
        "input WAV must be mono 16-bit PCM"
    );
    let format = match spec.sample_rate {
        16_000 => AudioFormat::Pcm16Mono16000,
        24_000 => AudioFormat::Pcm16Mono24000,
        _ => bail!("input WAV must be 16 or 24 kHz"),
    };
    ensure!(
        reader.duration() > 0
            && reader.duration() as usize <= format.rate() as usize * MAX_INPUT_SECONDS,
        "input WAV must contain up to {MAX_INPUT_SECONDS} seconds of audio"
    );
    let mut pcm = Vec::with_capacity(reader.duration() as usize * size_of::<i16>());
    for sample in reader.samples::<i16>() {
        pcm.extend_from_slice(&sample?.to_le_bytes());
    }
    Ok((format, pcm))
}

pub(super) fn write_audio(path: &Path, format: AudioFormat, pcm: &[u8]) -> Result<()> {
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .with_context(|| format!("create WAV at {}", path.display()))?;
    let mut writer = WavWriter::new(
        BufWriter::new(file),
        WavSpec {
            channels: 1,
            sample_rate: format.rate(),
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        },
    )?;
    for sample in pcm.chunks_exact(2) {
        writer.write_sample(i16::from_le_bytes([sample[0], sample[1]]))?;
    }
    writer.finalize()?;
    Ok(())
}
