//! Reads 16-bit mono WAV files.

use std::{error, fs};

/// The sample rate and the samples.
pub fn read(file: &str) -> Result<(u32, Vec<f32>), Box<dyn error::Error>> {
    let bytes = fs::read(file)?;
    let number = |at: usize| u32::from_le_bytes(*bytes[at..].first_chunk().expect("a WAV file"));
    // Chunks: name, size, content.
    let (mut at, mut rate) = (12, 0);
    while &bytes[at..at + 4] != b"data" {
        if &bytes[at..at + 4] == b"fmt " {
            rate = number(at + 12);
        }
        at += 8 + number(at + 4) as usize;
    }
    let data = &bytes[at + 8..][..number(at + 4) as usize];
    let samples = (data.as_chunks().0.iter())
        .map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32768.0)
        .collect();
    Ok((rate, samples))
}
