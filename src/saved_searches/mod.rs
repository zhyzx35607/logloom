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
    #[serde(default, alias = "q")]
    pub query: String,
    #[serde(default)]
    pub level: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
}

impl SavedSearch {
    /// 将保存的条件转换为普通搜索所使用的筛选器。
    pub fn to_filter(&self) -> crate::SearchFilter {
        crate::SearchFilter {
            query: self.query.clone(),
            level: self.level.clone(),
            source: self.source.clone(),
            from: self.from.clone(),
            to: self.to.clone(),
            field: self.field.clone(),
            value: self.value.clone(),
        }
    }

    /// 判断保存的搜索是否至少包含一个有效筛选条件。
    pub fn has_conditions(&self) -> bool {
        has_conditions(&self.to_filter())
    }

    /// 返回用于列表展示的筛选条件摘要。
    pub fn condition_summary(&self) -> String {
        let mut conditions = Vec::new();
        if !self.query.trim().is_empty() {
            conditions.push(format!("关键词：{}", self.query.trim()));
        }
        push_condition(&mut conditions, "级别", self.level.as_deref());
        push_condition(&mut conditions, "文件", self.source.as_deref());
        push_condition(&mut conditions, "起始时间", self.from.as_deref());
        push_condition(&mut conditions, "结束时间", self.to.as_deref());
        if self
            .field
            .as_deref()
            .is_some_and(|field| !field.trim().is_empty())
        {
            push_condition(&mut conditions, "字段", self.field.as_deref());
            push_condition(&mut conditions, "字段值", self.value.as_deref());
        }

        if conditions.is_empty() {
            "全部日志".to_string()
        } else {
            conditions.join(" · ")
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
    #[serde(default)]
    searches: Vec<SavedSearch>,
}

impl SavedSearchStore {
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path,
                    searches: Vec::new(),
                });
            }
            Err(error) => return Err(error),
        };
        let searches = if content.trim().is_empty() {
            Vec::new()
        } else {
            match serde_json::from_str::<SavedSearchFile>(&content) {
                Ok(file) => file.searches,
                Err(_) => serde_json::from_str::<Vec<SavedSearch>>(&content).map_err(|error| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("读取已保存搜索失败：{error}"),
                    )
                })?,
            }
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
        self.create_from_filter(
            name,
            &crate::SearchFilter {
                query: query.to_string(),
                level,
                source,
                ..crate::SearchFilter::default()
            },
        )
    }

    /// 保存完整的日志筛选条件。
    pub fn create_from_filter(
        &mut self,
        name: &str,
        filter: &crate::SearchFilter,
    ) -> io::Result<SavedSearch> {
        let name = valid_name(name)?;
        ensure_unique_name(&self.searches, &name, None)?;
        if !has_conditions(filter) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "至少需要一个有效搜索条件",
            ));
        }

        let id = self
            .searches
            .iter()
            .filter_map(|search| search.id.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .to_string();
        let field = nonempty(filter.field.clone());
        let value = field.as_ref().and_then(|_| nonempty(filter.value.clone()));
        let search = SavedSearch {
            id,
            name,
            query: filter.query.clone(),
            level: nonempty(filter.level.clone()),
            source: nonempty(filter.source.clone()),
            from: nonempty(filter.from.clone()),
            to: nonempty(filter.to.clone()),
            field,
            value,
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

fn has_conditions(filter: &crate::SearchFilter) -> bool {
    !filter.query.trim().is_empty()
        || [
            filter.level.as_deref(),
            filter.source.as_deref(),
            filter.from.as_deref(),
            filter.to.as_deref(),
            filter.field.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|value| !value.trim().is_empty())
}

fn push_condition(conditions: &mut Vec<String>, label: &str, value: Option<&str>) {
    if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
        conditions.push(format!("{label}：{value}"));
    }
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

    #[test]
    fn saves_and_replays_every_search_filter_condition() {
        let path = temporary_path();
        let mut searches = SavedSearchStore::open(&path).unwrap();
        let saved = searches
            .create_from_filter(
                "请求超时",
                &crate::SearchFilter {
                    query: "timeout".to_string(),
                    level: Some("ERROR".to_string()),
                    source: Some("api.log".to_string()),
                    from: Some("2026-12-10T10:00:00Z".to_string()),
                    to: Some("2026-12-10T10:59:59Z".to_string()),
                    field: Some("request.id".to_string()),
                    value: Some("req-42".to_string()),
                },
            )
            .unwrap();

        let reopened = SavedSearchStore::open(&path).unwrap();
        let persisted = reopened.get(&saved.id).unwrap();
        assert_eq!(persisted, &saved);
        assert!(persisted.has_conditions());
        assert_eq!(
            persisted.condition_summary(),
            "关键词：timeout · 级别：ERROR · 文件：api.log · 起始时间：2026-12-10T10:00:00Z · 结束时间：2026-12-10T10:59:59Z · 字段：request.id · 字段值：req-42"
        );

        let mut logs = crate::LogStore::new();
        let expected = logs.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-10T10:30:00Z","level":"ERROR","message":"request timeout","request":{"id":"req-42"}}"#,
        );
        logs.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-10T11:00:00Z","level":"ERROR","message":"request timeout","request":{"id":"req-42"}}"#,
        );
        assert_eq!(persisted.matching_ids(&logs), vec![expected]);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn treats_missing_and_empty_files_as_empty_stores() {
        let missing_path = temporary_path();
        let store = SavedSearchStore::open(&missing_path).unwrap();
        assert!(store.all().is_empty());

        let empty_path = temporary_path();
        fs::write(&empty_path, "  \n\t").unwrap();
        let store = SavedSearchStore::open(&empty_path).unwrap();
        assert!(store.all().is_empty());
        let _ = fs::remove_file(empty_path);
    }

    #[test]
    fn reads_legacy_searches_with_missing_conditions_and_q_alias() {
        let path = temporary_path();
        fs::write(&path, r#"[{"id":"1","name":"旧版搜索","q":"timeout"}]"#).unwrap();

        let store = SavedSearchStore::open(&path).unwrap();
        let search = store.get("1").unwrap();
        assert_eq!(search.query, "timeout");
        assert_eq!(search.from, None);
        assert_eq!(search.to, None);
        assert_eq!(search.field, None);
        assert_eq!(search.value, None);
        assert_eq!(search.condition_summary(), "关键词：timeout");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn rejects_empty_filter_conditions_and_reports_legacy_empty_searches() {
        let path = temporary_path();
        let mut store = SavedSearchStore::open(&path).unwrap();
        assert!(store
            .create_from_filter("空搜索", &crate::SearchFilter::default())
            .is_err());
        assert!(store
            .create_from_filter(
                "孤立字段值",
                &crate::SearchFilter {
                    value: Some("req-42".to_string()),
                    ..crate::SearchFilter::default()
                },
            )
            .is_err());

        let empty = super::SavedSearch {
            id: "legacy".to_string(),
            name: "旧空搜索".to_string(),
            query: "  ".to_string(),
            level: Some("  ".to_string()),
            source: None,
            from: None,
            to: None,
            field: None,
            value: None,
        };
        assert!(!empty.has_conditions());
        assert_eq!(empty.condition_summary(), "全部日志");

        let orphan_value = super::SavedSearch {
            id: "legacy-value".to_string(),
            name: "无效字段值".to_string(),
            query: String::new(),
            level: None,
            source: None,
            from: None,
            to: None,
            field: None,
            value: Some("req-42".to_string()),
        };
        assert!(!orphan_value.has_conditions());
        assert_eq!(orphan_value.condition_summary(), "全部日志");
        let _ = fs::remove_file(path);
    }
}
