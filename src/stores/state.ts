import { computed, reactive } from "vue";
import { hasTauriRuntime } from "../api/tauri";
import type {
  AppLocale, AppSettings, BatchItemOutcome, BlameLine, BlobPreview, BranchInfo, ChangelistRecord, CommitDetail,
  CommitMessageHistoryEntry, CommitMode, CommitRow, ConflictSides, DiagnosticsSnapshot, DiffResult, DiffTarget,
  FileChangeEntry, InteractiveRebasePlan, LogAuthor, LogFilter, OperationLogRecord, OperationPlanSummary, PushPreview,
  RebaseAction, RecoveryDiagnosis, RecoveryRecord, RemoteInfo, RepoCapabilities, RepoIdentity, RepoOverviewItem,
  RepoStatus, RepoUserIdentityConfig, ResetPreview, RevisionComparison, ShelfEntry, ShelfSummary, SnapshotDetail, StashEntry, TagInfo,
  TreeEntry, WorktreeInfo,
} from "../api/types";

interface BaseTab { id: string; title: string; }
export interface AsyncTab extends BaseTab { loading: boolean; error: string | null; }
export interface OpenDiffTab extends AsyncTab { tabKind: "diff"; target: DiffTarget; diff: DiffResult | null; source: "changes" | "commitDetail"; }
export interface OpenConflictTab extends AsyncTab { tabKind: "conflict"; path: string; sides: ConflictSides | null; }
export interface OpenHistoryTab extends AsyncTab { tabKind: "history"; path: string; commits: CommitRow[]; }
export interface OpenBlameTab extends AsyncTab { tabKind: "blame"; path: string; rev: string | null; lines: BlameLine[]; }
export interface OpenCombinedDiffTab extends AsyncTab {
  tabKind: "combinedDiff"; targets: DiffTarget[]; diffs: DiffResult[]; truncatedTargetCount?: number;
}
export interface OpenTreeTab extends AsyncTab {
  tabKind: "tree"; rev: string; label: string; currentDir: string; entries: TreeEntry[]; selectedBlob: BlobPreview | null; blobLoading: boolean;
}
export interface OpenBlockHistoryTab extends AsyncTab {
  tabKind: "blockHistory"; path: string; startLine: number; endLine: number; rev: string | null; commits: CommitRow[];
}
export interface OpenBlankDiffTab extends BaseTab { tabKind: "blankDiff"; }
export interface OpenLogTab extends BaseTab {
  tabKind: "log"; filter: LogFilter; commits: CommitRow[]; queryId: string | null;
  hasMore: boolean; capped?: boolean; totalEmitted: number; loading: boolean; scrollTop: number;
}
export type CenterTab =
  | OpenDiffTab | OpenConflictTab | OpenHistoryTab | OpenBlameTab | OpenCombinedDiffTab
  | OpenTreeTab | OpenBlockHistoryTab | OpenBlankDiffTab | OpenLogTab;

export interface ModalState {
  kind:
    | "none" | "operationPreview" | "pushPending" | "batchFetch" | "batchWrite" | "watchLimit"
    | "recovery" | "settings" | "initRepo" | "cloneRepo" | "newBranch" | "renameBranch"
    | "deleteBranch" | "checkoutRemote" | "remotes" | "stashSave" | "shelve" | "shelfPreview"
    | "createTag" | "confirmRevert" | "resetPreview" | "interactiveRebase" | "rewordCommit"
    | "worktrees" | "confirmClearStash" | "applyPatch" | "importPatchShelf" | "changelistModal"
    | "renameShelf" | "githubPr" | "feedback";
  plan?: OperationPlanSummary | null;
  planRequest?: Record<string, unknown> | null;
  pushPending?: { worktreeId: string; viewGen: number; branch: string | null; preview: PushPreview | null; newCommitOid: string; setUpstream: boolean; noVerify?: boolean; pushError?: string | null } | null;
  batchOutcomes?: BatchItemOutcome[];
  batchRows?: OperationPlanSummary["batchPreflight"];
  batchExecuted?: boolean;
  executing?: boolean;
  reviewNote?: string;
  batchRunning?: boolean;
  batchWriteMode?: "checkout" | "commit" | "push";
  batchTargetIds?: string[];
  watchTargetId?: string;
  watchCandidates?: RepoOverviewItem["record"][];
  recoveries?: [RecoveryRecord, RecoveryDiagnosis][];
  branchStartPoint?: string | null;
  targetBranchName?: string | null;
  remoteList?: RemoteInfo[];
  targetPaths?: string[];
  shelfEntry?: ShelfEntry | null;
  tagTargetOid?: string | null;
  resetPreview?: ResetPreview | null;
  interactiveRebasePlan?: InteractiveRebasePlan | null;
  rebasePresetOverrides?: Record<string, RebaseAction> | null;
  rewordTarget?: { oid: string; subject: string } | null;
  worktreesTab?: "worktrees" | "special";
  changelistAction?: "create" | "rename";
  changelistId?: string;
  changelistName?: string;
  targetShelfId?: string;
  targetShelfName?: string;
  settingsSection?: "git" | "hooks" | "log" | "signing" | "accounts" | "appearance" | "shortcuts" | "storage";
  prTab?: "list" | "create";
  errorText?: string | null;
  errorCode?: string | null;
}

export const DEFAULT_FILTER = (): LogFilter => ({
  text: null, branch: null, author: null, path: null, since: null, until: null, matchCase: false, useRegex: false,
});

export const state = reactive({
  tauriAvailable: hasTauriRuntime(), loadingWorkspace: false, repositories: [] as RepoOverviewItem[],
  activeWorktreeId: null as string | null, activeIdentity: null as RepoIdentity | null,
  viewMode: "single" as "single" | "overview", viewGen: 0, status: null as RepoStatus | null,
  expandedUntrackedDirs: {} as Record<string, FileChangeEntry[]>, branches: [] as BranchInfo[],
  logCommits: [] as CommitRow[], logQueryId: null as string | null, logHasMore: false, logCapped: false, logTotalEmitted: 0,
  logLoading: false, logScrollTop: 0, logScrollRestoreTick: 0, logFilter: DEFAULT_FILTER(),
  selectedCommitOid: null as string | null, selectedParentIndex: 0, commitDetail: null as CommitDetail | null,
  commitDetailLoading: false, centerTabs: [] as CenterTab[], activeCenterTabId: "log",
  selectedChangePath: null as string | null, selectedChangeSection: "changes" as "changes" | "staged" | "unstaged" | "untracked",
  groupChangesByTree: true, checkedFiles: {} as Record<string, boolean>, checkedHunks: {} as Record<string, string[]>,
  checkedLines: {} as Record<string, Record<string, number[]>>, stashes: [] as StashEntry[], shelves: [] as ShelfSummary[],
  changelists: [] as ChangelistRecord[], tags: [] as TagInfo[], cherryPickedOids: {} as Record<string, boolean>,
  repoCapabilities: null as RepoCapabilities | null, worktrees: [] as WorktreeInfo[],
  leftSubTab: "changes" as "changes" | "stash" | "shelf", commitMessage: "", amendMode: false, commitNoVerify: false,
  repoUserIdentity: null as RepoUserIdentityConfig | null,
  logAuthors: [] as LogAuthor[],
  logAuthorsLoading: false,
  logAuthorsWorktreeId: null as string | null,
  savedNonAmendDraft: null as string | null, commitModeOverrides: {} as Record<string, CommitMode>,
  batchSelectedIds: {} as Record<string, boolean>, expandedOverviewIds: {} as Record<string, boolean>,
  activeTaskId: null as string | null, activeTaskLabel: null as string | null, lastRefreshLabel: "尚未刷新",
  bannerError: null as string | null, bannerNotice: null as string | null, staleActiveSummary: false,
  settings: {
    theme: "dark", defaultCommitMode: "checkbox", singleClickPreview: false, logPageSize: 200,
    showTagNames: true, compactRefs: false, alignRefLabels: false, preferCommitDate: false,
    detailLayout: "right", highlightCherryPicked: false, syntaxHighlighting: true,
    showWhitespace: false, externalDiffTool: "", keybindings: {}, locale: "zh-CN" as AppLocale,
    preferredCredentialStore: "os_manager",
  } as AppSettings,
  paneLeftPct: 20, paneRightPct: 23, leftPaneOpen: true, rightPaneOpen: true, branchesSidebarOpen: false,
  includeIgnored: false, commitMessageHistory: [] as CommitMessageHistoryEntry[],
  operationLogs: [] as OperationLogRecord[], consoleOpen: false, comparison: null as RevisionComparison | null,
  selectedCommitOids: [] as string[], newCommitsAvailable: false, expandedOverviewDetails: {} as Record<string, SnapshotDetail>,
  diagnostics: null as DiagnosticsSnapshot | null, modal: { kind: "none" } as ModalState,
  triggerFocusMessageTick: 0, triggerFocusSearchTick: 0, triggerGoToRefTick: 0, triggerDiffSearchTick: 0,
});

export const activeRepoItem = computed(() => state.repositories.find((r) => r.record.worktreeId === state.activeWorktreeId) ?? null);
export const effectiveCommitMode = computed<CommitMode>(() => (state.activeWorktreeId && state.commitModeOverrides[state.activeWorktreeId]) || state.settings.defaultCommitMode);
export const activeCenterTab = computed<CenterTab | null>(() => state.activeCenterTabId === "log" ? null : (state.centerTabs.find((t) => t.id === state.activeCenterTabId) ?? null));
export const activeDiffTab = computed<OpenDiffTab | null>(() => { const t = activeCenterTab.value; return t && t.tabKind === "diff" ? t : null; });

export const baseNameOf = (p: string) => p.split("/").pop() ?? p;
export const isStaleError = (err: unknown) => Boolean(err && typeof err === "object" && (err as { code?: string }).code === "STALE_VIEW_GEN");

export const applyTheme = (theme: "dark" | "light") => {
  if (typeof document !== "undefined") document.documentElement.setAttribute("data-theme", theme);
  if (state.tauriAvailable) {
    void import("@tauri-apps/api/window")
      .then(async ({ getCurrentWindow }) => {
        const win = getCurrentWindow();
        await Promise.allSettled([
          win.setTheme(theme),
          win.setBackgroundColor(theme === "light" ? "#e9eaee" : "#26282c"),
        ]);
      })
      .catch(() => { /* ignored outside Tauri window */ });
  }
};

export function extractMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err && typeof err === "object" && "message" in err && typeof (err as { message?: unknown }).message === "string") return (err as { message: string }).message;
  return String(err);
}

export const setError = (err: unknown) => { state.bannerError = extractMessage(err); };

export function clampMenuPos(x: number, y: number, w = 210, h = 340) {
  return typeof window === "undefined" ? { x, y } : { x: Math.max(8, Math.min(x, window.innerWidth - w)), y: Math.max(8, Math.min(y, window.innerHeight - h)) };
}
