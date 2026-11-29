//! Bounded UTF-8 streams. Readers never hold a writer lock or own a process.
use anyhow::{Result, ensure};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

pub const PAGE: usize = 32 * 1024;
pub const SEGMENT: u64 = 256 * 1024;
pub const FILES: usize = 4;
#[derive(Debug)]
pub struct Page {
    pub text: String,
    pub cursor: u64,
    pub gap: bool,
}
fn segments(path: &Path) -> Result<Vec<u64>> {
    let mut ids = Vec::new();
    for (index, entry) in fs::read_dir(path)?.enumerate() {
        ensure!(
            index < FILES,
            "unexpected log directory contents; inspect the stream directory"
        );
        if let Ok(id) = entry?.file_name().to_string_lossy().parse::<u64>() {
            ids.push(id);
            ensure!(
                ids.len() <= FILES,
                "log stream has unexpected files; inspect private stream directory"
            );
        }
    }
    ids.sort_unstable();
    Ok(ids)
}
pub fn read(path: &Path, cursor: Option<u64>) -> Result<Page> {
    let mut page = read_terminal(path, cursor)?;
    page.text = safe(&page.text);
    Ok(page)
}
/// Terminal data must only be consumed by an emulator, never printed to the host.
pub fn read_terminal(path: &Path, cursor: Option<u64>) -> Result<Page> {
    for _ in 0..3 {
        match read_once(path, cursor) {
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                continue;
            }
            result => return result,
        }
    }
    anyhow::bail!(
        "log range rotated during replay or stream unavailable; retry from retained output"
    )
}
fn read_once(path: &Path, cursor: Option<u64>) -> Result<Page> {
    let ids = segments(path)?;
    let first = *ids.first().unwrap_or(&0);
    let last = *ids.last().unwrap_or(&0);
    let end = if ids.is_empty() {
        0
    } else {
        last + fs::metadata(path.join(last.to_string()))?.len()
    };
    let requested = cursor.unwrap_or(end.saturating_sub(PAGE as u64).max(first));
    let mut pos = requested.clamp(first, end);
    let mut bytes = Vec::new();
    for id in ids {
        if id > pos || id + SEGMENT <= pos {
            continue;
        }
        let mut file = fs::File::open(path.join(id.to_string()))?;
        file.seek(SeekFrom::Start(pos - id))?;
        let n = file
            .take((PAGE - bytes.len()) as u64)
            .read_to_end(&mut bytes)?;
        pos += n as u64;
        if bytes.len() == PAGE {
            break;
        }
    }
    // Keep complete UTF-8 characters across page boundaries. Capture stores valid UTF-8.
    if let Err(e) = std::str::from_utf8(&bytes)
        && e.error_len().is_none()
    {
        let trailing = bytes.len() - e.valid_up_to();
        bytes.truncate(e.valid_up_to());
        pos -= trailing as u64;
    }
    Ok(Page {
        text: String::from_utf8_lossy(&bytes).into_owned(),
        cursor: pos,
        gap: requested < first || requested > end,
    })
}
pub fn safe(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}
/// Incremental UTF-8 decoder preserving terminal sequences for emulator replay.
#[derive(Default)]
pub struct Decoder {
    pending: Vec<u8>,
}
impl Decoder {
    pub fn feed(&mut self, bytes: &[u8], eof: bool) -> String {
        self.pending.extend_from_slice(bytes);
        let mut result = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(text) => {
                    result.push_str(text);
                    self.pending.clear();
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    result.push_str(std::str::from_utf8(&self.pending[..valid]).unwrap());
                    self.pending.drain(..valid);
                    if let Some(n) = e.error_len() {
                        self.pending.drain(..n);
                        result.push('�');
                    } else {
                        if eof {
                            result.push('�');
                            self.pending.clear();
                        }
                        break;
                    }
                }
            }
        }
        result
    }
}
pub struct Writer {
    path: PathBuf,
    offset: u64,
    size: u64,
    limit: u64,
    files: usize,
}
impl Writer {
    pub fn new(path: &Path) -> Result<Self> {
        Self::with_limits(path, SEGMENT, FILES)
    }
    pub fn with_limits(path: &Path, limit: u64, files: usize) -> Result<Self> {
        ensure!(
            (1..=SEGMENT).contains(&limit) && (1..=FILES).contains(&files),
            "invalid log retention limits"
        );
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
        let ids = segments(path)?;
        let offset = *ids.last().unwrap_or(&0);
        let size = fs::metadata(path.join(offset.to_string())).map_or(0, |m| m.len());
        Ok(Self {
            path: path.into(),
            offset,
            size,
            limit,
            files,
        })
    }
    pub fn append(&mut self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            match fs::metadata(self.path.join(self.offset.to_string())) {
                Ok(metadata) => self.size = metadata.len(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
            if self.size >= self.limit {
                self.offset += self.size;
                self.size = 0;
            }
            // Delete before allocating a new segment: never exceed the disk budget.
            let ids = segments(&self.path)?;
            if self.size == 0 && ids.len() >= self.files {
                for id in ids.iter().take(ids.len() + 1 - self.files) {
                    fs::remove_file(self.path.join(id.to_string()))?;
                }
            }
            let n = bytes.len().min((self.limit - self.size) as usize);
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(self.path.join(self.offset.to_string()))?;
            file.write_all(&bytes[..n])?;
            self.size += n as u64;
            bytes = &bytes[n..];
        }
        Ok(())
    }
}
/// Drain directly into fixed-size buffers, independent of viewers. On storage failure
/// keep draining and retain an explicit error for live status; never claim capture succeeded.
pub struct Capture {
    done: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.done.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
pub fn capture(
    reader: impl Read + std::os::fd::AsRawFd + Send + 'static,
    writer: Arc<Mutex<Writer>>,
    error: Arc<Mutex<Option<String>>>,
) -> Capture {
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop = done.clone();
    unsafe {
        let flags = libc::fcntl(reader.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(reader.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
    }

    let thread = thread::spawn(move || {
        let mut reader = reader;
        let mut decoder = Decoder::default();
        let mut buf = [0; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(n) => {
                    let text = decoder.feed(&buf[..n], n == 0);
                    if let Err(e) = writer.lock().unwrap().append(text.as_bytes()) {
                        *error.lock().unwrap() = Some(format!(
                            "log capture failed: {e}; free disk space and retry"
                        ));
                    }
                    if n == 0 {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        let tail = decoder.feed(&[], true);
                        if let Err(e) = writer.lock().unwrap().append(tail.as_bytes()) {
                            *error.lock().unwrap() = Some(format!("log capture failed: {e}"));
                        }
                        break;
                    }
                    thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(e) => {
                    *error.lock().unwrap() = Some(format!("log pipe read failed: {e}"));
                    break;
                }
            }
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
        }
    });
    Capture {
        done,
        thread: Some(thread),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_replay_gap_and_independent_readers() {
        let temp = tempfile::tempdir().unwrap();
        let mut w = Writer::new(temp.path()).unwrap();
        w.append(&vec![b'a'; SEGMENT as usize * 6]).unwrap();
        assert_eq!(segments(temp.path()).unwrap().len(), FILES);
        let p = read(temp.path(), Some(0)).unwrap();
        assert!(p.gap);
        assert_eq!(p.text.len(), PAGE);
        assert_eq!(read(temp.path(), Some(p.cursor)).unwrap().text.len(), PAGE);
        assert_eq!(read(temp.path(), Some(0)).unwrap().cursor, p.cursor);
    }
    #[test]
    fn split_unicode_and_controls() {
        let mut d = Decoder::default();
        assert_eq!(d.feed(&[0xe2, 0x82], false), "");
        assert_eq!(
            d.feed(&[0xac, 27, b'[', b'2', b'J', 0xff], false),
            "€\x1b[2J�"
        );
        assert_eq!(
            d.feed(b"\x1b]52;c;secret\x07\n", true),
            "\x1b]52;c;secret\x07\n"
        );
    }
    #[test]
    fn replay_preserves_terminal_sequences_but_plain_read_is_safe() {
        let temp = tempfile::tempdir().unwrap();
        let mut writer = Writer::new(temp.path()).unwrap();
        let mut decoder = Decoder::default();
        for part in [
            b"\x1b[38;2;1;".as_slice(),
            b"2;3mready\r\x1b[2Kdone\x1b]52;c;secret\x07",
        ] {
            writer.append(decoder.feed(part, false).as_bytes()).unwrap();
        }
        let raw = read_terminal(temp.path(), Some(0)).unwrap();
        assert!(raw.text.starts_with("\x1b[38;2;1;2;3m"));
        let plain = read(temp.path(), Some(0)).unwrap();
        assert!(!plain.text.contains('\x1b'));
        assert!(!plain.text.contains('\x07'));
        assert_eq!(plain.cursor, raw.cursor);
    }
    #[test]
    fn disk_failure_is_not_success() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("stream");
        let mut w = Writer::new(&path).unwrap();
        fs::remove_dir(&path).unwrap();
        assert!(w.append(b"lost").is_err());
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;
    #[test]
    fn small_budget_reconnect_and_utf8_page_boundary() {
        let tmp = tempfile::tempdir().unwrap();
        let mut writer = Writer::with_limits(tmp.path(), 1024, 2).unwrap();
        writer.append(&vec![b'x'; 5000]).unwrap();
        let ids = segments(tmp.path()).unwrap();
        assert_eq!(ids.len(), 2);
        assert!(
            ids.iter()
                .map(|i| fs::metadata(tmp.path().join(i.to_string())).unwrap().len())
                .sum::<u64>()
                <= 2048
        );
        let page = read(tmp.path(), Some(0)).unwrap();
        assert!(page.gap);
        writer.append(b"next").unwrap();
        assert_eq!(read(tmp.path(), Some(page.cursor)).unwrap().text, "next");
        let tmp = tempfile::tempdir().unwrap();
        let mut w = Writer::new(tmp.path()).unwrap();
        let source = format!("{}€done", "a".repeat(PAGE - 1));
        w.append(source.as_bytes()).unwrap();
        let a = read(tmp.path(), Some(0)).unwrap();
        let b = read(tmp.path(), Some(a.cursor)).unwrap();
        assert_eq!(format!("{}{}", a.text, b.text), source);
    }
    #[test]
    fn stalled_observer_does_not_block_capture_and_permissions_are_private() {
        use std::os::unix::{fs::PermissionsExt, net::UnixStream};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("logs");
        let writer = Arc::new(Mutex::new(Writer::with_limits(&path, 1024, 2).unwrap()));
        let error = Arc::new(Mutex::new(None));
        let (reader, mut producer) = UnixStream::pair().unwrap();
        producer
            .set_write_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let capture = capture(reader, writer, error.clone());
        producer.write_all(&vec![b'x'; 1024 * 100]).unwrap();
        drop(producer);
        drop(capture);
        assert!(error.lock().unwrap().is_none());
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        for id in segments(&path).unwrap() {
            assert_eq!(
                fs::metadata(path.join(id.to_string()))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o077,
                0
            );
        }
    }
}
