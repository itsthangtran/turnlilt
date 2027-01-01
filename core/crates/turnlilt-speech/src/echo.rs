use sonora_aec3::block::Block;
use sonora_aec3::block_processor::{BlockProcessor, BlockProcessorMetricsOutput};
use sonora_aec3::common::BLOCK_SIZE;
use sonora_aec3::config::EchoCanceller3Config;

use crate::RATE;

const FULL_SCALE: f32 = 32_768.0;
const CLIPPED: f32 = 0.99;
const JUMP: i64 = RATE as i64 / 50;
const WEIGHT_OF_ONE_ERROR: f32 = 0.02;
const ROOM_FOR_A_LATE_CLOCK: i64 = RATE as i64 / 25;
const LONGEST_WAIT: i64 = RATE as i64 / 4;
const MOST_KEPT: usize = RATE as usize * 60;
const LONGEST_ECHO: usize = RATE as usize * 12 / 100 / BLOCK_SIZE;
const LOUD_ENOUGH_TO_ECHO: f32 = 1e-5 * FULL_SCALE * FULL_SCALE;
const PLAYED_BEFORE_THE_FIRST_SIGN: usize = RATE as usize * 2 / BLOCK_SIZE;
const PLAYED_AFTER_THE_LAST_SIGN: usize = RATE as usize * 10 / BLOCK_SIZE;
const LOSS_BEFORE_ANY_ECHO_IS_LEARNED: f64 = -25.0;

/// Takes the sound of the Mac out of the microphone, which hears it again from loudspeakers.
/// Positions count samples at [`RATE`] on the clock of the session.
pub struct EchoCanceller {
    canceller: BlockProcessor,
    played: Played,
    mic: Follower,
    signs: SignsOfEcho,
    waiting: Vec<f32>,
    waiting_from: i64,
    block: Block,
    with_whole_voice: Block,
}

#[derive(Default)]
pub struct Cleaned {
    /// The whole voice of the user, with a little of the echo.
    pub for_words: Vec<f32>,
    /// No echo, but the voice loses parts while both speak.
    pub for_detector: Vec<f32>,
}

impl EchoCanceller {
    pub fn new() -> Self {
        let mut config = EchoCanceller3Config::default();
        config.filter.export_linear_aec_output = true;
        config.delay.delay_selection_thresholds.initial = 2;
        config.filter.refined.length_blocks = LONGEST_ECHO;
        config.filter.coarse.length_blocks = LONGEST_ECHO;
        let voice = &mut config.suppressor.dominant_nearend_detection;
        voice.enr_threshold = 0.5;
        voice.snr_threshold = 10.0;
        voice.trigger_threshold = 6;
        voice.use_during_initial_phase = false;
        Self {
            canceller: BlockProcessor::new(&config, RATE as usize, 1, 1),
            played: Played::default(),
            mic: Follower::default(),
            signs: SignsOfEcho::default(),
            waiting: Vec::new(),
            waiting_from: 0,
            block: Block::new(1, 1),
            with_whole_voice: Block::new(1, 1),
        }
    }

    pub fn play(&mut self, position: i64, samples: &[f32]) {
        self.played.push(position, samples);
    }

    pub const fn has_played_until(&self, position: i64) -> bool {
        self.played.end.next >= position
    }

    pub const fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Holds back what the Mac may not have reported as played yet, but not for long: a quiet Mac
    /// may report nothing.
    pub fn clean(&mut self, position: i64, samples: &[f32], cleaned: &mut Cleaned) {
        self.waiting_from = position - self.waiting.len() as i64;
        self.waiting.extend_from_slice(samples);
        let newest = self.waiting_from + self.waiting.len() as i64;
        let blocks = self.waiting.len() / BLOCK_SIZE;
        let ready = (0..blocks).take_while(|block| {
            let start = self.waiting_from + (block * BLOCK_SIZE) as i64;
            newest - start >= LONGEST_WAIT
                || self.has_played_until(start + BLOCK_SIZE as i64 + ROOM_FOR_A_LATE_CLOCK)
        });
        let ready = ready.count() * BLOCK_SIZE;
        self.clean_waiting(ready, cleaned);
    }

    /// Gives out what still waits.
    pub fn finish(&mut self, cleaned: &mut Cleaned) {
        let silence = self.waiting.len().next_multiple_of(BLOCK_SIZE) - self.waiting.len();
        self.waiting.resize(self.waiting.len() + silence, 0.0);
        self.clean_waiting(self.waiting.len(), cleaned);
        for output in [&mut cleaned.for_words, &mut cleaned.for_detector] {
            output.truncate(output.len() - silence);
        }
    }

    fn clean_waiting(&mut self, count: usize, cleaned: &mut Cleaned) {
        for block in self.waiting[..count].as_chunks::<BLOCK_SIZE>().0 {
            self.mic.follow(self.waiting_from);
            let heard_at = self.mic.next + ROOM_FOR_A_LATE_CLOCK;
            for (i, sample) in self.block.view_mut(0, 0).iter_mut().enumerate() {
                *sample = scaled(self.played.at(heard_at + i as i64));
            }
            let played = self.block.view(0, 0);
            let power = played.iter().map(|x| x * x).sum::<f32>() / BLOCK_SIZE as f32;
            self.canceller.buffer_render(&self.block);
            for (to, from) in self.block.view_mut(0, 0).iter_mut().zip(block) {
                *to = scaled(*from);
            }
            self.canceller.process_capture(
                false,
                block.iter().any(|x| x.abs() >= CLIPPED),
                Some(&mut self.with_whole_voice),
                &mut self.block,
            );
            let metrics = self.canceller.get_metrics();
            let hears_no_echo = (self.signs).show_no_echo(&metrics, power > LOUD_ENOUGH_TO_ECHO);
            let outputs = [
                (&mut cleaned.for_words, &self.with_whole_voice),
                (&mut cleaned.for_detector, &self.block),
            ];
            for (output, cleaned) in outputs {
                if hears_no_echo {
                    output.extend(block.iter().map(|x| scaled(*x) / FULL_SCALE));
                } else {
                    output.extend(cleaned.view(0, 0).iter().map(|x| x / FULL_SCALE));
                }
            }
            self.mic.next += BLOCK_SIZE as i64;
            self.waiting_from += BLOCK_SIZE as i64;
        }
        self.waiting.drain(..count);
        self.played.forget_before(self.mic.next);
    }
}

/// Whoever wears headphones has no echo, and then the canceller only takes parts of the voice or
/// adds the sound of the Mac.
#[derive(Default)]
struct SignsOfEcho {
    delay_ms: Option<i32>,
    any: bool,
    played_since: usize,
}

impl SignsOfEcho {
    fn show_no_echo(&mut self, metrics: &BlockProcessorMetricsOutput, plays: bool) -> bool {
        let found = self.delay_ms.replace(metrics.delay_ms);
        let moved = found.is_some_and(|delay_ms| delay_ms != metrics.delay_ms);
        if moved || metrics.echo_return_loss > LOSS_BEFORE_ANY_ECHO_IS_LEARNED {
            (self.any, self.played_since) = (true, 0);
        }
        self.played_since += usize::from(plays);
        let enough = if self.any {
            PLAYED_AFTER_THE_LAST_SIGN
        } else {
            PLAYED_BEFORE_THE_FIRST_SIGN
        };
        self.played_since >= enough
    }
}

fn scaled(sample: f32) -> f32 {
    let not_a_number_is_silence = if sample.is_nan() { 0.0 } else { sample };
    not_a_number_is_silence.clamp(-1.0, 1.0) * FULL_SCALE
}

#[derive(Default)]
struct Played {
    samples: Vec<f32>,
    end: Follower,
}

impl Played {
    fn push(&mut self, position: i64, samples: &[f32]) {
        let step = self.end.follow(position);
        let said_twice = usize::try_from(-step).unwrap_or(0);
        let missing = usize::try_from(step).unwrap_or(0).min(MOST_KEPT);
        self.samples
            .truncate(self.samples.len().saturating_sub(said_twice));
        self.samples.resize(self.samples.len() + missing, 0.0);
        self.samples.extend_from_slice(samples);
        self.end.next += samples.len() as i64;
        let too_many = self.samples.len().saturating_sub(MOST_KEPT);
        self.samples.drain(..too_many);
    }

    const fn from(&self) -> i64 {
        self.end.next - self.samples.len() as i64
    }

    fn at(&self, position: i64) -> f32 {
        let index = usize::try_from(position - self.from());
        let sample = index.ok().and_then(|at| self.samples.get(at));
        sample.copied().unwrap_or(0.0)
    }

    fn forget_before(&mut self, position: i64) {
        let old = usize::try_from(position - self.from()).unwrap_or(0);
        self.samples.drain(..old.min(self.samples.len()));
    }
}

/// Counts the samples of one device, and moves by one at a time where its clock runs faster or
/// slower than that of the session. A single late report moves nothing.
#[derive(Default)]
struct Follower {
    next: i64,
    drift: f32,
    started: bool,
}

impl Follower {
    fn follow(&mut self, position: i64) -> i64 {
        let error = position - self.next;
        let step = if !self.started || error.abs() > JUMP {
            (self.started, self.drift) = (true, 0.0);
            error
        } else {
            self.drift += (error as f32 - self.drift) * WEIGHT_OF_ONE_ERROR;
            let step = self.drift.clamp(-1.0, 1.0).trunc();
            self.drift -= step;
            step as i64
        };
        self.next += step;
        step
    }
}

#[cfg(test)]
mod tests;
