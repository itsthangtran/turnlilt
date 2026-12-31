//! Kept meeting audio: one CAF file per source with 16-bit mono samples.
//!
//! The size in the file header stays open, so a file that was cut off at any point still plays.
//! The store says how many frames count. A file may hold more, and is never shortened.
//!
//! Every operation works only on a regular file with a name that Turnlilt gives out, directly in
//! the media folder. It follows no link, and it checks again each time.
//!
//! Known limit: another program of the same user could replace the folder or a file between that
//! check and a deletion. Creating a file has no such moment for the file itself, only for the
//! folder. Closing it needs file calls relative to an open folder, which std does not offer yet.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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

    pub(crate) fn profile_dir(&self) -> &Path {
        &self.profile_dir
    }

    /// Starts an empty file and makes its name durable. Never opens anything that exists.
    pub(crate) fn create(&mut self, name: &str, rate: u32) -> io::Result<()> {
        if !self.has_folder()? {
            fs::create_dir(&self.dir)?;
            sync_dir(&self.profile_dir)?;
        }
        // Left behind by an attempt that failed.
        self.delete_empty(name)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.dir.join(name))?;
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

    /// Whether the media folder exists. An error if anything else, such as a link, has its name.
    fn has_folder(&self) -> io::Result<bool> {
        match fs::symlink_metadata(&self.dir) {
            Ok(found) if found.is_dir() => Ok(true),
            Ok(_) => Err(ErrorKind::NotADirectory.into()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// `None` when there is no such file. An error if it is not one that this module made.
    fn find(&self, name: &str) -> io::Result<Option<fs::Metadata>> {
        if !is_ours(name) {
            return Err(ErrorKind::InvalidInput.into());
        }
        if !self.has_folder()? {
            return Ok(None);
        }
        match fs::symlink_metadata(self.dir.join(name)) {
            Ok(found) if found.is_file() => Ok(Some(found)),
            Ok(_) => Err(ErrorKind::InvalidInput.into()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// How many whole frames the file holds. `None` when it is missing or lacks its header.
    pub(crate) fn frames(&self, name: &str) -> io::Result<Option<u64>> {
        let found = self.find(name)?;
        Ok(found.and_then(|file| Some(file.len().checked_sub(length(0))? / FRAME_BYTES)))
    }

    /// Deletes a recording. Succeeds only when it is gone for good, and one that is already missing
    /// counts. Call it only when the user or the row of the file asks for it.
    pub(crate) fn delete(&mut self, name: &str) -> io::Result<()> {
        self.close(name);
        if self.find(name)?.is_none() {
            return Ok(());
        }
        // Removes a name and never what a link points to.
        fs::remove_file(self.dir.join(name))?;
        sync_dir(&self.dir)
    }

    /// Deletes a file that holds no audio. False when it holds some, and then it stays.
    pub(crate) fn delete_empty(&mut self, name: &str) -> io::Result<bool> {
        if self.find(name)?.is_some_and(|file| file.len() > length(0)) {
            return Ok(false);
        }
        self.delete(name).map(|()| true)
    }

    /// Everything in the media folder with a name that Turnlilt gives out.
    pub(crate) fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        if self.has_folder()? {
            for entry in fs::read_dir(&self.dir)? {
                if let Ok(name) = entry?.file_name().into_string()
                    && is_ours(&name)
                {
                    names.push(name);
                }
            }
        }
        Ok(names)
    }

    pub(crate) fn describe(&self, name: &str) -> io::Result<Option<AudioFile>> {
        Ok(self.find(name)?.map(|file| AudioFile {
            name: name.to_owned(),
            bytes: file.len(),
            modified: file.modified().ok(),
        }))
    }
}

/// A recording on the disk, to show to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AudioFile {
    /// Its name in the media folder.
    pub(crate) name: String,
    pub(crate) bytes: u64,
    pub(crate) modified: Option<SystemTime>,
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
