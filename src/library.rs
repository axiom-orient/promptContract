use std::fs;
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::provider_protocol::ProviderMetadata;

pub(crate) const LIBRARY_SCHEMA_VERSION: u8 = 1;
const MAX_RECORDS: usize = 200;
const MAX_RESULTS: usize = 100;
const MAX_PROMPT_BYTES: usize = 512 * 1024;
const MAX_TITLE_CHARS: usize = 200;
const LIBRARY_ENV: &str = "PROMPT_CONTRACT_LIBRARY_HOME";
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub(crate) struct PromptStore {
    state: Arc<Mutex<LibraryFile>>,
    path: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LibraryFile {
    schema_version: u8,
    prompts: Vec<PromptRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PromptRecord {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) prompt: String,
    pub(crate) contract: Value,
    pub(crate) provider: ProviderMetadata,
    #[serde(default)]
    pub(crate) rendering: Option<crate::prompt_profile::RenderingMetadata>,
    pub(crate) stage_id: Option<String>,
    pub(crate) stage_name: Option<String>,
    pub(crate) created_at: u64,
    pub(crate) last_used_at: u64,
    pub(crate) use_count: u64,
}

impl PromptStore {
    pub(crate) fn from_environment() -> io::Result<Self> {
        let directory = match std::env::var_os(LIBRARY_ENV).filter(|value| !value.is_empty()) {
            Some(value) => PathBuf::from(value),
            None => default_library_directory()?,
        };
        if directory.as_os_str().is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{LIBRARY_ENV} must not be empty"),
            ));
        }
        Self::load(Some(directory.join("prompts.json")))
    }

    #[cfg(test)]
    pub(crate) fn memory() -> Self {
        Self {
            state: Arc::new(Mutex::new(LibraryFile {
                schema_version: LIBRARY_SCHEMA_VERSION,
                prompts: Vec::new(),
            })),
            path: None,
        }
    }

    fn load(path: Option<PathBuf>) -> io::Result<Self> {
        let state = match path.as_deref() {
            Some(path) => match fs::read(path) {
                Ok(bytes) => decode_library(path, &bytes)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => LibraryFile {
                    schema_version: LIBRARY_SCHEMA_VERSION,
                    prompts: Vec::new(),
                },
                Err(error) => {
                    return Err(io::Error::new(
                        error.kind(),
                        format!("could not read prompt library {}: {error}", path.display()),
                    ));
                }
            },
            None => LibraryFile {
                schema_version: LIBRARY_SCHEMA_VERSION,
                prompts: Vec::new(),
            },
        };
        Ok(Self {
            state: Arc::new(Mutex::new(state)),
            path,
        })
    }

    pub(crate) fn save_compiled(
        &self,
        prompt: &str,
        contract: &Value,
        provider: &ProviderMetadata,
        rendering: Option<&crate::prompt_profile::RenderingMetadata>,
        stage_id: Option<&str>,
        stage_name: Option<&str>,
    ) -> io::Result<PromptRecord> {
        if prompt.is_empty() || prompt.len() > MAX_PROMPT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("prompt must contain 1..={MAX_PROMPT_BYTES} bytes"),
            ));
        }
        let _file_lock = self.acquire_file_lock()?;
        let mut state = self.lock_state()?;
        self.reload_from_disk(&mut state)?;
        let now = unix_seconds()?;
        let mut next = state.clone();
        if let Some(existing) = next.prompts.iter_mut().find(|item| {
            item.prompt == prompt
                && item.stage_id.as_deref() == stage_id
                && item.rendering.as_ref() == rendering
        }) {
            existing.last_used_at = now;
            existing.use_count = existing.use_count.saturating_add(1);
            let record = existing.clone();
            self.persist(&next)?;
            *state = next;
            return Ok(record);
        }

        let record = PromptRecord {
            id: format!(
                "prompt-{now}-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ),
            title: prompt_title(prompt),
            prompt: prompt.to_owned(),
            contract: contract.clone(),
            provider: provider.clone(),
            rendering: rendering.cloned(),
            stage_id: stage_id.map(str::to_owned),
            stage_name: stage_name.map(str::to_owned),
            created_at: now,
            last_used_at: now,
            use_count: 1,
        };
        next.prompts.insert(0, record.clone());
        next.prompts.truncate(MAX_RECORDS);
        self.persist(&next)?;
        *state = next;
        Ok(record)
    }

    pub(crate) fn list(
        &self,
        query: Option<&str>,
        stage_id: Option<&str>,
    ) -> io::Result<Vec<PromptRecord>> {
        let _file_lock = self.acquire_file_lock()?;
        let mut state = self.lock_state()?;
        self.reload_from_disk(&mut state)?;
        let needle = query.unwrap_or_default().trim().to_lowercase();
        let stage = stage_id.unwrap_or_default().trim();
        Ok(state
            .prompts
            .iter()
            .filter(|item| stage.is_empty() || item.stage_id.as_deref() == Some(stage))
            .filter(|item| {
                needle.is_empty()
                    || item.title.to_lowercase().contains(&needle)
                    || item.prompt.to_lowercase().contains(&needle)
                    || item
                        .stage_id
                        .as_deref()
                        .is_some_and(|value| value.to_lowercase().contains(&needle))
                    || item
                        .stage_name
                        .as_deref()
                        .is_some_and(|value| value.to_lowercase().contains(&needle))
            })
            .take(MAX_RESULTS)
            .cloned()
            .collect())
    }

    fn lock_state(&self) -> io::Result<std::sync::MutexGuard<'_, LibraryFile>> {
        self.state.lock().map_err(|_| {
            io::Error::other("prompt library state lock is poisoned; refusing to continue")
        })
    }

    fn persist(&self, state: &LibraryFile) -> io::Result<()> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };
        let parent = path.parent().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("prompt library path {} has no parent", path.display()),
            )
        })?;
        fs::create_dir_all(parent)?;
        let bytes = serde_json::to_vec_pretty(state).map_err(|error| {
            io::Error::other(format!("prompt library serialization failed: {error}"))
        })?;
        let temporary = parent.join(format!(
            ".{}.tmp-{}-{}",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("prompts.json"),
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, path).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "could not atomically publish prompt library {}: {error}",
                    path.display()
                ),
            )
        })
    }

    fn acquire_file_lock(&self) -> io::Result<Option<std::fs::File>> {
        let Some(path) = self.path.as_deref() else {
            return Ok(None);
        };
        let parent = path.parent().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("prompt library path {} has no parent", path.display()),
            )
        })?;
        fs::create_dir_all(parent)?;
        let lock_path = path.with_extension("json.lock");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        file.lock_exclusive()?;
        Ok(Some(file))
    }

    fn reload_from_disk(&self, state: &mut LibraryFile) -> io::Result<()> {
        let Some(path) = self.path.as_deref() else {
            return Ok(());
        };
        match fs::read(path) {
            Ok(bytes) => *state = decode_library(path, &bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                *state = LibraryFile {
                    schema_version: LIBRARY_SCHEMA_VERSION,
                    prompts: Vec::new(),
                };
            }
            Err(error) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!("could not read prompt library {}: {error}", path.display()),
                ));
            }
        }
        Ok(())
    }
}

fn decode_library(path: &Path, bytes: &[u8]) -> io::Result<LibraryFile> {
    let state: LibraryFile = serde_json::from_slice(bytes).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("prompt library {} is invalid JSON: {error}", path.display()),
        )
    })?;
    if state.schema_version != LIBRARY_SCHEMA_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("prompt library schemaVersion must be {LIBRARY_SCHEMA_VERSION}"),
        ));
    }
    if state.prompts.len() > MAX_RECORDS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("prompt library contains more than {MAX_RECORDS} records"),
        ));
    }
    for record in &state.prompts {
        if record.prompt.is_empty() || record.prompt.len() > MAX_PROMPT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "prompt library contains an oversized or empty prompt",
            ));
        }
    }
    Ok(state)
}

fn default_library_directory() -> io::Result<PathBuf> {
    if let Some(root) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Ok(PathBuf::from(root).join("prompt-contract"));
    }
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "HOME, XDG_DATA_HOME, or PROMPT_CONTRACT_LIBRARY_HOME is required",
            )
        })?;
    Ok(PathBuf::from(home).join(".local/share/prompt-contract"))
}

fn unix_seconds() -> io::Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .map_err(|error| io::Error::other(format!("system clock is before Unix epoch: {error}")))
}

fn prompt_title(prompt: &str) -> String {
    let title = prompt
        .lines()
        .find(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .or_else(|| prompt.lines().find(|line| !line.trim().is_empty()))
        .unwrap_or("저장된 프롬프트")
        .trim();
    title.chars().take(MAX_TITLE_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider_protocol::ProviderMetadata;

    fn provider() -> ProviderMetadata {
        ProviderMetadata {
            adapter: "test".to_owned(),
            model: "test".to_owned(),
            attempts: 1,
            usage: None,
        }
    }

    #[test]
    fn memory_store_deduplicates_same_prompt_and_stage() {
        let store = PromptStore::memory();
        let contract = serde_json::json!({"task":"test"});
        let first = store
            .save_compiled(
                "# Goal\ntest",
                &contract,
                &provider(),
                None,
                Some("G5"),
                Some("구현"),
            )
            .expect("first save");
        let second = store
            .save_compiled(
                &first.prompt,
                &contract,
                &provider(),
                None,
                Some("G5"),
                Some("구현"),
            )
            .expect("second save");
        assert_eq!(first.id, second.id);
        assert_eq!(second.use_count, 2);
        assert_eq!(store.list(None, Some("G5")).expect("list").len(), 1);
    }

    #[test]
    fn memory_store_searches_title_prompt_and_stage() {
        let store = PromptStore::memory();
        let contract = serde_json::json!({"task":"test"});
        store
            .save_compiled(
                "# Goal\n검증 경로",
                &contract,
                &provider(),
                None,
                Some("G6"),
                Some("검증"),
            )
            .expect("save");
        assert_eq!(store.list(Some("검증"), None).expect("search").len(), 1);
        assert_eq!(store.list(None, Some("G6")).expect("stage").len(), 1);
        assert!(
            store
                .list(Some("없는 단어"), None)
                .expect("empty")
                .is_empty()
        );
    }

    #[test]
    fn file_stores_reload_under_lock_before_writing() {
        let path = std::env::temp_dir().join(format!(
            "prompt-contract-library-test-{}-{}.json",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let first = PromptStore::load(Some(path.clone())).expect("first store");
        let second = PromptStore::load(Some(path.clone())).expect("second store");
        let contract = serde_json::json!({"task":"test"});
        first
            .save_compiled("# Goal\nfirst", &contract, &provider(), None, None, None)
            .expect("first save");
        second
            .save_compiled("# Goal\nsecond", &contract, &provider(), None, None, None)
            .expect("second save");

        let reloaded = PromptStore::load(Some(path.clone())).expect("reload");
        assert_eq!(reloaded.list(None, None).expect("list").len(), 2);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("json.lock"));
    }

    #[test]
    fn library_preserves_unknown_historical_target_and_separates_profiles() {
        let store = PromptStore::memory();
        let contract = serde_json::json!({"task":"test"});
        let metadata = crate::prompt_profile::metadata(
            &crate::prompt_profile::PromptOptions::default(),
            crate::prompt_profile::PromptCase::Implementation,
        );
        let historical = store
            .save_compiled("# Goal\ntest", &contract, &provider(), None, None, None)
            .unwrap();
        let current = store
            .save_compiled(
                "# Goal\ntest",
                &contract,
                &provider(),
                Some(&metadata),
                None,
                None,
            )
            .unwrap();
        assert_ne!(historical.id, current.id);
        assert!(historical.rendering.is_none());
        assert_eq!(current.rendering, Some(metadata));
        let mut old = serde_json::to_value(historical).unwrap();
        old.as_object_mut().unwrap().remove("rendering");
        assert!(
            serde_json::from_value::<PromptRecord>(old)
                .unwrap()
                .rendering
                .is_none()
        );
    }
}
