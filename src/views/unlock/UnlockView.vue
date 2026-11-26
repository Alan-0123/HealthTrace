<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { ElMessage } from 'element-plus';
import SvgIcon from '@/components/SvgIcon.vue';
import { useSessionStore } from '@/stores/session';
import { errorMessage } from '@/api/invoke';
import { isDarkTheme } from '@/utils/uiTheme';

const router = useRouter();
const route = useRoute();
const session = useSessionStore();

const password = ref('');
const confirmPassword = ref('');
const submitting = ref(false);
const errorText = ref('');
const statusLoaded = ref(false);
const statusError = ref('');

const mode = computed<'init' | 'unlock'>(() => (session.initialized ? 'unlock' : 'init'));
const reason = computed(() => String(route.query.reason ?? ''));
const version = computed(() => session.status?.appVersion ?? '1.0.0');
const cipher = computed(() => session.status?.cipherVersion ?? '');

function passwordLength(value: string): number {
  return Array.from(value).length;
}

function charClasses(value: string): number {
  return [
    /[a-zA-Z]/.test(value),
    /[0-9]/.test(value),
    /[^a-zA-Z0-9]/.test(value),
  ].filter(Boolean).length;
}

const strengthEmptyColor = computed(() => (isDarkTheme.value ? '#2b384c' : '#e6edf7'));

const strength = computed(() => {
  const dark = isDarkTheme.value;
  const value = password.value;
  if (!value) return { score: 0, label: '未输入', color: strengthEmptyColor.value };
  let score = 0;
  if (passwordLength(value) === 8) score += 1;
  const classes = charClasses(value);
  if (classes >= 2) score += 1;
  if (classes >= 3) score += 1;
  const labels = ['很弱', '较弱', '中等', '较强', '很强'];
  const colors = dark
    ? ['#ff6b6f', '#f0a35c', '#e8c45a', '#3ecf8e', '#2ba471']
    : ['#e5484d', '#e8833a', '#e8b23a', '#2ba471', '#1f8b5f'];
  return { score, label: labels[Math.min(score, 4)], color: colors[Math.min(score, 4)] };
});

const policyOk = computed(() => {
  const value = password.value;
  if (passwordLength(value) !== 8) return false;
  if (!value.trim()) return false;
  return charClasses(value) >= 2;
});

const canSubmit = computed(() => {
  if (submitting.value) return false;
  if (mode.value === 'unlock') return password.value.length > 0;
  return policyOk.value && confirmPassword.value === password.value;
});

onMounted(async () => {
  try {
    await session.refreshStatus();
    statusLoaded.value = true;
  } catch (err) {
    statusError.value = errorMessage(err);
  }
});

async function submit(): Promise<void> {
  errorText.value = '';
  if (mode.value === 'init') {
    if (password.value !== confirmPassword.value) {
      errorText.value = '两次输入的密码不一致。';
      return;
    }
    const length = passwordLength(password.value);
    if (length > 8) {
      errorText.value = '密码长度不能超过 8 位。';
      return;
    }
    if (length < 8) {
      errorText.value = '密码必须为 8 位。';
      return;
    }
    if (!policyOk.value) {
      errorText.value = '密码需包含字母与数字（或符号）中的至少两类。';
      return;
    }
    submitting.value = true;
    try {
      await session.init(password.value);
      password.value = '';
      confirmPassword.value = '';
      ElMessage.success('加密数据库已创建，请牢记密码。');
      await goNext();
    } catch (err) {
      errorText.value = errorMessage(err);
    } finally {
      submitting.value = false;
    }
    return;
  }

  submitting.value = true;
  try {
    await session.unlock(password.value);
    password.value = '';
    await goNext();
  } catch (err) {
    errorText.value = errorMessage(err);
    password.value = '';
  } finally {
    submitting.value = false;
  }
}

async function goNext(): Promise<void> {
  const redirect = typeof route.query.redirect === 'string' ? route.query.redirect : '';
  await router.replace(redirect && redirect.startsWith('/') ? redirect : '/dashboard');
}
</script>

<template>
  <div class="unlock-page">
    <section class="brand">
      <div class="brand-inner">
        <div class="logo">
          <SvgIcon name="pulse" :size="34" color="#ffffff" />
        </div>
        <h1>康迹 HealthTrace</h1>
        <p class="tagline">记录每一次检测，关注每一份健康。</p>

        <ul class="features">
          <li>
            <SvgIcon name="shield" :size="17" />
            <span>数据库 SQLCipher 加密，原始报告 AES-256-GCM 加密保存</span>
          </li>
          <li>
            <SvgIcon name="offline" :size="17" />
            <span>完全离线运行，医疗数据不出本机</span>
          </li>
          <li>
            <SvgIcon name="users" :size="17" />
            <span>家庭成员独立建档，报告与指标互不串联</span>
          </li>
        </ul>

        <p class="brand-foot">本地桌面应用 · {{ version }}</p>
      </div>
    </section>

    <section class="panel">
      <div class="form-card">
        <h2>{{ mode === 'init' ? '创建密码' : '解锁健康档案' }}</h2>
        <p class="sub">
          {{
            mode === 'init'
              ? '首次使用需要创建 8 位密码，用于加密本机全部医疗数据。'
              : '请输入密码解锁本地加密数据库。'
          }}
        </p>

        <el-alert
          v-if="reason === 'idle-timeout'"
          type="warning"
          :closable="false"
          show-icon
          title="长时间无操作，应用已自动锁定"
          description="重新输入密码即可继续使用，数据未被修改。"
          style="margin-bottom: 16px"
        />

        <el-alert
          v-if="statusError"
          type="error"
          :closable="false"
          show-icon
          title="无法访问本地后端"
          :description="statusError"
          style="margin-bottom: 16px"
        />

        <el-form label-position="top" @submit.prevent>
          <el-form-item :label="mode === 'init' ? '设置密码' : '密码'">
            <el-input
              v-model="password"
              type="password"
              show-password
              size="large"
              :placeholder="mode === 'init' ? '请输入 8 位密码' : '请输入密码'"
              :maxlength="mode === 'init' ? 8 : undefined"
              autofocus
              @keyup.enter="submit"
            />
          </el-form-item>

          <template v-if="mode === 'init'">
            <div class="strength">
              <div class="bars">
                <span
                  v-for="i in 4"
                  :key="i"
                  :style="{
                    background: i <= strength.score ? strength.color : strengthEmptyColor,
                  }"
                />
              </div>
              <span class="strength-label" :style="{ color: strength.color }">
                强度：{{ strength.label }}
              </span>
            </div>
            <el-form-item label="确认密码">
              <el-input
                v-model="confirmPassword"
                type="password"
                show-password
                size="large"
                placeholder="再次输入 8 位密码"
                maxlength="8"
                @keyup.enter="submit"
              />
            </el-form-item>
            <p class="hint">
              固定 8 位，需包含字母与数字（或符号）中的至少两类。密码不会保存在任何位置。
            </p>
          </template>

          <p v-if="errorText" class="error">{{ errorText }}</p>

          <el-button
            type="primary"
            size="large"
            class="submit"
            :loading="submitting"
            :disabled="!canSubmit"
            @click="submit"
          >
            {{ mode === 'init' ? '创建并进入' : '解锁' }}
          </el-button>
        </el-form>

        <div class="notice">
          <SvgIcon name="info" :size="16" color="#8492A6" />
          <div>
            <strong>请务必牢记密码。</strong>
            密码遗失且没有可用备份时，数据可能永久无法恢复；系统不提供明文密码找回功能。
          </div>
        </div>

        <div class="meta">
          <span v-if="cipher">SQLCipher {{ cipher }}</span>
          <span>版本 {{ version }}</span>
          <span v-if="statusLoaded && !session.initialized">尚未创建本地数据库</span>
        </div>
      </div>
    </section>
  </div>
</template>

<style scoped>
.unlock-page {
  display: grid;
  grid-template-columns: 1.05fr 1fr;
  min-height: 100%;
  background: var(--ht-bg);
}

.brand {
  background: #2f6fe0;
  color: var(--ht-on-accent);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 56px;
}

.brand-inner {
  max-width: 440px;
}

.logo {
  width: 62px;
  height: 62px;
  border-radius: 16px;
  background: rgba(255, 255, 255, 0.16);
  display: flex;
  align-items: center;
  justify-content: center;
  margin-bottom: 22px;
}

.brand h1 {
  font-size: 30px;
  margin: 0 0 8px;
  letter-spacing: 0.4px;
}

.tagline {
  margin: 0 0 34px;
  font-size: 14px;
  color: rgba(255, 255, 255, 0.82);
}

.features {
  list-style: none;
  padding: 0;
  margin: 0 0 44px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.features li {
  display: flex;
  gap: 10px;
  align-items: flex-start;
  font-size: 13px;
  line-height: 1.6;
  color: rgba(255, 255, 255, 0.9);
}

.features svg {
  flex: none;
  margin-top: 2px;
  opacity: 0.9;
}

.brand-foot {
  font-size: 12px;
  color: rgba(255, 255, 255, 0.6);
  margin: 0;
}

.panel {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 40px;
}

.form-card {
  width: 100%;
  max-width: 420px;
  background: var(--ht-card);
  border: 1px solid var(--ht-border);
  border-radius: 16px;
  padding: 32px 32px 26px;
  box-shadow: var(--ht-shadow-md);
}

.form-card h2 {
  margin: 0 0 6px;
  font-size: 21px;
  font-weight: 600;
}

.sub {
  margin: 0 0 20px;
  color: var(--ht-text-2);
  font-size: 13px;
  line-height: 1.6;
}

.strength {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: -6px 0 14px;
}

.bars {
  display: flex;
  gap: 4px;
  flex: 1;
}

.bars span {
  height: 4px;
  border-radius: 4px;
  flex: 1;
  transition: background 0.2s ease;
}

.strength-label {
  font-size: 12px;
  white-space: nowrap;
}

.hint {
  font-size: 12px;
  color: var(--ht-text-2);
  margin: 0 0 14px;
  line-height: 1.6;
}

.error {
  color: var(--ht-danger);
  font-size: 13px;
  margin: 0 0 12px;
}

.submit {
  width: 100%;
  margin-top: 4px;
  height: 44px;
  font-size: 15px;
}

.notice {
  display: flex;
  gap: 8px;
  margin-top: 20px;
  padding: 12px 14px;
  background: var(--ht-surface-subtle);
  border: 1px solid var(--ht-border);
  border-radius: 10px;
  font-size: 12px;
  line-height: 1.7;
  color: var(--ht-text-3);
}

.notice svg {
  flex: none;
  margin-top: 2px;
}

.notice strong {
  color: var(--ht-text);
}

.meta {
  display: flex;
  gap: 14px;
  margin-top: 16px;
  color: var(--ht-text-4);
  font-size: 11px;
  flex-wrap: wrap;
}

@media (max-width: 1100px) {
  .unlock-page {
    grid-template-columns: 1fr;
  }
  .brand {
    display: none;
  }
}
</style>
