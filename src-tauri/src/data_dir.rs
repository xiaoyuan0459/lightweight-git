use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static PROBE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataDirOrigin {
    Env,
    Portable,
    OsDefault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortablePolicy {
    AutoCreate,
    ExistingOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDataDir {
    pub path: PathBuf,
    pub origin: DataDirOrigin,
}

impl ResolvedDataDir {
    pub fn webview_dir(&self) -> Option<PathBuf> {
        match self.origin {
            DataDirOrigin::Env | DataDirOrigin::Portable => Some(self.path.join("webview")),
            DataDirOrigin::OsDefault => None,
        }
    }
}

pub fn resolve_app_data_dir(
    env_override: Option<&OsStr>,
    exe_path: Option<&Path>,
    os_default_dir: &Path,
    legacy_local_dir: Option<&Path>,
    migrate_legacy: bool,
) -> std::io::Result<ResolvedDataDir> {
    let policy = if cfg!(windows) {
        PortablePolicy::AutoCreate
    } else {
        PortablePolicy::ExistingOnly
    };
    resolve_app_data_dir_with_policy(env_override, exe_path, os_default_dir, legacy_local_dir, policy, migrate_legacy)
}

pub fn resolve_app_data_dir_with_policy(
    env_override: Option<&OsStr>,
    exe_path: Option<&Path>,
    os_default_dir: &Path,
    legacy_local_dir: Option<&Path>,
    policy: PortablePolicy,
    migrate_legacy: bool,
) -> std::io::Result<ResolvedDataDir> {
    if let Some(val) = env_override.filter(|v| !v.is_empty()) {
        let dir = PathBuf::from(val);
        std::fs::create_dir_all(&dir)?;
        return Ok(ResolvedDataDir {
            path: dir,
            origin: DataDirOrigin::Env,
        });
    }

    if let Some(exe_dir) = exe_path.and_then(Path::parent).filter(|p| !p.as_os_str().is_empty()) {
        if !is_inside_macos_app_bundle(exe_dir) {
            let portable_dir = exe_dir.join("data");
            let should_try = match policy {
                PortablePolicy::AutoCreate => true,
                PortablePolicy::ExistingOnly => portable_dir.is_dir(),
            };
            let existed = portable_dir.exists();
            if should_try && try_prepare_writable_dir(&portable_dir) {
                if migrate_legacy
                    && !paths_equivalent(&portable_dir, os_default_dir)
                    && migrate_legacy_data_dir(os_default_dir, legacy_local_dir, &portable_dir).is_err()
                {
                    if !existed {
                        let _ = std::fs::remove_dir(&portable_dir);
                    }
                    std::fs::create_dir_all(os_default_dir)?;
                    return Ok(ResolvedDataDir {
                        path: os_default_dir.to_path_buf(),
                        origin: DataDirOrigin::OsDefault,
                    });
                }
                return Ok(ResolvedDataDir {
                    path: portable_dir,
                    origin: DataDirOrigin::Portable,
                });
            }
        }
    }

    std::fs::create_dir_all(os_default_dir)?;
    Ok(ResolvedDataDir {
        path: os_default_dir.to_path_buf(),
        origin: DataDirOrigin::OsDefault,
    })
}

fn is_inside_macos_app_bundle(exe_dir: &Path) -> bool {
    let Some(macos) = exe_dir.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    if !macos.eq_ignore_ascii_case("MacOS") {
        return false;
    }
    let Some(contents_dir) = exe_dir.parent() else {
        return false;
    };
    let Some(contents) = contents_dir.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    if !contents.eq_ignore_ascii_case("Contents") {
        return false;
    }
    let Some(bundle_dir) = contents_dir.parent() else {
        return false;
    };
    bundle_dir
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

fn try_prepare_writable_dir(dir: &Path) -> bool {
    let existed = dir.exists();
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let seq = PROBE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let probe_path = dir.join(format!(".write-probe-{}-{seq}", std::process::id()));
    match OpenOptions::new().write(true).create_new(true).open(&probe_path) {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&probe_path);
            true
        }
        Err(_) => {
            if !existed {
                let _ = std::fs::remove_dir(dir);
            }
            false
        }
    }
}

fn paths_equivalent(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => {
            #[cfg(windows)]
            {
                a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
            }
            #[cfg(not(windows))]
            {
                a == b
            }
        }
    }
}

fn path_contains_or_equals(parent: &Path, child: &Path) -> bool {
    match (std::fs::canonicalize(parent), std::fs::canonicalize(child)) {
        (Ok(cp), Ok(cc)) => cc.starts_with(&cp),
        _ => child.starts_with(parent),
    }
}

fn migrate_legacy_data_dir(os_default_dir: &Path, legacy_local_dir: Option<&Path>, portable_dir: &Path) -> Result<bool, String> {
    if portable_dir.join("state.sqlite3").exists() {
        return Ok(false);
    }

    let legacy_db = os_default_dir.join("state.sqlite3");
    let legacy_diag = os_default_dir.join("diagnostics");
    let legacy_vault = os_default_dir.join(storage::vault::VAULT_FILE_NAME);
    if !legacy_db.is_file() && !legacy_diag.is_dir() && !legacy_vault.is_file() {
        return Ok(false);
    }

    let dst_db = portable_dir.join("state.sqlite3");
    let staging_db = portable_dir.join("state.sqlite3.migrating");
    let dst_vault = portable_dir.join(storage::vault::VAULT_FILE_NAME);
    let staging_vault = portable_dir.join(format!("{}.migrating", storage::vault::VAULT_FILE_NAME));

    let staged_db = if legacy_db.is_file() {
        if let Err(err) = storage::export_sqlite_snapshot(&legacy_db, &staging_db) {
            let _ = std::fs::remove_file(&staging_db);
            return Err(err.to_string());
        }
        true
    } else {
        false
    };

    let staged_vault = if legacy_vault.is_file() && !dst_vault.exists() {
        if staging_vault.is_file() {
            let _ = std::fs::remove_file(&staging_vault);
        }
        if let Err(err) = (|| -> std::io::Result<()> {
            let mut src_file = std::fs::File::open(&legacy_vault)?;
            let mut dst_file = OpenOptions::new().write(true).create_new(true).open(&staging_vault)?;
            std::io::copy(&mut src_file, &mut dst_file)?;
            dst_file.sync_all()?;
            Ok(())
        })() {
            if staging_vault.is_file() {
                let _ = std::fs::remove_file(&staging_vault);
            }
            if staged_db {
                let _ = std::fs::remove_file(&staging_db);
            }
            return Err(err.to_string());
        }
        true
    } else {
        false
    };

    if staged_vault {
        if let Err(err) = std::fs::rename(&staging_vault, &dst_vault) {
            if staging_vault.is_file() {
                let _ = std::fs::remove_file(&staging_vault);
            }
            if staged_db {
                let _ = std::fs::remove_file(&staging_db);
            }
            return Err(err.to_string());
        }
    }

    if staged_db {
        if let Err(err) = std::fs::rename(&staging_db, &dst_db) {
            let _ = std::fs::remove_file(&staging_db);
            if staged_vault {
                let _ = std::fs::remove_file(&dst_vault);
            }
            return Err(err.to_string());
        }
    }

    if staged_db {
        let _ = std::fs::remove_file(&legacy_db);
        let _ = std::fs::remove_file(os_default_dir.join("state.sqlite3-wal"));
        let _ = std::fs::remove_file(os_default_dir.join("state.sqlite3-shm"));
    }

    if staged_vault {
        let _ = std::fs::remove_file(&legacy_vault);
    }

    if legacy_diag.is_dir() {
        let dst_diag = portable_dir.join("diagnostics");
        if std::fs::create_dir_all(&dst_diag).is_ok() {
            if let Ok(entries) = std::fs::read_dir(&legacy_diag) {
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|ft| ft.is_file()) {
                        let dst_file = dst_diag.join(entry.file_name());
                        if !dst_file.exists() && std::fs::copy(entry.path(), &dst_file).is_ok() {
                            let _ = std::fs::remove_file(entry.path());
                        }
                    }
                }
            }
            let _ = std::fs::remove_dir(&legacy_diag);
        }
    }

    let _ = std::fs::remove_dir(os_default_dir);

    if let Some(local_dir) = legacy_local_dir {
        if !paths_equivalent(local_dir, portable_dir)
            && !path_contains_or_equals(local_dir, portable_dir)
            && !path_contains_or_equals(portable_dir, local_dir)
        {
            let eb = local_dir.join("EBWebView");
            if eb.is_dir() {
                let _ = std::fs::remove_dir_all(&eb);
            }
            let _ = std::fs::remove_dir(local_dir);
        }
    }

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use storage::{AccountProfileRecord, AppSettings, Storage};
    use tempfile::TempDir;

    #[test]
    fn env_override_takes_precedence_and_sets_webview_dir() {
        let temp = TempDir::new().unwrap();
        let env_dir = temp.path().join("custom-env-data");
        let exe_path = temp.path().join("bin").join("lightweight-git.exe");
        std::fs::create_dir_all(exe_path.parent().unwrap()).unwrap();
        let os_default = temp.path().join("appdata");

        let resolved = resolve_app_data_dir_with_policy(
            Some(env_dir.as_os_str()),
            Some(&exe_path),
            &os_default,
            None,
            PortablePolicy::AutoCreate,
            true,
        )
        .unwrap();

        assert_eq!(resolved.origin, DataDirOrigin::Env);
        assert_eq!(resolved.path, env_dir);
        assert_eq!(resolved.webview_dir(), Some(env_dir.join("webview")));
        assert!(!os_default.exists());
        assert!(!exe_path.parent().unwrap().join("data").exists());
    }

    #[test]
    fn auto_create_uses_colocated_data_without_creating_os_default() {
        let temp = TempDir::new().unwrap();
        let exe_dir = temp.path().join("install");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let exe_path = exe_dir.join("lightweight-git.exe");
        let os_default = temp.path().join("roaming");

        let resolved =
            resolve_app_data_dir_with_policy(None, Some(&exe_path), &os_default, None, PortablePolicy::AutoCreate, false).unwrap();

        let expected = exe_dir.join("data");
        assert_eq!(resolved.origin, DataDirOrigin::Portable);
        assert_eq!(resolved.path, expected);
        assert_eq!(resolved.webview_dir(), Some(expected.join("webview")));
        assert!(expected.is_dir());
        assert!(!os_default.exists());
    }

    #[test]
    fn auto_create_migrates_legacy_db_diagnostics_and_webview_cache() {
        let temp = TempDir::new().unwrap();
        let exe_dir = temp.path().join("install");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let exe_path = exe_dir.join("lightweight-git.exe");

        let os_default = temp.path().join("roaming").join("app");
        let legacy_local = temp.path().join("local").join("app");
        let legacy_db = os_default.join("state.sqlite3");
        {
            let storage = Storage::open(&legacy_db).unwrap();
            storage.upsert_repository("wt-1", "repo-1", "/tmp/repo", "repo", true).unwrap();
            let settings = AppSettings {
                locale: "en-US".into(),
                ..Default::default()
            };
            storage.save_settings(&settings).unwrap();
            storage
                .upsert_account_profile(&AccountProfileRecord {
                    id: "acc-1".into(),
                    label: "Work".into(),
                    protocol: "https".into(),
                    host: "github.com".into(),
                    username: "alice".into(),
                    path_scope: None,
                    auth_kind: "fine_grained_pat".into(),
                    stored_in_os_manager: true,
                    stored_in_vault: false,
                    created_at: 10,
                    updated_at: 20,
                })
                .unwrap();
        }
        let legacy_diag = os_default.join("diagnostics");
        std::fs::create_dir_all(&legacy_diag).unwrap();
        std::fs::write(legacy_diag.join("Lightweight-Git-diagnostics-001.txt"), "trace").unwrap();
        std::fs::write(os_default.join(storage::vault::VAULT_FILE_NAME), "vault-blob").unwrap();

        let eb = legacy_local.join("EBWebView");
        std::fs::create_dir_all(eb.join("Default")).unwrap();
        std::fs::write(eb.join("Default").join("Cache"), "cached").unwrap();

        let resolved = resolve_app_data_dir_with_policy(
            None,
            Some(&exe_path),
            &os_default,
            Some(&legacy_local),
            PortablePolicy::AutoCreate,
            true,
        )
        .unwrap();

        let expected = exe_dir.join("data");
        assert_eq!(resolved.origin, DataDirOrigin::Portable);
        assert_eq!(resolved.path, expected);
        assert!(!os_default.exists());
        assert!(!legacy_local.exists());

        let migrated_diag = expected.join("diagnostics").join("Lightweight-Git-diagnostics-001.txt");
        assert_eq!(std::fs::read_to_string(migrated_diag).unwrap(), "trace");
        assert_eq!(
            std::fs::read_to_string(expected.join(storage::vault::VAULT_FILE_NAME)).unwrap(),
            "vault-blob"
        );

        let migrated = Storage::open(&expected.join("state.sqlite3")).unwrap();
        assert_eq!(migrated.list_repositories().unwrap().len(), 1);
        assert_eq!(migrated.load_settings().unwrap().locale, "en-US");
        assert_eq!(migrated.list_account_profiles().unwrap().len(), 1);
    }

    #[test]
    fn skips_migration_when_target_db_exists_or_migration_disabled() {
        let temp = TempDir::new().unwrap();
        let exe_dir = temp.path().join("install");
        let portable_dir = exe_dir.join("data");
        let exe_path = exe_dir.join("lightweight-git.exe");

        let os_default = temp.path().join("roaming");
        {
            let legacy = Storage::open(&os_default.join("state.sqlite3")).unwrap();
            legacy.upsert_repository("wt-legacy", "r-legacy", "/tmp/l", "l", true).unwrap();
        }
        {
            let existing = Storage::open(&portable_dir.join("state.sqlite3")).unwrap();
            existing.upsert_repository("wt-local", "r-local", "/tmp/c", "c", true).unwrap();
        }

        let resolved =
            resolve_app_data_dir_with_policy(None, Some(&exe_path), &os_default, None, PortablePolicy::AutoCreate, true).unwrap();
        assert_eq!(resolved.origin, DataDirOrigin::Portable);
        assert!(os_default.join("state.sqlite3").is_file());
        let local = Storage::open(&portable_dir.join("state.sqlite3")).unwrap();
        let repos = local.list_repositories().unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].worktree_id, "wt-local");
        drop(local);

        // Also skip when migrate_legacy is false even if target DB does not yet exist.
        let exe_dir2 = temp.path().join("install-debug");
        std::fs::create_dir_all(&exe_dir2).unwrap();
        let exe_path2 = exe_dir2.join("lightweight-git.exe");
        let resolved2 =
            resolve_app_data_dir_with_policy(None, Some(&exe_path2), &os_default, None, PortablePolicy::AutoCreate, false).unwrap();
        assert_eq!(resolved2.origin, DataDirOrigin::Portable);
        assert!(!exe_dir2.join("data").join("state.sqlite3").exists());
        assert!(os_default.join("state.sqlite3").is_file());
    }

    #[test]
    fn corrupt_legacy_db_falls_back_to_os_default_without_data_loss() {
        let temp = TempDir::new().unwrap();
        let exe_dir = temp.path().join("install");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let exe_path = exe_dir.join("lightweight-git.exe");
        let os_default = temp.path().join("roaming");
        std::fs::create_dir_all(&os_default).unwrap();
        let legacy_db = os_default.join("state.sqlite3");
        std::fs::write(&legacy_db, b"not a valid sqlite database").unwrap();

        let resolved =
            resolve_app_data_dir_with_policy(None, Some(&exe_path), &os_default, None, PortablePolicy::AutoCreate, true).unwrap();

        assert_eq!(resolved.origin, DataDirOrigin::OsDefault);
        assert_eq!(resolved.path, os_default);
        assert_eq!(resolved.webview_dir(), None);
        assert_eq!(std::fs::read(&legacy_db).unwrap(), b"not a valid sqlite database");
        assert!(!exe_dir.join("data").join("state.sqlite3.migrating").exists());
    }

    #[test]
    fn existing_only_policy_and_macos_app_bundle_guard() {
        let temp = TempDir::new().unwrap();
        let exe_dir = temp.path().join("bin");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let exe_path = exe_dir.join("lightweight-git");
        let os_default = temp.path().join("os-default");

        // Without <exe_dir>/data, ExistingOnly falls back to OsDefault.
        let r1 = resolve_app_data_dir_with_policy(None, Some(&exe_path), &os_default, None, PortablePolicy::ExistingOnly, false).unwrap();
        assert_eq!(r1.origin, DataDirOrigin::OsDefault);
        assert!(!exe_dir.join("data").exists());

        // Creating <exe_dir>/data activates Portable under ExistingOnly.
        std::fs::create_dir_all(exe_dir.join("data")).unwrap();
        let r2 = resolve_app_data_dir_with_policy(None, Some(&exe_path), &os_default, None, PortablePolicy::ExistingOnly, false).unwrap();
        assert_eq!(r2.origin, DataDirOrigin::Portable);
        assert_eq!(r2.path, exe_dir.join("data"));

        // Inside a macOS .app bundle, ignore <exe_dir>/data even if present.
        let bundle_exe_dir = temp.path().join("Lightweight Git.app").join("Contents").join("MacOS");
        std::fs::create_dir_all(bundle_exe_dir.join("data")).unwrap();
        let bundle_exe = bundle_exe_dir.join("lightweight-git");
        let r3 = resolve_app_data_dir_with_policy(None, Some(&bundle_exe), &os_default, None, PortablePolicy::ExistingOnly, false).unwrap();
        assert_eq!(r3.origin, DataDirOrigin::OsDefault);
        assert_eq!(r3.path, os_default);
    }

    #[test]
    fn unwritable_portable_path_falls_back_to_os_default() {
        let temp = TempDir::new().unwrap();
        let exe_dir = temp.path().join("install");
        std::fs::create_dir_all(&exe_dir).unwrap();
        // A regular file named "data" blocks creating "<exe_dir>/data" as a directory.
        std::fs::write(exe_dir.join("data"), b"blocker").unwrap();
        let exe_path = exe_dir.join("lightweight-git.exe");
        let os_default = temp.path().join("roaming");

        let resolved =
            resolve_app_data_dir_with_policy(None, Some(&exe_path), &os_default, None, PortablePolicy::AutoCreate, true).unwrap();

        assert_eq!(resolved.origin, DataDirOrigin::OsDefault);
        assert_eq!(resolved.path, os_default);
        assert_eq!(resolved.webview_dir(), None);
        assert!(os_default.is_dir());
    }

    #[test]
    fn vault_migration_failure_rolls_back_and_preserves_legacy_db_and_vault() {
        let temp = TempDir::new().unwrap();
        let exe_dir = temp.path().join("install");
        let portable_dir = exe_dir.join("data");
        std::fs::create_dir_all(&portable_dir).unwrap();
        let exe_path = exe_dir.join("lightweight-git.exe");

        let os_default = temp.path().join("roaming").join("app");
        let legacy_db = os_default.join("state.sqlite3");
        {
            let storage = Storage::open(&legacy_db).unwrap();
            storage.upsert_repository("wt-1", "repo-1", "/tmp/repo", "repo", true).unwrap();
        }
        let legacy_vault = os_default.join(storage::vault::VAULT_FILE_NAME);
        std::fs::write(&legacy_vault, b"vault-payload").unwrap();

        // Block staging the vault with a directory.
        std::fs::create_dir_all(portable_dir.join(format!("{}.migrating", storage::vault::VAULT_FILE_NAME))).unwrap();

        let resolved =
            resolve_app_data_dir_with_policy(None, Some(&exe_path), &os_default, None, PortablePolicy::AutoCreate, true).unwrap();

        assert_eq!(resolved.origin, DataDirOrigin::OsDefault);
        assert_eq!(resolved.path, os_default);
        assert!(legacy_db.is_file());
        assert_eq!(std::fs::read(&legacy_vault).unwrap(), b"vault-payload");
        assert!(!portable_dir.join("state.sqlite3").exists());
        assert!(!portable_dir.join("state.sqlite3.migrating").exists());
        assert!(!portable_dir.join(storage::vault::VAULT_FILE_NAME).exists());
    }
}
