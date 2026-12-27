use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::aead::{Aead, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use thiserror::Error;
use zeroize::{Zeroize, Zeroizing};

pub const VAULT_FILE_NAME: &str = "credentials.vault";
pub const VAULT_FORMAT: &str = "lightweight-git-vault";
pub const VAULT_VERSION: u32 = 1;
pub const MIN_MASTER_PASSWORD_LEN: usize = 6;
pub const MAX_VAULT_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_ARGON2_M_COST_KIB: u32 = 65_536;
pub const DEFAULT_ARGON2_T_COST: u32 = 3;
pub const DEFAULT_ARGON2_P_COST: u32 = 1;
#[cfg(test)]
const MIN_ARGON2_M_COST_KIB: u32 = 1024;
#[cfg(not(test))]
const MIN_ARGON2_M_COST_KIB: u32 = 16_384;
#[cfg(test)]
const MIN_ARGON2_T_COST: u32 = 1;
#[cfg(not(test))]
const MIN_ARGON2_T_COST: u32 = 2;

static TEMP_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("保险库文件读写失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("保险库数据解析失败：{0}")]
    Json(#[from] serde_json::Error),
    #[error("无效的加密保险库文件：{0}")]
    InvalidFormat(String),
    #[error("加密保险库已存在，请直接解锁或重置")]
    AlreadyInitialized,
    #[error("尚未创建加密保险库，请先设置加密密码")]
    NotInitialized,
    #[error("保险库中的账户或密码已在其他窗口更改。请重新锁定并解锁保险库后再操作。")]
    ConcurrentChange,
    #[error("加密保险库已锁定，请先输入加密密码解锁")]
    Locked,
    #[error("加密密码错误或保险库内容已损坏")]
    InvalidPassword,
    #[error("导入文件的加密密码错误或文件已损坏")]
    InvalidImportPassword,
    #[error("当前设备的保险库加密密码错误")]
    InvalidLocalPassword,
    #[error("加密密码不能为空且长度至少为 6 个字符")]
    WeakPassword,
}

pub type VaultResult<T> = Result<T, VaultError>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultEntry {
    pub account_id: String,
    pub label: String,
    pub protocol: String,
    pub host: String,
    pub username: String,
    pub path_scope: Option<String>,
    pub auth_kind: String,
    pub secret: String,
}

impl std::fmt::Debug for VaultEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultEntry")
            .field("account_id", &self.account_id)
            .field("label", &self.label)
            .field("protocol", &self.protocol)
            .field("host", &self.host)
            .field("username", &self.username)
            .field("path_scope", &self.path_scope)
            .field("auth_kind", &self.auth_kind)
            .field("secret", &"<redacted>")
            .finish()
    }
}

impl Drop for VaultEntry {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultStatus {
    pub initialized: bool,
    pub unlocked: bool,
    pub entry_count: Option<usize>,
    pub vault_path: String,
}

#[derive(Debug, Clone)]
pub struct VaultImportOutcome {
    pub imported_count: Option<usize>,
    pub locked: bool,
    pub entries: Vec<VaultEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultKdfParams {
    algorithm: String,
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
    salt_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultEnvelope {
    format: String,
    version: u32,
    kdf: VaultKdfParams,
    cipher: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VaultPlaintext {
    entries: Vec<VaultEntry>,
}

type VaultKey = Zeroizing<[u8; 32]>;
type EntryMap = BTreeMap<String, VaultEntry>;

struct UnlockedVaultState {
    key: VaultKey,
    kdf: VaultKdfParams,
    entries: EntryMap,
}

enum VaultRuntime {
    Locked,
    Unlocked(UnlockedVaultState),
}

pub struct CredentialVault {
    path: PathBuf,
    kdf_defaults: (u32, u32, u32),
    op_lock: Mutex<()>,
    runtime: Mutex<VaultRuntime>,
}

impl CredentialVault {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            kdf_defaults: (DEFAULT_ARGON2_M_COST_KIB, DEFAULT_ARGON2_T_COST, DEFAULT_ARGON2_P_COST),
            op_lock: Mutex::new(()),
            runtime: Mutex::new(VaultRuntime::Locked),
        }
    }

    #[cfg(test)]
    pub(crate) fn new_with_params(path: PathBuf, m_cost_kib: u32, t_cost: u32, p_cost: u32) -> Self {
        Self {
            path,
            kdf_defaults: (m_cost_kib, t_cost, p_cost),
            op_lock: Mutex::new(()),
            runtime: Mutex::new(VaultRuntime::Locked),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock_op(&self) -> std::sync::MutexGuard<'_, ()> {
        self.op_lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_runtime(&self) -> std::sync::MutexGuard<'_, VaultRuntime> {
        self.runtime.lock().unwrap_or_else(|e| e.into_inner())
    }

    // Atomic replacement changes the file identity, so lock a stable sibling across
    // the entire read/modify/write rather than locking the replaceable vault itself.
    fn lock_file(&self) -> VaultResult<std::fs::File> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut path = self.path.as_os_str().to_owned();
        path.push(".lock");
        let file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)?;
        file.lock()?;
        Ok(file)
    }

    pub fn is_initialized(&self) -> bool {
        self.path.is_file()
    }

    pub fn is_locked(&self) -> bool {
        let mut rt = self.lock_runtime();
        if !self.path.is_file() {
            *rt = VaultRuntime::Locked;
            return true;
        }
        matches!(*rt, VaultRuntime::Locked)
    }

    pub fn status(&self) -> VaultStatus {
        let mut rt = self.lock_runtime();
        let initialized = self.path.is_file();
        if !initialized {
            *rt = VaultRuntime::Locked;
        }
        let (unlocked, entry_count) = match &*rt {
            VaultRuntime::Locked => (false, None),
            VaultRuntime::Unlocked(state) => (true, Some(state.entries.len())),
        };
        VaultStatus {
            initialized,
            unlocked,
            entry_count,
            vault_path: self.path.display().to_string(),
        }
    }

    pub fn initialize(&self, master_password: &str) -> VaultResult<VaultStatus> {
        validate_master_password(master_password)?;
        let _op = self.lock_op();
        let _file = self.lock_file()?;
        if self.path.exists() {
            return Err(VaultError::AlreadyInitialized);
        }
        let entries = BTreeMap::new();
        let (key, kdf, envelope) = seal_new_key(&entries, master_password, self.kdf_defaults)?;
        write_envelope_atomic(&self.path, &envelope)?;
        *self.lock_runtime() = VaultRuntime::Unlocked(UnlockedVaultState { key, kdf, entries });
        Ok(VaultStatus {
            initialized: true,
            unlocked: true,
            entry_count: Some(0),
            vault_path: self.path.display().to_string(),
        })
    }

    pub fn unlock(&self, master_password: &str) -> VaultResult<Vec<VaultEntry>> {
        if master_password.is_empty() {
            return Err(VaultError::InvalidPassword);
        }
        let _op = self.lock_op();
        let _file = self.lock_file()?;
        if !self.path.is_file() {
            return Err(VaultError::NotInitialized);
        }
        let envelope = read_and_validate_envelope(&self.path)?;
        let (mut key, entries) = decrypt_envelope_with_key(&envelope, master_password)?;
        let kdf = if envelope.kdf.m_cost_kib < self.kdf_defaults.0
            || envelope.kdf.t_cost < self.kdf_defaults.1
            || envelope.kdf.p_cost < self.kdf_defaults.2
        {
            let (upgraded_key, upgraded_kdf, upgraded_envelope) = seal_new_key(&entries, master_password, self.kdf_defaults)?;
            write_envelope_atomic(&self.path, &upgraded_envelope)?;
            key = upgraded_key;
            upgraded_kdf
        } else {
            envelope.kdf
        };
        let list: Vec<VaultEntry> = entries.values().cloned().collect();
        *self.lock_runtime() = VaultRuntime::Unlocked(UnlockedVaultState { key, kdf, entries });
        Ok(list)
    }

    pub fn lock(&self) -> Vec<String> {
        let _op = self.lock_op();
        let mut rt = self.lock_runtime();
        let ids = match &*rt {
            VaultRuntime::Locked => Vec::new(),
            VaultRuntime::Unlocked(state) => state.entries.keys().cloned().collect(),
        };
        *rt = VaultRuntime::Locked;
        ids
    }

    pub fn change_password(&self, current_password: &str, new_password: &str) -> VaultResult<VaultStatus> {
        validate_master_password(new_password)?;
        if current_password.is_empty() {
            return Err(VaultError::InvalidPassword);
        }
        let _op = self.lock_op();
        let _file = self.lock_file()?;
        if !self.path.is_file() {
            return Err(VaultError::NotInitialized);
        }
        let existing_envelope = read_and_validate_envelope(&self.path)?;
        let (_old_key, entries) = decrypt_envelope_with_key(&existing_envelope, current_password)?;
        let (new_key, new_kdf, new_envelope) = seal_new_key(&entries, new_password, self.kdf_defaults)?;
        write_envelope_atomic(&self.path, &new_envelope)?;
        let count = entries.len();
        *self.lock_runtime() = VaultRuntime::Unlocked(UnlockedVaultState {
            key: new_key,
            kdf: new_kdf,
            entries,
        });
        Ok(VaultStatus {
            initialized: true,
            unlocked: true,
            entry_count: Some(count),
            vault_path: self.path.display().to_string(),
        })
    }

    pub fn upsert_entry(&self, entry: VaultEntry) -> VaultResult<()> {
        self.upsert_entries(vec![entry]).map(|_| ())
    }

    pub fn upsert_entries(&self, updates: Vec<VaultEntry>) -> VaultResult<bool> {
        for entry in &updates {
            validate_vault_entry(entry)?;
        }
        if updates.is_empty() {
            return Ok(false);
        }
        self.edit_entries(|base, current| {
            let mut changed = false;
            for entry in updates {
                let id = &entry.account_id;
                if current.get(id) == Some(&entry) {
                    continue;
                }
                if current.get(id) != base.get(id) {
                    return Err(VaultError::ConcurrentChange);
                }
                current.insert(id.clone(), entry);
                changed = true;
            }
            Ok(changed)
        })
    }

    pub fn remove_entry(&self, account_id: &str) -> VaultResult<bool> {
        match self.edit_entries(|base, current| {
            if current.get(account_id) != base.get(account_id) {
                return Err(VaultError::ConcurrentChange);
            }
            Ok(current.remove(account_id).is_some())
        }) {
            Err(VaultError::NotInitialized) => Ok(false),
            result => result,
        }
    }

    fn edit_entries(&self, edit: impl FnOnce(&EntryMap, &mut EntryMap) -> VaultResult<bool>) -> VaultResult<bool> {
        let _op = self.lock_op();
        let _file = self.lock_file()?;
        if !self.path.is_file() {
            return Err(VaultError::NotInitialized);
        }
        let mut rt = self.lock_runtime();
        let VaultRuntime::Unlocked(state) = &mut *rt else {
            return Err(VaultError::Locked);
        };
        let mut current = self.read_current_entries(state)?;
        let changed = edit(&state.entries, &mut current)?;
        if changed {
            let envelope = seal_with_existing_key(&current, &state.key, &state.kdf)?;
            write_envelope_atomic(&self.path, &envelope)?;
        }
        state.entries = current;
        Ok(changed)
    }

    fn read_current_entries(&self, state: &UnlockedVaultState) -> VaultResult<EntryMap> {
        let envelope = read_and_validate_envelope(&self.path)?;
        if envelope.kdf.salt_b64 != state.kdf.salt_b64 {
            return Err(VaultError::ConcurrentChange);
        }
        decrypt_entries(&envelope, &state.key)
    }

    pub fn get_entry(&self, account_id: &str) -> Option<VaultEntry> {
        let mut rt = self.lock_runtime();
        if !self.path.is_file() {
            *rt = VaultRuntime::Locked;
            return None;
        }
        match &*rt {
            VaultRuntime::Locked => None,
            VaultRuntime::Unlocked(state) => state.entries.get(account_id).cloned(),
        }
    }

    pub fn list_entries(&self) -> Option<Vec<VaultEntry>> {
        let mut rt = self.lock_runtime();
        if !self.path.is_file() {
            *rt = VaultRuntime::Locked;
            return None;
        }
        match &*rt {
            VaultRuntime::Locked => None,
            VaultRuntime::Unlocked(state) => Some(state.entries.values().cloned().collect()),
        }
    }

    pub fn reset(&self) -> VaultResult<Vec<String>> {
        let _op = self.lock_op();
        let _file = self.lock_file()?;
        if self.path.exists() {
            std::fs::remove_file(&self.path)?;
        }
        let mut rt = self.lock_runtime();
        let cleared_ids = match &*rt {
            VaultRuntime::Locked => Vec::new(),
            VaultRuntime::Unlocked(state) => state.entries.keys().cloned().collect(),
        };
        *rt = VaultRuntime::Locked;
        Ok(cleared_ids)
    }

    pub fn export_to_path(&self, dest: &Path) -> VaultResult<()> {
        let _op = self.lock_op();
        let _file = self.lock_file()?;
        if !self.path.is_file() {
            return Err(VaultError::NotInitialized);
        }
        let envelope = read_and_validate_envelope(&self.path)?;
        if let VaultRuntime::Unlocked(state) = &*self.lock_runtime() {
            if decrypt_entries(&envelope, &state.key)?.is_empty() {
                return Err(VaultError::InvalidFormat("保险库内暂无可导出的凭证".into()));
            }
        }
        write_envelope_atomic(dest, &envelope)?;
        Ok(())
    }

    pub fn import_from_path(
        &self,
        src: &Path,
        import_password: Option<&str>,
        local_password: Option<&str>,
    ) -> VaultResult<VaultImportOutcome> {
        let src_envelope = read_and_validate_envelope(src)?;
        let _op = self.lock_op();
        let _file = self.lock_file()?;
        let local_initialized = self.path.is_file();

        if !local_initialized {
            let Some(pw) = import_password.filter(|p| !p.is_empty()) else {
                write_envelope_atomic(&self.path, &src_envelope)?;
                *self.lock_runtime() = VaultRuntime::Locked;
                return Ok(VaultImportOutcome {
                    imported_count: None,
                    locked: true,
                    entries: Vec::new(),
                });
            };

            let (_src_key, entries) = decrypt_envelope_with_key(&src_envelope, pw).map_err(|e| match e {
                VaultError::InvalidPassword => VaultError::InvalidImportPassword,
                other => other,
            })?;
            let (new_key, new_kdf, local_envelope) = seal_new_key(&entries, pw, self.kdf_defaults)?;
            write_envelope_atomic(&self.path, &local_envelope)?;
            let list: Vec<VaultEntry> = entries.values().cloned().collect();
            let count = list.len();
            *self.lock_runtime() = VaultRuntime::Unlocked(UnlockedVaultState {
                key: new_key,
                kdf: new_kdf,
                entries,
            });
            return Ok(VaultImportOutcome {
                imported_count: Some(count),
                locked: false,
                entries: list,
            });
        }

        let Some(imp_pw) = import_password.filter(|p| !p.is_empty()) else {
            return Err(VaultError::InvalidImportPassword);
        };
        let (_src_key, imported_entries) = decrypt_envelope_with_key(&src_envelope, imp_pw).map_err(|e| match e {
            VaultError::InvalidPassword => VaultError::InvalidImportPassword,
            other => other,
        })?;
        let imported_count = imported_entries.len();

        let unlocked_snapshot = {
            let rt = self.lock_runtime();
            match &*rt {
                VaultRuntime::Unlocked(state) => {
                    let current = self.read_current_entries(state)?;
                    if imported_entries.keys().any(|id| current.get(id) != state.entries.get(id)) {
                        return Err(VaultError::ConcurrentChange);
                    }
                    Some((state.key.clone(), state.kdf.clone(), current))
                }
                VaultRuntime::Locked => None,
            }
        };

        let (local_key, local_kdf, mut merged_entries) = match unlocked_snapshot {
            Some(snapshot) => snapshot,
            None => {
                let unlock_pw = local_password.filter(|p| !p.is_empty()).unwrap_or(imp_pw);
                let local_env = read_and_validate_envelope(&self.path)?;
                let (key, entries) = decrypt_envelope_with_key(&local_env, unlock_pw).map_err(|e| match e {
                    VaultError::InvalidPassword => VaultError::InvalidLocalPassword,
                    other => other,
                })?;
                (key, local_env.kdf, entries)
            }
        };

        for (id, entry) in imported_entries {
            merged_entries.insert(id, entry);
        }

        let new_envelope = seal_with_existing_key(&merged_entries, &local_key, &local_kdf)?;
        write_envelope_atomic(&self.path, &new_envelope)?;
        let all_entries: Vec<VaultEntry> = merged_entries.values().cloned().collect();
        *self.lock_runtime() = VaultRuntime::Unlocked(UnlockedVaultState {
            key: local_key,
            kdf: local_kdf,
            entries: merged_entries,
        });

        Ok(VaultImportOutcome {
            imported_count: Some(imported_count),
            locked: false,
            entries: all_entries,
        })
    }
}

fn reject_control_chars(val: &str, field: &str) -> VaultResult<()> {
    if val.contains('\n') || val.contains('\r') || val.contains('\0') {
        return Err(VaultError::InvalidFormat(format!("{field} 不能包含换行符或空字符")));
    }
    Ok(())
}

fn validate_vault_entry(entry: &VaultEntry) -> VaultResult<()> {
    if entry.account_id.trim().is_empty() {
        return Err(VaultError::InvalidFormat("账户 ID 不能为空".into()));
    }
    if entry.host.trim().is_empty() {
        return Err(VaultError::InvalidFormat("远端主机名不能为空".into()));
    }
    if entry.username.trim().is_empty() {
        return Err(VaultError::InvalidFormat("用户名不能为空".into()));
    }
    reject_control_chars(&entry.account_id, "accountId")?;
    reject_control_chars(&entry.label, "label")?;
    reject_control_chars(&entry.protocol, "protocol")?;
    reject_control_chars(&entry.host, "host")?;
    reject_control_chars(&entry.username, "username")?;
    reject_control_chars(&entry.auth_kind, "authKind")?;
    reject_control_chars(&entry.secret, "secret")?;
    if let Some(ref scope) = entry.path_scope {
        reject_control_chars(scope, "pathScope")?;
    }
    Ok(())
}

fn validate_master_password(password: &str) -> VaultResult<()> {
    if password.trim().is_empty() || password.chars().count() < MIN_MASTER_PASSWORD_LEN {
        return Err(VaultError::WeakPassword);
    }
    Ok(())
}

pub fn validate_vault_file(path: &Path) -> VaultResult<()> {
    read_and_validate_envelope(path).map(|_| ())
}

fn build_aad(kdf: &VaultKdfParams) -> String {
    format!(
        "{VAULT_FORMAT}:v{VAULT_VERSION}:argon2id:{}:{}:{}:{}:aes-256-gcm",
        kdf.m_cost_kib, kdf.t_cost, kdf.p_cost, kdf.salt_b64
    )
}

fn derive_key(password: &str, kdf: &VaultKdfParams) -> VaultResult<VaultKey> {
    let salt = BASE64
        .decode(&kdf.salt_b64)
        .map_err(|_| VaultError::InvalidFormat("盐值编码无效".into()))?;
    if salt.len() != 16 {
        return Err(VaultError::InvalidFormat("盐值长度必须为 16 字节".into()));
    }
    let params = Params::new(kdf.m_cost_kib, kdf.t_cost, kdf.p_cost, Some(32))
        .map_err(|e| VaultError::InvalidFormat(format!("KDF 参数无效：{e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password.as_bytes(), &salt, &mut *key)
        .map_err(|e| VaultError::InvalidFormat(format!("密钥派生失败：{e}")))?;
    Ok(key)
}

fn seal_new_key(
    entries: &EntryMap,
    password: &str,
    kdf_defaults: (u32, u32, u32),
) -> VaultResult<(VaultKey, VaultKdfParams, VaultEnvelope)> {
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let kdf = VaultKdfParams {
        algorithm: "argon2id".into(),
        m_cost_kib: kdf_defaults.0,
        t_cost: kdf_defaults.1,
        p_cost: kdf_defaults.2,
        salt_b64: BASE64.encode(salt),
    };
    let key = derive_key(password, &kdf)?;
    let envelope = seal_with_existing_key(entries, &key, &kdf)?;
    Ok((key, kdf, envelope))
}

fn seal_with_existing_key(entries: &EntryMap, key: &VaultKey, kdf: &VaultKdfParams) -> VaultResult<VaultEnvelope> {
    let plaintext = VaultPlaintext {
        entries: entries.values().cloned().collect(),
    };
    let plaintext_bytes = Zeroizing::new(serde_json::to_vec(&plaintext)?);
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let aad = build_aad(kdf);
    let cipher = Aes256Gcm::new_from_slice(&key[..]).map_err(|_| VaultError::InvalidFormat("AES 密钥长度无效".into()))?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: plaintext_bytes.as_slice(),
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| VaultError::InvalidFormat("保险库加密失败".into()))?;

    Ok(VaultEnvelope {
        format: VAULT_FORMAT.into(),
        version: VAULT_VERSION,
        kdf: kdf.clone(),
        cipher: "aes-256-gcm".into(),
        nonce_b64: BASE64.encode(nonce_bytes),
        ciphertext_b64: BASE64.encode(ciphertext),
    })
}

fn decrypt_envelope_with_key(envelope: &VaultEnvelope, password: &str) -> VaultResult<(VaultKey, EntryMap)> {
    let key = derive_key(password, &envelope.kdf)?;
    let entries = decrypt_entries(envelope, &key)?;
    Ok((key, entries))
}

fn decrypt_entries(envelope: &VaultEnvelope, key: &VaultKey) -> VaultResult<EntryMap> {
    let nonce_bytes = BASE64
        .decode(&envelope.nonce_b64)
        .map_err(|_| VaultError::InvalidFormat("Nonce 编码无效".into()))?;
    if nonce_bytes.len() != 12 {
        return Err(VaultError::InvalidFormat("Nonce 长度必须为 12 字节".into()));
    }
    let ciphertext = BASE64
        .decode(&envelope.ciphertext_b64)
        .map_err(|_| VaultError::InvalidFormat("密文编码无效".into()))?;
    let aad = build_aad(&envelope.kdf);
    let cipher = Aes256Gcm::new_from_slice(&key[..]).map_err(|_| VaultError::InvalidFormat("AES 密钥长度无效".into()))?;
    let plaintext_bytes = Zeroizing::new(
        cipher
            .decrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: ciphertext.as_slice(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| VaultError::InvalidPassword)?,
    );
    let payload: VaultPlaintext = serde_json::from_slice(&plaintext_bytes)?;
    let mut map = BTreeMap::new();
    for entry in payload.entries {
        validate_vault_entry(&entry)?;
        map.insert(entry.account_id.clone(), entry);
    }
    Ok(map)
}

fn read_and_validate_envelope(path: &Path) -> VaultResult<VaultEnvelope> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_VAULT_BYTES as u64 {
        return Err(VaultError::InvalidFormat("保险库文件超过最大允许大小".into()));
    }
    let raw = std::fs::read(path)?;
    if raw.len() > MAX_VAULT_BYTES {
        return Err(VaultError::InvalidFormat("保险库文件超过最大允许大小".into()));
    }
    let envelope: VaultEnvelope = serde_json::from_slice(&raw)?;
    validate_envelope(&envelope)?;
    Ok(envelope)
}

fn validate_envelope(envelope: &VaultEnvelope) -> VaultResult<()> {
    if envelope.format != VAULT_FORMAT {
        return Err(VaultError::InvalidFormat("不匹配的保险库格式标识".into()));
    }
    if envelope.version != VAULT_VERSION {
        return Err(VaultError::InvalidFormat(format!("不支持的保险库版本：{}", envelope.version)));
    }
    if envelope.kdf.algorithm != "argon2id" {
        return Err(VaultError::InvalidFormat("不支持的密钥派生算法".into()));
    }
    if !(MIN_ARGON2_M_COST_KIB..=262_144).contains(&envelope.kdf.m_cost_kib)
        || !(MIN_ARGON2_T_COST..=10).contains(&envelope.kdf.t_cost)
        || !(1..=4).contains(&envelope.kdf.p_cost)
    {
        return Err(VaultError::InvalidFormat("KDF 参数超出安全允许范围".into()));
    }
    if envelope.cipher != "aes-256-gcm" {
        return Err(VaultError::InvalidFormat("不支持的对称加密算法".into()));
    }
    let salt = BASE64
        .decode(&envelope.kdf.salt_b64)
        .map_err(|_| VaultError::InvalidFormat("盐值编码无效".into()))?;
    if salt.len() != 16 {
        return Err(VaultError::InvalidFormat("盐值长度必须为 16 字节".into()));
    }
    let nonce = BASE64
        .decode(&envelope.nonce_b64)
        .map_err(|_| VaultError::InvalidFormat("Nonce 编码无效".into()))?;
    if nonce.len() != 12 {
        return Err(VaultError::InvalidFormat("Nonce 长度必须为 12 字节".into()));
    }
    let ciphertext = BASE64
        .decode(&envelope.ciphertext_b64)
        .map_err(|_| VaultError::InvalidFormat("密文编码无效".into()))?;
    if ciphertext.len() < 16 {
        return Err(VaultError::InvalidFormat("密文长度无效".into()));
    }
    Ok(())
}

fn write_envelope_atomic(path: &Path, envelope: &VaultEnvelope) -> VaultResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_vec_pretty(envelope)?;
    let seq = TEMP_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let base_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("credentials.vault");
    let tmp_name = format!(".{base_name}.tmp.{}.{seq}", std::process::id());
    let tmp_path = path.with_file_name(tmp_name);

    let write_res = (|| -> VaultResult<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        file.write_all(&serialized)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    write_res
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn sample_entry(id: &str, user: &str, secret: &str) -> VaultEntry {
        VaultEntry {
            account_id: id.into(),
            label: format!("Label {user}"),
            protocol: "http".into(),
            host: "192.168.1.10:8080".into(),
            username: user.into(),
            path_scope: None,
            auth_kind: "fine_grained_pat".into(),
            secret: secret.into(),
        }
    }

    #[test]
    fn independent_vault_writers_preserve_other_accounts_and_reject_stale_edits() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join(VAULT_FILE_NAME);
        let open = || CredentialVault::new_with_params(path.clone(), 1024, 1, 1);
        let (a, b) = (open(), open());
        a.initialize("initial-password").unwrap();
        b.unlock("initial-password").unwrap();
        a.upsert_entry(sample_entry("a", "alice", "first")).unwrap();
        b.upsert_entry(sample_entry("b", "bob", "second")).unwrap();
        assert_eq!(open().unlock("initial-password").unwrap().len(), 2);
        a.upsert_entry(sample_entry("a", "alice", "edited")).unwrap();
        assert!(b.upsert_entry(sample_entry("a", "alice", "stale")).is_err());
        assert!(b.remove_entry("a").is_err());
        a.remove_entry("a").unwrap();
        b.upsert_entry(sample_entry("b", "bob", "updated")).unwrap();
        let reader = open();
        assert_eq!(
            reader.unlock("initial-password").unwrap(),
            vec![sample_entry("b", "bob", "updated")]
        );
        reader.change_password("initial-password", "replacement-password").unwrap();
        assert!(b.upsert_entry(sample_entry("c", "carol", "new")).is_err());
        assert_eq!(open().unlock("replacement-password").unwrap().len(), 1);
    }

    #[test]
    fn initializes_upserts_locks_unlocks_and_redacts_debug() {
        let temp = TempDir::new().unwrap();
        let vault = CredentialVault::new_with_params(temp.path().join(VAULT_FILE_NAME), 1024, 1, 1);

        assert!(!vault.is_initialized());
        assert!(matches!(vault.initialize("12345"), Err(VaultError::WeakPassword)));
        assert!(matches!(vault.initialize("      "), Err(VaultError::WeakPassword)));

        let status = vault.initialize("master-pass-1").unwrap();
        assert!(status.initialized);
        assert!(status.unlocked);
        assert_eq!(status.entry_count, Some(0));

        let e1 = sample_entry("acc-1", "alice", "secret-alpha");
        assert!(!format!("{e1:?}").contains("secret-alpha"));
        assert!(format!("{e1:?}").contains("<redacted>"));
        vault.upsert_entry(e1).unwrap();
        vault.upsert_entry(sample_entry("acc-2", "bob", "secret-beta")).unwrap();
        assert_eq!(vault.list_entries().unwrap().len(), 2);

        let locked_ids = vault.lock();
        assert_eq!(locked_ids.len(), 2);
        assert!(vault.is_locked());
        assert!(vault.get_entry("acc-1").is_none());
        assert!(matches!(
            vault.upsert_entry(sample_entry("acc-3", "carol", "x")),
            Err(VaultError::Locked)
        ));
        assert!(matches!(vault.unlock("wrong-pass"), Err(VaultError::InvalidPassword)));
        assert!(vault.is_locked());

        let unlocked = vault.unlock("master-pass-1").unwrap();
        assert_eq!(unlocked.len(), 2);
        assert_eq!(vault.get_entry("acc-1").unwrap().secret, "secret-alpha");
        assert_eq!(vault.get_entry("acc-2").unwrap().secret, "secret-beta");
    }

    #[test]
    fn rejects_tampered_aad_or_ciphertext() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join(VAULT_FILE_NAME);
        let vault = CredentialVault::new_with_params(path.clone(), 1024, 1, 1);
        vault.initialize("strong-pw").unwrap();
        vault.upsert_entry(sample_entry("acc-1", "alice", "pat-1")).unwrap();
        vault.lock();

        let mut env: VaultEnvelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        env.kdf.t_cost = 2; // Tampering with KDF header violates AES-GCM AAD.
        std::fs::write(&path, serde_json::to_vec_pretty(&env).unwrap()).unwrap();
        assert!(matches!(vault.unlock("strong-pw"), Err(VaultError::InvalidPassword)));

        // Restore t_cost and tamper ciphertext.
        env.kdf.t_cost = 1;
        let mut ct = BASE64.decode(&env.ciphertext_b64).unwrap();
        ct[0] ^= 0xff;
        env.ciphertext_b64 = BASE64.encode(ct);
        std::fs::write(&path, serde_json::to_vec_pretty(&env).unwrap()).unwrap();
        assert!(matches!(vault.unlock("strong-pw"), Err(VaultError::InvalidPassword)));
    }

    #[test]
    fn changes_password_rotates_salt_and_nonce_and_rejects_old_password() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join(VAULT_FILE_NAME);
        let vault = CredentialVault::new_with_params(path.clone(), 1024, 1, 1);
        vault.initialize("old-pass-1").unwrap();
        vault.upsert_entry(sample_entry("acc-1", "alice", "secret-1")).unwrap();
        let before: VaultEnvelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        vault.lock();

        assert!(matches!(
            vault.change_password("bad-old", "new-pass-2"),
            Err(VaultError::InvalidPassword)
        ));
        let st = vault.change_password("old-pass-1", "new-pass-2").unwrap();
        assert!(st.unlocked);
        assert_eq!(st.entry_count, Some(1));

        let after: VaultEnvelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_ne!(before.kdf.salt_b64, after.kdf.salt_b64);
        assert_ne!(before.nonce_b64, after.nonce_b64);

        vault.lock();
        assert!(matches!(vault.unlock("old-pass-1"), Err(VaultError::InvalidPassword)));
        let entries = vault.unlock("new-pass-2").unwrap();
        assert_eq!(entries[0].secret, "secret-1");
    }

    #[test]
    fn exports_and_imports_across_devices_locked_unlocked_and_merged() {
        let src_dir = TempDir::new().unwrap();
        let src_vault = CredentialVault::new_with_params(src_dir.path().join(VAULT_FILE_NAME), 1024, 1, 1);
        src_vault.initialize("export-pass").unwrap();
        src_vault.upsert_entry(sample_entry("acc-a", "alice", "tok-a")).unwrap();
        src_vault.upsert_entry(sample_entry("acc-b", "bob", "tok-b")).unwrap();

        let export_file = src_dir.path().join("backup.lgvault");
        src_vault.export_to_path(&export_file).unwrap();

        // Locked import onto fresh device without password keeps vault locked until unlocked.
        let dst1_dir = TempDir::new().unwrap();
        let dst1_vault = CredentialVault::new_with_params(dst1_dir.path().join(VAULT_FILE_NAME), 1024, 1, 1);
        let outcome1 = dst1_vault.import_from_path(&export_file, None, None).unwrap();
        assert!(outcome1.locked);
        assert_eq!(outcome1.imported_count, None);
        assert!(dst1_vault.is_initialized());
        assert!(dst1_vault.is_locked());

        assert!(matches!(dst1_vault.unlock("wrong"), Err(VaultError::InvalidPassword)));
        let recovered = dst1_vault.unlock("export-pass").unwrap();
        assert_eq!(recovered.len(), 2);
        assert_eq!(dst1_vault.get_entry("acc-a").unwrap().secret, "tok-a");

        // Unlocked import onto fresh device with password decrypts immediately.
        let dst2_dir = TempDir::new().unwrap();
        let dst2_vault = CredentialVault::new_with_params(dst2_dir.path().join(VAULT_FILE_NAME), 1024, 1, 1);
        let outcome2 = dst2_vault.import_from_path(&export_file, Some("export-pass"), None).unwrap();
        assert!(!outcome2.locked);
        assert_eq!(outcome2.imported_count, Some(2));
        assert_eq!(outcome2.entries.len(), 2);

        // Merge import into an initialized locked vault using a different local password.
        let dst3_dir = TempDir::new().unwrap();
        let dst3_vault = CredentialVault::new_with_params(dst3_dir.path().join(VAULT_FILE_NAME), 1024, 1, 1);
        dst3_vault.initialize("local-pass").unwrap();
        dst3_vault.upsert_entry(sample_entry("acc-local", "carol", "tok-local")).unwrap();
        dst3_vault.lock();

        let merged = dst3_vault
            .import_from_path(&export_file, Some("export-pass"), Some("local-pass"))
            .unwrap();
        assert!(!merged.locked);
        assert_eq!(merged.imported_count, Some(2));
        assert_eq!(merged.entries.len(), 3);

        dst3_vault.lock();
        let reloaded = dst3_vault.unlock("local-pass").unwrap();
        assert_eq!(reloaded.len(), 3);

        // Reset removes vault file and memory state.
        let cleared = dst3_vault.reset().unwrap();
        assert_eq!(cleared.len(), 3);
        assert!(!dst3_vault.is_initialized());
        assert!(dst3_vault.is_locked());
    }

    #[test]
    fn default_production_argon2id_params_roundtrip() {
        let temp = TempDir::new().unwrap();
        let vault = CredentialVault::new(temp.path().join(VAULT_FILE_NAME));
        vault.initialize("prod-master-pass").unwrap();
        vault.upsert_entry(sample_entry("acc-prod", "dev", "prod-secret")).unwrap();
        vault.lock();
        let entries = vault.unlock("prod-master-pass").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].secret, "prod-secret");
    }

    #[test]
    fn validates_vault_file_and_rejects_empty_export() {
        let temp = TempDir::new().unwrap();
        let vault = CredentialVault::new_with_params(temp.path().join(VAULT_FILE_NAME), 1024, 1, 1);
        vault.initialize("valid-pass").unwrap();

        let empty_export = temp.path().join("empty.lgvault");
        assert!(matches!(vault.export_to_path(&empty_export), Err(VaultError::InvalidFormat(_))));

        vault.upsert_entry(sample_entry("acc-1", "alice", "tok-1")).unwrap();
        let good_export = temp.path().join("good.lgvault");
        vault.export_to_path(&good_export).unwrap();
        assert!(validate_vault_file(&good_export).is_ok());

        let bad_file = temp.path().join("bad.lgvault");
        std::fs::write(
            &bad_file,
            br#"{"format":"other","version":1,"kdf":{"algorithm":"argon2id","mCostKib":1024,"tCost":1,"pCost":1,"saltB64":"AAAAAAAAAAAAAAAAAAAAAA=="},"cipher":"aes-256-gcm","nonceB64":"AAAAAAAAAAAAAAAA","ciphertextB64":"AAAAAAAAAAAAAAAAAAAAAA=="}"#,
        )
        .unwrap();
        assert!(matches!(validate_vault_file(&bad_file), Err(VaultError::InvalidFormat(_))));

        let not_json = temp.path().join("corrupt.lgvault");
        std::fs::write(&not_json, b"plain text").unwrap();
        assert!(matches!(validate_vault_file(&not_json), Err(VaultError::Json(_))));
    }

    #[test]
    fn rejects_invalid_entries_separates_import_errors_upgrades_kdf_and_syncs_status() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join(VAULT_FILE_NAME);
        let vault = CredentialVault::new_with_params(path.clone(), 1024, 1, 1);
        vault.initialize("local-pw").unwrap();

        let mut bad_nl = sample_entry("acc-bad", "alice", "tok\ninjected=1");
        assert!(matches!(vault.upsert_entry(bad_nl.clone()), Err(VaultError::InvalidFormat(_))));
        bad_nl.secret = "ok".into();
        bad_nl.account_id = "   ".into();
        assert!(matches!(vault.upsert_entry(bad_nl), Err(VaultError::InvalidFormat(_))));

        let valid = sample_entry("acc-1", "alice", "tok-1");
        assert!(vault.upsert_entries(vec![valid.clone()]).unwrap());
        let env_before: VaultEnvelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(!vault.upsert_entries(vec![valid]).unwrap());
        let env_after: VaultEnvelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(env_before.nonce_b64, env_after.nonce_b64);

        // Export from another vault and test distinct import vs local password errors.
        let src_dir = TempDir::new().unwrap();
        let src_vault = CredentialVault::new_with_params(src_dir.path().join(VAULT_FILE_NAME), 1024, 1, 1);
        src_vault.initialize("import-pw").unwrap();
        src_vault.upsert_entry(sample_entry("acc-2", "bob", "tok-2")).unwrap();
        let export_file = src_dir.path().join("backup.lgvault");
        src_vault.export_to_path(&export_file).unwrap();

        vault.lock();
        assert!(matches!(
            vault.import_from_path(&export_file, Some("wrong-imp"), Some("local-pw")),
            Err(VaultError::InvalidImportPassword)
        ));
        assert!(matches!(
            vault.import_from_path(&export_file, Some("import-pw"), Some("wrong-local")),
            Err(VaultError::InvalidLocalPassword)
        ));

        // Unlocking with higher default KDF params upgrades the stored envelope.
        let upgraded_vault = CredentialVault::new_with_params(path.clone(), 2048, 2, 1);
        let unlocked = upgraded_vault.unlock("local-pw").unwrap();
        assert_eq!(unlocked.len(), 1);
        let env_upgraded: VaultEnvelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(env_upgraded.kdf.m_cost_kib, 2048);
        assert_eq!(env_upgraded.kdf.t_cost, 2);

        // External file deletion causes status() and list_entries() to reconcile to locked/uninitialized.
        std::fs::remove_file(&path).unwrap();
        let st = upgraded_vault.status();
        assert!(!st.initialized);
        assert!(!st.unlocked);
        assert_eq!(st.entry_count, None);
        assert!(upgraded_vault.is_locked());
        assert!(upgraded_vault.list_entries().is_none());
    }
}
