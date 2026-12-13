use bytes::{Bytes, BytesMut};

/// Linear interpolation for the supported upsampling ratios. Keep one sample
/// across messages so packet boundaries have no effect on the waveform.
pub(crate) struct Resampler {
    source: i32,
    target: i32,
    offset: i32,
    previous: Option<i16>,
}

impl Resampler {
    pub(crate) fn new(source: u32, target: u32) -> Self {
        debug_assert!(target >= source);
        Self {
            source: source as i32,
            target: target as i32,
            offset: 0,
            previous: None,
        }
    }

    pub(crate) fn convert(&mut self, pcm: Bytes) -> Bytes {
        if self.source == self.target {
            return pcm;
        }
        let mut output = BytesMut::with_capacity(pcm.len() * 2);
        for sample in pcm.chunks_exact(2) {
            let sample = i16::from_le_bytes([sample[0], sample[1]]);
            if let Some(previous) = self.previous.replace(sample) {
                self.interpolate(previous, sample, &mut output);
            }
        }
        output.freeze()
    }

    pub(crate) fn finish(&mut self) -> Bytes {
        let mut output = BytesMut::new();
        if let Some(last) = self.previous.take() {
            self.interpolate(last, last, &mut output);
        }
        output.freeze()
    }

    fn interpolate(&mut self, from: i16, to: i16, output: &mut BytesMut) {
        while self.offset < self.target {
            let sum = i32::from(from) * (self.target - self.offset) + i32::from(to) * self.offset;
            output.extend_from_slice(&((sum / self.target) as i16).to_le_bytes());
            self.offset += self.source;
        }
        self.offset -= self.target;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsampling_preserves_phase_across_frames() {
        let pcm: Bytes = [0i16, 300, 600, 900]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>()
            .into();
        let mut resampler = Resampler::new(16_000, 24_000);
        let output = [
            resampler.convert(pcm.slice(..2)),
            resampler.convert(pcm.slice(2..6)),
            resampler.convert(pcm.slice(6..)),
            resampler.finish(),
        ]
        .concat();
        let samples: Vec<i16> = output
            .chunks_exact(2)
            .map(|s| i16::from_le_bytes([s[0], s[1]]))
            .collect();
        assert_eq!(samples, [0, 200, 400, 600, 800, 900]);
        assert!(resampler.finish().is_empty());
    }
}
