use std::io;
use thiserror::Error;

pub type GitResult<T> = Result<T, GitError>;

#[derive(Debug, Error)]
pub enum GitError {
    #[error("所选路径不是 Git 仓库：{path}")]
    NotARepo { path: String },

    #[error("未找到系统 Git 可执行文件")]
    GitNotFound,

    #[error("Git 命令 `{command}` 执行失败（退出码 {exit_code:?}）：{message}")]
    CommandFailed {
        command: String,
        exit_code: Option<i32>,
        message: String,
    },

    #[error("{message}")]
    OperationBlocked { message: String },

    #[error("{message}")]
    AuthRequired {
        host: String,
        protocol: String,
        method: String,
        repo_path: Option<String>,
        message: String,
    },

    #[error("操作已取消")]
    Cancelled,

    #[error("预览状态已过期（{reason}），请重新检查变更并生成新的预览。")]
    StalePlan { reason: String },

    #[error("所选路径已包含索引区变更：{paths:?}")]
    MixedStagedConflict { paths: Vec<String> },

    #[error("提交已创建（{new_head}），但钩子改写了树对象（{expected_tree} → {actual_tree}），已停止同步索引区。")]
    HookRewriteDetected {
        new_head: String,
        expected_tree: String,
        actual_tree: String,
    },

    #[error("提交期间外部进程修改了真实索引区，已停止同步且未丢弃任何更改。")]
    ExternalIndexChanged,

    #[error("分支无法干净地快进，已保留本地状态，请手动处理。")]
    NonFastForward { message: String },

    #[error("仓库有进行中的操作（{operation}），请先完成或中止。")]
    OngoingOperation { operation: String },

    #[error("仓库尚未信任，请先确认信任后再执行远端或钩子操作。")]
    UntrustedRepo,

    #[error("差异超出预览安全限制（{size_bytes} 字节，{lines} 行），已阻止生成补丁。")]
    LargeOrTruncatedDiff { size_bytes: u64, lines: usize },

    #[error("Git 锁冲突（{message}），请保留锁文件并在其他进程结束后重试。")]
    LockConflict { message: String },

    #[error("校验失败：{message}")]
    Validation { message: String },

    #[error("I/O 错误：{0}")]
    Io(#[from] io::Error),
}

impl GitError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotARepo { .. } => "NOT_A_REPO",
            Self::GitNotFound => "GIT_NOT_FOUND",
            Self::CommandFailed { .. } | Self::OperationBlocked { .. } => "COMMAND_FAILED",
            Self::AuthRequired { .. } => "AUTH_REQUIRED",
            Self::Cancelled => "CANCELLED",
            Self::StalePlan { .. } => "STALE_PLAN",
            Self::MixedStagedConflict { .. } => "MIXED_STAGED_CONFLICT",
            Self::HookRewriteDetected { .. } => "HOOK_REWRITE_DETECTED",
            Self::ExternalIndexChanged => "EXTERNAL_INDEX_CHANGED",
            Self::NonFastForward { .. } => "NON_FAST_FORWARD",
            Self::OngoingOperation { .. } => "ONGOING_OPERATION",
            Self::UntrustedRepo => "UNTRUSTED_REPO",
            Self::LargeOrTruncatedDiff { .. } => "LARGE_OR_TRUNCATED_DIFF",
            Self::LockConflict { .. } => "LOCK_CONFLICT",
            Self::Validation { .. } => "VALIDATION",
            Self::Io(_) => "IO_ERROR",
        }
    }
}

/// Masks credentials embedded in URLs, Authorization headers, and known token prefixes before logging or display.
pub fn redact_secrets(input: &str) -> String {
    let url_redacted = redact_url_credentials(input);
    let header_redacted = redact_auth_headers(&url_redacted);
    redact_known_tokens(&header_redacted)
}

fn redact_url_credentials(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some((scheme_idx, scheme_len)) = find_next_scheme_ci(rest) {
        out.push_str(&rest[..scheme_idx + scheme_len]);
        let url_tail = &rest[scheme_idx + scheme_len..];
        let token_end = url_tail
            .find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | ')' | '>' | ']'))
            .unwrap_or(url_tail.len());
        let token = &url_tail[..token_end];
        let authority_end = token.find('/').unwrap_or(token.len());
        let authority = &token[..authority_end];

        if let Some(at_pos) = authority.rfind('@') {
            let creds = &authority[..at_pos];
            if let Some((user, _)) = creds.split_once(':') {
                out.push_str(user);
                out.push_str(":***");
            } else {
                out.push_str("***");
            }
            out.push_str(&token[at_pos..]);
        } else {
            out.push_str(token);
        }
        rest = &url_tail[token_end..];
    }

    out.push_str(rest);
    out
}

fn redact_auth_headers(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let rest_bytes = &bytes[i..];
        let header_len = b"authorization:".len();
        if rest_bytes.len() >= header_len && rest_bytes[..header_len].eq_ignore_ascii_case(b"authorization:") {
            let after_colon = &input[i + header_len..];
            let ws1 = after_colon.len() - after_colon.trim_start_matches([' ', '\t']).len();
            let scheme_part = &after_colon[ws1..];
            let scheme = ["bearer", "basic"]
                .into_iter()
                .find(|s| scheme_part.len() > s.len() && scheme_part.as_bytes()[..s.len()].eq_ignore_ascii_case(s.as_bytes()));
            if let Some(scheme_name) = scheme {
                let after_scheme = &scheme_part[scheme_name.len()..];
                let ws2 = after_scheme.len() - after_scheme.trim_start_matches([' ', '\t']).len();
                if ws2 > 0 {
                    let token_start_rel = header_len + ws1 + scheme_name.len() + ws2;
                    let token_tail = &input[i + token_start_rel..];
                    let token_len = token_tail
                        .find(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | ')' | '>' | ']' | ',' | ';'))
                        .unwrap_or(token_tail.len());
                    if token_len > 0 {
                        out.push_str(&input[i..i + token_start_rel]);
                        out.push_str("***");
                        i += token_start_rel + token_len;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_known_tokens(input: &str) -> String {
    const PREFIXES: &[&str] = &["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"];
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < input.len() {
        let prev_ok = i == 0 || !input[..i].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric());
        let tail = &input[i..];
        if prev_ok {
            if let Some(prefix) = PREFIXES.iter().find(|p| tail.starts_with(*p)) {
                let after = &tail[prefix.len()..];
                let body_len = after
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(after.len());
                if body_len > 0 {
                    out.push_str("***");
                    i += prefix.len() + body_len;
                    continue;
                }
            }
        }
        let ch = tail.chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn find_next_scheme_ci(text: &str) -> Option<(usize, usize)> {
    const SCHEMES: &[&[u8]] = &[
        b"git+https://",
        b"git+http://",
        b"https://",
        b"http://",
        b"ssh://",
        b"git://",
        b"ftp://",
    ];
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        for &scheme in SCHEMES {
            if bytes.len() - i >= scheme.len() && bytes[i..i + scheme.len()].eq_ignore_ascii_case(scheme) {
                return Some((i, scheme.len()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::redact_secrets;

    #[test]
    fn redacts_http_and_ssh_credentials_case_insensitively() {
        let msg = "fatal: unable to access 'https://alice:secret_token@example.com/org/repo.git': 403";
        let clean = redact_secrets(msg);
        assert!(!clean.contains("secret_token"));
        assert!(clean.contains("https://alice:***@example.com/org/repo.git"));

        let upper = "HTTPS://bob:TOPSECRET@example.com/org/repo.git";
        assert_eq!(redact_secrets(upper), "HTTPS://bob:***@example.com/org/repo.git");

        let ssh_msg = "ssh://deploy_token@git.internal/team/repo.git failed";
        assert_eq!(redact_secrets(ssh_msg), "ssh://***@git.internal/team/repo.git failed");
    }

    #[test]
    fn redacts_github_tokens_and_authorization_headers() {
        let classic = "token=ghp_1234567890abcdefXYZ in output";
        assert_eq!(redact_secrets(classic), "token=*** in output");

        let fine = "Authorization: Bearer github_pat_11AAABBB_cccddd123 failed";
        assert_eq!(redact_secrets(fine), "Authorization: Bearer *** failed");

        let basic = "authorization: basic dXNlcjpzZWNyZXQ= rejected";
        assert_eq!(redact_secrets(basic), "authorization: basic *** rejected");

        let raw_pat = "bad credential github_pat_999_ABCxyz!";
        assert_eq!(redact_secrets(raw_pat), "bad credential ***!");
    }
}
