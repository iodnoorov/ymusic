//! Sparse checkpoints for contiguous MPEG-1 Layer III streams. Never infer a
//! timestamp from nominal bitrate, a TOC, or the contents of a sparse hole.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const STEP: u64 = 32;
const MAX_BYTES: u64 = 64 << 20;
const TTL: u64 = 86400;

#[derive(Default, Serialize, Deserialize, Clone)]
pub(crate) struct Index {
    created: u64,
    rate: u32,
    frames: u64,
    next: u64,
    offsets: Vec<u64>,
    #[serde(skip)]
    disabled: bool,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Index {
    pub fn fresh() -> Self {
        Self {
            created: now(),
            ..Default::default()
        }
    }
    pub fn frontier(&self) -> u64 {
        self.next
    }
    pub fn checkpoint(&self, rate: u32, sample: u64) -> Option<(u64, u64)> {
        if self.disabled || rate != self.rate || sample >= self.frames * 1152 {
            return None;
        }
        // Decode at least 16 earlier packets for reservoir and synthesis history.
        let slot = (sample / 1152).checked_sub(16)? / STEP;
        Some((
            *self.offsets.get(slot as usize)?,
            sample - slot * STEP * 1152,
        ))
    }

    pub fn advance(&mut self, file: &fs::File, end: u64) {
        if self.disabled {
            return;
        }
        let mut buf = [0; 65536];
        while end > self.next {
            let start = self.next;
            let n = (end - start).min(buf.len() as u64) as usize;
            if file.read_exact_at(&mut buf[..n], start).is_err() {
                self.disabled = true;
                return;
            }
            while self.next < start + n as u64 {
                let b = &buf[(self.next - start) as usize..n];
                if b.len() < 10 {
                    break;
                }
                if self.next == 0 && b.starts_with(b"ID3") {
                    if b[6..10].iter().any(|v| *v >= 128) || b[5] & 16 != 0 {
                        self.disabled = true;
                        return;
                    }
                    let len = b[6..10].iter().fold(0u64, |a, &x| a * 128 + u64::from(x));
                    if len + 10 > end {
                        return;
                    }
                    self.next = len + 10;
                    continue;
                }
                let rate = [44100, 48000, 32000, 0][usize::from((b[2] >> 2) & 3)];
                let kbps = [
                    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0,
                ][usize::from(b[2] >> 4)];
                if b[0] != 255
                    || b[1] & 0xfe != 0xfa
                    || rate == 0
                    || kbps == 0
                    || (self.rate != 0 && rate != self.rate)
                {
                    // A trailing ID3v1 tag does not change any previous offsets.
                    if !b.starts_with(b"TAG") {
                        self.disabled = true
                    }
                    return;
                }
                let len = (144000 * kbps / rate + u32::from((b[2] >> 1) & 1)) as usize;
                if b.len() < len {
                    break;
                }
                let side = if b[3] >> 6 == 3 { 21 } else { 36 };
                let tag = matches!(&b[side..side + 4], b"Info" | b"Xing") || &b[36..40] == b"VBRI";
                let header = if b[1] & 1 == 0 { 6 } else { 4 };
                let tag_start = if &b[36..40] == b"VBRI" { 36 } else { side };
                if tag && (self.rate != 0 || b[header..tag_start].iter().any(|&v| v != 0)) {
                    self.disabled = true;
                    return;
                }
                self.rate = rate;
                if !tag {
                    if self.frames.is_multiple_of(STEP) {
                        self.offsets.push(self.next)
                    }
                    self.frames += 1;
                }
                self.next += len as u64;
            }
            if self.next == start || n < buf.len() {
                break;
            }
        }
    }
}

pub(crate) fn path(id: &str, etag: &str, total: u64) -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::home_dir().map(|p| {
                p.join(if cfg!(target_os = "macos") {
                    "Library/Caches"
                } else {
                    ".cache"
                })
            })
        })?;
    let key = Sha256::digest(format!("v1\0{id}\0{etag}\0{total}"));
    Some(root.join("ymusic/mp3-index").join(format!("{key:x}.idx")))
}
pub(crate) fn load(path: &Path, total: u64) -> Option<Index> {
    load_at(path, total, now())
}
fn load_at(path: &Path, total: u64, time: u64) -> Option<Index> {
    if fs::metadata(path).ok()?.len() > 4 << 20 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let (sum, data) = bytes.split_at_checked(32)?;
    if Sha256::digest(data)[..] != *sum {
        return None;
    }
    let idx: Index = serde_json::from_slice(data).ok()?;
    (time.checked_sub(idx.created)? < TTL
        && idx.next <= total
        && idx.frames <= total / 96
        && idx.frames.div_ceil(STEP) == idx.offsets.len() as u64
        && idx.offsets.last()? < &idx.next
        && idx.offsets.windows(2).all(|p| p[0] < p[1]))
    .then_some(idx)
}
pub(crate) fn save(path: &Path, index: &Index) -> io::Result<()> {
    if index.disabled || index.frames < STEP || now().saturating_sub(index.created) >= TTL {
        return Ok(());
    }
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let data = serde_json::to_vec(index)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&Sha256::digest(&data))?;
    tmp.write_all(&data)?;
    tmp.persist(path)?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
        if entry.path().extension().is_some_and(|s| s == "idx")
            && let Ok(m) = entry.metadata()
            && m.is_file()
        {
            entries.push((m.modified()?, m.len(), entry.path()));
        }
    }
    entries.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    let mut size = 0;
    for (modified, len, p) in entries {
        size += len;
        if size > MAX_BYTES || modified.elapsed().is_ok_and(|t| t.as_secs() >= TTL) {
            let _ = fs::remove_file(p);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_vbr_cache_expires_and_rejects_damage() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("vbr.idx");
        let mut f = tempfile::tempfile().unwrap();
        let mut bytes = Vec::new();
        for i in 0..96 {
            let (len, h) = if i % 3 == 0 { (417, 0x90) } else { (626, 0xb0) };
            let n = bytes.len();
            bytes.resize(n + len, 0);
            bytes[n..n + 4].copy_from_slice(&[255, 251, h, 0]);
        }
        f.write_all(&bytes).unwrap();
        let n = bytes.len() as u64;
        let mut index = Index::fresh();
        index.advance(&f, n - 1);
        assert!(index.checkpoint(44100, 95 * 1152).is_none());
        save(&p, &index).unwrap();
        let mut index = load(&p, n).unwrap();
        index.advance(&f, n);
        assert_eq!(
            index.checkpoint(44100, 95 * 1152),
            Some((22 * 417 + 42 * 626, 31 * 1152))
        );
        assert!(load_at(&p, n, index.created + TTL - 1).is_some());
        assert!(load_at(&p, n, index.created + TTL).is_none());
        let mut data = fs::read(&p).unwrap();
        data[5] ^= 1;
        fs::write(&p, data).unwrap();
        assert!(load(&p, n).is_none());

        assert_ne!(path("a", "tag1", n), path("a", "tag2", n));
    }
}
