use crate::github_api::{has_next_page, CreatePullRequestInput, CreatedPullRequest, GitHubPullRequestItem};
use crate::{WorkspaceError, WorkspaceResult};
use git_core::GitError;
use reqwest::{Client, RequestBuilder, Response, Url};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub(crate) struct GitLabApi {
    client: Client,
    project: String,
    endpoint: Url,
}

#[derive(Deserialize)]
struct Author {
    username: String,
}

#[derive(Deserialize)]
struct MergeRequest {
    iid: u64,
    title: String,
    state: String,
    web_url: String,
    #[serde(default)]
    draft: bool,
    source_branch: String,
    target_branch: String,
    author: Option<Author>,
    #[serde(default)]
    labels: Vec<String>,
    created_at: String,
    updated_at: String,
    description: Option<String>,
}

#[derive(Serialize)]
struct NewMergeRequest<'a> {
    title: String,
    description: &'a str,
    source_branch: &'a str,
    target_branch: &'a str,
}

fn invalid(message: &str) -> WorkspaceError {
    WorkspaceError::Validation { message: message.into() }
}

impl GitLabApi {
    pub(crate) fn for_project(project: &str) -> WorkspaceResult<Self> {
        Self::new("https://gitlab.com/api/v4/", project)
    }

    fn new(base: &str, project: &str) -> WorkspaceResult<Self> {
        let mut endpoint = Url::parse(base).map_err(|_| invalid("GitLab API 地址无效"))?;
        endpoint
            .path_segments_mut()
            .map_err(|_| invalid("GitLab 项目路径无效"))?
            .pop_if_empty()
            .extend(["projects", project, "merge_requests"]);
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent("lightweight-git")
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| invalid("GitLab 客户端初始化失败"))?;
        Ok(Self {
            client,
            endpoint,
            project: project.to_string(),
        })
    }

    async fn send(&self, req: RequestBuilder, token: Option<&str>) -> WorkspaceResult<Response> {
        let req = match token {
            Some(token) => req.header("PRIVATE-TOKEN", token),
            None => req,
        };
        let response = req
            .send()
            .await
            .map_err(|_| invalid("GitLab 请求未完成，请检查网络并核对远端状态"))?;
        let code = response.status().as_u16();
        if code == 401 || (code == 404 && token.is_none()) {
            return Err(GitError::AuthRequired {
                host: "gitlab.com".into(),
                protocol: "https".into(),
                method: "https".into(),
                repo_path: Some(format!("{}.git", self.project)),
                message: "请提供该 GitLab 项目的访问令牌".into(),
            }
            .into());
        }
        if !response.status().is_success() {
            return Err(invalid(&format!("GitLab 请求被拒绝（HTTP {code}），请检查权限、项目和分支")));
        }
        Ok(response)
    }

    pub(crate) async fn list(&self, filter: &str, page: u32, token: Option<&str>) -> WorkspaceResult<(Vec<GitHubPullRequestItem>, bool)> {
        let state = match filter {
            "closed" => "closed",
            "merged" => "merged",
            "all" => "all",
            _ => "opened",
        };
        let mut url = self.endpoint.clone();
        url.query_pairs_mut()
            .append_pair("state", state)
            .append_pair("per_page", "30")
            .append_pair("page", &page.to_string())
            .append_pair("order_by", "updated_at")
            .append_pair("sort", "desc");
        let response = self.send(self.client.get(url), token).await?;
        let more = has_next_page(response.headers());
        let items: Vec<MergeRequest> = response.json().await.map_err(|_| invalid("无法读取 GitLab 合并请求列表"))?;
        let rows = items
            .into_iter()
            .map(|item| GitHubPullRequestItem {
                number: item.iid,
                title: item.title,
                merged: item.state == "merged",
                state: item.state,
                draft: item.draft,
                html_url: item.web_url,
                author: item.author.map_or_else(|| "unknown".into(), |a| a.username),
                head_label: item.source_branch.clone(),
                head_ref: item.source_branch,
                base_ref: item.target_branch,
                labels: item.labels,
                created_at: item.created_at,
                updated_at: item.updated_at,
                body: item.description.unwrap_or_default(),
            })
            .collect();
        Ok((rows, more))
    }

    pub(crate) async fn create(&self, head: &str, input: &CreatePullRequestInput, token: &str) -> WorkspaceResult<CreatedPullRequest> {
        let target = input.base.trim();
        if head == target || head.is_empty() || target.is_empty() || head.contains(':') {
            return Err(invalid("GitLab 合并请求需要同一项目下两个不同的分支"));
        }
        let title = if input.draft {
            format!("Draft: {}", input.title.trim())
        } else {
            input.title.trim().into()
        };
        let request = NewMergeRequest {
            title,
            description: &input.body,
            source_branch: head,
            target_branch: target,
        };
        let resp = self
            .send(self.client.post(self.endpoint.clone()).json(&request), Some(token))
            .await?;
        let item: MergeRequest = resp
            .json()
            .await
            .map_err(|_| invalid("GitLab 已接受请求，请刷新列表核对创建结果"))?;
        Ok(CreatedPullRequest {
            number: item.iid,
            title: item.title,
            html_url: item.web_url,
            state: item.state,
            draft: item.draft,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github_api::tests::spawn_mock_http;

    const MR: &str = r#"{"iid":7,"title":"Draft: fix: example","state":"opened","web_url":"https://gitlab.com/a/b/c/-/merge_requests/7","draft":true,"author":{"username":"test"},"source_branch":"feature/x","target_branch":"main","created_at":"2026-01-01","updated_at":"2026-01-02"}"#;

    #[tokio::test]
    async fn nested_project_mr_list_and_draft_use_project_iid_and_scoped_endpoint() {
        let (base, request) = spawn_mock_http("200 OK\r\nX-Next-Page: 3", format!("[{MR}]")).await;
        let api = GitLabApi::new(&base, "a/b/c").unwrap();
        let (rows, more) = api.list("open", 2, Some("fixture")).await.unwrap();
        let raw = request.await.unwrap();
        assert!(raw.contains("/projects/a%2Fb%2Fc/merge_requests?state=opened&per_page=30&page=2"));
        assert!(raw.to_ascii_lowercase().contains("private-token: fixture"));
        assert!(more && rows[0].draft);
        assert_eq!((rows[0].number, rows[0].head_ref.as_str()), (7, "feature/x"));

        let (base, request) = spawn_mock_http("201 Created", MR).await;
        let api = GitLabApi::new(&base, "a/b/c").unwrap();
        let input = CreatePullRequestInput {
            title: "fix: example".into(),
            body: "text".into(),
            base: "main".into(),
            head: None,
            draft: true,
        };
        assert!(api.create("main", &input, "fixture").await.is_err());
        let created = api.create("feature/x", &input, "fixture").await.unwrap();
        assert_eq!(created.number, 7);
        let raw = request.await.unwrap();
        assert!(raw.starts_with("POST /projects/a%2Fb%2Fc/merge_requests "));
        let payload: serde_json::Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(
            payload,
            serde_json::json!({"title":"Draft: fix: example","description":"text","source_branch":"feature/x","target_branch":"main"})
        );
    }
}
