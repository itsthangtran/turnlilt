use super::*;

const SECOND: usize = RATE as usize;
const BATCH: usize = SECOND / 50;
const LEARNED: usize = 5 * SECOND;

fn babble(seed: u32, seconds: usize) -> Vec<f32> {
    let mut state = seed;
    let mut smooth = 0.0;
    (0..seconds * SECOND)
        .map(|i| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            smooth = 0.6 * smooth + (state >> 16) as f32 / 65_536.0 - 0.5;
            let syllable = (i as f32 * std::f32::consts::TAU * 4.0 / RATE as f32).sin();
            0.3 * smooth * syllable.max(0.0)
        })
        .collect()
}

fn in_turns(mut samples: Vec<f32>, mine: usize) -> Vec<f32> {
    for (second, samples) in samples.chunks_mut(SECOND).enumerate() {
        if second % 2 != mine {
            samples.fill(0.0);
        }
    }
    samples
}

fn through_the_room(played: &[f32], delay: usize) -> Vec<f32> {
    let at = |i: usize, late: usize| i.checked_sub(delay + late).map_or(0.0, |i| played[i]);
    (0..played.len())
        .map(|i| 0.5 * at(i, 0) + 0.2 * at(i, 90) - 0.1 * at(i, 400))
        .collect()
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32
}

fn clean(played: &[f32], mic: &[f32], mic_clock: impl Fn(usize) -> i64) -> Cleaned {
    let (mut echo, mut cleaned) = (EchoCanceller::new(), Cleaned::default());
    for (i, (played, mic)) in played.chunks(BATCH).zip(mic.chunks(BATCH)).enumerate() {
        echo.play((i * BATCH) as i64, played);
        echo.clean(mic_clock(i * BATCH), mic, &mut cleaned);
    }
    echo.finish(&mut cleaned);
    cleaned
}

const fn on_time(position: usize) -> i64 {
    position as i64
}

#[test]
fn what_the_mac_plays_leaves_the_microphone() {
    for delay_ms in [0, 30, 200, 400] {
        let played = babble(1, 12);
        let mic = through_the_room(&played, delay_ms * SECOND / 1000);
        let cleaned = clean(&played, &mic, on_time);
        let left = power(&cleaned.for_detector[LEARNED..]) / power(&mic[LEARNED..]);
        assert!(left < 0.001, "{delay_ms} ms: {left}");
        let left = power(&cleaned.for_words[LEARNED..]) / power(&mic[LEARNED..]);
        assert!(left < 0.05, "{delay_ms} ms: {left}");
    }
}

#[test]
fn an_echo_that_seems_to_come_before_its_sound_leaves_too() {
    let played = babble(1, 12);
    let mic = through_the_room(&played, 0);
    let early = |position| position as i64 - 20 * i64::from(RATE) / 1000;
    let cleaned = clean(&played, &mic, early);
    let left = power(&cleaned.for_detector[LEARNED..]) / power(&mic[LEARNED..]);
    assert!(left < 0.001, "{left}");
}

#[test]
fn a_voice_in_headphones_stays_exactly_as_it_is_also_while_the_others_speak() {
    let (played, voice) = (babble(1, 12), babble(2, 12));
    let cleaned = clean(&played, &voice, on_time);
    assert_eq!(cleaned.for_words.len(), voice.len());
    for output in [&cleaned.for_words, &cleaned.for_detector] {
        assert!(output[LEARNED..] == voice[LEARNED..]);
    }
}

#[test]
fn headphones_taken_off_are_noticed() {
    let (played, voice) = (babble(1, 40), babble(2, 40));
    let off = 20 * SECOND;
    let mut mic = voice.clone();
    mic[off..].copy_from_slice(&through_the_room(&played, SECOND / 20)[off..]);
    let cleaned = clean(&played, &mic, on_time);
    assert!(cleaned.for_detector[LEARNED..off] == voice[LEARNED..off]);
    let noticed = off + 5 * SECOND;
    let left = power(&cleaned.for_detector[noticed..]) / power(&mic[noticed..]);
    assert!(left < 0.01, "{left}");
}

#[test]
fn a_device_whose_clock_runs_faster_keeps_its_echo_out() {
    const PARTS_PER_MILLION: f64 = 200.0;
    let played = babble(1, 120);
    let heard = through_the_room(&played, SECOND / 20);
    let stretch = 1.0 + PARTS_PER_MILLION / 1e6;
    let mic: Vec<_> = (0..heard.len() - 1)
        .map(|i| {
            let at = i as f64 / stretch;
            let (index, part) = (at as usize, at.fract() as f32);
            heard[index] * (1.0 - part) + heard[index + 1] * part
        })
        .collect();
    let jitter = |position: usize| (position / BATCH * 7 % 11) as i64 - 5;
    let clock = |position: usize| (position as f64 / stretch) as i64 + jitter(position);
    let cleaned = clean(&played, &mic, clock);
    let last = mic.len() - 20 * SECOND;
    let left = power(&cleaned.for_detector[last..]) / power(&mic[last..]);
    assert!(left < 0.01, "{left}");
}

#[test]
fn every_sample_comes_out_once_whatever_the_size_of_the_batches() {
    let voice = babble(3, 1);
    for size in [1, 63, 64, 100, 5_000] {
        let (mut echo, mut cleaned) = (EchoCanceller::new(), Cleaned::default());
        let mut position = 0;
        for batch in voice.chunks(size) {
            echo.clean(position, batch, &mut cleaned);
            position += batch.len() as i64;
            let held_back = position as usize - cleaned.for_words.len();
            assert_eq!(held_back, echo.waiting());
            assert!(
                held_back < LONGEST_WAIT as usize + BLOCK_SIZE,
                "{held_back}"
            );
        }
        echo.finish(&mut cleaned);
        assert_eq!(cleaned.for_words.len(), voice.len(), "{size}");
        assert_eq!(cleaned.for_detector.len(), voice.len(), "{size}");
    }
}

#[test]
fn a_broken_sample_does_not_silence_the_rest() {
    for broken in [f32::NAN, f32::INFINITY, -1e30] {
        let (mut played, mut voice) = (in_turns(babble(1, 9), 1), in_turns(babble(2, 9), 0));
        (played[SECOND], voice[SECOND]) = (broken, broken);
        let cleaned = clean(&played, &voice, on_time);
        assert!(cleaned.for_words.iter().all(|x| x.is_finite()));
        let heard = power(&cleaned.for_detector[LEARNED..]) / power(&voice[LEARNED..]);
        assert!(heard > 0.3, "{broken}: {heard}");
    }
}

#[test]
fn the_echo_stays_out_after_both_inputs_were_away() {
    let played = babble(1, 20);
    let mic = through_the_room(&played, SECOND / 20);
    let (mut echo, mut cleaned) = (EchoCanceller::new(), Cleaned::default());
    for (i, (played, mic)) in played.chunks(BATCH).zip(mic.chunks(BATCH)).enumerate() {
        let at = i * BATCH;
        let away = if at < 10 * SECOND { 0 } else { 600 * SECOND };
        echo.play((at + away) as i64, played);
        echo.clean((at + away) as i64, mic, &mut cleaned);
    }
    let from = 14 * SECOND;
    let left = power(&cleaned.for_detector[from..]) / power(&mic[from..]);
    assert!(left < 0.01, "{left}");
}
