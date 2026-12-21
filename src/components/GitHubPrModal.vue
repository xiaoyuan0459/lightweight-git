<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { api } from "../api/tauri";
import type { GitHubPullRequestItem } from "../api/types";
import { t } from "../i18n/index";
import { openAccountsSettings } from "../stores/accounts";
import { openRemoteReviewInBrowser } from "../stores/plans";
import {
  createPullRequest, loadForkWorkflowStatus, loadPullRequests, prState, syncWithUpstream,
} from "../stores/pr";
import { state } from "../stores/state";
import {
  buildStructuredPrBody, composeConventionalTitle, CONVENTIONAL_TYPES, draftPrFromCommits,
  validateConventionalTitle, type ConventionalType,
} from "../utils/prFormat";
import Icons from "./Icons.vue";
import UiDialog from "./ui/UiDialog.vue";

const activeTab = ref<"list" | "create">(state.modal.prTab ?? "list");
const bodyMode = ref<"structured" | "markdown">("structured");

const titleType = ref<ConventionalType>("feat");
const titleScope = ref("");
const titleBreaking = ref(false);
const titleSubject = ref("");
const finalTitle = ref("");
const baseBranch = ref("main");
const headOverride = ref("");
const draftPr = ref(false);

const structured = reactive({
  why: "",
  what: "",
  impact: "",
  testing: "",
});
const markdownBody = ref("");

const titleValidation = computed(() => validateConventionalTitle(finalTitle.value));
const fork = computed(() => prState.forkStatus);
const isGitLab = computed(() => fork.value?.targetRepo.host === "gitlab.com");
const filters = computed(() => isGitLab.value ? (["open","merged","closed","all"] as const) : (["open","closed","all"] as const));

const targetBadge = computed(() => {
  if (prState.repoFullName) return prState.repoFullName;
  if (fork.value) return `${fork.value.targetRepo.owner}/${fork.value.targetRepo.repo}`;
  return t("pr.modalTitle");
});

function syncTitleFromBuilder() {
  finalTitle.value = composeConventionalTitle(titleType.value, titleScope.value, titleSubject.value, titleBreaking.value);
}

function autoFillFromCommits() {
  if (!fork.value) return;
  const drafted = draftPrFromCommits(fork.value.branchCommits, fork.value.currentBranch);
  titleType.value = drafted.type;
  titleScope.value = drafted.scope;
  titleSubject.value = drafted.subject;
  syncTitleFromBuilder();
  if (drafted.what && !structured.what.trim()) {
    structured.what = drafted.what;
  }
  if (bodyMode.value === "markdown") {
    markdownBody.value = buildStructuredPrBody(structured, t("pr.templateBody"));
  }
}

function switchBodyMode(next: "structured" | "markdown") {
  if (next === "markdown" && bodyMode.value === "structured") {
    markdownBody.value = buildStructuredPrBody(structured, t("pr.templateBody"));
  }
  bodyMode.value = next;
}

async function initData() {
  const wt = state.activeWorktreeId;
  if (!wt) return;
  const forkRes = await loadForkWorkflowStatus(wt);
  if (forkRes) {
    void loadPullRequests(wt, prState.stateFilter);
    baseBranch.value = forkRes.defaultBaseBranch || "main";
    if (!finalTitle.value.trim()) {
      autoFillFromCommits();
    }
  }
}

watch(
  () => [state.modal.kind, state.modal.prTab, state.activeWorktreeId] as const,
  ([kind, tab]) => {
    if (kind !== "githubPr") return;
    if (tab) activeTab.value = tab;
    void initData();
  },
  { immediate: true },
);

function statusPillLabel(pr: GitHubPullRequestItem): string {
  if (pr.merged) return t("pr.stateMerged");
  if (pr.draft) return t("pr.stateDraft");
  return pr.state === "closed" ? t("pr.stateClosed") : t("pr.stateOpen");
}

function statusPillClass(pr: GitHubPullRequestItem): string {
  if (pr.merged) return "merged";
  if (pr.draft) return "draft";
  return pr.state === "closed" ? "closed" : "open";
}

function openUrl(url: string) {
  if (state.tauriAvailable) void api.openExternalUrl(url);
}

function jumpToAccounts() {
  openAccountsSettings();
}

async function onCreateSubmit() {
  if (!state.activeWorktreeId || prState.creatingPr || !titleValidation.value.valid) return;
  const body =
    bodyMode.value === "markdown"
      ? markdownBody.value
      : buildStructuredPrBody(structured, t("pr.templateBody"));
  const wt = state.activeWorktreeId, gen = state.viewGen;
  const created = await createPullRequest(wt, {
    title: finalTitle.value.trim(),
    body,
    base: baseBranch.value.trim() || "main",
    head: headOverride.value.trim() || null,
    draft: draftPr.value,
  });
  if (created && state.activeWorktreeId === wt && state.viewGen === gen) {
    await loadForkWorkflowStatus(wt);
  }
}

function close() {
  state.modal = { kind: "none" };
}
</script>

<template>
  <UiDialog :open="state.modal.kind === 'githubPr'" :title="isGitLab ? 'GitLab · Merge Requests' : t('pr.modalTitle')" :width="780" :height="580" no-body-padding @close="close">
    <div class="pr-shell">
      <div class="pr-topbar">
        <div class="pr-topbar-left">
          <span class="repo-badge mono"><Icons name="pull-request" :size="13" /> {{ targetBadge }}</span>
          <span v-if="prState.authenticatedAs" class="auth-pill ok">{{ t("pr.authedAs", { user: prState.authenticatedAs }) }}</span>
          <span v-else class="auth-pill muted">{{ t("pr.unauthedHint") }}</span>
        </div>
        <div class="pr-topbar-right">
          <button type="button" class="btn btn-sm" @click="jumpToAccounts">{{ t("pr.manageAccounts") }}</button>
          <button type="button" class="btn btn-sm" @click="openRemoteReviewInBrowser()">{{ t("pr.openBrowserCompare") }}</button>
        </div>
      </div>

      <div class="pr-tabs">
        <button type="button" class="pr-tab" :class="{ active: activeTab === 'list' }" @click="activeTab = 'list'">
          <span>{{ isGitLab ? "Merge Requests" : t("pr.tabList") }}</span>
          <span v-if="prState.items.length > 0" class="tab-count">{{ prState.items.length }}</span>
        </button>
        <button type="button" class="pr-tab" :class="{ active: activeTab === 'create' }" @click="activeTab = 'create'">
          <span>{{ t(isGitLab ? "mr.create" : "pr.tabCreate") }}</span>
        </button>
      </div>

      <div class="pr-body">
        <template v-if="activeTab === 'list'">
          <div class="list-controls">
            <div class="filter-pills">
              <button
                v-for="f in filters"
                :key="f"
                type="button"
                class="filter-pill"
                :class="{ active: prState.stateFilter === f }"
                :disabled="prState.listLoading || prState.forkLoading || !fork"
                @click="loadPullRequests(state.activeWorktreeId, f)"
              >
                {{ f === "open" ? t("pr.filterOpen") : f === "closed" ? t("pr.filterClosed") : f === "merged" ? t("pr.stateMerged") : t("pr.filterAll") }}
              </button>
            </div>
            <button
              type="button"
              class="btn btn-sm"
              :disabled="prState.listLoading || prState.forkLoading"
              @click="initData"
            >
              {{ prState.listLoading ? t("common.loading") : t("common.refresh") }}
            </button>
          </div>

          <div v-if="prState.page > 1 || prState.hasMore" class="list-controls">
            <button type="button" class="btn btn-sm" :disabled="prState.listLoading || prState.page <= 1" @click="loadPullRequests(state.activeWorktreeId, prState.stateFilter, prState.page - 1)">{{ t("pr.previous") }}</button>
            <span>{{ t("pr.page", { page: prState.page }) }}</span>
            <button type="button" class="btn btn-sm" :disabled="prState.listLoading || !prState.hasMore" @click="loadPullRequests(state.activeWorktreeId, prState.stateFilter, prState.page + 1)">{{ t("pr.next") }}</button>
          </div>
          <div v-if="prState.listLoading || prState.forkLoading" class="state-box muted">{{ t("pr.loadingList") }}</div>
          <div v-else-if="prState.forkError" class="err-box">{{ prState.forkError }}</div>
          <div v-else-if="prState.listError" class="err-block">
            <div class="err-box">{{ prState.listError }}</div>
            <div class="err-hint">
              <span>{{ t(isGitLab ? "mr.hint" : "pr.permissionHint") }}</span>
              <button type="button" class="btn btn-sm" @click="loadPullRequests(state.activeWorktreeId, prState.stateFilter)">{{ t("common.retry") }}</button>
            </div>
          </div>
          <div v-else-if="prState.items.length === 0" class="state-box muted">{{ t("pr.emptyList") }}</div>

          <div v-else class="pr-list">
            <div v-for="pr in prState.items" :key="pr.number" class="pr-row">
              <div class="pr-row-main">
                <div class="pr-row-head">
                  <span class="pr-state" :class="statusPillClass(pr)">{{ statusPillLabel(pr) }}</span>
                  <span class="pr-title">{{ pr.title }}</span>
                </div>
                <div class="pr-row-meta mono">
                  {{ t(isGitLab ? "mr.listMeta" : "pr.listMeta", { number: pr.number, author: pr.author, head: pr.headLabel || pr.headRef, base: pr.baseRef }) }}
                </div>
                <details v-if="pr.body" class="pr-description">
                  <summary>{{ t("pr.description") }}</summary>
                  <div>{{ pr.body }}</div>
                </details>
                <div v-if="pr.labels.length > 0" class="pr-labels">
                  <span v-for="lbl in pr.labels" :key="lbl" class="pr-label">{{ lbl }}</span>
                </div>
              </div>
              <button type="button" class="btn btn-sm" @click="openUrl(pr.htmlUrl)">{{ t("pr.openInBrowser") }}</button>
            </div>
          </div>
        </template>

        <template v-else>
          <div class="fork-card">
            <div class="card-head">
              <h4>{{ t(isGitLab ? "mr.project" : "pr.forkSectionTitle") }}</h4>
              <button
                type="button"
                class="btn btn-sm"
                :disabled="prState.forkLoading"
                @click="loadForkWorkflowStatus(state.activeWorktreeId)"
              >
                {{ prState.forkLoading ? t("common.loading") : t("common.refresh") }}
              </button>
            </div>

            <div v-if="prState.forkError" class="err-box">{{ prState.forkError }}</div>

            <template v-if="fork">
              <div class="fork-summary">
                <span class="mono strong">
                  {{
                    fork.isForkWorkflow && fork.forkRepo
                      ? t("pr.forkTopology", {
                          fork: `${fork.forkRepo.owner}/${fork.forkRepo.repo}`,
                          target: `${fork.targetRepo.owner}/${fork.targetRepo.repo}`,
                        })
                      : t("pr.directTopology", { target: `${fork.targetRepo.owner}/${fork.targetRepo.repo}` })
                  }}
                </span>
                <span class="muted mono">
                  {{ t("pr.branchAheadBehind", { branch: fork.currentBranch, baseRef: fork.baseRef, ahead: fork.aheadOfBase, behind: fork.behindBase }) }}
                </span>
              </div>
              <p class="fork-hint">{{ t(isGitLab ? "mr.hint" : "pr.forkBaseHint") }}</p>

              <div class="sync-actions">
                <template v-if="!isGitLab">
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="prState.syncing || fork.workingTreeDirty || fork.detached"
                  @click="syncWithUpstream(state.activeWorktreeId!, 'ff')"
                >
                  {{ prState.syncing ? t("pr.syncing") : t("pr.syncFf") }}
                </button>
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  :disabled="prState.syncing || fork.workingTreeDirty || fork.detached"
                  @click="syncWithUpstream(state.activeWorktreeId!, 'rebase')"
                >
                  {{ prState.syncing ? t("pr.syncing") : t("pr.syncRebase", { baseRef: fork.baseRef }) }}
                </button>
                </template>
                <button
                  type="button"
                  class="btn btn-sm"
                  :disabled="fork.branchCommits.length === 0"
                  @click="autoFillFromCommits"
                >
                  {{ t("pr.autoFillFromCommits") }}
                </button>
              </div>

              <div v-if="fork.workingTreeDirty" class="warn-box">{{ t("pr.warnDirty") }}</div>
              <div v-if="fork.isDefaultBranch" class="warn-box">{{ t("pr.warnDefaultBranch", { branch: fork.currentBranch }) }}</div>
              <div v-if="!fork.headPushedToOrigin && !fork.detached" class="warn-box">{{ t("pr.warnNotPushed") }}</div>
              <div v-if="fork.behindBase > 0" class="warn-box">{{ t("pr.warnBehind", { baseRef: fork.baseRef, count: fork.behindBase }) }}</div>
            </template>
          </div>

          <div class="composer-card">
            <div class="card-head">
              <h4>{{ t("pr.titleBuilderLabel") }}</h4>
              <span class="cc-badge" :class="titleValidation.valid ? 'ok' : 'bad'">
                {{ titleValidation.valid ? t("pr.titleValid") : t("pr.titleInvalid") }}
              </span>
            </div>

            <div class="cc-grid">
              <label class="field">
                <span>{{ t("pr.typeLabel") }}</span>
                <select v-model="titleType" class="input" @change="syncTitleFromBuilder">
                  <option v-for="ct in CONVENTIONAL_TYPES" :key="ct" :value="ct">{{ ct }}</option>
                </select>
              </label>
              <label class="field">
                <span>{{ t("pr.scopeLabel") }}</span>
                <input v-model="titleScope" class="input mono" :placeholder="t('pr.scopePlaceholder')" @input="syncTitleFromBuilder" />
              </label>
              <label class="field cc-subject">
                <span>{{ t("pr.subjectLabel") }}</span>
                <input v-model="titleSubject" class="input" :placeholder="t('pr.subjectPlaceholder')" @input="syncTitleFromBuilder" />
              </label>
              <label class="inline-check cc-break">
                <input v-model="titleBreaking" type="checkbox" @change="syncTitleFromBuilder" />
                <span>{{ t("pr.breakingLabel") }}</span>
              </label>
            </div>

            <label class="field">
              <span>{{ t("pr.finalTitleLabel") }}</span>
              <input v-model="finalTitle" class="input mono" placeholder="feat(scope): description" />
            </label>

            <div class="two-col">
              <label class="field">
                <span>{{ t("pr.baseBranchLabel") }}</span>
                <input v-model="baseBranch" class="input mono" placeholder="main" />
              </label>
              <label class="field">
                <span>{{ t("pr.headBranchLabel") }}</span>
                <input v-model="headOverride" class="input mono" :placeholder="fork?.isForkWorkflow && fork.forkRepo ? `${fork.forkRepo.owner}:${fork.currentBranch}` : (fork?.currentBranch ?? '')" />
              </label>
            </div>

            <div class="mode-row">
              <div class="filter-pills">
                <button type="button" class="filter-pill" :class="{ active: bodyMode === 'structured' }" @click="switchBodyMode('structured')">
                  {{ t("pr.modeStructured") }}
                </button>
                <button type="button" class="filter-pill" :class="{ active: bodyMode === 'markdown' }" @click="switchBodyMode('markdown')">
                  {{ t("pr.modeMarkdown") }}
                </button>
              </div>
              <label class="inline-check">
                <input v-model="draftPr" type="checkbox" />
                <span>{{ t("pr.draftCheckbox") }}</span>
              </label>
            </div>

            <div v-if="bodyMode === 'structured'" class="structured-grid">
              <label class="field">
                <span>{{ t("pr.whyLabel") }}</span>
                <textarea v-model="structured.why" class="input" rows="2" :placeholder="t('pr.whyPlaceholder')" />
              </label>
              <label class="field">
                <span>{{ t("pr.whatLabel") }}</span>
                <textarea v-model="structured.what" class="input" rows="3" :placeholder="t('pr.whatPlaceholder')" />
              </label>
              <label class="field">
                <span>{{ t("pr.impactLabel") }}</span>
                <textarea v-model="structured.impact" class="input" rows="2" :placeholder="t('pr.impactPlaceholder')" />
              </label>
              <label class="field">
                <span>{{ t("pr.testingLabel") }}</span>
                <textarea v-model="structured.testing" class="input" rows="2" :placeholder="t('pr.testingPlaceholder')" />
              </label>
            </div>
            <label v-else class="field">
              <span>{{ t("pr.bodyMarkdownLabel") }}</span>
              <textarea v-model="markdownBody" class="input mono" rows="8" />
            </label>

            <div v-if="prState.createError" class="err-box">{{ prState.createError }}</div>
            <div v-if="prState.lastCreated" class="ok-banner pr-created-banner">
              <span>{{ t(isGitLab ? "mr.created" : "pr.createdSuccessBanner", { number: prState.lastCreated.number, title: prState.lastCreated.title }) }}</span>
              <button type="button" class="btn btn-sm" @click="openUrl(prState.lastCreated!.htmlUrl)">{{ t("pr.openInBrowser") }}</button>
            </div>
          </div>
        </template>
      </div>
    </div>

    <template #footer>
      <button type="button" class="btn" @click="close">{{ t("common.close") }}</button>
      <button
        v-if="activeTab === 'create'"
        type="button"
        class="btn btn-primary"
        :disabled="prState.creatingPr || prState.forkLoading || !fork || !titleValidation.valid || !state.activeWorktreeId || !baseBranch.trim()"
        @click="onCreateSubmit"
      >
        {{ prState.creatingPr ? t("pr.creating") : t(isGitLab ? "mr.create" : "pr.submitCreate") }}
      </button>
    </template>
  </UiDialog>
</template>

<style scoped>
.pr-description { margin-top: 5px; font-size: 12px; }
.pr-description > div { white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; margin-top: 5px; }
.pr-shell { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.pr-topbar {
  padding: 10px 16px;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.pr-topbar-left, .pr-topbar-right { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.repo-badge {
  padding: 2px 8px;
  border-radius: 5px;
  background: var(--bg-selected-muted);
  border: 1px solid var(--tab-active-border);
  color: var(--accent-text);
  font-size: 12px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 5px;
}
.auth-pill { font-size: 11.5px; }
.auth-pill.ok { color: var(--status-added); }

.pr-tabs {
  display: flex;
  gap: 4px;
  padding: 8px 16px 0;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-surface);
}
.pr-tab {
  border: 1px solid transparent;
  border-bottom: none;
  background: transparent;
  color: var(--text-muted);
  padding: 6px 12px;
  border-radius: 6px 6px 0 0;
  font-size: 12.5px;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.pr-tab.active {
  background: var(--bg-window);
  border-color: var(--border-subtle);
  color: var(--text-strong);
  font-weight: 600;
}
.tab-count {
  font-size: 11px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--bg-hover-strong);
}

.pr-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.list-controls { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.filter-pills { display: inline-flex; gap: 4px; }
.filter-pill {
  height: 25px;
  padding: 0 10px;
  border-radius: 5px;
  border: 1px solid var(--border-control);
  background: var(--bg-surface);
  color: var(--text-primary);
  font-size: 11.5px;
  cursor: pointer;
}
.filter-pill.active { background: var(--tab-active-bg); border-color: var(--tab-active-border); color: var(--text-strong); font-weight: 600; }

.state-box { padding: 24px 12px; text-align: center; }
.err-block { display: flex; flex-direction: column; gap: 8px; }
.err-hint { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 11.5px; color: var(--text-muted); }

.pr-list { display: flex; flex-direction: column; gap: 7px; }
.pr-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 9px 11px;
  border-radius: 7px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
}
.pr-row-main { min-width: 0; display: flex; flex-direction: column; gap: 4px; }
.pr-row-head { display: flex; align-items: center; gap: 7px; min-width: 0; }
.pr-title { font-size: 12.5px; font-weight: 600; color: var(--text-strong); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.pr-state { font-size: 10.5px; padding: 1px 6px; border-radius: 999px; border: 1px solid var(--border-control); flex-shrink: 0; }
.pr-state.open { color: var(--status-added); border-color: color-mix(in srgb, var(--status-added) 45%, transparent); }
.pr-state.merged { color: var(--ref-remote-icon); border-color: color-mix(in srgb, var(--ref-remote-icon) 45%, transparent); }
.pr-state.closed { color: var(--status-danger); border-color: color-mix(in srgb, var(--status-danger) 45%, transparent); }
.pr-state.draft { color: var(--text-muted); }
.pr-row-meta { font-size: 11.5px; color: var(--text-muted); }
.pr-labels { display: flex; gap: 4px; flex-wrap: wrap; }
.pr-label { font-size: 10.5px; padding: 1px 6px; border-radius: 4px; background: var(--bg-window); border: 1px solid var(--border-subtle); color: var(--text-muted); }

.fork-card, .composer-card {
  display: flex;
  flex-direction: column;
  gap: 9px;
  padding: 12px;
  border-radius: 8px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
}
.card-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
.card-head h4 { margin: 0; font-size: 13px; color: var(--text-strong); }
.fork-summary { display: flex; flex-direction: column; gap: 3px; font-size: 12px; }
.fork-hint { margin: 0; font-size: 11.5px; color: var(--text-muted); }
.sync-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }

.cc-badge { font-size: 11px; padding: 1px 7px; border-radius: 999px; border: 1px solid var(--border-control); }
.cc-badge.ok { color: var(--status-added); border-color: color-mix(in srgb, var(--status-added) 45%, transparent); }
.cc-badge.bad { color: var(--status-warning); border-color: color-mix(in srgb, var(--status-warning) 45%, transparent); }

.cc-grid { display: grid; grid-template-columns: 110px 130px minmax(0, 1fr) auto; gap: 8px; align-items: end; }
.cc-break { height: 28px; }
.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
.mode-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
.structured-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
.pr-created-banner { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.btn-sm { height: 26px; padding: 0 9px; font-size: 11.5px; }
</style>
