use crate::PROVIDER_AUDIO;

const RATE: usize = PROVIDER_AUDIO.rate() as usize;
const WINDOW_SAMPLES: usize = RATE / 50;
const SILENCE_SAMPLES: usize = RATE * 3 / 5;
const SPEECH_RMS: u64 = 180;
const SPEECH_ENERGY: u64 = SPEECH_RMS * SPEECH_RMS * WINDOW_SAMPLES as u64;

#[derive(Default)]
pub struct LocalActivity {
    heard: bool,
    start_pending: bool,
    finished: bool,
    quiet_samples: usize,
    window_samples: usize,
    window_energy: u64,
}

impl LocalActivity {
    pub fn append(&mut self, pcm: &[u8]) {
        for sample in pcm.chunks_exact(2) {
            if self.finished {
                break;
            }
            let value = i64::from(i16::from_le_bytes([sample[0], sample[1]]));
            self.window_energy += (value * value) as u64;
            self.window_samples += 1;
            if self.window_samples != WINDOW_SAMPLES {
                continue;
            }
            self.window_samples = 0;
            if std::mem::take(&mut self.window_energy) >= SPEECH_ENERGY {
                self.start_pending |= !self.heard;
                self.heard = true;
                self.quiet_samples = 0;
            } else if self.heard {
                self.quiet_samples += WINDOW_SAMPLES;
                self.finished = self.quiet_samples >= SILENCE_SAMPLES;
            }
        }
    }

    pub fn take_start(&mut self) -> bool {
        std::mem::take(&mut self.start_pending)
    }

    pub fn heard(&self) -> bool {
        self.heard
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn finish(&mut self) {
        self.finished = true;
    }
}
