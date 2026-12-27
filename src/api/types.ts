export type AppLocale = "zh-CN" | "en-US";
export type CommitMode = "checkbox" | "stage";
export type ResetMode = "soft" | "mixed" | "hard";
export type RebaseAction = "pick" | "reword" | "squash" | "fixup" | "drop";
export type BatchStatus = "ready" | "succeeded" | "needsReview" | "failed" | "skipped" | "cancelled" | "unknown";
export type ChangeKind =
  | "unmodified" | "modified" | "added" | "deleted" | "renamed"
  | "copied" | "typeChanged" | "untracked" | "conflicted";

export interface FileChangeEntry {
  path: string; origPath: string | null; indexStatus: ChangeKind; worktreeStatus: ChangeKind;
  isStaged: boolean; isUnstaged: boolean; isMixed: boolean; isUntracked: boolean;
  isIgnored?: boolean; isConflict: boolean;
}

export interface RepoStatus {
  branchOid: string | null; branchHead: string; detached: boolean; unborn: boolean;
  upstream: string | null; ahead: number; behind: number; ongoingOp: string; entries: FileChangeEntry[];
  stateFingerprint?: string;
}

export interface RepoIdentity {
  repoId: string; worktreeId: string; commonDir: string; gitDir: string; worktreeRoot: string;
  displayName: string; isLinkedWorktree: boolean; isBare: boolean; ongoingOp: string;
}

export interface RepoSnapshot {
  branchHead: string; detached: boolean; unborn: boolean; upstream: string | null;
  ahead: number; behind: number; changedCount: number; untrackedCount: number; conflictCount: number;
  lastCommitOid: string | null; lastCommitSubject: string | null; lastCommitTime: number | null;
  ongoingOp: string; available: boolean; unavailableReason: string | null; snapshotTruncated: boolean;
}

export interface RepositoryRecord {
  worktreeId: string; repoId: string; path: string; displayName: string;
  trusted: boolean; isFavorite: boolean; watchLive: boolean;
  lastCheckedAt: number | null; snapshot: RepoSnapshot | null; updatedAt: number;
}

export interface RepoOverviewItem { record: RepositoryRecord; isActive: boolean; watchDegraded: string | null; }

export interface FeedbackReport {
  environment: string;
  log: string;
  count: number;
  truncated: boolean;
  through: number;
  issueUrl: string;
  issueWithLogUrl: string;
  included: number;
}

export interface ViewStateRecord {
  activeTab: string | null; selectedCommitOid: string | null; logScrollTop: number;
  selectedParentIndex?: number; selectedCommitRow?: number | null;
  filterSince?: string | null; filterUntil?: string | null;
  filterText: string | null; filterBranch: string | null; filterAuthor: string | null; filterPath: string | null;
  filterMatchCase: boolean; filterUseRegex?: boolean;
  checkedPaths: Record<string, string[]>;
  checkedLines?: Record<string, Record<string, number[]>>;
  checkedFingerprint: string | null; commitModeOverride: CommitMode | null;
  paneLeftPct: number | null; paneRightPct: number | null;
}

export interface DraftRecord { worktreeId: string; branchName: string; message: string; amend: boolean; updatedAt: number; }

export interface AppSettings {
  theme: "dark" | "light"; defaultCommitMode: CommitMode; singleClickPreview: boolean;
  logPageSize: number; showTagNames: boolean; compactRefs?: boolean; alignRefLabels?: boolean;
  preferCommitDate?: boolean; detailLayout?: "right" | "bottom"; highlightCherryPicked?: boolean;
  syntaxHighlighting?: boolean; showWhitespace?: boolean; externalDiffTool?: string;
  keybindings: Record<string, string>; locale?: AppLocale;
  preferredCredentialStore?: "os_manager" | "vault" | string;
}

export interface GpgConfig { commitGpgSign: boolean; signingKey: string; gpgFormat: string; gpgProgram: string; gpgAvailable: boolean; }
export interface RepoUserIdentityConfig {
  localName: string | null;
  localEmail: string | null;
  globalName: string | null;
  globalEmail: string | null;
  effectiveName: string | null;
  effectiveEmail: string | null;
  nameSource: "local" | "global" | "inherited" | "unset" | string;
  emailSource: "local" | "global" | "inherited" | "unset" | string;
}
export interface UpdateRepoUserIdentityInput {
  name: string;
  email: string;
}
export interface GitHookSummary {
  name: string;
  category: "commit" | "push" | "workflow" | "other" | string;
  exists: boolean;
  enabled: boolean;
  hasSample: boolean;
  isStandard: boolean;
  sizeBytes: number;
  path: string;
}
export interface RepoHooksOverview {
  localHooksPath: string | null;
  globalHooksPath: string | null;
  effectiveHooksPath: string | null;
  hooksPathSource: "local" | "global" | "inherited" | "default" | string;
  resolvedHooksDir: string;
  dirExists: boolean;
  insideWorktree: boolean;
  externalUntrustedBlocked: boolean;
  trusted: boolean;
  hooks: GitHookSummary[];
}
export interface GitHookDetail {
  name: string;
  exists: boolean;
  enabled: boolean;
  hasSample: boolean;
  content: string;
  sampleContent: string | null;
  path: string;
}
export interface RemoteReviewUrl { provider: string; repoUrl: string; compareUrl: string; }
export interface RemoteInfo { name: string; fetchUrl: string | null; pushUrl: string | null; }
export interface FetchOutcome { remote: string; summary: string; }
export interface RevisionComparison { baseOid: string; targetOid: string; baseLabel: string; targetLabel: string; commits: CommitRow[]; files: AffectedFile[]; }
export interface SnapshotDetail { worktreeId: string; status: RepoStatus; recentCommits: CommitRow[]; }
export interface CommitMessageHistoryEntry { id: number; worktreeId: string; message: string; createdAt: number; }
export interface OperationLogRecord { id: number; repoId: string; worktreeId: string; action: string; status: string; summary: string; createdAt: number; }

export interface DiagnosticsSnapshot {
  openRepoCount: number; liveWatchCount: number; activeWatcherCount: number; activeTaskCount: number;
  logCacheBytes: number; diffCacheBytes: number; viewGen: number; dbPath: string;
}
export interface OpenWorkspaceResult { repositories: RepoOverviewItem[]; settings: AppSettings; diagnostics: DiagnosticsSnapshot; }

export interface RecoveryRecord {
  id: string; repoId: string; worktreeId: string; mode: CommitMode; oldHead: string | null;
  expectedTree: string; originalIndexSha256: string; selectedPaths: string[];
  newHead: string | null; newTree: string | null; status: string; details: string | null;
}
export interface RecoveryDiagnosis { recordId: string; canSyncIndex: boolean; alreadyCommitted: boolean; reason: string; }

export interface FocusRepoResult {
  identity: RepoIdentity; record: RepositoryRecord; viewGen: number;
  viewState: ViewStateRecord; draft: DraftRecord | null; pendingRecoveries: RecoveryRecord[];
}

export interface BranchInfo {
  name: string; fullRef: string; isRemote: boolean; isCurrent: boolean; oid: string;
  upstream: string | null; ahead: number; behind: number; lastCommitTime: number;
}

export interface LogFilter {
  text: string | null; branch: string | null; author: string | null; path: string | null;
  since: string | null; until: string | null; matchCase: boolean; useRegex?: boolean;
}
export interface LogAuthor {
  name: string;
  email: string;
  commitCount: number;
}

export interface RefDecoration { name: string; kind: "head" | "localBranch" | "remoteBranch" | "tag"; }
export interface GraphEdge { fromCol: number; toCol: number; color: number; }
export interface GraphRow {
  column: number; color: number; hasIncoming?: boolean;
  laneCountBefore: number; laneCountAfter: number; passThrough: GraphEdge[]; mergeLines: GraphEdge[];
}

export interface CommitRow {
  oid: string; shortOid: string; parents: string[]; authorName: string; authorEmail: string;
  authorTime: number; committerTime: number; subject: string; refs: RefDecoration[]; graph: GraphRow;
}
export interface LogChunk {
  taskId: string; queryId: string; viewGen: number; commits: CommitRow[];
  hasMore: boolean; totalEmitted: number; done: boolean;
}
export interface AffectedFile { path: string; oldPath: string | null; status: string; }
export interface CommitDetail {
  oid: string; shortOid: string; parents: string[]; parentIndex: number;
  authorName: string; authorEmail: string; authorTime: number; committerName: string;
  committerTime: number; subject: string; body: string; branches: string[]; files: AffectedFile[];
}

export type DiffTarget =
  | { kind: "worktreeVsHead"; path: string }
  | { kind: "indexVsHead"; path: string }
  | { kind: "worktreeVsIndex"; path: string }
  | { kind: "untracked"; path: string }
  | { kind: "commitVsParent"; commitOid: string; parentOid: string | null; path: string }
  | { kind: "revisionRange"; baseOid: string; targetOid: string; path: string };

export interface DiffLine { kind: "context" | "add" | "delete"; oldLine: number | null; newLine: number | null; text: string; noNewline?: boolean; }
export interface DiffHunk { id: string; header: string; oldStart: number; oldLines: number; newStart: number; newLines: number; lines: DiffLine[]; rawHunk?: string; }
export interface DiffResult {
  path: string; target: DiffTarget; readOnly: boolean; isBinary: boolean; isTruncated: boolean;
  truncateReason: string | null; fileSizeBytes: number; lineCount: number;
  isNewFile: boolean; isDeletedFile: boolean; fileHeader: string; hunks: DiffHunk[];
}
export interface DiffChunk { taskId: string; viewGen: number; result: DiffResult; }

export type PathSelection =
  | { kind: "wholeFile"; path: string }
  | { kind: "hunks"; path: string; hunkIds: string[] }
  | { kind: "lines"; path: string; lineSelections: Record<string, number[]> };

export interface GitOpResult { status: "succeeded" | "conflict"; ongoingOp: string; conflictedFiles: string[]; summary: string; }
export interface ConflictSides {
  version: string;
  path: string; ongoingOp: string; swappedByRebase: boolean; baseLabel: string; oursLabel: string; theirsLabel: string;
  baseContent: string | null; oursContent: string | null; theirsContent: string | null; workingContent: string;
}
export type ConflictResolution = { kind: "acceptOurs" } | { kind: "acceptTheirs" } | { kind: "saveContent"; content: string };

export interface StashEntry { reference: string; oid: string; message: string; branch?: string | null; subject?: string; createdAt: number; }
export interface StashFileItem { path: string; oldPath: string | null; status: string; isUntracked: boolean; }
export interface StashDetail { reference: string; oid: string; baseOid: string; untrackedOid: string | null; files: StashFileItem[]; }
export interface StashApplyOutcome { hadConflicts: boolean; stashPreserved: boolean; conflictedFiles: string[]; summary: string; }
export interface ShelvedUntrackedFile { path: string; contentHex: string; }
export interface ShelfSummary { id: string; worktreeId: string; name: string; filePaths: string[]; createdAt: number; }
export interface ShelfEntry extends ShelfSummary { indexPatch: string | null; patchText: string; untrackedFiles: ShelvedUntrackedFile[]; }
export interface ChangelistRecord { id: string; worktreeId: string; name: string; isDefault: boolean; files: string[]; updatedAt: number; }
export interface TagInfo { name: string; oid: string; shortOid: string; message: string; createdAt: number; }
export interface BlameLine { lineNo: number; oid: string; shortOid: string; author: string; authorTime: number; summary: string; text: string; }
export interface BatchCommitTarget { worktreeId: string; mode: CommitMode; message: string; }
export interface PlannedFileSummary { path: string; scope: string; hunkCount: number | null; }
export interface CommitPlanData {
  mode: CommitMode; repoId: string; worktreeId: string; message: string;
  amend: boolean; noVerify?: boolean; selections: PathSelection[]; previewFiles: PlannedFileSummary[];
}
export interface PushPreview { headOid: string;
  endpointId: string;
  outgoingCount: number;
  remote: string; localBranch: string; remoteBranch: string; outgoingCommits: string[];
  hasUpstream: boolean; expectedRemoteOid: string | null; canForceWithLease: boolean; targetCommitOid: string | null;
}
export interface ResetPreview { planId: string;
  totalCommits: number;
  targetOid: string; targetShortOid: string; targetSubject: string; currentHead: string | null;
  branchName: string; commitsToMove: CommitRow[]; dirtyFileCount: number; untrackedFileCount: number;
}
export interface UncommitOutcome { previousOid: string; previousShortOid: string; previousMessage: string; newHead: string | null; }
export interface RebaseTodoItem { oid: string; shortOid: string; subject: string; action: RebaseAction; newMessage: string | null; }
export interface InteractiveRebasePlan { planId: string; baseOid: string; baseShortOid: string; isRootBase: boolean; headOid: string; items: RebaseTodoItem[]; hasMerges: boolean; }
export interface WorktreeInfo {
  path: string; headOid: string | null; branch: string | null; isMain: boolean; isBare: boolean;
  isDetached: boolean; isLocked: boolean; lockReason: string | null; isPrunable: boolean; prunableReason: string | null;
}
export interface SubmoduleInfo { path: string; oid: string; status: string; describe: string | null; }
export interface RepoCapabilities {
  isShallow: boolean; isBare: boolean; isLinkedWorktree: boolean; sparseCheckoutEnabled: boolean;
  sparsePatterns: string[]; submodules: SubmoduleInfo[]; lfsDetected: boolean; lfsAvailable: boolean; lfsTrackedCount: number;
}
export interface LfsFileInfo { oid: string; path: string; downloaded: boolean; }
export interface TreeEntry { path: string; name: string; kind: string; oid: string; mode: string; size: number | null; }
export interface BlobPreview { path: string; rev: string; isBinary: boolean; isTruncated: boolean; sizeBytes: number; content: string; }
export interface BatchPreflightItem {
  worktreeId: string; displayName: string; branch: string; remote: string | null; status: BatchStatus; reason: string | null;
  previewFiles?: string[]; totalFiles?: number;
}
export interface BatchAuthChallenge { host: string; protocol: string; method: string; repoPath?: string | null; }
export type AuthKind = "fine_grained_pat" | "classic_pat" | "password" | "ssh";
export type CredentialStorageMode = "vault" | "session" | "os_manager";
export interface VaultStatus {
  initialized: boolean;
  unlocked: boolean;
  entryCount: number | null;
  vaultPath: string;
}
export interface VaultImportResult {
  importedCount: number | null;
  locked: boolean;
  status: VaultStatus;
}
export interface AccountProfileView {
  id: string; label: string; protocol: string; host: string; username: string;
  pathScope: string | null; authKind: AuthKind | string;
  storedInOsManager: boolean; storedInVault: boolean; hasSessionSecret: boolean; createdAt: number; updatedAt: number;
}
export interface SaveAccountProfileInput {
  id?: string | null; label: string; protocol?: string | null; host: string; username: string;
  pathScope?: string | null; authKind?: AuthKind | string | null; secret?: string | null;
  rememberInOsManager?: boolean | null; storageMode?: CredentialStorageMode | null; vaultPassword?: string | null;
  bindWorktreeId?: string | null;
}
export interface RepoCredentialConfig {
  remoteName: string | null; remoteUrl: string | null; protocol: string; host: string;
  repoPath: string | null; useHttpPathLocal: boolean | null; useHttpPathEffective: boolean;
  credentialHelpers: string[];
}
export interface RepoCredentialState {
  config: RepoCredentialConfig;
  boundAccountId: string | null; boundAccountLabel: string | null; boundUsername: string | null;
  boundAccountInVault: boolean; vaultLocked: boolean;
  hasActiveSessionCredential: boolean; activeSessionUsername: string | null;
}
export interface GitHubRepoRef { host: string; owner: string; repo: string; remoteName: string; }
export interface BranchCommitSummary { shortOid: string; subject: string; }
export interface ForkWorkflowStatus {
  targetRepo: GitHubRepoRef; forkRepo: GitHubRepoRef | null; isForkWorkflow: boolean;
  currentBranch: string; detached: boolean; isDefaultBranch: boolean;
  upstreamRemote: string | null; defaultBaseBranch: string; baseRef: string;
  aheadOfBase: number; behindBase: number; headPushedToOrigin: boolean;
  workingTreeDirty: boolean; branchCommits: BranchCommitSummary[];
}
export interface GitHubPullRequestItem {
  number: number; title: string; state: string; draft: boolean; merged: boolean;
  htmlUrl: string; author: string; headLabel: string; headRef: string; baseRef: string;
  labels: string[]; createdAt: string; updatedAt: string; body: string;
}
export interface PullRequestListResult {
  repoFullName: string; items: GitHubPullRequestItem[]; authenticatedAs: string | null; hasMore: boolean;
}
export type ReviewFilter = "open" | "closed" | "merged" | "all";
export interface CreatePullRequestInput {
  title: string; body: string; base: string; head?: string | null; draft: boolean;
}
export interface CreatedPullRequest {
  number: number; title: string; htmlUrl: string; state: string; draft: boolean;
}
export interface BatchItemOutcome { worktreeId: string; displayName: string; status: BatchStatus; message: string; canRetry: boolean; auth?: BatchAuthChallenge | null; }
export interface OperationPlanSummary {
  planId: string; kind: "commit" | "push" | "updateFf" | "batchFetch" | "batchCheckout" | "batchCommit" | "batchPush";
  worktreeId: string | null; commitPreview: CommitPlanData | null; andPush: boolean;
  pushPreview: PushPreview | null; batchPreflight: BatchPreflightItem[]; trusted: boolean; warnings: string[];
}
export interface CommitOutcome {
  newHead: string; shortHead: string; newTree: string; committedPaths: string[];
  mode: CommitMode; recoveryId: string; syncedIndex: boolean; warning: string | null;
}
export interface PushOutcome { remote: string; branch: string; summary: string; }
export interface UpdateOutcome { updated: boolean; oldHead: string | null; newHead: string | null; summary: string; }
export interface PlanProgressEvent {
  taskId: string; planId: string; stage: string; commitOutcome: CommitOutcome | null;
  pushOutcome: PushOutcome | null; updateOutcome: UpdateOutcome | null;
  batchItems: BatchItemOutcome[]; pushPendingAfterCommit: PushPreview | null; error: string | null; finished: boolean;
}
export type WatchChangeResult =
  | { kind: "updated"; watchedIds: string[] }
  | { kind: "limitReached"; limit: number; currentWatched: RepositoryRecord[] };
