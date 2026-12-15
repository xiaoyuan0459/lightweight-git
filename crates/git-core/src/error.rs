use std::io;
use thiserror::Error;

pub type GitResult<T> = Result<T, GitError>;

#[derive(Debug, Error)]
pub enum GitError {
    #[error("The selected path is not a Git repository: {path}")]
    NotARepo { path: String },

    #[error("System Git executable was not found")]
    GitNotFound,

    #[error("Git command `{command}` failed (exit {exit_code:?}): {message}")]
    CommandFailed {
        command: String,
        exit_code: Option<i32>,
        message: String,
    },

    #[error("Operation was cancelled")]
    Cancelled,

    #[error("Preview state is stale ({reason}). Review changes and generate a new preview.")]
    StalePlan { reason: String },

    #[error("Selected paths already have staged changes: {paths:?}")]
    MixedStagedConflict { paths: Vec<String> },

    #[error("Commit created {new_head}, but a hook rewrote tree ({expected_tree} -> {actual_tree}). Index sync stopped.")]
    HookRewriteDetected {
        new_head: String,
        expected_tree: String,
        actual_tree: String,
    },

    #[error("External process modified the real index while committing. Index sync stopped without discarding changes.")]
    ExternalIndexChanged,

    #[error("Branch cannot fast-forward cleanly. Keep local state and resolve manually.")]
    NonFastForward { message: String },

    #[error("Repository has an ongoing operation ({operation}). Finish or abort it first.")]
    OngoingOperation { operation: String },

    #[error("Repository is not trusted yet. Confirm trust before running remote or hook operations.")]
    UntrustedRepo,

    #[error("Diff exceeds preview safety limits ({size_bytes} bytes, {lines} lines). Patch generation is blocked.")]
    LargeOrTruncatedDiff { size_bytes: u64, lines: usize },

    #[error("Git lock conflict ({message}). Keep the lock file and retry after the other process finishes.")]
    LockConflict { message: String },

    #[error("Validation error: {message}")]
    Validation { message: String },

    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

impl GitError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotARepo { .. } => "NOT_A_REPO",
            Self::GitNotFound => "GIT_NOT_FOUND",
            Self::CommandFailed { .. } => "COMMAND_FAILED",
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

/// Masks credentials embedded in URLs (case-insensitive scheme matching) before logging or display.
pub fn redact_secrets(input: &str) -> String {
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
}
