//! Named log searches shared by the command line and the embedded web UI.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;

pub const DEFAULT_SAVED_SEARCHES_FILE: &str = ".logloom-saved-searches.json";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SavedSearch {
    pub id: String,
    pub name: String,
    pub query: String,
    pub level: Option<String>,
    pub source: Option<String>,
}

impl SavedSearch {
    /// 将保存的条件转换为普通搜索所使用的筛选器。
    pub fn to_filter(&self) -> crate::SearchFilter {
        crate::SearchFilter {
            query: self.query.clone(),
            level: self.level.clone(),
            source: self.source.clone(),
            ..crate::SearchFilter::default()
        }
    }

    /// 在已加载的日志中执行此搜索，返回命中日志的索引。
    pub fn matching_ids(&self, logs: &crate::LogStore) -> Vec<usize> {
        logs.search(&self.to_filter())
    }
}

#[derive(Debug)]
pub struct SavedSearchStore {
    path: PathBuf,
    searches: Vec<SavedSearch>,
}

#[derive(Deserialize, Serialize)]
struct SavedSearchFile {
    version: u32,
    searches: Vec<SavedSearch>,
}

impl SavedSearchStore {
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self {
                path,
                searches: Vec::new(),
            });
        }

        let content = fs::read_to_string(&path)?;
        let searches = match serde_json::from_str::<SavedSearchFile>(&content) {
            Ok(file) => file.searches,
            Err(_) => serde_json::from_str::<Vec<SavedSearch>>(&content).map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("读取已保存搜索失败：{error}"),
                )
            })?,
        };
        Ok(Self { path, searches })
    }

    pub fn open_default() -> io::Result<Self> {
        let path = std::env::var_os("LOGLOOM_SAVED_SEARCHES")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_SAVED_SEARCHES_FILE));
        Self::open(path)
    }

    pub fn all(&self) -> &[SavedSearch] {
        &self.searches
    }

    pub fn get(&self, id: &str) -> Option<&SavedSearch> {
        self.searches.iter().find(|search| search.id == id)
    }

    pub fn find_name_or_id(&self, value: &str) -> Option<&SavedSearch> {
        self.searches
            .iter()
            .find(|search| search.id == value || search.name == value)
    }

    pub fn create(
        &mut self,
        name: &str,
        query: &str,
        level: Option<String>,
        source: Option<String>,
    ) -> io::Result<SavedSearch> {
        let name = valid_name(name)?;
        ensure_unique_name(&self.searches, &name, None)?;

        let id = self
            .searches
            .iter()
            .filter_map(|search| search.id.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .to_string();
        let search = SavedSearch {
            id,
            name,
            query: query.to_string(),
            level: nonempty(level),
            source: nonempty(source),
        };
        let mut searches = self.searches.clone();
        searches.push(search.clone());
        self.write(&searches)?;
        self.searches = searches;
        Ok(search)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> io::Result<Option<SavedSearch>> {
        let Some(index) = self.searches.iter().position(|search| search.id == id) else {
            return Ok(None);
        };
        let name = valid_name(name)?;
        ensure_unique_name(&self.searches, &name, Some(id))?;

        let mut searches = self.searches.clone();
        searches[index].name = name;
        let renamed = searches[index].clone();
        self.write(&searches)?;
        self.searches = searches;
        Ok(Some(renamed))
    }

    pub fn remove(&mut self, id: &str) -> io::Result<bool> {
        let Some(index) = self.searches.iter().position(|search| search.id == id) else {
            return Ok(false);
        };
        let mut searches = self.searches.clone();
        searches.remove(index);
        self.write(&searches)?;
        self.searches = searches;
        Ok(true)
    }

    fn write(&self, searches: &[SavedSearch]) -> io::Result<()> {
        if let Some(parent) = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_vec_pretty(&SavedSearchFile {
            version: 1,
            searches: searches.to_vec(),
        })
        .map_err(io::Error::other)?;
        let file_name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let temporary_path = self
            .path
            .with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
        fs::write(&temporary_path, content)?;
        if let Err(error) = fs::rename(&temporary_path, &self.path) {
            let _ = fs::remove_file(temporary_path);
            return Err(error);
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> io::Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "搜索名称不能为空",
        ));
    }
    Ok(name.to_string())
}

fn ensure_unique_name(
    searches: &[SavedSearch],
    name: &str,
    except_id: Option<&str>,
) -> io::Result<()> {
    if searches
        .iter()
        .any(|search| Some(search.id.as_str()) != except_id && search.name == name)
    {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("已存在名为“{name}”的搜索"),
        ));
    }
    Ok(())
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::SavedSearchStore;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_path() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("logloom-saved-searches-{nonce}.json"))
    }

    #[test]
    fn saves_search_conditions_and_reopens_renamed_search() {
        let path = temporary_path();
        let mut store = SavedSearchStore::open(&path).unwrap();
        let search = store
            .create(
                "数据库故障",
                "连接失败",
                Some("ERROR".to_string()),
                Some("api.log".to_string()),
            )
            .unwrap();

        let mut reopened = SavedSearchStore::open(&path).unwrap();
        assert_eq!(reopened.get(&search.id), Some(&search));
        let renamed = reopened
            .rename(&search.id, "API 数据库故障")
            .unwrap()
            .unwrap();
        assert_eq!(renamed.query, "连接失败");
        assert_eq!(renamed.level.as_deref(), Some("ERROR"));
        assert_eq!(renamed.source.as_deref(), Some("api.log"));

        let reopened = SavedSearchStore::open(&path).unwrap();
        assert_eq!(reopened.find_name_or_id("API 数据库故障"), Some(&renamed));
        let mut reopened = reopened;
        assert!(reopened.remove(&search.id).unwrap());
        assert!(reopened.all().is_empty());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn rejects_empty_and_duplicate_names() {
        let path = temporary_path();
        let mut store = SavedSearchStore::open(&path).unwrap();

        assert!(store.create("  ", "", None, None).is_err());
        store.create("错误", "timeout", None, None).unwrap();
        assert!(store.create("错误", "failed", None, None).is_err());
        assert_eq!(store.all().len(), 1);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn saved_search_runs_keyword_level_and_source_filters() {
        let path = temporary_path();
        let mut searches = SavedSearchStore::open(&path).unwrap();
        let saved = searches
            .create(
                "数据库连接失败",
                "connection refused",
                Some("ERROR".to_string()),
                Some("api.log".to_string()),
            )
            .unwrap();

        let mut logs = crate::LogStore::new();
        let expected = logs.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","message":"database connection refused"}"#,
        );
        logs.append_line(
            "api.log",
            2,
            r#"{"level":"INFO","message":"database connection refused"}"#,
        );
        logs.append_line(
            "worker.log",
            1,
            r#"{"level":"ERROR","message":"database connection refused"}"#,
        );

        assert_eq!(saved.matching_ids(&logs), vec![expected]);
        let _ = fs::remove_file(path);
    }
}
