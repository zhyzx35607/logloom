use crate::{LogStore, SearchFilter};
use serde::Serialize;
use std::fs::{self, File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
#[cfg(not(unix))]
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TailStatus {
    Watching,
    Missing,
    Unreadable,
    ReadError,
    Replaced,
    Truncated,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TailRecord {
    pub source: String,
    pub line_number: usize,
    pub file_generation: u64,
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TailPoll {
    pub records: Vec<TailRecord>,
    pub status: TailStatus,
    pub offset: u64,
    pub file_generation: u64,
}

#[derive(Clone, Debug)]
pub struct LiveTail {
    path: PathBuf,
    source: String,
    offset: u64,
    line_number: usize,
    file_generation: u64,
    pending: Vec<u8>,
    identity: Option<FileIdentity>,
    status: TailStatus,
}

impl LiveTail {
    pub fn new(
        path: impl Into<PathBuf>,
        source: impl Into<String>,
        offset: u64,
        line_number: usize,
    ) -> Self {
        let path = path.into();
        let identity = fs::metadata(&path)
            .ok()
            .map(|metadata| FileIdentity::from_metadata(&metadata));
        Self {
            path,
            source: source.into(),
            offset,
            line_number,
            file_generation: 0,
            pending: Vec::new(),
            identity,
            status: TailStatus::Watching,
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn status(&self) -> TailStatus {
        self.status.clone()
    }

    pub fn poll(&mut self) -> TailPoll {
        self.poll_lines()
    }

    pub fn poll_filtered(&mut self, filter: &SearchFilter) -> TailPoll {
        let mut report = self.poll_lines();
        let mut store = LogStore::new();
        for record in &report.records {
            store.append_line(
                record.source.clone(),
                record.line_number,
                record.raw.clone(),
            );
        }
        let matching = store
            .search(filter)
            .into_iter()
            .collect::<std::collections::HashSet<_>>();
        report.records = report
            .records
            .into_iter()
            .enumerate()
            .filter_map(|(index, record)| matching.contains(&index).then_some(record))
            .collect();
        report
    }

    fn poll_lines(&mut self) -> TailPoll {
        let result = self.read_current_file();
        let report = match result {
            Ok((bytes, identity, reset_status)) => {
                let status = reset_status.clone().unwrap_or(TailStatus::Watching);
                if reset_status.is_some() {
                    self.offset = 0;
                    self.file_generation = self.file_generation.saturating_add(1);
                    self.pending.clear();
                    self.identity = Some(identity.clone());
                }
                self.offset = self.offset.saturating_add(bytes.len() as u64);
                self.pending.extend(bytes);
                let records = self.take_complete_lines();
                self.identity = Some(identity);
                TailPoll {
                    records,
                    status,
                    offset: self.offset,
                    file_generation: self.file_generation,
                }
            }
            Err(status) => TailPoll {
                records: Vec::new(),
                status,
                offset: self.offset,
                file_generation: self.file_generation,
            },
        };
        self.status = report.status.clone();
        report
    }

    fn read_current_file(&self) -> Result<(Vec<u8>, FileIdentity, Option<TailStatus>), TailStatus> {
        let mut file = File::open(&self.path).map_err(status_for_open_error)?;
        let metadata = file.metadata().map_err(|_| TailStatus::Unreadable)?;
        let identity = FileIdentity::from_metadata(&metadata);
        let reset_status = if self
            .identity
            .as_ref()
            .is_some_and(|known| known != &identity)
        {
            Some(TailStatus::Replaced)
        } else if metadata.len() < self.offset {
            Some(TailStatus::Truncated)
        } else {
            None
        };
        let start = if reset_status.is_some() {
            0
        } else {
            self.offset
        };
        file.seek(SeekFrom::Start(start))
            .map_err(|_| TailStatus::ReadError)?;
        let mut appended = Vec::new();
        file.read_to_end(&mut appended)
            .map_err(|_| TailStatus::ReadError)?;
        Ok((appended, identity, reset_status))
    }

    fn take_complete_lines(&mut self) -> Vec<TailRecord> {
        let mut records = Vec::new();
        let mut consumed = 0;
        for end in 0..self.pending.len() {
            if self.pending[end] != b'\n' {
                continue;
            }
            let mut raw = String::from_utf8_lossy(&self.pending[consumed..end]).into_owned();
            if raw.ends_with('\r') {
                raw.pop();
            }
            self.line_number += 1;
            records.push(TailRecord {
                source: self.source.clone(),
                line_number: self.line_number,
                file_generation: self.file_generation,
                raw,
            });
            consumed = end + 1;
        }
        if consumed > 0 {
            self.pending.drain(..consumed);
        }
        records
    }
}

fn status_for_open_error(error: std::io::Error) -> TailStatus {
    if error.kind() == std::io::ErrorKind::NotFound {
        TailStatus::Missing
    } else {
        TailStatus::Unreadable
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileIdentity {
    platform: PlatformIdentity,
}

impl FileIdentity {
    fn from_metadata(metadata: &Metadata) -> Self {
        Self {
            platform: PlatformIdentity::from_metadata(metadata),
        }
    }
}

#[cfg(unix)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct PlatformIdentity {
    device: u64,
    inode: u64,
}

#[cfg(unix)]
impl PlatformIdentity {
    fn from_metadata(metadata: &Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        }
    }
}

#[cfg(not(unix))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct PlatformIdentity {
    created: Option<SystemTime>,
}

#[cfg(not(unix))]
impl PlatformIdentity {
    fn from_metadata(metadata: &Metadata) -> Self {
        Self {
            created: metadata.created().ok(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LiveTail, TailStatus};
    use crate::SearchFilter;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempFile {
        directory: PathBuf,
        path: PathBuf,
    }

    impl TempFile {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("Unix epoch")
                .as_nanos();
            let directory = std::env::temp_dir()
                .join(format!("logloom-live-tail-{}-{nonce}", std::process::id()));
            fs::create_dir(&directory).expect("create temp directory");
            let path = directory.join("app.log");
            fs::write(&path, b"seed\n").expect("write seed");
            Self { directory, path }
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    fn tail(temp: &TempFile) -> LiveTail {
        LiveTail::new(&temp.path, temp.path.display().to_string(), 5, 1)
    }

    #[test]
    fn emits_only_newline_terminated_lines_across_split_appends() {
        let temp = TempFile::new();
        let mut tail = tail(&temp);
        fs::write(&temp.path, b"seed\nfirst\npart").unwrap();
        let first = tail.poll();
        assert_eq!(first.records.len(), 1);
        assert_eq!(first.records[0].raw, "first");
        assert_eq!(first.records[0].line_number, 2);
        assert_eq!(tail.poll().records.len(), 0);

        fs::write(&temp.path, b"seed\nfirst\npartial\nsecond\n").unwrap();
        let second = tail.poll();
        assert_eq!(
            second
                .records
                .iter()
                .map(|record| record.raw.as_str())
                .collect::<Vec<_>>(),
            vec!["partial", "second"]
        );
        assert_eq!(second.records[1].line_number, 4);
    }

    #[test]
    fn resets_offset_and_partial_data_after_truncation_without_reusing_line_numbers() {
        let temp = TempFile::new();
        let mut tail = tail(&temp);
        fs::write(&temp.path, b"seed\nunfinished").unwrap();
        assert!(tail.poll().records.is_empty());
        fs::write(&temp.path, b"new\n").unwrap();
        let report = tail.poll();
        assert_eq!(report.status, TailStatus::Truncated);
        assert_eq!(report.records[0].raw, "new");
        assert_eq!(report.records[0].line_number, 2);
    }

    #[cfg(unix)]
    #[test]
    fn detects_same_or_larger_replacement_by_file_identity() {
        use std::os::unix::fs::MetadataExt;
        let temp = TempFile::new();
        let mut tail = tail(&temp);
        let rotated = temp.directory.join("app.log.1");
        fs::rename(&temp.path, &rotated).unwrap();
        fs::write(&temp.path, b"larger replacement\n").unwrap();
        let report = tail.poll();
        assert_eq!(report.status, TailStatus::Replaced);
        assert_eq!(report.records[0].raw, "larger replacement");
        assert_eq!(report.records[0].line_number, 2);
        assert_ne!(
            fs::metadata(&rotated).unwrap().ino(),
            fs::metadata(&temp.path).unwrap().ino()
        );
    }

    #[test]
    fn missing_path_is_transient_and_recovers_from_original_offset() {
        let temp = TempFile::new();
        let mut tail = tail(&temp);
        let rotated = temp.directory.join("app.log.saved");
        fs::rename(&temp.path, &rotated).unwrap();
        let missing = tail.poll();
        assert_eq!(missing.status, TailStatus::Missing);
        assert_eq!(missing.offset, 5);
        fs::write(&rotated, b"seed\nrecovered\n").unwrap();
        fs::rename(&rotated, &temp.path).unwrap();
        let recovered = tail.poll();
        assert_eq!(recovered.status, TailStatus::Watching);
        assert_eq!(recovered.records[0].raw, "recovered");
    }

    #[test]
    fn status_tracks_the_latest_poll_and_read_errors_preserve_cursor() {
        let temp = TempFile::new();
        let mut tail = tail(&temp);
        let saved = temp.directory.join("app.log.saved");
        fs::rename(&temp.path, &saved).unwrap();
        fs::create_dir(&temp.path).unwrap();
        let failed = tail.poll();
        assert_eq!(failed.status, TailStatus::ReadError);
        assert_eq!(tail.status(), TailStatus::ReadError);
        assert_eq!(failed.offset, 5);
        assert!(failed.records.is_empty());

        fs::remove_dir(&temp.path).unwrap();
        fs::write(&saved, b"seed\nrecovered\n").unwrap();
        fs::rename(&saved, &temp.path).unwrap();
        let recovered = tail.poll();
        assert_eq!(recovered.status, TailStatus::Watching);
        assert_eq!(recovered.records[0].raw, "recovered");
        assert_eq!(recovered.offset, 15);
    }

    #[test]
    fn filtered_poll_returns_only_matching_new_records() {
        let temp = TempFile::new();
        let mut tail = tail(&temp);
        fs::write(&temp.path, b"seed\nINFO ready\nERROR failed\n").unwrap();
        let report = tail.poll_filtered(&SearchFilter {
            level: Some("error".to_string()),
            ..SearchFilter::default()
        });
        assert_eq!(report.records.len(), 1);
        assert_eq!(report.records[0].raw, "ERROR failed");
    }
}
