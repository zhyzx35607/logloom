//! 日志书签持久化与查询。
//!
//! 书签保存日志来源、行号、时间戳、原始内容和当时的前后文快照。默认写入
//! 当前工作目录下的 `.logloom-bookmarks.json`，也可以由调用方指定保存路径。

use crate::LogEntry;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_BOOKMARKS_FILE: &str = ".logloom-bookmarks.json";

/// 书签附近的一行日志快照。
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BookmarkContext {
    pub line_number: usize,
    pub timestamp: Option<String>,
    pub raw: String,
}

impl BookmarkContext {
    pub fn from_entry(entry: &LogEntry) -> Self {
        Self {
            line_number: entry.line_number,
            timestamp: entry.timestamp.clone(),
            raw: entry.raw.clone(),
        }
    }
}

/// 可在排查线索页中回看的日志书签。
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Bookmark {
    /// 由来源和行号生成，在同一日志文件中稳定不变。
    #[serde(default)]
    pub id: String,
    /// 原始日志文件路径或 `stdin`。
    pub source: String,
    pub line_number: usize,
    pub timestamp: Option<String>,
    pub level: Option<String>,
    pub message: String,
    pub raw: String,
    /// 用户补充的中文排查备注。
    #[serde(default)]
    pub note: String,
    /// 收藏时保存的前后文快照，第一项通常是当前行。
    #[serde(default)]
    pub context: Vec<BookmarkContext>,
    /// 书签最近一次写入的 Unix 秒时间，便于线索页排序和诊断。
    #[serde(default)]
    pub updated_at: u64,
}

impl Bookmark {
    pub fn from_entry(entry: &LogEntry, note: impl Into<String>, context: &[&LogEntry]) -> Self {
        let mut context = context
            .iter()
            .map(|line| BookmarkContext::from_entry(line))
            .collect::<Vec<_>>();
        if !context
            .iter()
            .any(|line| line.line_number == entry.line_number)
        {
            context.push(BookmarkContext::from_entry(entry));
        }
        context.sort_by_key(|line| line.line_number);
        Self {
            id: bookmark_id(&entry.source, entry.line_number),
            source: entry.source.clone(),
            line_number: entry.line_number,
            timestamp: entry.timestamp.clone(),
            level: entry.level.clone(),
            message: entry.message.clone(),
            raw: entry.raw.clone(),
            note: note.into(),
            context,
            updated_at: unix_seconds(),
        }
    }

    /// 兼容旧版手工保存的数据，并按来源和行号恢复稳定标识。
    fn normalize(&mut self) {
        self.id = bookmark_id(&self.source, self.line_number);
        if self.updated_at == 0 {
            self.updated_at = unix_seconds();
        }
        if self.context.is_empty() {
            self.context.push(BookmarkContext {
                line_number: self.line_number,
                timestamp: self.timestamp.clone(),
                raw: self.raw.clone(),
            });
        }
    }
}

/// 书签列表的查询条件。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BookmarkFilter {
    pub source: Option<String>,
    pub level: Option<String>,
    pub query: String,
}

/// 本地 JSON 书签存储。
#[derive(Debug)]
pub struct BookmarkStore {
    path: Option<PathBuf>,
    bookmarks: Vec<Bookmark>,
}

#[derive(Deserialize, Serialize)]
struct BookmarkFile {
    version: u32,
    bookmarks: Vec<Bookmark>,
}

impl BookmarkStore {
    /// 打开指定文件。文件不存在时创建空列表，首次写入时再创建文件。
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self {
                path: Some(path),
                bookmarks: Vec::new(),
            });
        }
        let content = fs::read_to_string(&path)?;
        let mut bookmarks = match serde_json::from_str::<BookmarkFile>(&content) {
            Ok(file) => file.bookmarks,
            Err(_) => serde_json::from_str::<Vec<Bookmark>>(&content).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("读取书签文件失败：{error}"),
                )
            })?,
        };
        for bookmark in &mut bookmarks {
            bookmark.normalize();
        }
        bookmarks.sort_by(|left, right| {
            left.source
                .cmp(&right.source)
                .then(left.line_number.cmp(&right.line_number))
                .then(left.id.cmp(&right.id))
        });
        Ok(Self {
            path: Some(path),
            bookmarks,
        })
    }

    pub fn open_default() -> io::Result<Self> {
        let path = std::env::var_os("LOGLOOM_BOOKMARKS")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_BOOKMARKS_FILE));
        Self::open(path)
    }

    /// 用于测试或临时会话的内存存储，不会写入磁盘。
    pub fn in_memory() -> Self {
        Self {
            path: None,
            bookmarks: Vec::new(),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn all(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    pub fn get(&self, id: &str) -> Option<&Bookmark> {
        self.bookmarks.iter().find(|bookmark| bookmark.id == id)
    }

    pub fn find(&self, source: &str, line_number: usize) -> Option<&Bookmark> {
        self.bookmarks
            .iter()
            .find(|bookmark| bookmark.source == source && bookmark.line_number == line_number)
    }

    pub fn contains(&self, source: &str, line_number: usize) -> bool {
        self.find(source, line_number).is_some()
    }

    pub fn query(&self, filter: &BookmarkFilter) -> Vec<&Bookmark> {
        let query = filter.query.trim().to_lowercase();
        self.bookmarks
            .iter()
            .filter(|bookmark| {
                if filter
                    .source
                    .as_deref()
                    .is_some_and(|source| bookmark.source != source)
                {
                    return false;
                }
                if let Some(level) = filter.level.as_deref() {
                    if !bookmark
                        .level
                        .as_deref()
                        .is_some_and(|bookmark_level| bookmark_level.eq_ignore_ascii_case(level))
                    {
                        return false;
                    }
                }
                if query.is_empty() {
                    return true;
                }
                let searchable = format!(
                    "{} {} {} {} {}",
                    bookmark.source,
                    bookmark.message,
                    bookmark.raw,
                    bookmark.note,
                    bookmark.timestamp.as_deref().unwrap_or_default()
                )
                .to_lowercase();
                searchable.contains(&query)
            })
            .collect()
    }

    /// 新增或更新同一来源、行号的书签，并立即持久化。
    pub fn upsert(&mut self, mut bookmark: Bookmark) -> io::Result<()> {
        bookmark.normalize();
        if let Some(existing) = self
            .bookmarks
            .iter_mut()
            .find(|existing| existing.id == bookmark.id)
        {
            *existing = bookmark;
        } else {
            self.bookmarks.push(bookmark);
        }
        self.sort_bookmarks();
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> io::Result<bool> {
        let original_len = self.bookmarks.len();
        self.bookmarks.retain(|bookmark| bookmark.id != id);
        let removed = self.bookmarks.len() != original_len;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn remove_at(&mut self, source: &str, line_number: usize) -> io::Result<bool> {
        let id = bookmark_id(source, line_number);
        self.remove(&id)
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        let file = BookmarkFile {
            version: 1,
            bookmarks: self.bookmarks.clone(),
        };
        let content = serde_json::to_vec_pretty(&file)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, content)?;
        fs::rename(temporary, path)
    }

    fn sort_bookmarks(&mut self) {
        self.bookmarks.sort_by(|left, right| {
            left.source
                .cmp(&right.source)
                .then(left.line_number.cmp(&right.line_number))
                .then(left.id.cmp(&right.id))
        });
    }
}

pub fn bookmark_id(source: &str, line_number: usize) -> String {
    format!("{source}::{line_number}")
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use super::{bookmark_id, Bookmark, BookmarkContext, BookmarkFilter, BookmarkStore};
    use crate::LogStore;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_path() -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("logloom-bookmarks-{nonce}.json"))
    }

    #[test]
    fn persists_and_filters_bookmark_context() {
        let path = temporary_path();
        let mut logs = LogStore::new();
        logs.append_line("api.log", 1, "INFO 服务启动");
        logs.append_line("api.log", 2, "ERROR 数据库连接失败");
        logs.append_line("api.log", 3, "WARN 重试中");
        let context = logs.context(1, 1, 1);
        let bookmark = Bookmark::from_entry(&logs.entries[1], "检查数据库连接", &context);

        let mut store = BookmarkStore::open(&path).unwrap();
        store.upsert(bookmark.clone()).unwrap();
        assert_eq!(store.all(), std::slice::from_ref(&bookmark));
        assert!(store.contains("api.log", 2));

        let loaded = BookmarkStore::open(&path).unwrap();
        assert_eq!(loaded.get(&bookmark.id), Some(&bookmark));
        assert_eq!(
            loaded
                .query(&BookmarkFilter {
                    source: Some("api.log".to_string()),
                    level: None,
                    query: "数据库".to_string(),
                })
                .len(),
            1
        );
        assert_eq!(bookmark.context.len(), 3);
        assert_eq!(bookmark_id("api.log", 2), bookmark.id);

        let mut loaded = loaded;
        assert!(loaded.remove_at("api.log", 2).unwrap());
        assert!(loaded.all().is_empty());
        assert!(!path.exists() || BookmarkStore::open(&path).unwrap().all().is_empty());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn reads_legacy_array_and_fills_missing_fields() {
        let path = temporary_path();
        let legacy = r#"[{"source":"worker.log","line_number":7,"timestamp":null,"level":"ERROR","message":"失败","raw":"ERROR 失败"}]"#;
        fs::write(&path, legacy).unwrap();
        let store = BookmarkStore::open(&path).unwrap();
        let bookmark = store.all().first().unwrap();
        assert_eq!(bookmark.id, bookmark_id("worker.log", 7));
        assert_eq!(bookmark.context[0].raw, "ERROR 失败");
        assert!(bookmark.note.is_empty());
        assert_ne!(bookmark.updated_at, 0);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn in_memory_store_does_not_require_a_path() {
        let mut store = BookmarkStore::in_memory();
        let bookmark = Bookmark {
            id: bookmark_id("stdin", 1),
            source: "stdin".to_string(),
            line_number: 1,
            timestamp: None,
            level: None,
            message: "hello".to_string(),
            raw: "hello".to_string(),
            note: "备注".to_string(),
            context: vec![BookmarkContext {
                line_number: 1,
                timestamp: None,
                raw: "hello".to_string(),
            }],
            updated_at: 1,
        };
        store.upsert(bookmark).unwrap();
        assert_eq!(store.all().len(), 1);
    }

    #[test]
    fn upsert_and_remove_use_source_and_line_identity() {
        let mut store = BookmarkStore::in_memory();
        let mut bookmark = Bookmark {
            id: "stale-id".to_string(),
            source: "api.log".to_string(),
            line_number: 12,
            timestamp: None,
            level: Some("ERROR".to_string()),
            message: "first version".to_string(),
            raw: "ERROR first version".to_string(),
            note: String::new(),
            context: Vec::new(),
            updated_at: 1,
        };
        store.upsert(bookmark.clone()).unwrap();

        bookmark.id = "another-stale-id".to_string();
        bookmark.message = "updated version".to_string();
        bookmark.raw = "ERROR updated version".to_string();
        store.upsert(bookmark).unwrap();

        assert_eq!(store.all().len(), 1);
        assert_eq!(store.all()[0].id, bookmark_id("api.log", 12));
        assert_eq!(store.all()[0].message, "updated version");
        assert!(store.remove_at("api.log", 12).unwrap());
        assert!(store.all().is_empty());
    }

    #[test]
    fn filters_bookmarks_by_level_case_insensitively() {
        let mut store = BookmarkStore::in_memory();
        for bookmark in [
            Bookmark {
                id: bookmark_id("api.log", 1),
                source: "api.log".to_string(),
                line_number: 1,
                timestamp: None,
                level: Some("ERROR".to_string()),
                message: "request failed".to_string(),
                raw: "ERROR request failed".to_string(),
                note: "check connection".to_string(),
                context: Vec::new(),
                updated_at: 1,
            },
            Bookmark {
                id: bookmark_id("worker.log", 2),
                source: "worker.log".to_string(),
                line_number: 2,
                timestamp: None,
                level: Some("Warn".to_string()),
                message: "retrying".to_string(),
                raw: "Warn retrying".to_string(),
                note: String::new(),
                context: Vec::new(),
                updated_at: 1,
            },
            Bookmark {
                id: bookmark_id("worker.log", 3),
                source: "worker.log".to_string(),
                line_number: 3,
                timestamp: None,
                level: None,
                message: "level missing".to_string(),
                raw: "level missing".to_string(),
                note: String::new(),
                context: Vec::new(),
                updated_at: 1,
            },
        ] {
            store.upsert(bookmark).unwrap();
        }

        let matching = store.query(&BookmarkFilter {
            source: None,
            level: Some("error".to_string()),
            query: String::new(),
        });
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].id, bookmark_id("api.log", 1));

        let missing_level = store.query(&BookmarkFilter {
            source: None,
            level: Some("DEBUG".to_string()),
            query: String::new(),
        });
        assert!(missing_level.is_empty());
    }

    #[test]
    fn query_still_matches_note_content_and_source() {
        let mut store = BookmarkStore::in_memory();
        let bookmark = Bookmark {
            id: bookmark_id("special-file.log", 4),
            source: "special-file.log".to_string(),
            line_number: 4,
            timestamp: None,
            level: Some("ERROR".to_string()),
            message: "request failed".to_string(),
            raw: "stacktrace-token".to_string(),
            note: "manual-note-token".to_string(),
            context: Vec::new(),
            updated_at: 1,
        };
        store.upsert(bookmark).unwrap();

        for query in ["manual-note-token", "stacktrace-token", "special-file.log"] {
            assert_eq!(
                store
                    .query(&BookmarkFilter {
                        source: None,
                        level: None,
                        query: query.to_string(),
                    })
                    .len(),
                1
            );
        }
    }
}
