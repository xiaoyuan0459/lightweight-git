<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { api } from "../api/tauri";
import type { GpgConfig } from "../api/types";
import {
  bindings, defaultBinding, isMac, shortcutHint, shortcutLabel, SHORTCUT_DEFINITIONS, SHORTCUT_SCOPES, type ShortcutDefinition,
} from "../composables/useShortcuts";
import { canRecordCombo, displayCombo, formatCombo } from "../utils/shortcutKeys";
import { applyTheme, effectiveCommitMode, extractMessage, refreshCherryPickedHighlights, setLocale, state, switchCommitMode, t } from "../stores/appStore";
import AccountCredentialsSection from "./AccountCredentialsSection.vue";
import GitHooksSection from "./GitHooksSection.vue";
import Icons from "./Icons.vue";
import RepoIdentitySection from "./RepoIdentitySection.vue";
import UiDialog from "./ui/UiDialog.vue";
import UiTooltip from "./ui/UiTooltip.vue";

type SectionKey = "git" | "hooks" | "log" | "signing" | "accounts" | "appearance" | "shortcuts" | "storage";
const sections = computed<Array<[SectionKey, string]>>(() => [
  ["git", t("settings.section.git")],
  ["hooks", t("settings.section.hooks")],
  ["log", t("settings.section.log")],
  ["signing", t("settings.section.signing")],
  ["accounts", t("settings.section.accounts")],
  ["appearance", t("settings.section.appearance")],
  ["shortcuts", t("settings.section.shortcuts")],
  ["storage", t("settings.section.storage")],
]);

const activeSection = ref<SectionKey>(state.modal.settingsSection ?? "git");
watch(() => state.modal.settingsSection, (sec) => {
  if (sec) activeSection.value = sec;
});
const capturingId = ref<string | null>(null);
const gpgCfg = ref<GpgConfig | null>(null);
const gpgLoading = ref(false);
const gpgFeedback = ref<string | null>(null);
const gpgError = ref<string | null>(null);

async function loadGpgSection() {
  gpgFeedback.value = null;
  gpgError.value = null;
  if (!state.tauriAvailable || !state.activeWorktreeId) { gpgCfg.value = null; return; }
  gpgLoading.value = true;
  try { gpgCfg.value = await api.readGpgConfig(state.activeWorktreeId); }
  catch (err) { gpgError.value = extractMessage(err); }
  finally { gpgLoading.value = false; }
}

watch(() => [activeSection.value, state.activeWorktreeId] as const, ([sec]) => {
  if (sec === "signing") void loadGpgSection();
}, { immediate: true });

async function saveGpgConfig() {
  if (!state.activeWorktreeId || !gpgCfg.value) return;
  gpgFeedback.value = null;
  gpgError.value = null;
  try {
    await api.writeGpgConfig(state.activeWorktreeId, gpgCfg.value);
    gpgFeedback.value = "已保存提交签名配置";
  } catch (err) { gpgError.value = extractMessage(err); }
}

const close = () => { state.modal = { kind: "none" }; };

async function saveSettings() {
  applyTheme(state.settings.theme);
  setLocale(state.settings.locale);
  if (state.tauriAvailable) await api.updateSettings(state.settings);
}

async function onLocaleChange() {
  setLocale(state.settings.locale);
  await saveSettings();
}

async function toggleCherryPickSetting() {
  await saveSettings();
  if (state.settings.highlightCherryPicked) await refreshCherryPickedHighlights();
  else state.cherryPickedOids = {};
}

const shortcutFilter = ref("");
const shortcutError = ref("");
const savingShortcut = ref(false);
const shortcutGroups = computed(() => {
  const query = shortcutFilter.value.trim().toLowerCase();
  const matches = SHORTCUT_DEFINITIONS.filter(row => !query ||
    [shortcutLabel(row.id), shortcutHint(row.id), defaultBinding(row)].some(text => text.toLowerCase().includes(query)));
  return SHORTCUT_SCOPES.map(scope => ({
    title: t(`shortcuts.${scope}`),
    rows: matches.filter(row => row.scope === scope),
  })).filter(group => group.rows.length);
});

async function setShortcut(row?: ShortcutDefinition, combo?: string) {
  if (savingShortcut.value) return;
  const next = row ? { ...state.settings.keybindings } : {};
  if (row) {
    const key = (combo ?? defaultBinding(row)).toLowerCase();
    const taken = SHORTCUT_DEFINITIONS.find(other => other.id !== row.id &&
      bindings.value.byId.get(other.id)?.toLowerCase() === key);
    if (taken) {
      shortcutError.value = t("shortcuts.taken", { action: shortcutLabel(taken.id) });
      return;
    }
    if (combo && combo !== defaultBinding(row)) next[row.id] = combo;
    else delete next[row.id];
  }
  capturingId.value = null;
  shortcutError.value = "";
  savingShortcut.value = true;
  try {
    if (state.tauriAvailable) await api.updateSettings({ ...state.settings, keybindings: next });
    state.settings.keybindings = next;
  } catch {
    shortcutError.value = t("shortcuts.failed");
  } finally {
    savingShortcut.value = false;
  }
}

function onCaptureKey(event: KeyboardEvent, row: ShortcutDefinition) {
  if (event.key === "Tab" && !(event.ctrlKey || event.metaKey || event.altKey)) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.repeat || event.isComposing || event.keyCode === 229) return;
  const input = event.currentTarget as HTMLInputElement;
  if (event.key === "Escape") {
    shortcutError.value = "";
    input.blur();
    return;
  }
  const combo = formatCombo(event);
  if (!combo) return;
  if (!canRecordCombo(combo)) {
    shortcutError.value = t("shortcuts.reserved");
    return;
  }
  void setShortcut(row, combo);
  if (!shortcutError.value) input.blur();
}

const cacheClearing = ref(false);
const cacheFeedback = ref<string | null>(null);
const cacheError = ref<string | null>(null);

async function clearWorkspaceCaches() {
  cacheClearing.value = true;
  cacheFeedback.value = null;
  cacheError.value = null;
  try {
    await api.clearCaches();
    state.repositories = await api.listRepositories();
    state.diagnostics = await api.getDiagnostics();
    cacheFeedback.value = "已清理快照与内存缓存（草稿、搁置、变更列表与恢复记录已完整保留）";
  } catch (err) {
    cacheError.value = extractMessage(err);
  } finally {
    cacheClearing.value = false;
  }
}
</script>

<template>
  <UiDialog :title="t('settings.title')" :width="820" :height="560" no-body-padding :prevent-escape="Boolean(capturingId)" @close="close">
    <div class="settings-body">
      <nav class="settings-nav">
        <button v-for="[key, label] in sections" :key="key" class="nav-btn" :class="{ active: activeSection === key }" @click="activeSection = key">
          {{ label }}
        </button>
      </nav>

      <div class="settings-panel">
        <template v-if="activeSection === 'git'">
          <div class="h-row">
            <h4>提交方式</h4>
            <UiTooltip text="切换模式只改界面展示与执行策略，绝不自动写入或清空 Git 真实索引区" side="top">
              <span class="info-dot" tabindex="0" aria-label="提交方式说明"><Icons name="info" :size="13" /></span>
            </UiTooltip>
          </div>

          <div class="field">
            <div class="strong">全局默认模式</div>
            <label class="inline-check"><input type="radio" name="globalMode" :checked="state.settings.defaultCommitMode === 'checkbox'" @change="switchCommitMode('checkbox', 'global')" /><span>勾选提交（临时索引）</span></label>
            <label class="inline-check"><input type="radio" name="globalMode" :checked="state.settings.defaultCommitMode === 'stage'" @change="switchCommitMode('stage', 'global')" /><span>Git 索引区模式（真实索引）</span></label>
          </div>

          <div v-if="state.activeWorktreeId" class="field">
            <div class="strong">当前仓库覆盖</div>
            <div class="btn-row">
              <button class="btn" :class="{ 'btn-primary': effectiveCommitMode === 'checkbox' }" @click="switchCommitMode('checkbox', 'workspace')">本仓库使用勾选模式</button>
              <button class="btn" :class="{ 'btn-primary': effectiveCommitMode === 'stage' }" @click="switchCommitMode('stage', 'workspace')">本仓库使用索引区模式</button>
            </div>
          </div>

          <label class="inline-check"><input v-model="state.settings.singleClickPreview" type="checkbox" @change="saveSettings" /><span>单击变更文件时同步预览差异</span></label>
          <label class="inline-check"><input type="checkbox" :checked="state.settings.syntaxHighlighting !== false" @change="state.settings.syntaxHighlighting = ($event.target as HTMLInputElement).checked; saveSettings()" /><span>差异内容语法高亮</span></label>
          <label class="inline-check"><input v-model="state.settings.showWhitespace" type="checkbox" @change="saveSettings" /><span>差异中显示空格与制表符标记</span></label>

          <RepoIdentitySection class="section-gap" />
        </template>

        <template v-else-if="activeSection === 'hooks'">
          <GitHooksSection />
        </template>

        <template v-else-if="activeSection === 'log'">
          <h4>提交日志</h4>
          <label class="field-row">
            <span>每次分页加载条数</span>
            <select v-model.number="state.settings.logPageSize" class="input" @change="saveSettings">
              <option :value="100">100</option><option :value="200">200（推荐）</option><option :value="500">500</option>
            </select>
          </label>
          <label class="inline-check"><input v-model="state.settings.showTagNames" type="checkbox" @change="saveSettings" /><span>显示标签名称</span></label>
          <label class="inline-check"><input v-model="state.settings.compactRefs" type="checkbox" @change="saveSettings" /><span>紧凑显示分支/标签徽章</span></label>
          <label class="inline-check"><input v-model="state.settings.alignRefLabels" type="checkbox" @change="saveSettings" /><span>分支/标签徽章右对齐</span></label>
          <label class="inline-check"><input v-model="state.settings.preferCommitDate" type="checkbox" @change="saveSettings" /><span>日期列优先显示提交时间</span></label>
          <label class="inline-check"><input v-model="state.settings.highlightCherryPicked" type="checkbox" @change="toggleCherryPickSetting" /><span>高亮已 Cherry-Pick 提交</span></label>
          <label class="field-row">
            <span>提交详情面板位置</span>
            <select v-model="state.settings.detailLayout" class="input" @change="saveSettings">
              <option value="right">右侧（经典三栏）</option><option value="bottom">底部（宽幅日志视图）</option>
            </select>
          </label>
        </template>

        <template v-else-if="activeSection === 'signing'">
          <div class="h-row">
            <h4>外部差异对比工具</h4>
            <UiTooltip text="填写已加入 PATH 的命令名称，允许字母、数字、下划线、连字符和点，例如 code、meld、kdiff3、bcomp" side="top">
              <span class="info-dot" tabindex="0" aria-label="外部差异工具说明"><Icons name="info" :size="13" /></span>
            </UiTooltip>
          </div>
          <label class="field-row">
            <span>工具命令</span>
            <input v-model="state.settings.externalDiffTool" class="input mono" placeholder="例如：code 或 meld" @change="saveSettings" />
          </label>

          <h4 class="section-gap">提交签名 (GPG / SSH / X.509)</h4>
          <div v-if="!state.activeWorktreeId" class="muted">请先打开一个本地仓库以读取并修改签名配置。</div>
          <div v-else-if="gpgLoading" class="muted">正在读取 Git 签名配置…</div>
          <template v-else-if="gpgCfg">
            <div class="field-row"><span class="muted">环境可用性：</span><span class="mono">{{ gpgCfg.gpgAvailable ? "已检测到可用签名程序" : "未检测到签名程序或密钥" }}</span></div>
            <label class="inline-check"><input v-model="gpgCfg.commitGpgSign" type="checkbox" /><span>自动签名每次提交 (commit.gpgsign)</span></label>
            <label class="field-row">
              <span>签名格式 (gpg.format)</span>
              <select v-model="gpgCfg.gpgFormat" class="input"><option value="openpgp">openpgp</option><option value="ssh">ssh</option><option value="x509">x509</option></select>
            </label>
            <label class="field-row"><span>签名密钥 (user.signingkey)</span><input v-model="gpgCfg.signingKey" class="input mono" placeholder="Key ID / 指纹 / 公钥路径" /></label>
            <label class="field-row"><span>自定义程序 (gpg.program)</span><input v-model="gpgCfg.gpgProgram" class="input mono" placeholder="留空使用默认" /></label>
            <div v-if="gpgError" class="err-box">{{ gpgError }}</div>
            <div v-if="gpgFeedback" class="ok-banner">{{ gpgFeedback }}</div>
            <div><button class="btn btn-primary" @click="saveGpgConfig">保存签名配置</button></div>
          </template>
        </template>

        <template v-else-if="activeSection === 'accounts'">
          <AccountCredentialsSection />
        </template>

        <template v-else-if="activeSection === 'appearance'">
          <h4>{{ t("settings.appearance.themeTitle") }}</h4>
          <label class="inline-check"><input v-model="state.settings.theme" type="radio" value="dark" @change="saveSettings" /><span>{{ t("settings.appearance.themeDark") }}</span></label>
          <label class="inline-check"><input v-model="state.settings.theme" type="radio" value="light" @change="saveSettings" /><span>{{ t("settings.appearance.themeLight") }}</span></label>

          <h4 class="section-gap">{{ t("settings.appearance.languageTitle") }}</h4>
          <label class="inline-check"><input v-model="state.settings.locale" type="radio" value="zh-CN" @change="onLocaleChange" /><span>{{ t("settings.appearance.langZhCn") }}</span></label>
          <label class="inline-check"><input v-model="state.settings.locale" type="radio" value="en-US" @change="onLocaleChange" /><span>{{ t("settings.appearance.langEnUs") }}</span></label>
          <p class="muted" style="margin: 0; font-size: 11.5px; line-height: 1.5">{{ t("settings.appearance.languageHint") }}</p>
        </template>

        <template v-else-if="activeSection === 'shortcuts'">
          <div class="btn-row">
            <h4>{{ t("shortcuts.title") }}</h4>
            <button class="btn" :disabled="savingShortcut" @click="setShortcut()">{{ t("shortcuts.reset") }}</button>
          </div>
          <input v-model="shortcutFilter" class="input" type="search" :placeholder="t('shortcuts.filter')" :aria-label="t('shortcuts.filter')" />
          <div class="muted">{{ t("shortcuts.tips") }}</div>
          <div v-if="shortcutError || bindings.conflicts.size" class="err-box key-error" role="alert">{{ shortcutError || t("shortcuts.conflicts") }}</div>
          <div v-if="!shortcutGroups.length" class="muted">{{ t("shortcuts.empty") }}</div>
          <table v-else class="keymap-table">
            <thead><tr><th>{{ t("shortcuts.action") }}</th><th>{{ t("shortcuts.binding") }}</th><th>{{ t("shortcuts.default") }}</th></tr></thead>
            <tbody v-for="group in shortcutGroups" :key="group.title">
              <tr><th colspan="3" scope="rowgroup">{{ group.title }}</th></tr>
              <tr v-for="row in group.rows" :key="row.id">
                <td>{{ shortcutLabel(row.id) }}</td>
                <td>
                  <input
                    readonly
                    class="input key-capture mono"
                    :disabled="savingShortcut"
                    :aria-label="shortcutLabel(row.id)"
                    :class="{ conflict: bindings.conflicts.has(row.id) }"
                    :value="capturingId === row.id ? t('shortcuts.capture') : shortcutHint(row.id)"
                    @focus="capturingId = row.id; shortcutError = ''"
                    @blur="capturingId = null"
                    @keydown="onCaptureKey($event, row)"
                  />
                </td>
                <td class="muted mono">
                  <div class="btn-row">
                    <span>{{ displayCombo(defaultBinding(row), isMac) }}</span>
                    <button v-if="state.settings.keybindings?.[row.id]" class="mini-action" :disabled="savingShortcut" @click="setShortcut(row)">{{ t("shortcuts.restore") }}</button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
        </template>

        <template v-else>
          <h4>存储与缓存诊断</h4>
          <div v-if="state.diagnostics" class="diag-grid">
            <div>已打开仓库：<strong>{{ state.diagnostics.openRepoCount }}</strong></div>
            <div>实时关注：<strong>{{ state.diagnostics.liveWatchCount }}</strong>（活跃监听 {{ state.diagnostics.activeWatcherCount }}）</div>
            <div>日志内存缓存：<strong>{{ (state.diagnostics.logCacheBytes / 1048576).toFixed(2) }} MiB</strong></div>
            <div>差异内存缓存：<strong>{{ (state.diagnostics.diffCacheBytes / 1048576).toFixed(2) }} MiB</strong></div>
            <div class="muted mono">数据库：{{ state.diagnostics.dbPath }}</div>
          </div>
          <div v-if="cacheError" class="err-box">{{ cacheError }}</div>
          <div v-if="cacheFeedback" class="ok-banner">{{ cacheFeedback }}</div>
          <div>
            <button class="btn" :disabled="cacheClearing" @click="clearWorkspaceCaches">
              {{ cacheClearing ? "清理中..." : "清理快照与内存缓存" }}
            </button>
          </div>
        </template>
      </div>
    </div>

    <template #footer>
      <button class="btn btn-primary" @click="close">{{ t("common.done") }}</button>
    </template>
  </UiDialog>
</template>

<style scoped>
.settings-body { flex: 1; display: flex; min-height: 0; }
.settings-nav { width: 176px; flex-shrink: 0; background: var(--bg-surface); border-right: 1px solid var(--border-subtle); padding: 8px; display: flex; flex-direction: column; gap: 3px; }
.nav-btn { border: 1px solid transparent; background: transparent; text-align: left; padding: 6px 10px; border-radius: 6px; cursor: pointer; font-size: 12.5px; color: var(--text-primary); white-space: nowrap; }
.nav-btn:hover { background: var(--bg-hover); }
.nav-btn.active { background: var(--tab-active-bg); border-color: var(--tab-active-border); color: var(--text-strong); font-weight: 500; }
.settings-panel { flex: 1; padding: 16px 20px; overflow-y: auto; display: flex; flex-direction: column; gap: 12px; }
.settings-panel h4 { margin: 0; color: var(--text-strong); font-size: 13.5px; }
.section-gap { margin-top: 8px !important; }
.field-row { display: flex; align-items: center; gap: 8px; }
.btn-row { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.keymap-table { width: 100%; border-collapse: collapse; font-size: 12px; }
.keymap-table tbody th { background: var(--bg-surface); color: var(--text-strong); }
.keymap-table td:last-child { min-width: 164px; }
.key-error { position: sticky; top: 0; z-index: 1; background: var(--bg-surface); }
.keymap-table th, .keymap-table td { padding: 6px 8px; border-bottom: 1px solid var(--border-subtle); text-align: left; }
.key-capture { width: 170px; cursor: pointer; }
.key-capture.conflict { border-color: var(--status-danger); }
.ok-banner { padding: 7px 10px; border-radius: 6px; background: var(--status-added-bg); color: var(--status-added); }
.diag-grid { display: flex; flex-direction: column; gap: 6px; padding: 10px 12px; border: 1px solid var(--border-subtle); border-radius: 7px; background: var(--bg-surface); }
</style>
