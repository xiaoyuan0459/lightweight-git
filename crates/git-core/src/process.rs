use crate::error::{redact_secrets, GitError, GitResult};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const UNTRUSTED_CONFIG_ARGS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.sshCommand=false",
    "-c",
    "core.hooksPath=",
    "-c",
    "diff.external=",
    "-c",
    "core.pager=cat",
    "-c",
    "credential.helper=",
];

#[derive(Default)]
struct CancelInner {
    cancelled: AtomicBool,
    hooks: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}

#[derive(Clone, Default)]
pub struct CancelToken {
    inner: Arc<CancelInner>,
}

impl std::fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancelToken").field("cancelled", &self.is_cancelled()).finish()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }
    pub fn cancel(&self) {
        self.inner.cancelled.store(true, Ordering::SeqCst);
        let hooks = std::mem::take(&mut *self.inner.hooks.lock().unwrap_or_else(|e| e.into_inner()));
        for h in hooks {
            h();
        }
    }
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) {
        let mut guard = self.inner.hooks.lock().unwrap_or_else(|e| e.into_inner());
        if self.inner.cancelled.load(Ordering::SeqCst) {
            drop(guard);
            hook();
        } else {
            guard.push(Box::new(hook));
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct GitEnvConfig {
    pub extra_env: Vec<(String, String)>,
    pub remove_env: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GitOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: Option<i32>,
}

impl GitOutput {
    pub fn stdout_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
    pub fn stderr_lossy(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

const CREDENTIAL_HELPER: &str = r#"!f() { proto=""; host=""; path=""; while IFS= read -r line; do case "$line" in protocol=*) proto="${line#protocol=}";; host=*) host="${line#host=}";; path=*) path="${line#path=}";; "") break;; esac; done; host="$(printf '%s' "$host" | tr 'A-Z' 'a-z')"; case "$proto:$host" in http:*:80) host="${host%:80}";; https:*:443) host="${host%:443}";; ssh:*:22) host="${host%:22}";; esac; path="${path#/}"; path="${path%.git}"; want="${LIGHTWEIGHT_GIT_CRED_PATH#/}"; want="${want%.git}"; if [ "$host" = "$LIGHTWEIGHT_GIT_CRED_HOST" ] && { [ -z "$LIGHTWEIGHT_GIT_CRED_PROTOCOL" ] || [ "$proto" = "$LIGHTWEIGHT_GIT_CRED_PROTOCOL" ]; } && { [ -z "$want" ] || [ "$path" = "$want" ]; }; then printf 'username=%s\npassword=%s\n' "$LIGHTWEIGHT_GIT_CRED_USERNAME" "$LIGHTWEIGHT_GIT_CRED_PASSWORD"; fi; }; f"#;

pub fn validate_credential_field(val: &str, label: &str) -> GitResult<()> {
    if val.contains('\n') || val.contains('\r') || val.contains('\0') {
        return Err(GitError::Validation {
            message: format!("{label} 不能包含换行符或空字符"),
        });
    }
    Ok(())
}

pub fn normalize_cred_path(raw: Option<&str>) -> Option<String> {
    raw.map(|s| s.trim().trim_matches('/'))
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

/// Normalizes a URL authority (`[user@]host[:port]`), preserving non-default ports.
pub fn normalize_authority_host(protocol: &str, authority: &str) -> Option<String> {
    let host_port = authority.rsplit('@').next().unwrap_or(authority).trim();
    if host_port.is_empty() || host_port.chars().any(char::is_whitespace) || host_port.contains('/') {
        return None;
    }
    let (raw_host, port_opt) = if host_port.starts_with('[') {
        let close = host_port.find(']')?;
        let inner = &host_port[1..close];
        if inner.is_empty() || inner.contains('[') {
            return None;
        }
        let bracketed = &host_port[..=close];
        let rest = &host_port[close + 1..];
        let port = if rest.is_empty() {
            None
        } else {
            let p_str = rest.strip_prefix(':')?;
            if p_str.is_empty() {
                None
            } else if p_str.bytes().all(|b| b.is_ascii_digit()) {
                let p = p_str.parse::<u16>().ok()?;
                if p == 0 {
                    return None;
                }
                Some(p)
            } else {
                return None;
            }
        };
        (bracketed, port)
    } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
        if h.contains(':') {
            (host_port, None)
        } else if p_str.is_empty() {
            (h, None)
        } else if p_str.bytes().all(|b| b.is_ascii_digit()) {
            let p = p_str.parse::<u16>().ok()?;
            if p == 0 {
                return None;
            }
            (h, Some(p))
        } else {
            return None;
        }
    } else {
        (host_port, None)
    };

    let clean_host = raw_host.trim().trim_end_matches('.').to_ascii_lowercase();
    if clean_host.is_empty() {
        return None;
    }
    let default_port = match protocol.trim().to_ascii_lowercase().as_str() {
        "http" => Some(80),
        "https" => Some(443),
        "ssh" => Some(22),
        _ => None,
    };
    match port_opt {
        Some(p) if Some(p) != default_port => Some(format!("{clean_host}:{p}")),
        _ => Some(clean_host),
    }
}

#[derive(Clone)]
pub struct StoredCredential {
    pub protocol: String,
    pub host: String,
    pub path: Option<String>,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for StoredCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredCredential")
            .field("protocol", &self.protocol)
            .field("host", &self.host)
            .field("path", &self.path)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

struct CredentialRequest<'a> {
    action: &'a str,
    protocol: &'a str,
    host: &'a str,
    path: Option<&'a str>,
    username: Option<&'a str>,
    password: Option<&'a str>,
}

#[derive(Default, Debug)]
struct CredentialStore {
    by_repo: HashMap<String, StoredCredential>,
    by_account: HashMap<String, StoredCredential>,
    fallback: Option<StoredCredential>,
}

#[derive(Clone, Debug)]
pub struct GitRunner {
    git_bin: String,
    env_config: GitEnvConfig,
    credentials: Arc<Mutex<CredentialStore>>,
}

impl Default for GitRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl GitRunner {
    pub fn new() -> Self {
        Self {
            git_bin: "git".into(),
            env_config: GitEnvConfig::default(),
            credentials: Arc::new(Mutex::new(CredentialStore::default())),
        }
    }
    pub fn with_env(env_config: GitEnvConfig) -> Self {
        Self {
            git_bin: "git".into(),
            env_config,
            credentials: Arc::new(Mutex::new(CredentialStore::default())),
        }
    }

    pub fn set_credential(&self, credential: StoredCredential) {
        self.credentials.lock().unwrap_or_else(|e| e.into_inner()).fallback = Some(credential);
    }

    pub fn set_repo_credential(&self, repo_root: &Path, credential: StoredCredential) {
        let key = normalize_path_key(repo_root);
        self.credentials
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_repo
            .insert(key, credential);
    }

    pub fn clear_repo_credential(&self, repo_root: &Path) {
        let key = normalize_path_key(repo_root);
        self.credentials.lock().unwrap_or_else(|e| e.into_inner()).by_repo.remove(&key);
    }

    pub fn repo_credential(&self, repo_root: &Path) -> Option<StoredCredential> {
        let key = normalize_path_key(repo_root);
        self.credentials
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_repo
            .get(&key)
            .cloned()
    }

    pub fn set_account_credential(&self, account_id: &str, credential: StoredCredential) {
        self.credentials
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_account
            .insert(account_id.to_string(), credential);
    }

    pub fn account_credential(&self, account_id: &str) -> Option<StoredCredential> {
        self.credentials
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_account
            .get(account_id)
            .cloned()
    }

    pub fn has_account_credential(&self, account_id: &str) -> bool {
        self.credentials
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_account
            .contains_key(account_id)
    }

    pub fn clear_account_credential(&self, account_id: &str) {
        let mut guard = self.credentials.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(removed) = guard.by_account.remove(account_id) {
            let matches = |c: &StoredCredential| {
                c.protocol.eq_ignore_ascii_case(&removed.protocol)
                    && c.host.eq_ignore_ascii_case(&removed.host)
                    && c.username == removed.username
                    && (removed.path.is_none() || c.path == removed.path)
            };
            guard.by_repo.retain(|_, c| !matches(c));
            if guard.fallback.as_ref().is_some_and(matches) {
                guard.fallback = None;
            }
        }
    }

    pub fn clear_credentials_matching(&self, protocol: &str, host: &str, username: &str, path: Option<&str>) {
        let mut guard = self.credentials.lock().unwrap_or_else(|e| e.into_inner());
        let matches = |c: &StoredCredential| {
            c.protocol.eq_ignore_ascii_case(protocol)
                && c.host.eq_ignore_ascii_case(host)
                && c.username == username
                && (path.is_none() || c.path.as_deref() == path)
        };
        guard.by_repo.retain(|_, c| !matches(c));
        if guard.fallback.as_ref().is_some_and(matches) {
            guard.fallback = None;
        }
    }

    pub fn clear_credential(&self) {
        let mut guard = self.credentials.lock().unwrap_or_else(|e| e.into_inner());
        guard.by_repo.clear();
        guard.by_account.clear();
        guard.fallback = None;
    }

    pub fn stored_credential(&self) -> Option<StoredCredential> {
        self.credentials.lock().unwrap_or_else(|e| e.into_inner()).fallback.clone()
    }

    fn resolve_credential(&self, cwd: Option<&Path>) -> Option<StoredCredential> {
        let guard = self.credentials.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dir) = cwd {
            let key = normalize_path_key(dir);
            // A clone has no worktree yet. Its temporary login must not leak into existing repos.
            return guard.by_repo.get(&key).cloned();
        }
        guard.fallback.clone()
    }

    fn run_credential_action(&self, cwd: Option<&Path>, req: CredentialRequest<'_>) -> GitResult<GitOutput> {
        let CredentialRequest {
            action,
            protocol,
            host,
            path,
            username,
            password,
        } = req;
        validate_credential_field(protocol, "协议")?;
        validate_credential_field(host, "主机")?;
        let norm_path = normalize_cred_path(path);
        if let Some(ref p) = norm_path {
            validate_credential_field(p, "仓库路径")?;
        }
        if let Some(u) = username {
            validate_credential_field(u, "用户名")?;
        }
        if let Some(pw) = password {
            validate_credential_field(pw, "密码或访问令牌")?;
        }

        let mut cmd = Command::new(&self.git_bin);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        for name in &self.env_config.remove_env {
            cmd.env_remove(name);
        }
        for (key, value) in &self.env_config.extra_env {
            cmd.env(key, value);
        }
        if norm_path.is_some() {
            cmd.arg("-c").arg(format!("credential.{protocol}://{host}.useHttpPath=true"));
        }
        cmd.args(["credential", action])
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_ASKPASS", "")
            .env("LC_ALL", "C.UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::GitNotFound
            } else {
                GitError::Io(e)
            }
        })?;
        if let Some(mut stdin) = child.stdin.take() {
            let mut payload = format!("protocol={protocol}\nhost={host}\n");
            if let Some(ref p) = norm_path {
                payload.push_str(&format!("path={p}\n"));
            }
            if let Some(u) = username.filter(|s| !s.is_empty()) {
                payload.push_str(&format!("username={u}\n"));
            }
            if let Some(pw) = password {
                payload.push_str(&format!("password={pw}\n"));
            }
            payload.push('\n');
            let _ = stdin.write_all(payload.as_bytes());
        }
        let out = child.wait_with_output()?;
        let output = GitOutput {
            stdout: out.stdout,
            stderr: out.stderr,
            exit_code: out.status.code(),
        };
        if !out.status.success() {
            let msg = redact_secrets(output.stderr_lossy().trim());
            return Err(GitError::CommandFailed {
                command: format!("credential {action}"),
                exit_code: output.exit_code,
                message: if msg.is_empty() {
                    redact_secrets(output.stdout_lossy().trim())
                } else {
                    msg
                },
            });
        }
        Ok(output)
    }

    /// Hands the credential to the user's configured Git credential helper (`approve` action).
    pub fn remember_credential(&self, cwd: Option<&Path>, credential: &StoredCredential) -> GitResult<()> {
        self.run_credential_action(
            cwd,
            CredentialRequest {
                action: "approve",
                protocol: &credential.protocol,
                host: &credential.host,
                path: credential.path.as_deref(),
                username: Some(&credential.username),
                password: Some(&credential.password),
            },
        )?;
        Ok(())
    }

    /// Queries the user's configured Git credential helper non-interactively (`fill` action).
    pub fn fill_credential(
        &self,
        cwd: Option<&Path>,
        protocol: &str,
        host: &str,
        path: Option<&str>,
        username: Option<&str>,
    ) -> GitResult<Option<StoredCredential>> {
        let req = CredentialRequest {
            action: "fill",
            protocol,
            host,
            path,
            username,
            password: None,
        };
        let out = match self.run_credential_action(cwd, req) {
            Ok(o) => o,
            Err(GitError::CommandFailed { .. }) => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut parsed_proto = protocol.to_string();
        let mut parsed_host = host.to_string();
        let mut parsed_path = normalize_cred_path(path);
        let mut parsed_user = String::new();
        let mut parsed_pass = String::new();
        for line in out.stdout_lossy().lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k {
                    "protocol" if !v.is_empty() => parsed_proto = v.to_string(),
                    "host" if !v.is_empty() => parsed_host = v.to_string(),
                    "path" => parsed_path = normalize_cred_path(Some(v)),
                    "username" => parsed_user = v.to_string(),
                    "password" => parsed_pass = v.to_string(),
                    _ => {}
                }
            }
        }
        if parsed_user.is_empty() || parsed_pass.is_empty() {
            return Ok(None);
        }
        if let Some(expected_user) = username.map(str::trim).filter(|u| !u.is_empty()) {
            if parsed_user != expected_user {
                return Ok(None);
            }
        }
        Ok(Some(StoredCredential {
            protocol: parsed_proto,
            host: parsed_host,
            path: parsed_path,
            username: parsed_user,
            password: parsed_pass,
        }))
    }

    /// Removes matching credentials from the user's configured Git credential helper (`reject` action).
    pub fn reject_credential(
        &self,
        cwd: Option<&Path>,
        protocol: &str,
        host: &str,
        path: Option<&str>,
        username: Option<&str>,
    ) -> GitResult<()> {
        self.run_credential_action(
            cwd,
            CredentialRequest {
                action: "reject",
                protocol,
                host,
                path,
                username,
                password: None,
            },
        )?;
        Ok(())
    }

    pub(crate) fn has_git_dir_override(&self) -> bool {
        self.env_config
            .extra_env
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("GIT_DIR") || k.eq_ignore_ascii_case("GIT_WORK_TREE"))
    }

    pub fn build_command(&self, cwd: Option<&Path>, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.git_bin);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        for key in [
            "GIT_INDEX_FILE",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_PREFIX",
            "GIT_GLOB_PATHSPECS",
            "GIT_NOGLOB_PATHSPECS",
            "GIT_ICASE_PATHSPECS",
            "GIT_LITERAL_PATHSPECS",
        ] {
            cmd.env_remove(key);
        }
        // A path after -- can still contain Git wildcards or pathspec magic.
        if args.contains(&"--") {
            cmd.env("GIT_LITERAL_PATHSPECS", "1");
        }
        let has_untrusted_helper_reset = args.contains(&"credential.helper=");
        if is_network_git_command(args) && !has_untrusted_helper_reset {
            if let Some(cred) = self.resolve_credential(cwd) {
                // Reset configured helpers for this invocation so only the active scoped credential
                // is supplied for matching network operations.
                cmd.arg("-c").arg("credential.helper=");
                if let Some(ref cred_path) = cred.path {
                    if !cred_path.is_empty() {
                        cmd.arg("-c")
                            .arg(format!("credential.{}://{}.useHttpPath=true", cred.protocol, cred.host))
                            .env("LIGHTWEIGHT_GIT_CRED_PATH", cred_path);
                    }
                }
                cmd.arg("-c")
                    .arg(format!("credential.helper={CREDENTIAL_HELPER}"))
                    .env("LIGHTWEIGHT_GIT_CRED_PROTOCOL", &cred.protocol)
                    .env("LIGHTWEIGHT_GIT_CRED_HOST", &cred.host)
                    .env("LIGHTWEIGHT_GIT_CRED_USERNAME", &cred.username)
                    .env("LIGHTWEIGHT_GIT_CRED_PASSWORD", &cred.password);
            }
        }
        cmd.args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_EDITOR", "true")
            .env("LC_ALL", "C.UTF-8");
        for k in &self.env_config.remove_env {
            cmd.env_remove(k);
        }
        for (k, v) in &self.env_config.extra_env {
            cmd.env(k, v);
        }
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }

    pub fn run_read(&self, cwd: &Path, args: &[&str], untrusted: bool, cancel: Option<&CancelToken>) -> GitResult<GitOutput> {
        self.run_read_with_stdin(cwd, args, None, untrusted, cancel)
    }
    pub fn run_read_with_stdin(
        &self,
        cwd: &Path,
        args: &[&str],
        stdin: Option<&[u8]>,
        untrusted: bool,
        cancel: Option<&CancelToken>,
    ) -> GitResult<GitOutput> {
        Ok(self.exec_read(cwd, args, stdin, None, untrusted, cancel)?.0)
    }
    pub fn run_read_capped(
        &self,
        cwd: &Path,
        args: &[&str],
        max_bytes: usize,
        untrusted: bool,
        cancel: Option<&CancelToken>,
    ) -> GitResult<(GitOutput, bool)> {
        self.exec_read(cwd, args, None, Some(max_bytes), untrusted, cancel)
    }

    fn exec_read(
        &self,
        cwd: &Path,
        args: &[&str],
        stdin: Option<&[u8]>,
        cap: Option<usize>,
        untrusted: bool,
        cancel: Option<&CancelToken>,
    ) -> GitResult<(GitOutput, bool)> {
        let mut full = vec!["--no-optional-locks", "-c", "core.quotepath=false"];
        if untrusted {
            full.extend_from_slice(UNTRUSTED_CONFIG_ARGS);
        }
        full.extend_from_slice(args);
        self.exec(Some(cwd), &full, &[], None, stdin, cap, cancel)
    }

    pub fn write(&self, cwd: &Path, args: &[&str]) -> GitResult<GitOutput> {
        self.run_write(Some(cwd), args, None, None, None)
    }
    pub fn run_write(
        &self,
        cwd: Option<&Path>,
        args: &[&str],
        idx: Option<&Path>,
        stdin: Option<&[u8]>,
        cancel: Option<&CancelToken>,
    ) -> GitResult<GitOutput> {
        self.run_write_with_env(cwd, args, &[], idx, stdin, cancel)
    }
    pub fn run_write_with_env(
        &self,
        cwd: Option<&Path>,
        args: &[&str],
        env: &[(&str, &str)],
        idx: Option<&Path>,
        stdin: Option<&[u8]>,
        cancel: Option<&CancelToken>,
    ) -> GitResult<GitOutput> {
        let mut full = vec!["-c", "core.quotepath=false"];
        full.extend_from_slice(args);
        Ok(self.exec(cwd, &full, env, idx, stdin, None, cancel)?.0)
    }

    #[expect(clippy::too_many_arguments, reason = "internal unified subprocess executor")]
    fn exec(
        &self,
        cwd: Option<&Path>,
        args: &[&str],
        env: &[(&str, &str)],
        idx: Option<&Path>,
        stdin_bytes: Option<&[u8]>,
        max_bytes: Option<usize>,
        cancel: Option<&CancelToken>,
    ) -> GitResult<(GitOutput, bool)> {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(GitError::Cancelled);
        }
        let mut cmd = self.build_command(cwd, args);
        for (k, v) in env {
            cmd.env(k, v);
        }
        if let Some(p) = idx {
            cmd.env("GIT_INDEX_FILE", p);
        }
        cmd.stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(if stdin_bytes.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::GitNotFound
            } else {
                GitError::Io(e)
            }
        })?;

        let (mut stdout_pipe, mut stderr_pipe) = (child.stdout.take(), child.stderr.take());
        let trunc = Arc::new(AtomicBool::new(false));
        let trunc_c = Arc::clone(&trunc);
        let out_h = thread::spawn(move || -> std::io::Result<Vec<u8>> {
            let mut buf = Vec::new();
            if let Some(ref mut pipe) = stdout_pipe {
                if let Some(lim) = max_bytes {
                    let mut chunk = [0u8; 8192];
                    loop {
                        let n = pipe.read(&mut chunk)?;
                        if n == 0 {
                            break;
                        }
                        if buf.len() + n > lim {
                            trunc_c.store(true, Ordering::SeqCst);
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                } else {
                    pipe.read_to_end(&mut buf)?;
                }
            }
            Ok(buf)
        });
        let err_h = thread::spawn(move || -> std::io::Result<Vec<u8>> {
            let mut buf = Vec::new();
            if let Some(ref mut pipe) = stderr_pipe {
                pipe.read_to_end(&mut buf)?;
            }
            Ok(buf)
        });

        if let Some(bytes) = stdin_bytes {
            if let Some(mut stdin) = child.stdin.take() {
                if let Err(err) = stdin.write_all(bytes) {
                    if err.kind() != std::io::ErrorKind::BrokenPipe {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = out_h.join();
                        let _ = err_h.join();
                        return Err(GitError::Io(err));
                    }
                }
            }
        }

        let status = if cancel.is_none() && max_bytes.is_none() {
            child.wait()?
        } else {
            let mut ms = 1u64;
            loop {
                if cancel.is_some_and(CancelToken::is_cancelled) {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_h.join();
                    let _ = err_h.join();
                    return Err(GitError::Cancelled);
                }
                if trunc.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    break child.wait()?;
                }
                if let Some(st) = child.try_wait()? {
                    break st;
                }
                thread::sleep(Duration::from_millis(ms));
                ms = (ms * 2).min(8);
            }
        };

        let stdout = out_h.join().map_err(|_| std::io::Error::other("stdout reader panicked"))??;
        let stderr = err_h.join().map_err(|_| std::io::Error::other("stderr reader panicked"))??;
        let was_trunc = trunc.load(Ordering::SeqCst);
        let output = GitOutput {
            stdout,
            stderr,
            exit_code: status.code(),
        };
        if !was_trunc && !status.success() {
            let msg = redact_secrets(output.stderr_lossy().trim());
            if let Some(auth) = detect_auth_failure(&msg) {
                return Err(auth.into_git_error());
            }
            if msg.contains("index.lock") || (msg.contains("Unable to create") && msg.contains(".lock")) {
                return Err(GitError::LockConflict { message: msg });
            }
            return Err(GitError::CommandFailed {
                command: args
                    .iter()
                    .copied()
                    .find(|a| !a.starts_with('-') && !a.contains('='))
                    .unwrap_or("git")
                    .into(),
                exit_code: output.exit_code,
                message: if msg.is_empty() {
                    redact_secrets(output.stdout_lossy().trim())
                } else {
                    msg
                },
            });
        }
        Ok((output, was_trunc))
    }
}

pub fn is_network_git_command(args: &[&str]) -> bool {
    let mut i = 0;
    while i < args.len() {
        let arg = args[i];
        if arg == "--" {
            i += 1;
            break;
        }
        if matches!(arg, "-c" | "-C" | "--git-dir" | "--work-tree" | "--namespace") {
            i += 2;
            continue;
        }
        if arg.starts_with('-') {
            i += 1;
            continue;
        }
        break;
    }
    let Some(&sub) = args.get(i) else {
        return false;
    };
    match sub {
        "fetch" | "push" | "pull" | "clone" | "ls-remote" => true,
        "lfs" => matches!(args.get(i + 1).copied(), Some("pull" | "fetch" | "push")),
        "remote" => matches!(args.get(i + 1).copied(), Some("update")),
        "submodule" => matches!(args.get(i + 1).copied(), Some("update" | "sync" | "add")),
        _ => false,
    }
}

struct AuthFailure {
    host: String,
    protocol: String,
    method: &'static str,
    repo_path: Option<String>,
    message: String,
}

impl AuthFailure {
    fn into_git_error(self) -> GitError {
        GitError::AuthRequired {
            host: self.host,
            protocol: self.protocol,
            method: self.method.into(),
            repo_path: self.repo_path,
            message: self.message,
        }
    }
}

/// Recognizes credential challenges from Git stderr so the UI can show a login dialog.
fn detect_auth_failure(stderr: &str) -> Option<AuthFailure> {
    let lower = stderr.to_lowercase();
    let ssh_failure = lower.contains("permission denied (publickey")
        || lower.contains("permission denied (password")
        || lower.contains("no supported authentication methods")
        || lower.contains("host key verification failed")
        || (lower.contains("could not read from remote repository") && lower.contains("access rights"));
    let http_failure = lower.contains("could not read username")
        || lower.contains("could not read password")
        || lower.contains("terminal prompts disabled")
        || lower.contains("authentication failed")
        || lower.contains("invalid username or password")
        || lower.contains("http basic: access denied")
        || lower.contains("returned error: 401")
        || lower.contains("support for password authentication was removed");
    if !ssh_failure && !http_failure {
        return None;
    }
    let (detected_protocol, host, repo_path) = extract_remote_target(stderr);
    let method = if ssh_failure { "ssh" } else { "https" };
    let protocol = if method == "ssh" { "ssh".to_string() } else { detected_protocol };
    let message = if method == "ssh" {
        format!("SSH 认证失败（{host}）：请检查 SSH 密钥、ssh-agent 或主机指纹配置后重试。")
    } else {
        format!("需要登录远程仓库 {host}：请输入用户名与密码或访问令牌（Personal Access Token）。")
    };
    Some(AuthFailure {
        host,
        protocol,
        method,
        repo_path,
        message,
    })
}

fn extract_remote_target(text: &str) -> (String, String, Option<String>) {
    let lower = text.to_ascii_lowercase();
    for scheme in ["https://", "http://", "ssh://"] {
        if let Some(idx) = lower.find(scheme) {
            let rest = &text[idx + scheme.len()..];
            let full_token = rest
                .split(|c: char| matches!(c, '\'' | '"' | ')' | '>') || c.is_whitespace())
                .next()
                .unwrap_or("");
            let (authority, raw_path) = full_token.split_once('/').map_or((full_token, None), |(a, p)| {
                (a, normalize_cred_path(Some(p.trim_end_matches([']', ':']))))
            });
            let clean_auth_colon = authority.trim_end_matches(':');
            let clean_auth = if !clean_auth_colon.starts_with('[')
                || clean_auth_colon
                    .find(']')
                    .is_some_and(|c| c + 1 < clean_auth_colon.len() && clean_auth_colon.ends_with(']'))
            {
                clean_auth_colon.trim_end_matches(']')
            } else {
                clean_auth_colon
            }
            .trim_end_matches(':');
            let proto = scheme.trim_end_matches("://");
            if let Some(host) = normalize_authority_host(proto, clean_auth) {
                return (proto.to_string(), host, raw_path);
            }
        }
    }
    // scp-like SSH remote (git@github.com:owner/repo.git)
    if let Some(idx) = text.find('@') {
        let rest = &text[idx + 1..];
        let host = rest
            .split(|c: char| matches!(c, ':' | '/' | '\'' | '"') || c.is_whitespace())
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if host.contains('.') && !host.contains('@') {
            let mut repo_path = None;
            let after_host = &rest[host.len()..];
            if let Some(after_colon) = after_host.strip_prefix(':') {
                if !after_colon.starts_with(char::is_whitespace) {
                    let candidate = after_colon
                        .split(|c: char| matches!(c, '\'' | '"' | ')' | '>' | ']') || c.is_whitespace())
                        .next()
                        .unwrap_or("")
                        .trim_end_matches(':');
                    repo_path = normalize_cred_path(Some(candidate));
                }
            }
            return ("ssh".into(), host, repo_path);
        }
    }
    ("https".into(), "remote".into(), None)
}

pub fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let trimmed = raw.trim_end_matches('/');
    #[cfg(windows)]
    {
        trimmed.trim_start_matches("//?/").to_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

pub fn canonical_path_key(path: &Path) -> String {
    std::fs::canonicalize(path)
        .map(|p| normalize_path_key(&p))
        .unwrap_or_else(|_| normalize_path_key(path))
}

pub fn strip_unc_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(rest) = path.to_string_lossy().strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || (meta.file_attributes() & 0x0400) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Git may recursively remove a directory that obstructs a restored file.
/// Return whether the leaf exists, rejecting replacement parent files or links.
pub fn check_restore_path(root: &Path, path: &str) -> GitResult<bool> {
    let abs = safe_join_repo_path(root, path)?;
    let conflict = || GitError::Validation {
        message: format!("文件与目录路径冲突：{path}，请先移走冲突文件或目录"),
    };
    let mut exists = false;
    for candidate in abs.ancestors().take_while(|p| *p != root) {
        match std::fs::symlink_metadata(candidate) {
            Ok(meta) if candidate == abs && !meta.is_dir() => exists = true,
            Ok(meta) if candidate != abs && meta.is_dir() && !is_symlink_or_reparse(&meta) => {}
            Ok(_) => return Err(conflict()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotADirectory => return Err(conflict()),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(exists)
}

pub fn safe_join_repo_path(worktree_root: &Path, rel_path: &str) -> GitResult<PathBuf> {
    let trimmed = rel_path;
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed.split('/').any(|s| s.eq_ignore_ascii_case(".git"))
        || trimmed.contains('\0')
        || trimmed.contains('\\')
    {
        return Err(GitError::Validation {
            message: format!("Invalid repository relative path `{rel_path}`"),
        });
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() {
        return Err(GitError::Validation {
            message: format!("Absolute path is not allowed: `{rel_path}`"),
        });
    }
    let (mut joined, mut saw_sym) = (worktree_root.to_path_buf(), false);
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                joined.push(seg);
                if !saw_sym && std::fs::symlink_metadata(&joined).is_ok_and(|m| is_symlink_or_reparse(&m)) {
                    saw_sym = true;
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(GitError::Validation {
                    message: format!("Path traversal outside repository root is blocked: `{rel_path}`"),
                });
            }
        }
    }
    if saw_sym {
        if let Ok(canon_root) = std::fs::canonicalize(worktree_root) {
            let root_key = normalize_path_key(&canon_root);
            let mut check = joined.as_path();
            while !check.exists() {
                match check.parent() {
                    Some(p) if p != check => check = p,
                    _ => break,
                }
            }
            if let Ok(ct) = std::fs::canonicalize(check) {
                let tk = normalize_path_key(&ct);
                if tk != root_key && !tk.starts_with(&format!("{root_key}/")) {
                    return Err(GitError::Validation {
                        message: format!("Symlink escape outside repository root is blocked: `{rel_path}`"),
                    });
                }
            }
        }
    }
    Ok(joined)
}

pub fn join_repo_path(worktree_root: &Path, rel_path: &str) -> PathBuf {
    safe_join_repo_path(worktree_root, rel_path).unwrap_or_else(|_| worktree_root.to_path_buf())
}
pub fn short_oid(s: &str) -> String {
    s.chars().take(7).collect()
}
pub fn require_trusted(trusted: bool) -> GitResult<()> {
    if trusted {
        Ok(())
    } else {
        Err(GitError::UntrustedRepo)
    }
}

pub fn validate_ref_arg<'a>(raw: &'a str, label: &str) -> GitResult<&'a str> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(GitError::Validation {
            message: format!("{label} cannot be empty"),
        });
    }
    if s.starts_with('-') || s.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(GitError::Validation {
            message: format!("Invalid {label}: `{s}`"),
        });
    }
    Ok(s)
}
pub fn validate_branch_name<'a>(raw: &'a str, label: &str) -> GitResult<&'a str> {
    let s = validate_ref_arg(raw, label)?;
    if s.starts_with('+') || s.starts_with(':') || s.chars().any(char::is_whitespace) || s.contains("..") {
        return Err(GitError::Validation {
            message: format!("Invalid {label}: `{s}`"),
        });
    }
    Ok(s)
}
pub fn validate_oid_arg<'a>(raw: &'a str, label: &str) -> GitResult<&'a str> {
    let s = validate_ref_arg(raw, label)?;
    if s.chars().any(char::is_whitespace) {
        return Err(GitError::Validation {
            message: format!("Invalid {label}: `{s}`"),
        });
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_https_credential_challenges() {
        let err = detect_auth_failure("fatal: could not read Username for 'https://github.com': terminal prompts disabled")
            .expect("https challenge");
        assert_eq!(err.host, "github.com");
        assert_eq!(err.protocol, "https");
        assert_eq!(err.method, "https");
        assert!(err.message.contains("github.com"));

        let err = detect_auth_failure(
            "remote: Invalid username or password.\nfatal: Authentication failed for 'https://gitlab.com/team/app.git/'",
        )
        .expect("auth failed");
        assert_eq!(err.host, "gitlab.com");
        assert_eq!(err.method, "https");
        assert_eq!(err.repo_path.as_deref(), Some("team/app.git"));

        let err = detect_auth_failure(
            "fatal: unable to access 'https://alice:***@example.com/org/repo.git/': The requested URL returned error: 401",
        )
        .expect("401 challenge");
        assert_eq!(err.host, "example.com");
        assert_eq!(err.repo_path.as_deref(), Some("org/repo.git"));
    }

    #[test]
    fn detects_ssh_auth_failures() {
        let err = detect_auth_failure("git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.")
            .expect("ssh challenge");
        assert_eq!(err.host, "github.com");
        assert_eq!(err.method, "ssh");
        assert_eq!(err.repo_path, None);
        assert!(err.message.contains("SSH"));
    }

    #[test]
    fn ignores_unrelated_failures() {
        assert!(detect_auth_failure("fatal: not a git repository").is_none());
        assert!(detect_auth_failure("error: pathspec 'x' did not match any file(s)").is_none());
    }

    #[test]
    fn injects_credential_helper_only_when_credential_is_stored() {
        let runner = GitRunner::new();
        let plain = runner.build_command(None, &["fetch", "origin"]);
        assert!(!plain.get_args().any(|a| a == "credential.helper="));

        runner.set_credential(StoredCredential {
            protocol: "https".into(),
            host: "github.com".into(),
            path: None,
            username: "alice".into(),
            password: "secret".into(),
        });
        let cmd = runner.build_command(None, &["fetch", "origin"]);
        let args: Vec<String> = cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args.iter().any(|a| a == "credential.helper="));
        assert!(args
            .iter()
            .any(|a| a.starts_with("credential.helper=!f()") && a.contains("LIGHTWEIGHT_GIT_CRED_HOST")));
        assert_eq!(args.last().map(String::as_str), Some("origin"));
        let envs: Vec<(String, String)> = cmd
            .get_envs()
            .filter_map(|(k, v)| v.map(|v| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())))
            .collect();
        assert!(envs.iter().any(|(k, v)| k == "LIGHTWEIGHT_GIT_CRED_HOST" && v == "github.com"));
        assert!(envs.iter().any(|(k, v)| k == "LIGHTWEIGHT_GIT_CRED_USERNAME" && v == "alice"));
        assert!(envs.iter().any(|(k, v)| k == "LIGHTWEIGHT_GIT_CRED_PASSWORD" && v == "secret"));

        // Local commands and untrusted reads must never receive credentials.
        assert!(!runner
            .build_command(None, &["status", "--porcelain"])
            .get_args()
            .any(|a| a == "credential.helper="));
        assert!(!runner
            .build_command(None, &["credential.helper=", "fetch", "origin"])
            .get_args()
            .any(|a| a.to_string_lossy().contains("LIGHTWEIGHT_GIT_CRED_HOST")));

        runner.clear_credential();
        assert!(!runner
            .build_command(None, &["fetch", "origin"])
            .get_args()
            .any(|a| a == "credential.helper="));
    }

    #[test]
    fn redacts_stored_credential_debug_and_isolates_repos() {
        let cred_a = StoredCredential {
            protocol: "https".into(),
            host: "github.com".into(),
            path: Some("org/repo-a.git".into()),
            username: "alice".into(),
            password: "super-secret-token".into(),
        };
        let dbg = format!("{cred_a:?}");
        assert!(!dbg.contains("super-secret-token"));
        assert!(dbg.contains("<redacted>"));

        let cred_b = StoredCredential {
            protocol: "https".into(),
            host: "github.com".into(),
            path: Some("org/repo-b.git".into()),
            username: "bob".into(),
            password: "bob-secret-token".into(),
        };
        let runner = GitRunner::new();
        let dir_a = Path::new("/tmp/repo-a");
        let dir_b = Path::new("/tmp/repo-b");
        runner.set_repo_credential(dir_a, cred_a);
        runner.set_repo_credential(dir_b, cred_b);

        let cmd_a = runner.build_command(Some(dir_a), &["push", "origin", "main"]);
        let args_a: Vec<String> = cmd_a.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert!(args_a.iter().any(|a| a == "credential.https://github.com.useHttpPath=true"));
        let envs_a: Vec<(String, String)> = cmd_a
            .get_envs()
            .filter_map(|(k, v)| v.map(|v| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())))
            .collect();
        assert!(envs_a.iter().any(|(k, v)| k == "LIGHTWEIGHT_GIT_CRED_USERNAME" && v == "alice"));
        assert!(envs_a
            .iter()
            .any(|(k, v)| k == "LIGHTWEIGHT_GIT_CRED_PATH" && v == "org/repo-a.git"));

        let cmd_b = runner.build_command(Some(dir_b), &["fetch", "origin"]);
        let envs_b: Vec<(String, String)> = cmd_b
            .get_envs()
            .filter_map(|(k, v)| v.map(|v| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())))
            .collect();
        assert!(envs_b.iter().any(|(k, v)| k == "LIGHTWEIGHT_GIT_CRED_USERNAME" && v == "bob"));

        assert!(is_network_git_command(&["--no-optional-locks", "fetch", "origin"]));
        assert!(is_network_git_command(&["lfs", "pull"]));
        assert!(!is_network_git_command(&["lfs", "version"]));
        assert!(!is_network_git_command(&["stash", "push"]));
        assert!(is_network_git_command(&["submodule", "update", "--init"]));
        assert!(!is_network_git_command(&["submodule", "status"]));

        assert!(validate_credential_field("ok-user", "user").is_ok());
        assert!(validate_credential_field("bad\npassword=x", "user").is_err());

        assert_eq!(
            normalize_authority_host("http", "192.168.1.10:8080").as_deref(),
            Some("192.168.1.10:8080")
        );
        assert_eq!(normalize_authority_host("http", "192.168.1.10:80").as_deref(), Some("192.168.1.10"));
        assert_eq!(
            normalize_authority_host("https", "alice@GitHub.COM:443").as_deref(),
            Some("github.com")
        );
        assert_eq!(normalize_authority_host("https", "[]"), None);
        assert_eq!(normalize_authority_host("http", "[]:8080"), None);
        assert_eq!(normalize_authority_host("https", "[[::1]]"), None);
        assert_eq!(normalize_authority_host("http", "192.168.1.10:0"), None);
        assert_eq!(normalize_authority_host("https", "github.com:0"), None);
        assert_eq!(normalize_authority_host("http", "[::1]:8080").as_deref(), Some("[::1]:8080"));
        let (proto, host, path) = extract_remote_target("fatal: Authentication failed for 'http://192.168.1.10:8080/team/proj.git/'");
        assert_eq!(proto, "http");
        assert_eq!(host, "192.168.1.10:8080");
        assert_eq!(path.as_deref(), Some("team/proj.git"));

        let (p1, h1, path1) = extract_remote_target("fatal: unable to access [https://github.com/org/repo.git]: 401");
        assert_eq!(
            (p1.as_str(), h1.as_str(), path1.as_deref()),
            ("https", "github.com", Some("org/repo.git"))
        );
        let (p2, h2, path2) = extract_remote_target("fatal: unable to access [https://github.com]");
        assert_eq!((p2.as_str(), h2.as_str(), path2.as_deref()), ("https", "github.com", None));
        let (p3, h3, path3) = extract_remote_target("fatal: Authentication failed for 'http://[::1]:8080/team/app.git'");
        assert_eq!(
            (p3.as_str(), h3.as_str(), path3.as_deref()),
            ("http", "[::1]:8080", Some("team/app.git"))
        );

        let host_cred = StoredCredential {
            protocol: "https".into(),
            host: "github.com".into(),
            path: None,
            username: "carol".into(),
            password: "secret".into(),
        };
        runner.set_account_credential("acc-carol", host_cred.clone());
        runner.set_credential(host_cred);
        runner.set_repo_credential(
            Path::new("/tmp/repo-carol"),
            StoredCredential {
                protocol: "https".into(),
                host: "github.com".into(),
                path: Some("org/carol.git".into()),
                username: "carol".into(),
                password: "secret".into(),
            },
        );
        runner.clear_account_credential("acc-carol");
        assert!(runner.stored_credential().is_none());
        assert!(runner.repo_credential(Path::new("/tmp/repo-carol")).is_none());

        runner.set_credential(StoredCredential {
            protocol: "https".into(),
            host: "github.com".into(),
            path: Some("org/dave.git".into()),
            username: "dave".into(),
            password: "secret".into(),
        });
        runner.clear_credentials_matching("https", "github.com", "dave", None);
        assert!(runner.stored_credential().is_none());
    }
}
