//! Kept meeting audio: one CAF file per source with 16-bit mono samples.
//!
//! The size in the file header stays open, so a file that was cut off at any point still plays.
//! The store says how many frames count. This module never decides that.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub(crate) const MEDIA_DIR: &str = "media";
const HEADER_BYTES: usize = 68;
const FRAME_BYTES: u64 = 2;

pub(crate) struct Media {
    profile_dir: PathBuf,
    dir: PathBuf,
    /// Files of running sessions, by name.
    open: Vec<(String, File)>,
}

impl Media {
    /// Touches nothing on the disk.
    pub(crate) fn new(profile_dir: &Path) -> Self {
        Self {
            profile_dir: profile_dir.to_owned(),
            dir: profile_dir.join(MEDIA_DIR),
            open: Vec::new(),
        }
    }

    /// Starts an empty file and makes its name durable.
    pub(crate) fn create(&mut self, name: &str, rate: u32) -> io::Result<()> {
        match fs::create_dir(&self.dir) {
            Ok(()) => sync_dir(&self.profile_dir)?,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let mut file = File::create(self.dir.join(name))?;
        file.write_all(&header(rate))?;
        file.sync_all()?;
        sync_dir(&self.dir)?;
        self.open.push((name.to_owned(), file));
        Ok(())
    }

    /// Writes samples after the first `frames` frames and returns once they are durable. What an
    /// earlier failed write left there is replaced.
    pub(crate) fn write(&mut self, name: &str, frames: u64, samples: &[f32]) -> io::Result<()> {
        let (_, file) = self
            .open
            .iter_mut()
            .find(|(open, _)| open == name)
            .ok_or(ErrorKind::NotFound)?;
        file.seek(SeekFrom::Start(length(frames)))?;
        let mut bytes = [0; 8192];
        for samples in samples.chunks(bytes.len() / 2) {
            for (bytes, sample) in bytes.as_chunks_mut().0.iter_mut().zip(samples) {
                let sample = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
                *bytes = sample.to_le_bytes();
            }
            file.write_all(&bytes[..samples.len() * 2])?;
        }
        file.sync_data()
    }

    pub(crate) fn close(&mut self, name: &str) {
        self.open.retain(|(open, _)| open != name);
    }

    /// Cuts the file back to `frames` frames. False when it is missing or holds fewer.
    pub(crate) fn trim(&self, name: &str, frames: u64) -> io::Result<bool> {
        let path = self.dir.join(name);
        let found = match fs::metadata(&path) {
            Ok(file) => file.len(),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        if found > length(frames) {
            let file = OpenOptions::new().write(true).open(path)?;
            file.set_len(length(frames))?;
            file.sync_all()?;
        }
        Ok(found >= length(frames))
    }

    /// Succeeds only when the file is gone for good. A file that is already missing counts.
    pub(crate) fn delete(&mut self, name: &str) -> io::Result<()> {
        self.close(name);
        match fs::remove_file(self.dir.join(name)) {
            Ok(()) => sync_dir(&self.dir),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Names in the media directory that only this app gives out. Anything else there is not ours.
    pub(crate) fn names(&self) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(&self.dir) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut names = Vec::new();
        for entry in entries {
            if let Ok(name) = entry?.file_name().into_string()
                && is_ours(&name)
            {
                names.push(name);
            }
        }
        Ok(names)
    }
}

/// `session` is the 32 hexadecimal digits of a session ID.
pub(crate) fn file_name(session: &str, source: &str) -> String {
    format!("{session}-{source}.caf")
}

fn is_ours(name: &str) -> bool {
    name.split_once('-').is_some_and(|(session, rest)| {
        session.len() == 32
            && session.bytes().all(|byte| byte.is_ascii_hexdigit())
            && matches!(rest, "mic.caf" | "system.caf")
    })
}

const fn length(frames: u64) -> u64 {
    HEADER_BYTES as u64 + frames * FRAME_BYTES
}

/// File header, audio description, and a data chunk of unknown size, which must come last.
fn header(rate: u32) -> [u8; HEADER_BYTES] {
    const LITTLE_ENDIAN_INTEGERS: u32 = 2;
    let mut bytes = [0; HEADER_BYTES];
    let mut rest = &mut bytes[..];
    let mut put = |part: &[u8]| {
        let (start, end) = std::mem::take(&mut rest).split_at_mut(part.len());
        start.copy_from_slice(part);
        rest = end;
    };
    put(b"caff");
    put(&1_u16.to_be_bytes()); // version
    put(&0_u16.to_be_bytes()); // flags
    put(b"desc");
    put(&32_i64.to_be_bytes());
    put(&f64::from(rate).to_be_bytes());
    put(b"lpcm");
    put(&LITTLE_ENDIAN_INTEGERS.to_be_bytes());
    put(&2_u32.to_be_bytes()); // bytes per packet
    put(&1_u32.to_be_bytes()); // frames per packet
    put(&1_u32.to_be_bytes()); // channels
    put(&16_u32.to_be_bytes()); // bits per sample
    put(b"data");
    put(&(-1_i64).to_be_bytes()); // up to the end of the file
    put(&0_u32.to_be_bytes()); // edit count
    bytes
}

/// Makes new and removed names durable. Windows cannot open a directory as a file.
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}
