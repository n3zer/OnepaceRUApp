use std::{
    collections::{HashMap, VecDeque},
    env,
    ffi::OsString,
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::SystemTime,
};

use tokio::sync::OnceCell;

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct FileVersion {
    pub path: PathBuf,
    modified: Option<SystemTime>,
    length: u64,
}

impl FileVersion {
    pub fn read(path: &Path) -> io::Result<Self> {
        let path = path.canonicalize()?;
        let metadata = path.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a local media file",
            ));
        }
        Ok(Self {
            path,
            modified: metadata.modified().ok(),
            length: metadata.len(),
        })
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct Tool {
    pub path: PathBuf,
    version: Option<FileVersion>,
}

impl Tool {
    pub fn new(program: &Path) -> Self {
        let path = tool_path(program);
        Self {
            version: FileVersion::read(&path).ok(),
            path,
        }
    }
}

/// Resolve PATH once for the lifetime of an unchanged process environment.
pub fn tool_path(program: &Path) -> PathBuf {
    if program.is_absolute() {
        return program.to_owned();
    }
    if program.components().count() != 1 {
        return std::path::absolute(program).unwrap_or_else(|_| program.to_owned());
    }
    type Locations = HashMap<(PathBuf, Option<OsString>, PathBuf), PathBuf>;
    static LOCATIONS: OnceLock<Mutex<Locations>> = OnceLock::new();
    let mut locations = LOCATIONS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let path = env::var_os("PATH");
    let cwd = env::current_dir().unwrap_or_default();
    let key = (program.to_owned(), path, cwd.clone());
    if let Some(found) = locations.get(&key).filter(|found| found.is_file()) {
        return found.clone();
    }
    #[cfg(windows)]
    let program = if program.extension().is_none() {
        program.with_extension("exe")
    } else {
        program.to_owned()
    };
    #[cfg(not(windows))]
    let program = program.to_owned();
    if let Ok(exe) = env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for sub in ["", "bin", "resources", "resources/bin"] {
            let candidate = if sub.is_empty() {
                exe_dir.join(&program)
            } else {
                exe_dir.join(sub).join(&program)
            };
            if candidate.is_file() {
                locations.insert(key, candidate.clone());
                return candidate;
            }
        }
    }
    if let Some(found) = key
        .1
        .iter()
        .flat_map(env::split_paths)
        .map(|directory| cwd.join(directory).join(&program))
        .find(|path| path.is_file())
    {
        locations.insert(key, found.clone());
        return found;
    }
    program
}

type CacheEntry<K, V> = (K, Arc<OnceCell<Arc<V>>>);

/// A bounded, coalescing cache for analyses of immutable file revisions.
pub struct Cache<K, V> {
    entries: Mutex<VecDeque<CacheEntry<K, V>>>,
    capacity: usize,
    budget_fn: fn() -> usize,
    weight: fn(&V) -> usize,
}

fn unlimited_budget() -> usize {
    usize::MAX
}

impl<K: Eq, V> Cache<K, V> {
    pub const fn new(capacity: usize, budget: usize, weight: fn(&V) -> usize) -> Self {
        let _ = budget;
        Self {
            entries: Mutex::new(VecDeque::new()),
            capacity,
            budget_fn: unlimited_budget,
            weight,
        }
    }

    pub const fn with_budget(
        capacity: usize,
        budget_fn: fn() -> usize,
        weight: fn(&V) -> usize,
    ) -> Self {
        Self {
            entries: Mutex::new(VecDeque::new()),
            capacity,
            budget_fn,
            weight,
        }
    }

    pub async fn get<E>(
        &self,
        key: K,
        load: impl Future<Output = Result<V, E>>,
    ) -> Result<Arc<V>, E> {
        let cell = {
            let mut entries = self
                .entries
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let cell = entries
                .iter()
                .position(|(existing, _)| existing == &key)
                .and_then(|index| entries.remove(index))
                .map_or_else(|| Arc::new(OnceCell::new()), |(_, cell)| cell);
            entries.push_back((key, cell.clone()));
            while entries.len() > self.capacity {
                if let Some(index) = entries
                    .iter()
                    .position(|(_, cell)| cell.get().is_some() || Arc::strong_count(cell) == 1)
                {
                    entries.remove(index);
                } else {
                    break;
                }
            }
            cell
        };
        let result = cell
            .get_or_try_init(|| async { load.await.map(Arc::new) })
            .await
            .cloned();
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(index) = entries
            .iter()
            .position(|(_, entry)| Arc::ptr_eq(entry, &cell))
            && let Some(entry) = entries.remove(index)
        {
            // Failed or cancelled loads can be retried by a later caller. Keep a
            // failed cell only while another waiter may be initializing it.
            if result.is_ok() || Arc::strong_count(&cell) > 1 {
                entries.push_back(entry);
            }
        }
        let budget = (self.budget_fn)();
        let mut weight = entries
            .iter()
            .filter_map(|(_, cell)| cell.get())
            .map(|value| (self.weight)(value))
            .sum::<usize>();
        while weight > budget || entries.len() > self.capacity {
            let Some(index) = entries.iter().position(|(_, cell)| cell.get().is_some()) else {
                break;
            };
            if let Some((_, cell)) = entries.remove(index) {
                weight -= cell.get().map_or(0, |value| (self.weight)(value));
            }
        }
        result
    }

    pub(crate) fn ready(&self, key: &K) -> Option<Arc<V>> {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let index = entries
            .iter()
            .position(|(existing, cell)| existing == key && cell.get().is_some())?;
        let entry = entries.remove(index)?;
        let value = entry.1.get().cloned();
        entries.push_back(entry);
        value
    }

    pub fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn concurrent_requests_load_once_and_failed_entries_retry() {
        let cache = Cache::new(4, 4, |_| 1);
        let loads = AtomicUsize::new(0);
        let load = || async {
            loads.fetch_add(1, Ordering::Relaxed);
            tokio::task::yield_now().await;
            Ok::<_, ()>(42)
        };
        let (first, second) = tokio::join!(cache.get("donor", load()), cache.get("donor", load()));
        assert!(Arc::ptr_eq(&first.unwrap(), &second.unwrap()));
        assert_eq!(loads.load(Ordering::Relaxed), 1);
        assert!(
            cache
                .get("missing", async { Err::<usize, _>(()) })
                .await
                .is_err()
        );
        assert_eq!(*cache.get("missing", load()).await.unwrap(), 42);
    }

    #[tokio::test]
    async fn dynamic_budget_evicts_older_entries_over_memory_limit() {
        static BUDGET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(100);
        fn budget() -> usize {
            BUDGET.load(Ordering::Relaxed)
        }
        let cache = Cache::with_budget(4, budget, |bytes: &Vec<u8>| bytes.len());
        let first = cache.get("a", async { Ok::<_, ()>(vec![1_u8; 60]) }).await.unwrap();
        let _second = cache.get("b", async { Ok::<_, ()>(vec![2_u8; 60]) }).await.unwrap();
        assert!(cache.ready(&"a").is_none());
        assert!(cache.ready(&"b").is_some());
        drop(first);
        BUDGET.store(40, Ordering::Relaxed);
        let _third = cache.get("c", async { Ok::<_, ()>(vec![3_u8; 30]) }).await.unwrap();
        assert!(cache.ready(&"b").is_none());
        assert!(cache.ready(&"c").is_some());
    }
}
