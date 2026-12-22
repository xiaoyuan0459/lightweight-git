use crate::error::{WorkspaceError, WorkspaceResult};
use git_core::{redact_secrets, GitError};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const GITHUB_API_VERSION: &str = "2022-11-28";
const ALLOWED_CONVENTIONAL_TYPES: &[&str] = &[
    "feat", "fix", "chore", "docs", "style", "refactor", "perf", "test", "build", "ci", "revert",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubPullRequestItem {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub draft: bool,
    pub merged: bool,
    pub html_url: String,
    pub author: String,
    pub head_label: String,
    pub head_ref: String,
    pub base_ref: String,
    pub labels: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestListResult {
    pub repo_full_name: String,
    pub items: Vec<GitHubPullRequestItem>,
    pub authenticated_as: Option<String>,
    pub has_more: bool,
}

pub(crate) fn has_next_page(headers: &reqwest::header::HeaderMap) -> bool {
    headers
        .get("x-next-page")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u32>().ok())
        .is_some_and(|n| n > 0)
        || headers
            .get_all(reqwest::header::LINK)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .any(|v| v.contains("rel=\"next\""))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePullRequestInput {
    pub title: String,
    pub body: String,
    pub base: String,
    pub head: Option<String>,
    pub draft: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedPullRequest {
    pub number: u64,
    pub title: String,
    pub html_url: String,
    pub state: String,
    pub draft: bool,
}

pub fn validate_conventional_title(title: &str) -> Result<(), String> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return Err("PR 标题不能为空".into());
    }
    let Some((prefix, subject)) = trimmed.split_once(": ") else {
        return Err("PR 标题必须遵循 Conventional Commits 规范（例如：feat: add login 或 fix(auth): handle 401）".into());
    };
    if subject.trim().is_empty() {
        return Err("PR 标题冒号后的描述不能为空".into());
    }
    let prefix_no_bang = prefix.strip_suffix('!').unwrap_or(prefix);
    let kind = if let Some((t, rest)) = prefix_no_bang.split_once('(') {
        let Some(scope) = rest.strip_suffix(')') else {
            return Err("PR 标题作用域括号格式无效，应为 type(scope): description".into());
        };
        if scope.is_empty()
            || !scope
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))
        {
            return Err("PR 标题作用域仅允许字母、数字及 . _ / -".into());
        }
        t
    } else {
        prefix_no_bang
    };
    if !ALLOWED_CONVENTIONAL_TYPES.contains(&kind) {
        return Err(format!(
            "PR 标题前缀 `{kind}` 不符合 Conventional Commits（支持：{}）",
            ALLOWED_CONVENTIONAL_TYPES.join(", ")
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
struct ApiUser {
    login: String,
}

#[derive(Deserialize)]
struct ApiLabel {
    name: String,
}

#[derive(Deserialize)]
struct ApiBranchRef {
    #[serde(default)]
    label: String,
    #[serde(rename = "ref", default)]
    branch_ref: String,
}

#[derive(Deserialize)]
struct ApiPullRequest {
    number: u64,
    title: String,
    state: String,
    #[serde(default)]
    draft: bool,
    merged_at: Option<String>,
    html_url: String,
    user: Option<ApiUser>,
    head: ApiBranchRef,
    base: ApiBranchRef,
    #[serde(default)]
    labels: Vec<ApiLabel>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    updated_at: String,
    body: Option<String>,
}

#[derive(Serialize)]
struct ApiCreatePullBody<'a> {
    title: &'a str,
    body: &'a str,
    head: &'a str,
    base: &'a str,
    draft: bool,
}

#[derive(Deserialize)]
struct ApiCreatedPull {
    number: u64,
    title: String,
    html_url: String,
    state: String,
    #[serde(default)]
    draft: bool,
}

#[derive(Deserialize)]
struct ApiErrorDetail {
    message: Option<String>,
    field: Option<String>,
    code: Option<String>,
}

#[derive(Deserialize)]
struct ApiErrorEnvelope {
    message: Option<String>,
    #[serde(default)]
    errors: Vec<ApiErrorDetail>,
}

pub struct GitHubApiClient {
    api_base: String,
    client: reqwest::Client,
}

impl GitHubApiClient {
    pub fn for_host(host: &str) -> WorkspaceResult<Self> {
        let clean = host.trim().to_ascii_lowercase();
        let base = if clean.is_empty() || clean == "github.com" {
            "https://api.github.com".to_string()
        } else {
            format!("https://{clean}/api/v3")
        };
        Self::with_base_url(base)
    }

    pub fn with_base_url(api_base: impl Into<String>) -> WorkspaceResult<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("lightweight-git")
            .build()
            .map_err(|e| WorkspaceError::Validation {
                message: format!("无法初始化 GitHub HTTP 客户端：{e}"),
            })?;
        Ok(Self {
            api_base: api_base.into().trim_end_matches('/').to_string(),
            client,
        })
    }

    fn apply_headers(&self, req: reqwest::RequestBuilder, token: Option<&str>) -> reqwest::RequestBuilder {
        let builder = req
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", GITHUB_API_VERSION);
        match token.map(str::trim).filter(|t| !t.is_empty()) {
            Some(tok) => builder.bearer_auth(tok),
            None => builder,
        }
    }

    fn map_http_error(
        status: reqwest::StatusCode,
        body_text: &str,
        host: &str,
        owner: &str,
        repo: &str,
        has_token: bool,
        required_scope_hint: &str,
    ) -> WorkspaceError {
        let safe_body = redact_secrets(body_text);
        let parsed = serde_json::from_str::<ApiErrorEnvelope>(&safe_body).ok();
        let api_msg = parsed
            .as_ref()
            .and_then(|e| e.message.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| safe_body.trim());
        let details: Vec<String> = parsed
            .as_ref()
            .map(|e| {
                e.errors
                    .iter()
                    .filter_map(|d| {
                        d.message
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(ToOwned::to_owned)
                            .or_else(|| {
                                d.field
                                    .as_ref()
                                    .map(|f| format!("{f} ({})", d.code.as_deref().unwrap_or("invalid")))
                            })
                    })
                    .collect()
            })
            .unwrap_or_default();

        if status.as_u16() == 401 || (status.as_u16() == 404 && !has_token) {
            return WorkspaceError::Git(GitError::AuthRequired {
                host: host.to_string(),
                protocol: "https".into(),
                method: "https".into(),
                repo_path: Some(format!("{owner}/{repo}.git")),
                message: format!("需要 {host} 访问令牌（Fine-grained PAT）以访问 {owner}/{repo}。"),
            });
        }

        if status.as_u16() == 403 {
            return WorkspaceError::Validation {
                message: format!(
                    "GitHub 拒绝请求（HTTP 403）：{api_msg}。请确认 Fine-grained PAT 已授权目标仓库及 {required_scope_hint} 权限，或稍后重试。"
                ),
            };
        }

        let suffix = if details.is_empty() {
            String::new()
        } else {
            format!("：{}", details.join("; "))
        };
        WorkspaceError::Validation {
            message: format!("GitHub API 请求失败（HTTP {}）：{api_msg}{suffix}", status.as_u16()),
        }
    }

    pub async fn list_pull_requests(
        &self,
        host: &str,
        owner: &str,
        repo: &str,
        state_filter: &str,
        page: u32,
        token: Option<&str>,
    ) -> WorkspaceResult<(Vec<GitHubPullRequestItem>, bool)> {
        let state = match state_filter.trim().to_ascii_lowercase().as_str() {
            "closed" => "closed",
            "all" => "all",
            _ => "open",
        };
        let url = format!(
            "{}/repos/{owner}/{repo}/pulls?state={state}&per_page=30&page={page}&sort=updated&direction=desc",
            self.api_base
        );
        let has_token = token.is_some_and(|t| !t.trim().is_empty());
        let resp = self
            .apply_headers(self.client.get(&url), token)
            .send()
            .await
            .map_err(|e| WorkspaceError::Validation {
                message: format!("连接 GitHub API 失败：{}", redact_secrets(&e.to_string())),
            })?;
        let has_more = has_next_page(resp.headers());
        let status = resp.status();
        let body = resp.text().await.map_err(|e| WorkspaceError::Validation {
            message: format!("读取 GitHub 响应失败：{}", redact_secrets(&e.to_string())),
        })?;
        if !status.is_success() {
            return Err(Self::map_http_error(
                status,
                &body,
                host,
                owner,
                repo,
                has_token,
                "Pull requests: Read",
            ));
        }

        let raw_items: Vec<ApiPullRequest> = serde_json::from_str(&body).map_err(|e| WorkspaceError::Validation {
            message: format!("解析 GitHub PR 列表响应失败：{e}"),
        })?;

        let items = raw_items
            .into_iter()
            .map(|pr| GitHubPullRequestItem {
                number: pr.number,
                title: pr.title,
                state: pr.state,
                draft: pr.draft,
                merged: pr.merged_at.is_some(),
                html_url: pr.html_url,
                author: pr.user.map_or_else(|| "unknown".into(), |u| u.login),
                head_label: pr.head.label,
                head_ref: pr.head.branch_ref,
                base_ref: pr.base.branch_ref,
                labels: pr.labels.into_iter().map(|l| l.name).collect(),
                created_at: pr.created_at,
                updated_at: pr.updated_at,
                body: pr.body.unwrap_or_default(),
            })
            .collect();
        Ok((items, has_more))
    }

    pub async fn create_pull_request(
        &self,
        host: &str,
        owner: &str,
        repo: &str,
        head: &str,
        input: &CreatePullRequestInput,
        token: &str,
    ) -> WorkspaceResult<CreatedPullRequest> {
        validate_conventional_title(&input.title).map_err(|message| WorkspaceError::Validation { message })?;
        let base = input.base.trim();
        if base.is_empty() {
            return Err(WorkspaceError::Validation {
                message: "目标基础分支不能为空".into(),
            });
        }
        let clean_head = head.trim();
        if clean_head.is_empty() {
            return Err(WorkspaceError::Validation {
                message: "源分支不能为空".into(),
            });
        }

        let url = format!("{}/repos/{owner}/{repo}/pulls", self.api_base);
        let payload = ApiCreatePullBody {
            title: input.title.trim(),
            body: input.body.trim(),
            head: clean_head,
            base,
            draft: input.draft,
        };
        let resp = self
            .apply_headers(self.client.post(&url), Some(token))
            .json(&payload)
            .send()
            .await
            .map_err(|e| WorkspaceError::Validation {
                message: format!("提交 GitHub PR 请求失败：{}", redact_secrets(&e.to_string())),
            })?;
        let status = resp.status();
        let body = resp.text().await.map_err(|e| WorkspaceError::Validation {
            message: format!("读取 GitHub 创建 PR 响应失败：{}", redact_secrets(&e.to_string())),
        })?;
        if !status.is_success() {
            return Err(Self::map_http_error(
                status,
                &body,
                host,
                owner,
                repo,
                true,
                "Pull requests: Read & Write",
            ));
        }

        let created: ApiCreatedPull = serde_json::from_str(&body).map_err(|e| WorkspaceError::Validation {
            message: format!("解析 GitHub 创建 PR 响应失败：{e}"),
        })?;
        Ok(CreatedPullRequest {
            number: created.number,
            title: created.title,
            html_url: created.html_url,
            state: created.state,
            draft: created.draft,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    pub(crate) async fn spawn_mock_http(status_line: &'static str, body: impl Into<String>) -> (String, tokio::task::JoinHandle<String>) {
        let body = body.into();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            loop {
                let mut chunk = [0; 2048];
                let n = socket.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|b| b == b"\r\n\r\n") {
                    let len = String::from_utf8_lossy(&buf[..pos])
                        .lines()
                        .find_map(|line| {
                            let (key, v) = line.split_once(':')?;
                            if key.eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if buf.len() >= pos + 4 + len {
                        break;
                    }
                }
            }
            let req = String::from_utf8(buf).unwrap();
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            req
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn validates_conventional_commit_titles() {
        assert!(validate_conventional_title("feat: add PR modal").is_ok());
        assert!(validate_conventional_title("fix(auth)!: handle token expiry").is_ok());
        assert!(validate_conventional_title("chore(deps/rust): bump reqwest").is_ok());
        assert!(validate_conventional_title("").is_err());
        assert!(validate_conventional_title("add PR modal").is_err());
        assert!(validate_conventional_title("feat:").is_err());
        assert!(validate_conventional_title("unknown: something").is_err());
        assert!(validate_conventional_title("feat(): missing scope").is_err());
    }

    #[tokio::test]
    async fn lists_pull_requests_and_maps_401_to_auth_required() {
        let json = r#"[{"number":42,"title":"feat: support fork sync","state":"open","draft":false,"merged_at":null,"html_url":"https://github.com/org/repo/pull/42","user":{"login":"alice"},"head":{"label":"me:feat/sync","ref":"feat/sync"},"base":{"label":"org:main","ref":"main"},"labels":[{"name":"enhancement"}],"created_at":"2026-12-18T00:00:00Z","updated_at":"2026-12-18T01:00:00Z","body":"Why\nTest"}]"#;
        let (base, req_task) = spawn_mock_http("200 OK", json).await;
        let client = GitHubApiClient::with_base_url(base).unwrap();
        let (items, has_more) = client
            .list_pull_requests("github.com", "org", "repo", "open", 2, Some("github_pat_test123"))
            .await
            .unwrap();
        let raw_req = req_task.await.unwrap();
        assert!(raw_req.contains("GET /repos/org/repo/pulls?state=open"));
        assert!(raw_req.contains("&page=2&"));
        assert!(!has_more);
        assert!(raw_req.to_ascii_lowercase().contains("authorization: bearer github_pat_test123"));
        assert!(raw_req.to_ascii_lowercase().contains("x-github-api-version: 2022-11-28"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].number, 42);
        assert_eq!(items[0].author, "alice");
        assert_eq!(items[0].labels, vec!["enhancement"]);

        let (base_401, _) = spawn_mock_http("401 Unauthorized", r#"{"message":"Bad credentials"}"#).await;
        let client_401 = GitHubApiClient::with_base_url(base_401).unwrap();
        let err = client_401
            .list_pull_requests("github.com", "org", "repo", "open", 1, None)
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            WorkspaceError::Git(GitError::AuthRequired {
                ref repo_path,
                ..
            }) if repo_path.as_deref() == Some("org/repo.git")
        ));
    }

    #[tokio::test]
    async fn creates_pull_request_and_redacts_422_errors() {
        let ok_json = r#"{"number":99,"title":"feat(pr): add workflow","html_url":"https://github.com/org/repo/pull/99","state":"open","draft":true}"#;
        let (base, req_task) = spawn_mock_http("201 Created", ok_json).await;
        let client = GitHubApiClient::with_base_url(base).unwrap();
        let created = client
            .create_pull_request(
                "github.com",
                "org",
                "repo",
                "me:feat/workflow",
                &CreatePullRequestInput {
                    title: "feat(pr): add workflow".into(),
                    body: "## Why\nNeeded".into(),
                    base: "main".into(),
                    head: None,
                    draft: true,
                },
                "github_pat_secret",
            )
            .await
            .unwrap();
        assert_eq!(created.number, 99);
        assert!(created.draft);
        let raw_req = req_task.await.unwrap();
        assert!(raw_req.contains("POST /repos/org/repo/pulls"));
        assert!(raw_req.contains(r#""head":"me:feat/workflow""#));

        let err_json = r#"{"message":"Validation Failed github_pat_leaked123","errors":[{"message":"A pull request already exists"}]}"#;
        let (base_422, _) = spawn_mock_http("422 Unprocessable Entity", err_json).await;
        let client_422 = GitHubApiClient::with_base_url(base_422).unwrap();
        let err = client_422
            .create_pull_request(
                "github.com",
                "org",
                "repo",
                "me:feat/workflow",
                &CreatePullRequestInput {
                    title: "feat: dup".into(),
                    body: "x".into(),
                    base: "main".into(),
                    head: None,
                    draft: false,
                },
                "github_pat_secret",
            )
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(!msg.contains("github_pat_leaked123"));
        assert!(msg.contains("A pull request already exists"));
    }
}
