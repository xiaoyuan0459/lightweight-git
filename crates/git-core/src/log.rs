use crate::error::{GitError, GitResult};
use crate::identity::{collect_commit_tips_fast, read_head_oid_fast, RepoIdentity};
use crate::process::{short_oid, validate_ref_arg, CancelToken, GitRunner};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

pub const DEFAULT_LOG_PAGE_SIZE: usize = 200;
pub(crate) const LOG_ROW_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%ct%x1f%D%x1f%s";
const MAX_GRAPH_LANES: usize = 32;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFilter {
    pub text: Option<String>,
    pub branch: Option<String>,
    pub author: Option<String>,
    pub path: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub match_case: bool,
    #[serde(default)]
    pub use_regex: bool,
}

impl LogFilter {
    fn is_unfiltered_dag(&self) -> bool {
        let empty = |o: &Option<String>| o.as_deref().map(str::trim).is_none_or(str::is_empty);
        empty(&self.text) && empty(&self.author) && empty(&self.path) && empty(&self.since) && empty(&self.until)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    Head,
    LocalBranch,
    RemoteBranch,
    Tag,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefDecoration {
    pub name: String,
    pub kind: RefKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub from_col: usize,
    pub to_col: usize,
    pub color: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRow {
    pub column: usize,
    pub color: usize,
    #[serde(default)]
    pub has_incoming: bool,
    pub lane_count_before: usize,
    pub lane_count_after: usize,
    pub pass_through: Vec<GraphEdge>,
    pub merge_lines: Vec<GraphEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogAuthor {
    pub name: String,
    pub email: String,
    pub commit_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitRow {
    pub oid: String,
    pub short_oid: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_time: i64,
    pub subject: String,
    pub refs: Vec<RefDecoration>,
    pub graph: GraphRow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    pub commits: Vec<CommitRow>,
    pub has_more: bool,
    pub total_emitted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub oid: String,
    pub short_oid: String,
    pub parents: Vec<String>,
    pub parent_index: usize,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_time: i64,
    pub subject: String,
    pub body: String,
    pub branches: Vec<String>,
    pub files: Vec<AffectedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevisionComparison {
    pub base_oid: String,
    pub target_oid: String,
    pub base_label: String,
    pub target_label: String,
    pub commits: Vec<CommitRow>,
    pub files: Vec<AffectedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameLine {
    pub line_no: usize,
    pub oid: String,
    pub short_oid: String,
    pub author: String,
    pub author_time: i64,
    pub summary: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeEntry {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub oid: String,
    pub mode: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlobPreview {
    pub path: String,
    pub rev: String,
    pub is_binary: bool,
    pub is_truncated: bool,
    pub size_bytes: u64,
    pub content: String,
}

#[derive(Debug, Default)]
pub struct GraphLaneState {
    active_lanes: Vec<Option<(String, usize)>>,
    next_color: usize,
}

impl GraphLaneState {
    fn alloc_color(&mut self) -> usize {
        let c = self.next_color;
        self.next_color = (c + 1) % 8;
        c
    }

    pub fn advance(&mut self, oid: &str, parents: &[String]) -> GraphRow {
        let found = self
            .active_lanes
            .iter()
            .enumerate()
            .find_map(|(i, s)| s.as_ref().filter(|(o, _)| o == oid).map(|(_, c)| (i, *c)));
        let has_incoming = found.is_some();
        let (column, commit_color) = match found {
            Some(pair) => pair,
            None => {
                let color = self.alloc_color();
                let col = if let Some(i) = self.active_lanes.iter().position(Option::is_none) {
                    self.active_lanes[i] = Some((oid.into(), color));
                    i
                } else if self.active_lanes.len() >= MAX_GRAPH_LANES {
                    let slot = MAX_GRAPH_LANES - 1;
                    self.active_lanes[slot] = Some((oid.into(), color));
                    slot
                } else {
                    self.active_lanes.push(Some((oid.into(), color)));
                    self.active_lanes.len() - 1
                };
                (col, color)
            }
        };

        let lane_count_before = self.active_lanes.len();
        let mut next = self.active_lanes.clone();
        let (mut pass_through, mut merge_lines) = (Vec::new(), Vec::new());

        for (idx, slot) in self.active_lanes.iter().enumerate() {
            if idx == column {
                continue;
            }
            match slot {
                Some((exp, color)) if exp == oid => {
                    merge_lines.push(GraphEdge {
                        from_col: idx,
                        to_col: column,
                        color: *color,
                    });
                    next[idx] = None;
                }
                Some((_, color)) => pass_through.push(GraphEdge {
                    from_col: idx,
                    to_col: idx,
                    color: *color,
                }),
                None => {}
            }
        }

        if parents.is_empty() {
            next[column] = None;
        } else {
            next[column] = Some((parents[0].clone(), commit_color));
            for p_oid in parents.iter().skip(1) {
                if let Some((ec, Some((_, ec_color)))) = next.iter().enumerate().find(|(_, s)| s.as_ref().is_some_and(|(o, _)| o == p_oid))
                {
                    if ec != column {
                        merge_lines.push(GraphEdge {
                            from_col: column,
                            to_col: ec,
                            color: *ec_color,
                        });
                    }
                } else if next.len() < MAX_GRAPH_LANES || next.iter().any(Option::is_none) {
                    let bc = self.alloc_color();
                    let col = if let Some(i) = next.iter().position(Option::is_none) {
                        next[i] = Some((p_oid.clone(), bc));
                        i
                    } else {
                        next.push(Some((p_oid.clone(), bc)));
                        next.len() - 1
                    };
                    merge_lines.push(GraphEdge {
                        from_col: column,
                        to_col: col,
                        color: bc,
                    });
                }
            }
        }

        while next.last().is_some_and(Option::is_none) {
            next.pop();
        }
        let lane_count_after = next.len();
        self.active_lanes = next;
        GraphRow {
            column,
            color: commit_color,
            has_incoming,
            lane_count_before,
            lane_count_after,
            pass_through,
            merge_lines,
        }
    }
}

/// Paginated log session using Upward-Closed Topological Frontier pagination + bounded read-ahead.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum CompactOid {
    Sha1([u8; 20]),
    Other(Box<str>),
}

impl CompactOid {
    fn from_hex(s: &str) -> Self {
        if s.len() == 40 {
            let mut out = [0u8; 20];
            if hex::decode_to_slice(s.as_bytes(), &mut out).is_ok() {
                return Self::Sha1(out);
            }
        }
        Self::Other(s.into())
    }
}

pub struct GitLogSession {
    runner: GitRunner,
    worktree_root: PathBuf,
    filter: LogFilter,
    untrusted: bool,
    frontier: Option<Vec<String>>,
    fetched: HashSet<CompactOid>,
    fetched_count: usize,
    buffered: VecDeque<CommitRow>,
    pinned_stdin: Option<Vec<u8>>,
    pinned_rev_arg: Option<String>,
    exact_commit: bool,
    lane_state: GraphLaneState,
    total_emitted: usize,
    exhausted: bool,
}

impl GitLogSession {
    pub fn open(runner: &GitRunner, identity: &RepoIdentity, filter: &LogFilter, untrusted: bool) -> GitResult<Self> {
        let branch_opt = filter.branch.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let can_frontier = filter.is_unfiltered_dag();
        let (frontier, mut pinned_stdin, mut pinned_rev_arg, mut exhausted) = match branch_opt {
            None | Some("--all") | Some("ALL") => {
                let oids = collect_all_tips(runner, identity, untrusted)?;
                if oids.is_empty() {
                    (None, None, None, true)
                } else if can_frontier {
                    (Some(oids), None, None, false)
                } else {
                    (None, Some(format!("{}\n", oids.join("\n")).into_bytes()), None, false)
                }
            }
            Some(branch) => {
                let valid = validate_ref_arg(branch, "Branch filter")?;
                if valid.contains("..") || valid.starts_with('^') {
                    (None, None, Some(valid.into()), false)
                } else {
                    match resolve_revision(runner, identity, valid, untrusted, None)? {
                        Some(oid) if can_frontier => (Some(vec![oid]), None, None, false),
                        Some(oid) => (None, None, Some(oid), false),
                        None => (None, None, Some(valid.into()), false),
                    }
                }
            }
        };
        let mut exact_commit = false;
        if let Some(needle) = filter
            .text
            .as_deref()
            .map(str::trim)
            .filter(|s| !filter.use_regex && (7..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            if let Some(oid) =
                resolve_revision(runner, identity, needle, untrusted, None)?.filter(|oid| oid.starts_with(&needle.to_ascii_lowercase()))
            {
                if let Some(tip) = &pinned_rev_arg {
                    if !tip.contains("..") && !tip.starts_with('^') {
                        match runner.run_read(
                            &identity.worktree_root,
                            &["merge-base", "--is-ancestor", &oid, tip],
                            untrusted,
                            None,
                        ) {
                            Ok(_) => exact_commit = true,
                            Err(GitError::CommandFailed { exit_code: Some(1), .. }) => exhausted = true,
                            Err(err) => return Err(err),
                        }
                    }
                } else {
                    exact_commit = true;
                }
                if exact_commit {
                    pinned_rev_arg = Some(format!("{oid}^!"));
                    pinned_stdin = None;
                }
            }
        }
        Ok(Self {
            runner: runner.clone(),
            worktree_root: identity.worktree_root.clone(),
            filter: filter.clone(),
            untrusted,
            frontier,
            fetched: HashSet::new(),
            fetched_count: 0,
            buffered: VecDeque::new(),
            pinned_stdin,
            pinned_rev_arg,
            exact_commit,
            lane_state: GraphLaneState::default(),
            total_emitted: 0,
            exhausted,
        })
    }

    pub fn buffered_len(&self) -> usize {
        self.buffered.len()
    }

    pub fn estimated_bytes(&self) -> usize {
        let buffered = self.buffered.len().saturating_mul(384);
        let fetched = self.fetched.len().saturating_mul(std::mem::size_of::<CompactOid>() + 8);
        let frontier = self.frontier.as_ref().map_or(0, |f| f.len().saturating_mul(64));
        buffered.saturating_add(fetched).saturating_add(frontier).saturating_add(512)
    }

    pub fn next_page(&mut self, page_size: usize, cancel: Option<&CancelToken>) -> GitResult<LogPage> {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            self.close();
            return Err(GitError::Cancelled);
        }
        let limit = page_size.max(1);
        while self.buffered.len() < limit && !self.exhausted {
            let batch = if self.fetched_count == 0 && limit <= 16 {
                limit
            } else {
                limit.saturating_mul(8).clamp(limit, 1000)
            };
            if self.fetch_batch(batch, cancel)? == 0 {
                self.exhausted = true;
                break;
            }
        }
        let take = limit.min(self.buffered.len());
        let commits: Vec<CommitRow> = self.buffered.drain(..take).collect();
        self.total_emitted += commits.len();
        Ok(LogPage {
            commits,
            has_more: !self.buffered.is_empty() || !self.exhausted,
            total_emitted: self.total_emitted,
        })
    }

    fn fetch_batch(&mut self, batch_limit: usize, cancel: Option<&CancelToken>) -> GitResult<usize> {
        let mut args: Vec<String> = vec![
            "log".into(),
            "--topo-order".into(),
            "--decorate=full".into(),
            "-z".into(),
            LOG_ROW_FORMAT.into(),
            format!("--max-count={}", batch_limit + 1),
        ];
        let frontier_stdin: Option<Vec<u8>> = if let Some(ref f) = self.frontier {
            if f.is_empty() {
                self.exhausted = true;
                return Ok(0);
            }
            Some(format!("{}\n", f.join("\n")).into_bytes())
        } else {
            args.push(format!("--skip={}", self.fetched_count));
            None
        };
        fn non_empty(o: &Option<String>) -> Option<&str> {
            o.as_deref().map(str::trim).filter(|s| !s.is_empty())
        }
        let text_opt = non_empty(&self.filter.text).filter(|_| !self.exact_commit);
        let author_opt = non_empty(&self.filter.author);
        if text_opt.is_some() || author_opt.is_some() {
            args.push(
                if self.filter.use_regex {
                    "--extended-regexp"
                } else {
                    "--fixed-strings"
                }
                .into(),
            );
            if !self.filter.match_case {
                args.push("-i".into());
            }
        }
        if let Some(t) = text_opt {
            args.push(format!("--grep={t}"));
        }
        if let Some(a) = author_opt {
            if self.filter.use_regex {
                args.push(format!("--author={}", escape_ere(a)));
            } else {
                args.push(format!("--author={a}"));
            }
        }
        if let Some(s) = non_empty(&self.filter.since) {
            args.push(format!("--since={s}"));
        }
        if let Some(u) = non_empty(&self.filter.until) {
            args.push(format!("--until={u}"));
        }

        let stdin_slice = if let Some(ref fb) = frontier_stdin {
            args.push("--stdin".into());
            Some(fb.as_slice())
        } else if let Some(ref pb) = self.pinned_stdin {
            args.push("--stdin".into());
            Some(pb.as_slice())
        } else {
            if let Some(ref rev) = self.pinned_rev_arg {
                args.push(rev.clone());
            }
            None
        };
        if let Some(p) = non_empty(&self.filter.path) {
            args.extend(["--".into(), p.into()]);
        }

        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = self
            .runner
            .run_read_with_stdin(&self.worktree_root, &arg_refs, stdin_slice, self.untrusted, cancel)?;
        let raw_records: Vec<&[u8]> = out.stdout.split(|&b| b == 0).filter(|r| !r.is_empty()).collect();
        if raw_records.len() <= batch_limit {
            self.exhausted = true;
        }

        let mut added = Vec::with_capacity(batch_limit.min(raw_records.len()));
        for rec in raw_records.into_iter().take(batch_limit) {
            if let Some(row) = parse_one_commit_record(rec, &mut self.lane_state) {
                self.fetched_count += 1;
                added.push(row);
            }
        }
        if let Some(ref mut f) = self.frontier {
            for c in &added {
                self.fetched.insert(CompactOid::from_hex(&c.oid));
            }
            let mut seen = HashSet::new();
            *f = f
                .iter()
                .chain(added.iter().flat_map(|c| c.parents.iter()))
                .filter(|oid| !self.fetched.contains(&CompactOid::from_hex(oid)) && seen.insert((*oid).clone()))
                .cloned()
                .collect();
            if f.is_empty() {
                self.exhausted = true;
            }
        }
        let n = added.len();
        self.buffered.extend(added);
        Ok(n)
    }

    pub fn close(&mut self) {
        self.exhausted = true;
        self.buffered.clear();
        self.fetched.clear();
        self.frontier = None;
    }
}

fn collect_all_tips(runner: &GitRunner, id: &RepoIdentity, untrusted: bool) -> GitResult<Vec<String>> {
    if !runner.has_git_dir_override() {
        if let Some(tips) = collect_commit_tips_fast(id) {
            return Ok(tips);
        }
    }
    let out = runner.run_read(
        &id.worktree_root,
        &[
            "for-each-ref",
            "--format=%(if)%(*objecttype)%(then)%(*objecttype) %(*objectname)%(else)%(objecttype) %(objectname)%(end)",
        ],
        untrusted,
        None,
    )?;
    let (mut seen, mut oids) = (HashSet::new(), Vec::new());
    for line in out.stdout_lossy().lines() {
        if let Some(oid) = line.trim().strip_prefix("commit ").map(str::trim).filter(|s| !s.is_empty()) {
            if seen.insert(oid.to_string()) {
                oids.push(oid.to_string());
            }
        }
    }
    if let Some(head) = resolve_revision(runner, id, "HEAD", untrusted, None)? {
        if seen.insert(head.clone()) {
            oids.push(head);
        }
    }
    Ok(oids)
}

pub(crate) fn count_commits(r: &GitRunner, id: &RepoIdentity, range: &str) -> GitResult<usize> {
    r.run_read(&id.worktree_root, &["rev-list", "--count", range], true, None)?
        .stdout_lossy()
        .trim()
        .parse()
        .map_err(|_| GitError::Validation {
            message: "无法核对提交总数".into(),
        })
}

pub fn read_head_commit_summary(
    runner: &GitRunner,
    id: &RepoIdentity,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Option<(String, String, i64)>> {
    let Ok(out) = runner.run_read(
        &id.worktree_root,
        &["log", "-1", "--format=%h%x1f%ct%x1f%s", "HEAD"],
        untrusted,
        cancel,
    ) else {
        return Ok(None);
    };
    let text = out.stdout_lossy();
    let p: Vec<&str> = text.trim_end_matches(['\r', '\n']).splitn(3, '\x1f').collect();
    Ok((p.len() >= 3).then(|| (p[0].into(), p[2].into(), p[1].parse().unwrap_or(0))))
}

fn parse_one_commit_record(bytes: &[u8], lane_state: &mut GraphLaneState) -> Option<CommitRow> {
    let text = String::from_utf8_lossy(bytes);
    let p: Vec<&str> = text.split('\x1f').collect();
    if p.len() < 8 {
        return None;
    }
    let oid = p[0].trim().to_string();
    if oid.is_empty() {
        return None;
    }
    let parents: Vec<String> = p[1].split_whitespace().map(str::to_string).collect();
    let graph = lane_state.advance(&oid, &parents);
    Some(CommitRow {
        short_oid: short_oid(&oid),
        oid,
        parents,
        author_name: p[2].into(),
        author_email: p[3].into(),
        author_time: p[4].parse().unwrap_or(0),
        committer_time: p[5].parse().unwrap_or(0),
        refs: parse_decorations(p[6]),
        subject: p[7].into(),
        graph,
    })
}

pub(crate) fn parse_commit_rows_z(bytes: &[u8]) -> Vec<CommitRow> {
    let mut ls = GraphLaneState::default();
    bytes
        .split(|&b| b == 0)
        .filter(|r| !r.is_empty())
        .filter_map(|r| parse_one_commit_record(r, &mut ls))
        .collect()
}

pub fn read_commit_detail(
    runner: &GitRunner,
    id: &RepoIdentity,
    oid: &str,
    parent_index: usize,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<CommitDetail> {
    let clean = validate_ref_arg(oid, "Commit OID")?;
    let out = runner.run_read(
        &id.worktree_root,
        &[
            "show",
            "-s",
            "-z",
            "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ct%x1f%s%x1f%b",
            clean,
        ],
        untrusted,
        cancel,
    )?;
    let raw = String::from_utf8_lossy(&out.stdout);
    let p: Vec<&str> = raw.trim_end_matches('\0').split('\x1f').collect();
    if p.len() < 9 {
        return Err(GitError::CommandFailed {
            command: "show".into(),
            exit_code: out.exit_code,
            message: format!("Unexpected commit metadata format for {oid}"),
        });
    }
    let full_oid = p[0].trim().to_string();
    let parents: Vec<String> = p[1].split_whitespace().map(str::to_string).collect();
    let pi = if parents.is_empty() {
        0
    } else {
        parent_index.min(parents.len() - 1)
    };
    let branches = runner
        .run_read(
            &id.worktree_root,
            &["branch", "--format=%(refname:short)", "--contains", &full_oid],
            untrusted,
            cancel,
        )?
        .stdout_lossy()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    let tree_args: Vec<&str> = match parents.get(pi) {
        Some(par) => vec![
            "diff-tree",
            "--no-commit-id",
            "--name-status",
            "-r",
            "-M",
            "-z",
            par.as_str(),
            &full_oid,
        ],
        None => vec![
            "diff-tree",
            "--root",
            "--no-commit-id",
            "--name-status",
            "-r",
            "-M",
            "-z",
            &full_oid,
        ],
    };
    let tree_out = runner.run_read(&id.worktree_root, &tree_args, untrusted, cancel)?;
    Ok(CommitDetail {
        short_oid: short_oid(&full_oid),
        oid: full_oid,
        parents,
        parent_index: pi,
        author_name: p[2].into(),
        author_email: p[3].into(),
        author_time: p[4].parse().unwrap_or(0),
        committer_name: p[5].into(),
        committer_time: p[6].parse().unwrap_or(0),
        subject: p[7].into(),
        body: p[8].trim_end().into(),
        branches,
        files: parse_diff_tree_z(&tree_out.stdout),
    })
}

pub(crate) fn parse_diff_tree_z(bytes: &[u8]) -> Vec<AffectedFile> {
    let toks: Vec<String> = bytes
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    let (mut files, mut i) = (Vec::new(), 0);
    while i < toks.len() {
        let st = &toks[i];
        i += 1;
        if (st.starts_with('R') || st.starts_with('C')) && i + 1 < toks.len() {
            files.push(AffectedFile {
                old_path: Some(toks[i].clone()),
                path: toks[i + 1].clone(),
                status: st.clone(),
            });
            i += 2;
        } else if i < toks.len() {
            files.push(AffectedFile {
                old_path: None,
                path: toks[i].clone(),
                status: st.clone(),
            });
            i += 1;
        }
    }
    files
}

fn parse_decorations(raw: &str) -> Vec<RefDecoration> {
    let mut out = Vec::new();
    for item in raw.trim().split(", ").map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(t) = item.strip_prefix("HEAD -> ") {
            out.push(RefDecoration {
                name: "HEAD".into(),
                kind: RefKind::Head,
            });
            out.push(RefDecoration {
                name: t.strip_prefix("refs/heads/").unwrap_or(t).into(),
                kind: RefKind::LocalBranch,
            });
        } else if item == "HEAD" {
            out.push(RefDecoration {
                name: "HEAD".into(),
                kind: RefKind::Head,
            });
        } else if let Some(t) = item.strip_prefix("tag: ") {
            out.push(RefDecoration {
                name: t.strip_prefix("refs/tags/").unwrap_or(t).into(),
                kind: RefKind::Tag,
            });
        } else if let Some(r) = item.strip_prefix("refs/remotes/") {
            if !r.ends_with("/HEAD") {
                out.push(RefDecoration {
                    name: r.into(),
                    kind: RefKind::RemoteBranch,
                });
            }
        } else {
            out.push(RefDecoration {
                name: item.strip_prefix("refs/heads/").unwrap_or(item).into(),
                kind: RefKind::LocalBranch,
            });
        }
    }
    out
}

pub fn resolve_revision(
    runner: &GitRunner,
    id: &RepoIdentity,
    rev_spec: &str,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Option<String>> {
    let Ok(trimmed) = validate_ref_arg(rev_spec, "Revision") else {
        return Ok(None);
    };
    if trimmed == "HEAD" && !runner.has_git_dir_override() {
        if let Some(fast) = read_head_oid_fast(id) {
            return Ok(fast);
        }
    }
    match runner.run_read(
        &id.worktree_root,
        &["rev-parse", "--verify", "-q", &format!("{trimmed}^{{commit}}")],
        untrusted,
        cancel,
    ) {
        Ok(out) => {
            let oid = out.stdout_lossy().trim().to_string();
            Ok((!oid.is_empty()).then_some(oid))
        }
        Err(_) => Ok(None),
    }
}

pub fn compare_revisions(
    runner: &GitRunner,
    id: &RepoIdentity,
    base_rev: &str,
    target_rev: &str,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<RevisionComparison> {
    let base_oid = resolve_revision(runner, id, base_rev, untrusted, cancel)?.ok_or_else(|| GitError::Validation {
        message: format!("Cannot resolve revision `{base_rev}`"),
    })?;
    let target_oid = resolve_revision(runner, id, target_rev, untrusted, cancel)?.ok_or_else(|| GitError::Validation {
        message: format!("Cannot resolve revision `{target_rev}`"),
    })?;
    let diff_out = runner.run_read(
        &id.worktree_root,
        &["diff", "--name-status", "-M", "-z", &base_oid, &target_oid],
        untrusted,
        cancel,
    )?;
    let log_out = runner.run_read(
        &id.worktree_root,
        &[
            "log",
            "--topo-order",
            "--decorate=full",
            "-n",
            "200",
            "-z",
            LOG_ROW_FORMAT,
            &format!("{base_oid}..{target_oid}"),
        ],
        untrusted,
        cancel,
    )?;
    Ok(RevisionComparison {
        base_oid,
        target_oid,
        base_label: base_rev.trim().into(),
        target_label: target_rev.trim().into(),
        commits: parse_commit_rows_z(&log_out.stdout),
        files: parse_diff_tree_z(&diff_out.stdout),
    })
}

pub fn read_file_history(
    runner: &GitRunner,
    id: &RepoIdentity,
    rel_path: &str,
    limit: usize,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Vec<CommitRow>> {
    let cap = limit.clamp(1, 500).to_string();
    let out = runner.run_read(
        &id.worktree_root,
        &[
            "log",
            "--follow",
            "--topo-order",
            "-n",
            &cap,
            "--decorate=full",
            "-z",
            LOG_ROW_FORMAT,
            "--",
            rel_path,
        ],
        untrusted,
        cancel,
    )?;
    Ok(parse_commit_rows_z(&out.stdout))
}

pub fn list_tree_at_revision(
    runner: &GitRunner,
    id: &RepoIdentity,
    rev: &str,
    dir_opt: Option<&str>,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Vec<TreeEntry>> {
    let clean = validate_ref_arg(rev, "Revision")?;
    let dir = dir_opt
        .map(|d| d.trim().trim_matches('/'))
        .filter(|d| !d.is_empty())
        .map(|d| format!("{d}/"));
    let mut args = vec!["ls-tree", "-z", "-l", clean];
    if let Some(ref ds) = dir {
        args.extend(["--", ds.as_str()]);
    }
    let out = runner.run_read(&id.worktree_root, &args, untrusted, cancel)?;
    let mut entries: Vec<TreeEntry> = out
        .stdout
        .split(|&b| b == 0)
        .filter(|r| !r.is_empty())
        .filter_map(|raw| {
            let line = String::from_utf8_lossy(raw);
            let (meta, full) = line.split_once('\t')?;
            let cols: Vec<&str> = meta.split_whitespace().collect();
            if cols.len() < 4 {
                return None;
            }
            let path = full.trim_end_matches('/').to_string();
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            Some(TreeEntry {
                path,
                name,
                kind: cols[1].into(),
                oid: cols[2].into(),
                mode: cols[0].into(),
                size: cols[3].parse().ok(),
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        u8::from(a.kind != "tree")
            .cmp(&u8::from(b.kind != "tree"))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

pub fn read_blob_at_revision(
    runner: &GitRunner,
    id: &RepoIdentity,
    rev: &str,
    rel_path: &str,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<BlobPreview> {
    const MAX_BLOB_LINES: usize = 20_000;
    let clean_rev = validate_ref_arg(rev, "Revision")?;
    let clean_path = rel_path.trim().trim_start_matches('/');
    if clean_path.is_empty() {
        return Err(GitError::Validation {
            message: "Revision and file path are required".into(),
        });
    }
    let (out, capped) = runner.run_read_capped(
        &id.worktree_root,
        &["cat-file", "-p", &format!("{clean_rev}:{clean_path}")],
        crate::diff::MAX_DIFF_BYTES as usize,
        untrusted,
        cancel,
    )?;
    let size_bytes = out.stdout.len() as u64;
    if capped {
        return Ok(BlobPreview {
            path: clean_path.into(),
            rev: clean_rev.into(),
            is_binary: false,
            is_truncated: true,
            size_bytes: crate::diff::MAX_DIFF_BYTES + 1,
            content: String::new(),
        });
    }
    if out.stdout[..out.stdout.len().min(8192)].contains(&0) {
        return Ok(BlobPreview {
            path: clean_path.into(),
            rev: clean_rev.into(),
            is_binary: true,
            is_truncated: false,
            size_bytes,
            content: String::new(),
        });
    }
    let full = out.stdout_lossy();
    let lines: Vec<&str> = full.lines().take(MAX_BLOB_LINES + 1).collect();
    let is_truncated = lines.len() > MAX_BLOB_LINES;
    Ok(BlobPreview {
        path: clean_path.into(),
        rev: clean_rev.into(),
        is_binary: false,
        is_truncated,
        size_bytes,
        content: if is_truncated { lines[..MAX_BLOB_LINES].join("\n") } else { full },
    })
}

#[derive(Debug, Clone, Copy)]
pub struct BlockHistoryQuery<'a> {
    pub rel_path: &'a str,
    pub start_line: usize,
    pub end_line: usize,
    pub rev_opt: Option<&'a str>,
    pub limit: usize,
}

pub fn read_block_history(
    runner: &GitRunner,
    id: &RepoIdentity,
    q: BlockHistoryQuery<'_>,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Vec<CommitRow>> {
    if q.start_line == 0 || q.end_line < q.start_line {
        return Err(GitError::Validation {
            message: "Invalid line range for block history".into(),
        });
    }
    let clean_path = q.rel_path.trim().trim_start_matches('/');
    if clean_path.is_empty() {
        return Err(GitError::Validation {
            message: "File path is required".into(),
        });
    }
    let cap = q.limit.clamp(1, 200).to_string();
    let spec = format!("{},{}:{clean_path}", q.start_line, q.end_line);
    let mut args = vec![
        "log",
        "--no-patch",
        "-n",
        &cap,
        "--decorate=full",
        "-z",
        LOG_ROW_FORMAT,
        "-L",
        &spec,
    ];
    if let Some(rev) = q.rev_opt.map(str::trim).filter(|s| !s.is_empty()) {
        args.push(validate_ref_arg(rev, "Revision")?);
    }
    Ok(parse_commit_rows_z(
        &runner.run_read(&id.worktree_root, &args, untrusted, cancel)?.stdout,
    ))
}

pub fn read_file_blame(
    runner: &GitRunner,
    id: &RepoIdentity,
    rel_path: &str,
    rev_opt: Option<&str>,
    untrusted: bool,
    cancel: Option<&CancelToken>,
) -> GitResult<Vec<BlameLine>> {
    let mut args = vec!["blame", "--line-porcelain"];
    if let Some(rev) = rev_opt.map(str::trim).filter(|s| !s.is_empty()) {
        args.push(validate_ref_arg(rev, "Revision")?);
    }
    args.extend(["--", rel_path]);
    let (out, capped) = runner.run_read_capped(
        &id.worktree_root,
        &args,
        (crate::diff::MAX_DIFF_BYTES * 2) as usize,
        untrusted,
        cancel,
    )?;
    if capped {
        return Err(GitError::LargeOrTruncatedDiff {
            size_bytes: crate::diff::MAX_DIFF_BYTES * 2 + 1,
            lines: 0,
        });
    }
    let (mut lines, mut oid, mut author, mut summary, mut time, mut ln) =
        (Vec::new(), String::new(), String::new(), String::new(), 0i64, 0usize);
    for raw in out.stdout_lossy().lines() {
        if let Some(code) = raw.strip_prefix('\t') {
            lines.push(BlameLine {
                line_no: if ln > 0 { ln } else { lines.len() + 1 },
                short_oid: short_oid(&oid),
                oid: oid.clone(),
                author: author.clone(),
                author_time: time,
                summary: summary.clone(),
                text: code.into(),
            });
        } else if let Some(a) = raw.strip_prefix("author ") {
            author = a.trim().into();
        } else if let Some(t) = raw.strip_prefix("author-time ") {
            time = t.trim().parse().unwrap_or(0);
        } else if let Some(s) = raw.strip_prefix("summary ") {
            summary = s.trim().into();
        } else {
            let mut it = raw.split_whitespace();
            if let (Some(h), Some(_), Some(fl)) = (it.next(), it.next(), it.next()) {
                if h.len() >= 40 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
                    oid = h.into();
                    ln = fl.parse().unwrap_or(lines.len() + 1);
                }
            }
        }
    }
    Ok(lines)
}

fn escape_ere(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '\\' | '.' | '^' | '$' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub fn list_log_authors(runner: &GitRunner, id: &RepoIdentity, untrusted: bool, cancel: Option<&CancelToken>) -> GitResult<Vec<LogAuthor>> {
    let out = match runner.run_read(
        &id.worktree_root,
        &["log", "--all", "--max-count=20000", "--format=%an%x1f%ae"],
        untrusted,
        cancel,
    ) {
        Ok(o) => o,
        Err(GitError::CommandFailed { ref message, .. }) => {
            let low = message.to_ascii_lowercase();
            if low.contains("does not have any commits yet") || low.contains("bad default revision") {
                return Ok(Vec::new());
            }
            return Err(GitError::CommandFailed {
                command: "log".into(),
                exit_code: None,
                message: message.clone(),
            });
        }
        Err(err) => return Err(err),
    };

    let mut counts: HashMap<(String, String), usize> = HashMap::new();
    for raw in out.stdout_lossy().lines() {
        let Some((raw_name, raw_email)) = raw.split_once('\x1f') else {
            continue;
        };
        let name = raw_name.trim().to_string();
        let email = raw_email.trim().to_string();
        if name.is_empty() && email.is_empty() {
            continue;
        }
        *counts.entry((name, email)).or_insert(0) += 1;
    }

    let mut authors: Vec<LogAuthor> = counts
        .into_iter()
        .map(|((name, email), commit_count)| LogAuthor { name, email, commit_count })
        .collect();
    authors.sort_by(|a, b| {
        b.commit_count
            .cmp(&a.commit_count)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.email.to_lowercase().cmp(&b.email.to_lowercase()))
    });
    authors.truncate(500);
    Ok(authors)
}
