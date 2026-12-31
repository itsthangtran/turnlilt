use std::{error, fs};

pub fn read(file: &str) -> Result<(u32, Vec<f32>), Box<dyn error::Error>> {
    let bytes = fs::read(file)?;
    let number = |at: usize| u32::from_le_bytes(*bytes[at..].first_chunk().expect("a WAV file"));
    let name = |chunk: usize| &bytes[chunk..chunk + 4];
    let size = |chunk: usize| number(chunk + 4) as usize;
    let content = |chunk: usize| chunk + 8;
    let (mut chunk, mut rate) = (12, 0);
    while name(chunk) != b"data" {
        if name(chunk) == b"fmt " {
            rate = number(content(chunk) + 4);
        }
        chunk = content(chunk) + size(chunk);
    }
    let data = &bytes[content(chunk)..][..size(chunk)];
    let samples = (data.as_chunks().0.iter())
        .map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32768.0)
        .collect();
    Ok((rate, samples))
}
