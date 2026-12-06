//! Ordered send queue for messages from the equipment (alarm reports, collection events), with an
//! optional spool file.
//!
//! Messages are sent one after another in the order they were queued. A message stays in the
//! queue until the host replied to it, so messages queued while the host is not connected are
//! sent once communication is established again. With a spool file the queue survives restarts.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};

/// Default maximum number of queued messages.
pub const DEFAULT_SPOOL_MAX_ENTRIES: usize = 10_000;

/// Number of delivered records after which the spool file is compacted.
const COMPACT_AFTER: usize = 1000;

const RECORD_ENTRY: u8 = b'E';
const RECORD_DELIVERED: u8 = b'D';
const RECORD_PURGE: u8 = b'P';

/// Message waiting to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpoolEntry {
    pub(crate) stream: u8,
    pub(crate) function: u8,
    pub(crate) data: Vec<u8>,
}

/// Append-only spool file.
///
/// Records: `E stream function len(u32 BE) data` adds an entry, `D` removes the oldest entry,
/// `P` removes all entries.
#[derive(Debug)]
struct SpoolFile {
    path: PathBuf,
    /// append handle, `None` only while the file is replaced
    file: Option<File>,
    delivered_records: usize,
}

impl SpoolFile {
    /// Open a spool file, returning the entries it contains.
    fn open(path: &Path) -> io::Result<(Self, VecDeque<SpoolEntry>)> {
        let entries = match File::open(path) {
            Ok(file) => Self::read(file)?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => VecDeque::new(),
            Err(err) => return Err(err),
        };

        let mut spool = Self {
            path: path.to_path_buf(),
            file: None,
            delivered_records: 0,
        };
        spool.rewrite(&entries)?;
        Ok((spool, entries))
    }

    fn read(file: File) -> io::Result<VecDeque<SpoolEntry>> {
        let mut entries = VecDeque::new();
        let mut reader = BufReader::new(file);
        loop {
            let mut kind = [0u8; 1];
            match reader.read_exact(&mut kind) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(err) => return Err(err),
            }
            match kind[0] {
                RECORD_ENTRY => {
                    let mut header = [0u8; 6];
                    let mut data = Vec::new();
                    let complete = reader.read_exact(&mut header).is_ok() && {
                        let length =
                            u32::from_be_bytes([header[2], header[3], header[4], header[5]]);
                        data.resize(length as usize, 0);
                        reader.read_exact(&mut data).is_ok()
                    };
                    if !complete {
                        // incomplete last record (power loss while writing)
                        log::warn!("ignoring incomplete record at end of spool file");
                        break;
                    }
                    entries.push_back(SpoolEntry {
                        stream: header[0],
                        function: header[1],
                        data,
                    });
                }
                RECORD_DELIVERED => {
                    entries.pop_front();
                }
                RECORD_PURGE => entries.clear(),
                other => {
                    log::warn!("ignoring rest of spool file after unknown record type {other}");
                    break;
                }
            }
        }
        Ok(entries)
    }

    fn encode_entry(entry: &SpoolEntry, out: &mut Vec<u8>) {
        out.push(RECORD_ENTRY);
        out.push(entry.stream);
        out.push(entry.function);
        out.extend_from_slice(&(entry.data.len() as u32).to_be_bytes());
        out.extend_from_slice(&entry.data);
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        if self.file.is_none() {
            self.file = Some(
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.path)?,
            );
        }
        let file = self.file.as_mut().expect("spool file open");
        file.write_all(data)?;
        file.sync_data()
    }

    fn append(&mut self, entry: &SpoolEntry) -> io::Result<()> {
        let mut data = Vec::with_capacity(entry.data.len() + 7);
        Self::encode_entry(entry, &mut data);
        self.write(&data)
    }

    fn delivered(&mut self, remaining: &VecDeque<SpoolEntry>) -> io::Result<()> {
        self.delivered_records += 1;
        if remaining.is_empty() || self.delivered_records >= COMPACT_AFTER {
            return self.rewrite(remaining);
        }
        self.write(&[RECORD_DELIVERED])
    }

    /// Replace the file with one containing only the given entries.
    ///
    /// The new content is written to a temporary file that replaces the spool file, so a power
    /// loss leaves either the old or the new file. (Truncating is not possible on Windows with a
    /// handle opened for appending.)
    fn rewrite(&mut self, entries: &VecDeque<SpoolEntry>) -> io::Result<()> {
        self.delivered_records = 0;
        let mut data = Vec::new();
        for entry in entries {
            Self::encode_entry(entry, &mut data);
        }
        let mut temp_name = self.path.as_os_str().to_owned();
        temp_name.push(".tmp");
        let temp_path = PathBuf::from(temp_name);
        {
            let mut temp = File::create(&temp_path)?;
            temp.write_all(&data)?;
            temp.sync_all()?;
        }
        // close the old file before it is replaced (required on Windows)
        self.file = None;
        std::fs::rename(&temp_path, &self.path)?;
        self.file = Some(OpenOptions::new().append(true).open(&self.path)?);
        Ok(())
    }
}

/// Queue state, protected by the equipment handler's spool lock.
#[derive(Debug)]
pub(crate) struct SpoolQueue {
    entries: VecDeque<SpoolEntry>,
    file: Option<SpoolFile>,
    max_entries: usize,
    /// send queued messages automatically when communication is (re-)established
    pub(crate) auto_transmit: bool,
    /// spooling is active (messages were queued while not communicating), used when
    /// `auto_transmit` is off
    pub(crate) active: bool,
    /// host requested transmission of the spooled messages (S6F23)
    pub(crate) transmit_requested: bool,
    /// sender thread is running
    pub(crate) worker_running: bool,
}

impl Default for SpoolQueue {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            file: None,
            max_entries: DEFAULT_SPOOL_MAX_ENTRIES,
            auto_transmit: true,
            active: false,
            transmit_requested: false,
            worker_running: false,
        }
    }
}

impl SpoolQueue {
    /// Use a spool file, loading the messages it contains in front of the queued ones.
    pub(crate) fn open_file(&mut self, path: &Path) -> io::Result<usize> {
        let (mut file, mut entries) = SpoolFile::open(path)?;
        let loaded = entries.len();
        entries.extend(self.entries.drain(..));
        file.rewrite(&entries)?;
        self.entries = entries;
        self.file = Some(file);
        if loaded > 0 {
            self.active = true;
        }
        Ok(loaded)
    }

    /// Stop using the spool file (the file is kept).
    pub(crate) fn close_file(&mut self) {
        self.file = None;
    }

    pub(crate) fn set_max_entries(&mut self, max_entries: usize) {
        self.max_entries = max_entries.max(1);
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn front(&self) -> Option<&SpoolEntry> {
        self.entries.front()
    }

    /// Queue a message, dropping the oldest one if the queue is full.
    pub(crate) fn push(&mut self, entry: SpoolEntry) {
        if self.entries.len() >= self.max_entries {
            log::error!(
                "spool full ({} messages), discarding oldest message",
                self.max_entries
            );
            self.entries.pop_front();
            if let Some(file) = &mut self.file {
                if let Err(err) = file.delivered(&self.entries) {
                    log::error!("failed to update spool file: {err}");
                }
            }
        }
        if let Some(file) = &mut self.file {
            if let Err(err) = file.append(&entry) {
                log::error!("failed to write spool file: {err}");
            }
        }
        self.entries.push_back(entry);
    }

    /// Remove the oldest message after it was delivered.
    pub(crate) fn pop_delivered(&mut self) {
        self.entries.pop_front();
        if let Some(file) = &mut self.file {
            if let Err(err) = file.delivered(&self.entries) {
                log::error!("failed to update spool file: {err}");
            }
        }
        if self.entries.is_empty() {
            self.active = false;
            self.transmit_requested = false;
        }
    }

    /// Remove all messages.
    pub(crate) fn purge(&mut self) {
        self.entries.clear();
        self.active = false;
        self.transmit_requested = false;
        if let Some(file) = &mut self.file {
            if let Err(err) = file.rewrite(&self.entries) {
                log::error!("failed to purge spool file: {err}");
            }
        }
    }

    /// Check if the next message may be sent (communication state is checked by the caller).
    pub(crate) fn may_send(&self) -> bool {
        !self.entries.is_empty() && (self.auto_transmit || !self.active || self.transmit_requested)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: u8) -> SpoolEntry {
        SpoolEntry {
            stream: 6,
            function: 11,
            data: vec![n; n as usize],
        }
    }

    fn temp_path(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("secsgem-spool-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn file_roundtrip() {
        let path = temp_path("roundtrip");
        {
            let mut queue = SpoolQueue::default();
            assert_eq!(queue.open_file(&path).unwrap(), 0);
            for n in 1..=5 {
                queue.push(entry(n));
            }
            queue.pop_delivered();
            queue.pop_delivered();
        }
        let mut queue = SpoolQueue::default();
        assert_eq!(queue.open_file(&path).unwrap(), 3);
        assert_eq!(queue.front(), Some(&entry(3)));
        assert!(queue.active);
        queue.pop_delivered();
        queue.pop_delivered();
        queue.pop_delivered();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn incomplete_record_ignored() {
        let path = temp_path("incomplete");
        {
            let mut queue = SpoolQueue::default();
            queue.open_file(&path).unwrap();
            queue.push(entry(2));
            queue.push(entry(3));
        }
        let length = std::fs::metadata(&path).unwrap().len();
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(length - 1).unwrap();
        drop(file);

        let mut queue = SpoolQueue::default();
        assert_eq!(queue.open_file(&path).unwrap(), 1);
        assert_eq!(queue.front(), Some(&entry(2)));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn purge_and_limit() {
        let path = temp_path("purge");
        let mut queue = SpoolQueue::default();
        queue.open_file(&path).unwrap();
        queue.set_max_entries(2);
        queue.push(entry(1));
        queue.push(entry(2));
        queue.push(entry(3));
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.front(), Some(&entry(2)));
        drop(queue);

        let mut queue = SpoolQueue::default();
        assert_eq!(queue.open_file(&path).unwrap(), 2);
        queue.purge();
        drop(queue);

        let mut queue = SpoolQueue::default();
        assert_eq!(queue.open_file(&path).unwrap(), 0);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn hold_until_transmit_requested() {
        let mut queue = SpoolQueue {
            auto_transmit: false,
            ..Default::default()
        };
        queue.push(entry(1));
        assert!(queue.may_send());
        queue.active = true;
        assert!(!queue.may_send());
        queue.transmit_requested = true;
        assert!(queue.may_send());
        queue.pop_delivered();
        assert!(!queue.active);
    }
}
