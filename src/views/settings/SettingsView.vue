<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useRouter } from 'vue-router';
import { save } from '@tauri-apps/plugin-dialog';
import { relaunch } from '@tauri-apps/plugin-process';
import { check } from '@tauri-apps/plugin-updater';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import {
  changePassword,
  exportPlainCopy,
  getSettings,
  updateSettings,
} from '@/api/auth';
import { errorMessage } from '@/api/invoke';
import { useSessionStore } from '@/stores/session';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { applyUiFontScale } from '@/utils/uiScale';
import { applyUiTheme } from '@/utils/uiTheme';
import type {
  AppSettings,
  AutoBackupMode,
  CloseBehavior,
  UiThemeMode,
} from '@/types';

const router = useRouter();
const session = useSessionStore();

const settings = ref<AppSettings | null>(null);
const autoLock = ref(15);
const uiFontScale = ref(100);
const uiTheme = ref<UiThemeMode>('light');
const saving = ref(false);

// 自动备份与关闭行为（本地镜像，变更后写回 settings）
const autoBackupMode = ref<AutoBackupMode>('off');
const autoBackupKeep = ref(5);
const autoBackupIncludeFiles = ref(true);
const closeBehavior = ref<CloseBehavior>('exit');

const currentPassword = ref('');
const newPassword = ref('');
const confirmPassword = ref('');
const passwordSaving = ref(false);
const passwordError = ref('');
const passwordDialogVisible = ref(false);

const exporting = ref(false);
const exportPassword = ref('');
const exportError = ref('');

type AppUpdate = Awaited<ReturnType<typeof check>>;
const updating = ref(false);
const updateStatus = ref('检查 GitHub Releases 上的新版本');
const updatePercent = ref(0);
const pendingUpdate = ref<AppUpdate>(null);

const lockOptions = [
  { value: 5, label: '5 分钟' },
  { value: 10, label: '10 分钟' },
  { value: 15, label: '15 分钟' },
  { value: 30, label: '30 分钟' },
  { value: 60, label: '1 小时' },
];

const themeOptions: { value: UiThemeMode; label: string; hint: string }[] = [
  { value: 'light', label: '浅色', hint: '始终使用明亮配色' },
  { value: 'dark', label: '深色', hint: '始终使用暗色配色' },
  { value: 'system', label: '跟随系统', hint: '与 Windows 配色同步' },
];

const fontScaleOptions = [
  { value: 90, label: '90% · 紧凑' },
  { value: 100, label: '100% · 标准' },
  { value: 110, label: '110% · 偏大' },
  { value: 120, label: '120% · 大' },
  { value: 130, label: '130% · 超大' },
];

const autoBackupModeOptions: { value: AutoBackupMode; label: string }[] = [
  { value: 'off', label: '关闭' },
  { value: 'on_exit', label: '每次退出应用时' },
  { value: 'weekly', label: '每周' },
  { value: 'monthly', label: '每月' },
];

const closeBehaviorOptions: { value: CloseBehavior; label: string }[] = [
  { value: 'exit', label: '直接退出' },
  { value: 'minimize_to_tray', label: '最小化到托盘' },
];

/** 左侧分类导航：点击滚动到对应卡片。 */
type SectionKey = 'display' | 'security' | 'privacy' | 'about';
const sections: { key: SectionKey; label: string; icon: string }[] = [
  { key: 'display', label: '显示与主题', icon: 'clock' },
  { key: 'security', label: '安全与解锁', icon: 'shield' },
  { key: 'privacy', label: '隐私与边界', icon: 'info' },
  { key: 'about', label: '关于与更新', icon: 'refresh' },
];
const activeSection = ref<SectionKey>('display');

/** 切换分类：activeSection 同时驱动菜单选中态与右侧内容显隐。 */
function gotoSection(key: SectionKey): void {
  activeSection.value = key;
}

async function load(): Promise<void> {
  try {
    const data = await getSettings();
    settings.value = data;
    autoLock.value = data.autoLockMinutes;
    uiFontScale.value = data.uiFontScale;
    uiTheme.value = data.uiTheme;
    autoBackupMode.value = data.autoBackupMode ?? 'off';
    autoBackupKeep.value = data.autoBackupKeep ?? 5;
    autoBackupIncludeFiles.value = data.autoBackupIncludeFiles ?? true;
    closeBehavior.value = data.closeBehavior ?? 'exit';
    applyUiFontScale(data.uiFontScale);
    applyUiTheme(data.uiTheme, true);
  } catch (err) {
    notifyError(err);
  }
}

async function patchSettings(
  patch: Parameters<typeof updateSettings>[0],
  message: string,
): Promise<void> {
  if (saving.value) return;
  saving.value = true;
  try {
    settings.value = await updateSettings(patch);
    notifySuccess(message);
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

async function changeAutoLock(value: number): Promise<void> {
  if (value === autoLock.value) return;
  await patchSettings({ autoLockMinutes: value }, `自动锁定已设置为 ${value} 分钟。`);
  autoLock.value = value;
}

function onAutoLockChange(value: unknown): void {
  const minutes = Number(value);
  if (Number.isFinite(minutes) && minutes !== autoLock.value) void changeAutoLock(minutes);
}

async function changeFontScale(value: number): Promise<void> {
  if (value === uiFontScale.value) return;
  await patchSettings({ uiFontScale: value }, `界面字号已调整为 ${value}%。`);
  uiFontScale.value = value;
  applyUiFontScale(value);
}

function onFontScaleChange(value: unknown): void {
  const scale = Number(value);
  if (Number.isFinite(scale)) void changeFontScale(scale);
}

async function changeTheme(theme: UiThemeMode): Promise<void> {
  if (theme === uiTheme.value || saving.value) return;
  await patchSettings(
    { uiTheme: theme },
    `界面主题已切换为「${themeOptions.find((o) => o.value === theme)?.label ?? theme}」。`,
  );
  uiTheme.value = theme;
  applyUiTheme(theme, true);
}

async function changeAutoBackupMode(value: AutoBackupMode): Promise<void> {
  if (value === autoBackupMode.value) return;
  await patchSettings({ autoBackupMode: value }, '自动备份时机已更新。');
  autoBackupMode.value = value;
}

async function changeAutoBackupKeep(value: number): Promise<void> {
  if (value === autoBackupKeep.value) return;
  await patchSettings({ autoBackupKeep: value }, `自动备份保留份数已设置为 ${value} 份。`);
  autoBackupKeep.value = value;
}

async function changeAutoBackupIncludeFiles(value: boolean): Promise<void> {
  await patchSettings({ autoBackupIncludeFiles: value }, '自动备份内容已更新。');
  autoBackupIncludeFiles.value = value;
}

async function changeCloseBehavior(value: CloseBehavior): Promise<void> {
  if (value === closeBehavior.value) return;
  await patchSettings({ closeBehavior: value }, '关闭窗口行为已更新。');
  closeBehavior.value = value;
}

function charClasses(value: string): number {
  return [
    /[a-zA-Z]/.test(value),
    /[0-9]/.test(value),
    /[^a-zA-Z0-9]/.test(value),
  ].filter(Boolean).length;
}

const passwordValid = computed(() => {
  const currentOk = currentPassword.value.trim().length > 0;
  const next = newPassword.value;
  const nextOk = Array.from(next).length === 8 && next.trim() !== '' && charClasses(next) >= 2;
  return currentOk && nextOk && confirmPassword.value === next;
});

function clearPasswordForm(): void {
  currentPassword.value = '';
  newPassword.value = '';
  confirmPassword.value = '';
  passwordError.value = '';
}

function openPasswordDialog(): void {
  clearPasswordForm();
  passwordDialogVisible.value = true;
}

async function submitPasswordChange(): Promise<void> {
  if (passwordSaving.value) return;
  passwordError.value = '';

  if (!currentPassword.value.trim()) {
    passwordError.value = '请输入当前密码。';
    return;
  }
  if (Array.from(newPassword.value).length !== 8) {
    passwordError.value = '新密码必须为 8 位（不超过 8 位）。';
    return;
  }
  if (charClasses(newPassword.value) < 2) {
    passwordError.value = '新密码需包含字母与数字（或符号）中的至少两类。';
    return;
  }
  if (confirmPassword.value !== newPassword.value) {
    passwordError.value = '两次输入的新密码不一致。';
    return;
  }

  try {
    await ElMessageBox.confirm(
      '修改密码会重新加密数据库与全部报告文件，修改前创建的备份仍需要使用旧密码恢复。确定继续？',
      '修改主密码',
      { confirmButtonText: '确认修改', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }

  passwordSaving.value = true;
  try {
    const outcome = await changePassword(currentPassword.value, newPassword.value);
    clearPasswordForm();
    passwordDialogVisible.value = false;
    notifySuccess(outcome.message);
    await load();
  } catch (err) {
    passwordError.value = errorMessage(err);
    notifyError(err);
  } finally {
    passwordSaving.value = false;
  }
}

async function exportPlainDatabase(): Promise<void> {
  if (exporting.value) return;
  exportError.value = '';

  if (!exportPassword.value.trim()) {
    exportError.value = '请输入当前主密码以确认导出。';
    return;
  }

  try {
    await ElMessageBox.confirm(
      '导出后得到的是完全未加密的 SQLite 文件，包含全部家庭成员与体检数据。' +
        '任何拿到该文件的人都能直接查看，且不受主密码保护。确定继续吗？',
      '导出明文副本',
      { confirmButtonText: '选择位置并导出', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }

  let target: string | null = null;
  try {
    target = await save({
      title: '选择明文副本保存位置',
      defaultPath: 'healthtrace-plain.db',
      filters: [{ name: 'SQLite 数据库', extensions: ['db'] }],
    });
  } catch (err) {
    exportError.value = errorMessage(err);
    notifyError(err);
    return;
  }
  if (!target) return;

  exporting.value = true;
  try {
    const objects = await exportPlainCopy(exportPassword.value, target);
    exportPassword.value = '';
    notifySuccess(`导出成功，共 ${objects} 个数据库对象。请用 Navicat 以普通 SQLite 打开；用完请立即删除该文件。`);
  } catch (err) {
    exportError.value = errorMessage(err);
    notifyError(err);
  } finally {
    exporting.value = false;
  }
}

async function lockNow(): Promise<void> {
  try {
    await ElMessageBox.confirm('立即锁定应用并清除内存中的密钥？', '锁定应用', {
      confirmButtonText: '锁定',
      cancelButtonText: '取消',
      type: 'warning',
    });
  } catch {
    return;
  }
  try {
    await session.lock();
    await router.replace({ name: 'unlock' });
  } catch (err) {
    notifyError(err);
  }
}

async function checkForUpdate(silent = false): Promise<void> {
  if (updating.value) return;
  updating.value = true;
  updatePercent.value = 0;
  updateStatus.value = '正在检查更新…';
  try {
    const update = await check();
    pendingUpdate.value = update;
    if (!update) {
      updateStatus.value = '当前已是最新版本';
      if (!silent) notifySuccess('当前已是最新版本。');
      return;
    }
    updateStatus.value = `发现新版本 ${update.version}`;
    if (silent) return;

    const confirmed = await ElMessageBox.confirm(
      `发现新版本 ${update.version}。下载并安装期间应用会关闭，是否继续？`,
      '应用更新',
      { confirmButtonText: '立即更新', cancelButtonText: '稍后再说', type: 'info' },
    )
      .then(() => true)
      .catch(() => false);
    if (!confirmed) return;

    let contentLength = 0;
    let downloaded = 0;
    updateStatus.value = '正在下载更新…';
    await update.downloadAndInstall((event) => {
      if (event.event === 'Started') {
        contentLength = event.data.contentLength ?? 0;
      } else if (event.event === 'Progress') {
        downloaded += event.data.chunkLength ?? 0;
        updatePercent.value = contentLength > 0 ? Math.min(99, Math.round((downloaded / contentLength) * 100)) : 0;
        updateStatus.value = `正在下载更新… ${updatePercent.value}%`;
      } else if (event.event === 'Finished') {
        updatePercent.value = 100;
        updateStatus.value = '更新已下载，正在安装…';
      }
    });
    notifySuccess('更新已安装，应用即将重启。');
    await relaunch();
  } catch (err) {
    updateStatus.value = '更新失败，请稍后重试';
    notifyError(err);
  } finally {
    updating.value = false;
  }
}

onMounted(() => {
  void load();
  if (!import.meta.env.DEV) void checkForUpdate(true);
});
</script>

<template>
  <div class="ht-page settings-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">系统设置</h1>
        <p class="ht-page-desc">本页仅包含非敏感配置；主密码、密钥不会以任何形式保存。</p>
      </div>
      <el-button type="danger" plain @click="lockNow">
        <SvgIcon name="lock" :size="15" style="margin-right: 6px" />立即锁定
      </el-button>
    </div>

    <div class="settings-layout">
      <!-- 左侧固定分类导航 -->
      <aside class="settings-nav">
        <div class="settings-nav-title">设置分类</div>
        <button
          v-for="item in sections"
          :key="item.key"
          type="button"
          class="s-nav-item"
          :class="{ active: activeSection === item.key }"
          @click="gotoSection(item.key)"
        >
          <SvgIcon :name="item.icon" :size="16" />
          <span>{{ item.label }}</span>
        </button>
        <div class="settings-nav-foot">所有设置仅保存在本机，不会上传至任何服务器。</div>
      </aside>

      <!-- 右侧详情区：仅显示当前选中分类 -->
      <div class="settings-main">
        <!-- 显示与主题 -->
        <section v-show="activeSection === 'display'" class="panel-card-wrap">
          <PanelCard title="显示与主题" subtitle="调整界面字号、主题与配色方案">
            <div class="row">
              <div class="row-label">
                <span>界面字号</span>
                <em>整体缩放显示层，立即生效并保存到本机；不影响报告原始内容</em>
              </div>
              <el-select
                :model-value="uiFontScale"
                style="width: 150px"
                :disabled="saving"
                @change="onFontScaleChange"
              >
                <el-option v-for="opt in fontScaleOptions" :key="opt.value" :value="opt.value" :label="opt.label" />
              </el-select>
            </div>
            <div class="divider" />
            <div class="row">
              <div class="row-label">
                <span>界面主题</span>
                <em>浅色、深色或跟随 Windows 系统配色</em>
              </div>
              <el-select
                :model-value="uiTheme"
                style="width: 150px"
                :disabled="saving"
                @change="changeTheme"
              >
                <el-option v-for="opt in themeOptions" :key="opt.value" :value="opt.value" :label="opt.label" />
              </el-select>
            </div>
          </PanelCard>
        </section>

        <!-- 安全与解锁 -->
        <section v-show="activeSection === 'security'" class="panel-card-wrap">
          <PanelCard title="安全与解锁" subtitle="控制自动锁定、自动备份与加密状态">
            <div class="row">
              <div class="row-label">
                <span>自动锁定时间</span>
                <em>无操作超过该时长后自动关闭数据库连接并清除密钥</em>
              </div>
              <el-select
                :model-value="autoLock"
                style="width: 140px"
                :disabled="saving"
                @change="onAutoLockChange"
              >
                <el-option v-for="opt in lockOptions" :key="opt.value" :value="opt.value" :label="opt.label" />
              </el-select>
            </div>
            <div class="divider" />
            <div class="row">
              <div class="row-label">
                <span>关闭窗口行为</span>
                <em>最小化到托盘后仍保持解锁；退出时按下方策略决定是否自动备份</em>
              </div>
              <el-select
                :model-value="closeBehavior"
                style="width: 150px"
                :disabled="saving"
                @change="changeCloseBehavior"
              >
                <el-option v-for="opt in closeBehaviorOptions" :key="opt.value" :value="opt.value" :label="opt.label" />
              </el-select>
            </div>
            <div class="divider" />
            <div class="row">
              <div class="row-label">
                <span>自动备份时机</span>
                <em>按固定节奏生成本机加密备份；应用处于锁定状态时跳过本次备份</em>
              </div>
              <el-select
                :model-value="autoBackupMode"
                style="width: 170px"
                :disabled="saving"
                @change="changeAutoBackupMode"
              >
                <el-option v-for="opt in autoBackupModeOptions" :key="opt.value" :value="opt.value" :label="opt.label" />
              </el-select>
            </div>
            <div class="divider" />
            <div class="row">
              <div class="row-label">
                <span>自动备份保留份数</span>
                <em>超过该数量后自动清理最早的自动备份，至少保留 1 份；不删除手动备份</em>
              </div>
              <div class="slider-wrap">
                <el-slider
                  :model-value="autoBackupKeep"
                  :min="1"
                  :max="20"
                  :disabled="saving || autoBackupMode === 'off'"
                  :format-tooltip="(v: number) => `${v} 份`"
                  @change="changeAutoBackupKeep"
                />
              </div>
            </div>
            <div class="divider" />
            <div class="row">
              <div class="row-label">
                <span>自动备份包含原始文件</span>
                <em>关闭后仅备份数据库，体积更小，但无法从该备份恢复报告原始 PDF 与图片</em>
              </div>
              <el-switch
                :model-value="autoBackupIncludeFiles"
                :disabled="saving || autoBackupMode === 'off'"
                @change="changeAutoBackupIncludeFiles"
              />
            </div>
            <div class="divider" />
            <div class="row">
              <div class="row-label">
                <span>主密码</span>
                <em>不保存到数据库、配置文件或日志中；遗失后无法找回</em>
              </div>
              <el-button size="small" @click="openPasswordDialog">修改主密码</el-button>
            </div>
          </PanelCard>

          <!-- 明文导出：开发测试所需，归入安全与解锁 -->
          <PanelCard
            title="导出明文副本"
            subtitle="供 Navicat 等第三方工具查看；导出前请完全退出其它操作，用完立即删除文件"
          >
            <el-form label-width="96px" class="password-form" @submit.prevent>
              <el-form-item label="当前主密码">
                <el-input
                  v-model="exportPassword"
                  type="password"
                  show-password
                  placeholder="输入当前主密码以确认导出"
                  :disabled="exporting"
                  @keyup.enter="exportPlainDatabase"
                />
              </el-form-item>
            </el-form>
            <p class="pwd-rule">
              数据库使用 Argon2id 派生的原始密钥加密，Navicat 无法直接用主密码连接。导出会得到未加密的
              SQLite 文件，包含全部健康数据，不受主密码保护；也不会写入数据目录。
            </p>
            <p v-if="exportError" class="pwd-error">{{ exportError }}</p>
            <div class="pwd-actions">
              <el-button :disabled="exporting" @click="exportPassword = ''">清空</el-button>
              <el-button
                type="warning"
                plain
                :loading="exporting"
                :disabled="!exportPassword.trim() || exporting"
                @click="exportPlainDatabase"
              >
                选择位置并导出
              </el-button>
            </div>
          </PanelCard>
        </section>

        <!-- 隐私与边界 -->
        <section v-show="activeSection === 'privacy'" class="panel-card-wrap">
          <PanelCard title="隐私与边界" subtitle="请如实理解本软件能做什么、不能做什么">
            <div class="privacy-grid">
              <div class="privacy-item">
                <SvgIcon name="offline" :size="16" color="#2ba471" />
                <div>
                  <strong>完全离线</strong>
                  <p>不包含任何网络请求逻辑，OCR 与解析全部在本机完成，医疗数据不会上传。</p>
                </div>
              </div>
              <div class="privacy-item">
                <SvgIcon name="shield" :size="16" color="#2ba471" />
                <div>
                  <strong>加密落盘</strong>
                  <p>数据库为 SQLCipher 密文；PDF 与图片以 AES-256-GCM 密文保存，磁盘不保留明文副本。</p>
                </div>
              </div>
              <div class="privacy-item">
                <SvgIcon name="info" :size="16" color="#E8833A" />
                <div>
                  <strong>内存态风险</strong>
                  <p>应用解锁期间，明文与密钥会短暂存在于进程内存中。本地加密无法抵御具备系统权限的内存抓取。</p>
                </div>
              </div>
              <div class="privacy-item">
                <SvgIcon name="info" :size="16" color="#E8833A" />
                <div>
                  <strong>非医疗诊断</strong>
                  <p>异常标记仅依据报告给出的参考范围计算，不构成医学诊断，请以医生意见为准。</p>
                </div>
              </div>
            </div>
          </PanelCard>
        </section>

        <!-- 关于与更新 -->
        <section v-show="activeSection === 'about'" class="panel-card-wrap">
          <PanelCard title="关于与更新">
            <div class="meta-grid">
              <div class="meta-item">
                <span class="k">应用版本</span>
                <span class="v">{{ settings?.appVersion ?? '—' }}</span>
              </div>
              <div class="meta-item">
                <span class="k">数据库结构版本</span>
                <span class="v">v{{ settings?.schemaVersion ?? 0 }}</span>
              </div>
              <div class="meta-item">
                <span class="k">密钥派生</span>
                <span class="v">{{ settings?.kdfLabel ?? '—' }}</span>
              </div>
              <div class="meta-item">
                <span class="k">数据库加密</span>
                <span class="v ht-mono">{{ settings?.cipherVersion ? `SQLCipher ${settings.cipherVersion}` : '—' }}</span>
              </div>
              <div class="meta-item">
                <span class="k">文件与备份加密</span>
                <span class="v ht-mono">{{ settings?.encryptionLabel || '—' }}</span>
              </div>
              <div class="meta-item">
                <span class="k">运行环境</span>
                <span class="v">{{ settings?.offlineGuarantee ? 'Windows 本地桌面 / 离线' : '—' }}</span>
              </div>
            </div>
            <div class="update-row">
              <div class="update-copy">
                <strong>应用更新</strong>
                <span>{{ updateStatus }}</span>
                <el-progress
                  v-if="updating && updatePercent > 0"
                  :percentage="updatePercent"
                  :stroke-width="6"
                  style="margin-top: 8px; max-width: 320px"
                />
              </div>
              <el-button type="primary" :loading="updating" @click="checkForUpdate(false)">
                {{ updating ? '处理中' : '检查更新' }}
              </el-button>
            </div>
          </PanelCard>
        </section>
      </div>
    </div>

    <!-- 修改主密码弹窗 -->
    <el-dialog
      v-model="passwordDialogVisible"
      title="修改主密码"
      width="460px"
      :close-on-click-modal="false"
    >
      <el-form label-width="96px" class="password-form" @submit.prevent>
        <el-form-item label="当前密码">
          <el-input v-model="currentPassword" type="password" show-password placeholder="请输入当前密码（旧密码不受 8 位限制）" :disabled="passwordSaving" @keyup.enter="submitPasswordChange" />
        </el-form-item>
        <el-form-item label="新密码">
          <el-input v-model="newPassword" type="password" show-password maxlength="8" placeholder="8 位新密码" :disabled="passwordSaving" @keyup.enter="submitPasswordChange" />
        </el-form-item>
        <el-form-item label="确认新密码">
          <el-input v-model="confirmPassword" type="password" show-password maxlength="8" placeholder="再次输入 8 位新密码" :disabled="passwordSaving" @keyup.enter="submitPasswordChange" />
        </el-form-item>
      </el-form>
      <p class="pwd-rule">
        新密码必须为 8 位，且包含字母与数字（或符号）中的至少两类。数据库与全部加密报告会同步换密钥；修改前创建的备份仍需使用旧密码恢复。
      </p>
      <p v-if="passwordError" class="pwd-error">{{ passwordError }}</p>
      <template #footer>
        <el-button :disabled="passwordSaving" @click="passwordDialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="passwordSaving" :disabled="!passwordValid || passwordSaving" @click="submitPasswordChange">
          确认修改
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.settings-page {
  padding: 18px 20px 28px;
}

.settings-layout {
  display: grid;
  grid-template-columns: 190px minmax(0, 1fr);
  gap: 20px;
  align-items: start;
}

.settings-nav {
  position: sticky;
  top: 0;
  align-self: start;
  background: var(--ht-card);
  border: 1px solid var(--ht-border);
  border-radius: var(--ht-radius);
  box-shadow: var(--ht-shadow);
  padding: 14px 10px 12px;
}

.settings-nav-title {
  padding: 0 10px 10px;
  font-size: 11.5px;
  color: var(--ht-text-4);
  letter-spacing: 0.5px;
}

.s-nav-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  height: 36px;
  padding: 0 10px;
  margin-bottom: 2px;
  border: none;
  border-radius: 9px;
  background: transparent;
  color: var(--ht-text-3);
  font-size: 13px;
  white-space: nowrap;
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.s-nav-item:hover {
  background: var(--ht-surface-hover);
  color: var(--ht-primary);
}

.s-nav-item.active {
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
  font-weight: 600;
}

.settings-nav-foot {
  margin: 12px 6px 0;
  padding: 10px 8px 0;
  border-top: 1px solid var(--ht-border);
  font-size: 11px;
  color: var(--ht-text-4);
  line-height: 1.6;
}

.settings-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  max-height: calc(100vh - 150px);
  padding-right: 4px;
  overflow-y: auto;
}

/* 单分类显示：section 内的多张卡片之间留间距 */
.panel-card-wrap {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
  min-height: 44px;
}

.row-label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
  min-width: 0;
}

.row-label span {
  font-size: 13.5px;
}

.row-label em {
  font-style: normal;
  font-size: 11.5px;
  color: var(--ht-text-2);
  line-height: 1.6;
}

.row > .el-select,
.row > .el-button,
.row > .el-switch {
  flex: none;
}

.divider {
  height: 1px;
  background: var(--ht-border);
  margin: 13px 0;
}

.slider-wrap {
  width: 196px;
  flex: none;
  padding-right: 8px;
}

.privacy-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
}

.privacy-item {
  display: flex;
  gap: 10px;
  align-items: flex-start;
}

.privacy-item strong {
  font-size: 13px;
}

.privacy-item p {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--ht-text-3);
  line-height: 1.7;
}

.meta-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 14px;
}

.meta-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.meta-item .k {
  font-size: 11.5px;
  color: var(--ht-text-2);
}

.meta-item .v {
  font-size: 12.5px;
}

.update-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px solid var(--ht-border);
}

.update-copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12.5px;
  color: var(--ht-text-2);
}

.update-copy strong {
  font-size: 13px;
  color: var(--ht-text);
}

.password-form {
  max-width: 560px;
}

.pwd-rule {
  margin: 0 0 10px 96px;
  font-size: 11.5px;
  color: var(--ht-text-2);
  line-height: 1.6;
}

.pwd-error {
  margin: 0 0 10px 96px;
  font-size: 12px;
  color: var(--ht-danger);
  line-height: 1.6;
}

.pwd-actions {
  display: flex;
  gap: 8px;
  justify-content: flex-end;
  margin-top: 6px;
}
</style>
