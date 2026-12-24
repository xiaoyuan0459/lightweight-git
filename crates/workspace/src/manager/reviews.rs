use super::*;
use crate::github_api::{validate_conventional_title, CreatePullRequestInput, CreatedPullRequest, GitHubApiClient, PullRequestListResult};
use crate::gitlab_api::GitLabApi;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReviewProvider {
    GitHub,
    GitLab,
}

struct ReviewContext {
    identity: RepoIdentity,
    workflow: ForkWorkflowStatus,
    project: String,
    auth: Option<StoredCredential>,
}

impl WorkspaceManager {
    async fn review_context(&self, wt: &str, provider: ReviewProvider, expected: Option<String>) -> WorkspaceResult<ReviewContext> {
        self.require_repo_vault_unlocked(wt)?;
        self.run_read(wt, TaskPriority::Active, None, "Review context", move |r, id, untrusted, cancel| {
            require_trusted(!untrusted)?;
            let workflow = inspect_fork_workflow(&r, &id, false, Some(&cancel))?;
            let target = &workflow.target_repo;
            let project = format!("{}/{}", target.owner, target.repo);
            let host = &target.host;
            if (host == "gitlab.com") != (provider == ReviewProvider::GitLab)
                || expected.as_deref().is_some_and(|key| key != format!("{host}/{project}"))
            {
                return Err(stale("远端项目已变化，请重新打开评审窗口"));
            }
            let mut paths = vec![format!("{project}.git")];
            if let Some(fork) = &workflow.fork_repo {
                if fork.host == *host {
                    paths.push(format!("{}/{}.git", fork.owner, fork.repo));
                }
            }
            let matches = |cred: &StoredCredential| {
                cred.host.eq_ignore_ascii_case(host)
                    && cred.protocol == "https"
                    && !cred.password.is_empty()
                    && cred
                        .path
                        .as_deref()
                        .is_none_or(|scope| paths.iter().any(|p| p.trim_end_matches(".git") == scope.trim_end_matches(".git")))
            };
            let auth = r.repo_credential(&id.worktree_root).filter(matches).or_else(|| {
                paths.iter().find_map(|path| {
                    r.fill_credential(Some(&id.worktree_root), "https", host, Some(path), None)
                        .ok()
                        .flatten()
                        .filter(matches)
                })
            });
            Ok(ReviewContext {
                identity: id,
                workflow,
                project,
                auth,
            })
        })
        .await
    }

    pub async fn list_reviews(
        &self,
        wt: &str,
        provider: ReviewProvider,
        state_filter: Option<String>,
        page: Option<u32>,
    ) -> WorkspaceResult<PullRequestListResult> {
        let ctx = self.review_context(wt, provider, None).await?;
        let target = &ctx.workflow.target_repo;
        let page = page.unwrap_or(1).max(1);
        let state = state_filter.as_deref().unwrap_or("open");
        let token = ctx.auth.as_ref().map(|a| a.password.as_str());
        let (items, has_more) = match provider {
            ReviewProvider::GitLab => GitLabApi::for_project(&ctx.project)?.list(state, page, token).await?,
            ReviewProvider::GitHub => {
                GitHubApiClient::for_host(&target.host)?
                    .list_pull_requests(&target.host, &target.owner, &target.repo, state, page, token)
                    .await?
            }
        };
        Ok(PullRequestListResult {
            repo_full_name: ctx.project,
            items,
            has_more,
            authenticated_as: ctx.auth.map(|a| a.username),
        })
    }

    pub async fn create_review(
        &self,
        wt: &str,
        provider: ReviewProvider,
        project: String,
        input: CreatePullRequestInput,
    ) -> WorkspaceResult<CreatedPullRequest> {
        validate_conventional_title(&input.title).map_err(|message| WorkspaceError::Validation { message })?;
        let ctx = self.review_context(wt, provider, Some(project)).await?;
        let target = &ctx.workflow.target_repo;
        let source = ctx.workflow.fork_repo.as_ref().unwrap_or(target);
        let Some(cred) = ctx.auth else {
            return Err(GitError::AuthRequired {
                host: target.host.clone(),
                protocol: "https".into(),
                method: "https".into(),
                repo_path: Some(format!("{}/{}.git", source.owner, source.repo)),
                message: format!("请登录 {} 并授权在 {} 创建评审请求", target.host, ctx.project),
            }
            .into());
        };
        let head = match input.head.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit) => explicit.to_string(),
            None if ctx.workflow.detached => {
                return Err(WorkspaceError::Validation {
                    message: "分离 HEAD 状态下请显式指定来源分支".into(),
                })
            }
            None if ctx.workflow.is_fork_workflow => format!("{}:{}", source.owner, ctx.workflow.current_branch),
            None => ctx.workflow.current_branch.clone(),
        };
        let (action, created) = match provider {
            ReviewProvider::GitLab => (
                "create_mr",
                GitLabApi::for_project(&ctx.project)?.create(&head, &input, &cred.password).await?,
            ),
            ReviewProvider::GitHub => (
                "create_pr",
                GitHubApiClient::for_host(&target.host)?
                    .create_pull_request(&target.host, &target.owner, &target.repo, &head, &input, &cred.password)
                    .await?,
            ),
        };
        let _ = self
            .storage
            .append_operation_log(&ctx.identity.repo_id, wt, action, "ok", &format!("#{}", created.number));
        Ok(created)
    }
}
