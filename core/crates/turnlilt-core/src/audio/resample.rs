//! Converts a stream of samples to another rate with a windowed sinc filter.

use std::f64::consts::PI;

/// Zero crossings of the filter on each side.
const CROSSINGS: f64 = 16.0;
/// Keeps the filter's slope below the frequency that would fold back.
const PASSBAND: f64 = 0.92;

pub struct Resampler {
    /// Output samples `up` per `down` input samples.
    up: usize,
    down: usize,
    /// Input samples on each side of an output sample.
    half: usize,
    /// One filter per position between two input samples.
    filters: Vec<f32>,
    /// Input that a later output still needs. Starts with `half` samples of silence.
    input: Vec<f32>,
    /// Position of the next output within `input`, in steps of 1/`up`.
    next: usize,
}

impl Resampler {
    /// Neither rate may be zero.
    pub fn new(from: u32, to: u32) -> Self {
        let divisor = gcd(from, to);
        let (up, down) = ((to / divisor) as usize, (from / divisor) as usize);
        // Relative to the input rate.
        let band = PASSBAND * (up as f64 / down as f64).min(1.0);
        let half = if up == down {
            0
        } else {
            (CROSSINGS / band).ceil() as usize
        };
        let mut filters = Vec::with_capacity(up * 2 * half);
        for phase in 0..up {
            let at = phase as f64 / up as f64;
            let filter: Vec<f64> = (0..2 * half)
                .map(|i| {
                    let x = i as f64 - (half as f64 - 1.0) - at;
                    let window = 0.5 + 0.5 * (PI * x / half as f64).cos();
                    let angle = PI * x * band;
                    window * if x == 0.0 { 1.0 } else { angle.sin() / angle }
                })
                .collect();
            let sum: f64 = filter.iter().sum();
            filters.extend(filter.iter().map(|value| (value / sum) as f32));
        }
        let mut resampler = Self {
            up,
            down,
            half,
            filters,
            input: Vec::new(),
            next: 0,
        };
        resampler.reset();
        resampler
    }

    /// Forgets the audio before a gap.
    pub fn reset(&mut self) {
        self.input.clear();
        self.input.resize(self.half, 0.0);
        self.next = self.half * self.up;
    }

    /// Output sample `n` since the reset is the input at `n * from / to`.
    pub fn push(&mut self, samples: &[f32], output: &mut Vec<f32>) {
        if self.half == 0 {
            output.extend_from_slice(samples);
            return;
        }
        self.input.extend_from_slice(samples);
        loop {
            let (at, phase) = (self.next / self.up, self.next % self.up);
            let Some(input) = self.input.get(at + 1 - self.half..at + 1 + self.half) else {
                break;
            };
            let filter = &self.filters[phase * 2 * self.half..][..2 * self.half];
            output.push(input.iter().zip(filter).map(|(a, b)| a * b).sum());
            self.next += self.down;
        }
        let done = (self.next / self.up + 1 - self.half).min(self.input.len());
        self.input.drain(..done);
        self.next -= done * self.up;
    }

    /// Gives out what still waits for later audio. Follow it with `reset`.
    pub fn finish(&mut self, output: &mut Vec<f32>) {
        // Exactly enough silence to reach the last input sample.
        let silence = [0.0; 16];
        let mut left = self.half;
        while left > 0 {
            let count = left.min(silence.len());
            self.push(&silence[..count], output);
            left -= count;
        }
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 16_000;

    fn tone(rate: u32, hertz: f64, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|i| (2.0 * PI * hertz * i as f64 / f64::from(rate)).sin() as f32)
            .collect()
    }

    fn convert(rate: u32, input: &[f32], step: usize) -> Vec<f32> {
        let mut resampler = Resampler::new(rate, RATE);
        let mut output = Vec::new();
        for chunk in input.chunks(step) {
            resampler.push(chunk, &mut output);
        }
        resampler.finish(&mut output);
        output
    }

    #[test]
    fn speech_keeps_its_level_and_its_time() {
        for rate in [8_000, 16_000, 24_000, 44_100, 48_000, 96_000] {
            let output = convert(rate, &tone(rate, 1000.0, 2.0), 480);
            assert_eq!(output.len(), 32_000, "{rate}");
            let expected = tone(RATE, 1000.0, 2.0);
            let worst = (200..31_800)
                .map(|i| (output[i] - expected[i]).abs())
                .fold(0.0, f32::max);
            assert!(worst < 0.01, "{rate}: {worst}");
        }
    }

    #[test]
    fn sound_that_16_khz_cannot_hold_does_not_fold_back() {
        for rate in [44_100, 48_000, 96_000] {
            let output = convert(rate, &tone(rate, 9_500.0, 1.0), 480);
            let loudest = output[200..15_800]
                .iter()
                .fold(0.0_f32, |max, x| max.max(x.abs()));
            assert!(loudest < 0.003, "{rate}: {loudest}");
        }
    }

    #[test]
    fn the_size_of_the_batches_changes_nothing() {
        let input = tone(44_100, 440.0, 0.5);
        let whole = convert(44_100, &input, input.len());
        for step in [1, 7, 441, 5000] {
            assert!(convert(44_100, &input, step) == whole, "{step}");
        }
    }
}
