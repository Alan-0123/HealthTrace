<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useRouter } from 'vue-router';
import { open, save } from '@tauri-apps/plugin-dialog';
import { relaunch } from '@tauri-apps/plugin-process';
import { check } from '@tauri-apps/plugin-updater';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import {
  changePassword,
  exportPlainCopy,
  getSettings,
  setAutoLock,
  updateSettings,
} from '@/api/auth';
import { errorMessage } from '@/api/invoke';
import { useSessionStore } from '@/stores/session';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { applyUiFontScale } from '@/utils/uiScale';
import { applyUiTheme } from '@/utils/uiTheme';
import type { AppSettings, UiThemeMode } from '@/types';

const router = useRouter();
const session = useSessionStore();

const settings = ref<AppSettings | null>(null);
const autoLock = ref(15);
const uiFontScale = ref(100);
const uiTheme = ref<UiThemeMode>('light');
const saving = ref(false);

const currentPassword = ref('');
const newPassword = ref('');
const confirmPassword = ref('');
const passwordSaving = ref(false);
const passwordError = ref('');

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

async function load(): Promise<void> {
  try {
    const data = await getSettings();
    settings.value = data;
    autoLock.value = data.autoLockMinutes;
    uiFontScale.value = data.uiFontScale;
    uiTheme.value = data.uiTheme;
    applyUiFontScale(data.uiFontScale);
    applyUiTheme(data.uiTheme, true);
  } catch (err) {
    notifyError(err);
  }
}

async function changeAutoLock(value: number): Promise<void> {
  saving.value = true;
  try {
    await setAutoLock(value);
    notifySuccess(`自动锁定已设置为 ${value} 分钟。`);
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

function onAutoLockChange(value: unknown): void {
  const minutes = Number(value);
  if (Number.isFinite(minutes) && minutes !== autoLock.value) {
    void changeAutoLock(minutes);
  }
}

async function changeFontScale(scale: number): Promise<void> {
  if (scale === uiFontScale.value) return;
  saving.value = true;
  try {
    settings.value = await updateSettings({ uiFontScale: scale });
    uiFontScale.value = scale;
    applyUiFontScale(scale);
    notifySuccess(`界面字号已调整为 ${scale}%。`);
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

function onFontScaleChange(value: unknown): void {
  const scale = Number(value);
  if (Number.isFinite(scale)) void changeFontScale(scale);
}

async function changeTheme(theme: UiThemeMode): Promise<void> {
  if (theme === uiTheme.value || saving.value) return;
  saving.value = true;
  try {
    settings.value = await updateSettings({ uiTheme: theme });
    uiTheme.value = theme;
    applyUiTheme(theme, true);
    const label = themeOptions.find((item) => item.value === theme)?.label ?? theme;
    notifySuccess(`界面主题已切换为「${label}」。`);
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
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
    // dialog 插件的错误可能是纯字符串，直接展示原始内容，避免只显示笼统提示。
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

async function changeBackupDir(): Promise<void> {
  try {
    const selected = await open({ directory: true, multiple: false, title: '选择默认备份目录' });
    if (!selected || Array.isArray(selected)) return;
    saving.value = true;
    const updated = await updateSettings({ backupDir: selected });
    settings.value = updated;
    notifySuccess('默认备份目录已更新。');
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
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
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">系统设置</h1>
        <p class="ht-page-desc">本页仅包含非敏感配置；主密码、密钥不会以任何形式保存。</p>
      </div>
      <el-button type="danger" plain @click="lockNow">
        <SvgIcon name="lock" :size="15" style="margin-right: 6px" />立即锁定
      </el-button>
    </div>

    <div class="grid">
      <PanelCard title="安全与解锁">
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
            <el-option
              v-for="opt in fontScaleOptions"
              :key="opt.value"
              :value="opt.value"
              :label="opt.label"
            />
          </el-select>
        </div>

        <div class="divider" />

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
            <span>主密码</span>
            <em>不保存到数据库、配置文件、浏览器存储或日志中；遗失后无法找回</em>
          </div>
          <span class="ht-pill ht-pill-normal">已启用</span>
        </div>

        <div class="divider" />

        <div class="row">
          <div class="row-label">
            <span>数据库加密</span>
            <em>SQLCipher 4，密钥由 Argon2id 派生，每次启动需重新解锁</em>
          </div>
          <span class="ht-mono">{{ settings?.cipherVersion ? `SQLCipher ${settings.cipherVersion}` : '—' }}</span>
        </div>

        <div class="divider" />

        <div class="row">
          <div class="row-label">
            <span>文件与备份加密</span>
            <em>报告原始文件与备份容器均使用 AES-256-GCM 独立加密</em>
          </div>
          <span class="ht-mono">{{ settings?.encryptionLabel || '—' }}</span>
        </div>
      </PanelCard>

      <PanelCard title="数据位置">
        <div class="row">
          <div class="row-label">
            <span>数据目录</span>
            <em>加密数据库、报告密文与备份默认存放于此</em>
          </div>
        </div>
        <div class="path-box ht-mono">{{ settings?.dataDir || '—' }}</div>

        <div class="row" style="margin-top: 16px">
          <div class="row-label">
            <span>默认备份目录</span>
            <em>可在备份页临时选择其它目录</em>
          </div>
          <el-button size="small" :disabled="saving" @click="changeBackupDir">更改</el-button>
        </div>
        <div class="path-box ht-mono">{{ settings?.backupDir || '—' }}</div>
      </PanelCard>

      <PanelCard title="主题设置" class="theme-panel">
        <div class="section-label">全部主题</div>
        <div class="theme-options">
          <button
            v-for="option in themeOptions"
            :key="option.value"
            type="button"
            class="theme-card"
            :class="{ active: uiTheme === option.value }"
            :disabled="saving"
            :aria-pressed="uiTheme === option.value"
            @click="changeTheme(option.value)"
          >
            <span class="theme-preview" :class="`theme-preview--${option.value}`">
              <span class="demo-side" />
              <span class="demo-main">
                <span class="demo-bar" />
                <span class="demo-bar short" />
                <span class="demo-block" />
              </span>
            </span>
            <span class="theme-name">{{ option.label }}</span>
            <span class="theme-hint">{{ option.hint }}</span>
          </button>
        </div>
      </PanelCard>


    </div>

    <PanelCard
      title="修改主密码"
      subtitle="修改后当前会话保持解锁；修改前创建的备份仍需使用旧密码恢复"
    >
      <el-form label-width="96px" class="password-form" @submit.prevent>
        <el-form-item label="当前密码">
          <el-input
            v-model="currentPassword"
            type="password"
            show-password
            placeholder="请输入当前密码（旧密码不受 8 位限制）"
            :disabled="passwordSaving"
            @keyup.enter="submitPasswordChange"
          />
        </el-form-item>
        <el-form-item label="新密码">
          <el-input
            v-model="newPassword"
            type="password"
            show-password
            maxlength="8"
            placeholder="8 位新密码"
            :disabled="passwordSaving"
            @keyup.enter="submitPasswordChange"
          />
        </el-form-item>
        <el-form-item label="确认新密码">
          <el-input
            v-model="confirmPassword"
            type="password"
            show-password
            maxlength="8"
            placeholder="再次输入 8 位新密码"
            :disabled="passwordSaving"
            @keyup.enter="submitPasswordChange"
          />
        </el-form-item>
      </el-form>

      <p class="pwd-rule">
        新密码必须为 8 位，且包含字母与数字（或符号）中的至少两类。数据库与全部加密报告会同步换密钥。
      </p>
      <p v-if="passwordError" class="pwd-error">{{ passwordError }}</p>

      <div class="pwd-actions">
        <el-button :disabled="passwordSaving" @click="clearPasswordForm">清空</el-button>
        <el-button
          type="primary"
          :loading="passwordSaving"
          :disabled="!passwordValid || passwordSaving"
          @click="submitPasswordChange"
        >
          确认修改
        </el-button>
      </div>
    </PanelCard>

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

    <PanelCard title="隐私与安全边界" subtitle="请如实理解本软件能做什么、不能做什么">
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

    <PanelCard title="版本信息">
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
  </div>
</template>

<style scoped>
.grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  margin-bottom: 16px;
}

.theme-panel {
  grid-column: 1 / -1;
}

.section-label {
  margin-bottom: 12px;
  font-size: 13.5px;
  font-weight: 600;
}

.theme-options {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 14px;
}

.theme-card {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  min-width: 0;
  padding: 10px 10px 12px;
  border: 2px solid transparent;
  border-radius: 11px;
  background: transparent;
  color: var(--ht-text);
  text-align: center;
  cursor: pointer;
  transition: border-color 0.15s ease, background 0.15s ease;
}

.theme-card:hover:not(:disabled) {
  background: var(--ht-primary-weak);
}

.theme-card.active {
  border-color: var(--ht-primary);
}

.theme-card:disabled {
  cursor: default;
}

.theme-preview {
  display: flex;
  height: 92px;
  margin-bottom: 10px;
  border: 1px solid #d6e0ee;
  border-radius: 9px;
  overflow: hidden;
  background: #f8fafd;
}

.demo-side {
  width: 24%;
  background: #fff;
  border-right: 1px solid rgba(120, 138, 164, 0.16);
}

.demo-main {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 7px;
  padding: 13px 11px;
}

.demo-bar {
  height: 7px;
  border-radius: 4px;
  background: rgba(120, 138, 164, 0.35);
}

.demo-bar.short {
  width: 62%;
}

.demo-block {
  flex: 1;
  border-radius: 6px;
  background: rgba(120, 138, 164, 0.16);
}

.theme-preview--dark {
  border-color: #3b4658;
  background: #262f3d;
}

.theme-preview--dark .demo-side {
  background: #1b2230;
  border-color: rgba(255, 255, 255, 0.06);
}

.theme-preview--dark .demo-bar {
  background: rgba(226, 232, 240, 0.42);
}

.theme-preview--dark .demo-block {
  background: rgba(226, 232, 240, 0.12);
}

.theme-preview--system {
  border-color: #3b4658;
  background: linear-gradient(90deg, #f8fafd 0 50%, #262f3d 50% 100%);
}

.theme-preview--system .demo-side {
  background: #fff;
}

.theme-preview--system .demo-main {
  background: linear-gradient(90deg, rgba(255, 255, 255, 0) 0 22%, rgba(38, 47, 61, 0) 22% 100%);
}

.theme-name {
  font-size: 13.5px;
  font-weight: 600;
  line-height: 1.4;
}

.theme-hint {
  margin-top: 3px;
  font-size: 11.5px;
  color: var(--ht-text-2);
  line-height: 1.5;
}

.row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 18px;
}

.row-label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
  min-width: 0;
}

.row > .el-select,
.row > .el-button {
  flex: none;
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

.divider {
  height: 1px;
  background: var(--ht-border);
  margin: 14px 0;
}

.path-box {
  margin-top: 8px;
  background: var(--ht-surface-subtle);
  border: 1px solid var(--ht-border);
  border-radius: 8px;
  padding: 9px 11px;
  font-size: 11.5px;
  word-break: break-all;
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
  grid-template-columns: repeat(4, 1fr);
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
  border-top: 1px solid var(--ht-border, rgba(148, 163, 184, 0.25));
}

.update-copy {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12.5px;
  color: var(--ht-text-2, #6b7280);
}

.update-copy strong {
  font-size: 13px;
  color: var(--ht-text, #374151);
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
