<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import { createReminder, deleteReminder, getHealthArchive, getReminders } from '@/api/statistics';
import { useSessionStore } from '@/stores/session';
import { dataVersion } from '@/utils/dataRefresh';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { bmi, calcAge, formatDate, genderLabel } from '@/utils/format';
import type { ArchiveView, HealthReminder } from '@/types';

const router = useRouter();
const session = useSessionStore();

const archive = ref<ArchiveView | null>(null);
const reminders = ref<HealthReminder[]>([]);
const loading = ref(false);

const dialogVisible = ref(false);
const saving = ref(false);
const form = reactive({
  title: '',
  remindDate: '',
  content: '',
});

const memberId = computed(() => session.currentMemberId);
const member = computed(() => archive.value?.member ?? session.currentMember ?? null);

async function load(): Promise<void> {
  if (!memberId.value) {
    archive.value = null;
    reminders.value = [];
    return;
  }
  loading.value = true;
  try {
    const [data, list] = await Promise.all([
      getHealthArchive(memberId.value),
      getReminders(memberId.value),
    ]);
    archive.value = data;
    reminders.value = list.filter((r) => !r.memberId || r.memberId === memberId.value);
  } catch (err) {
    notifyError(err);
  } finally {
    loading.value = false;
  }
}

function openReport(reportId: string | null): void {
  if (!reportId) return;
  router.push({ name: 'report-detail', params: { id: reportId } });
}

function choose(memberIdValue: string): void {
  session.setCurrentMember(memberIdValue);
}

function openNewReminder(): void {
  Object.assign(form, { title: '', remindDate: '', content: '' });
  dialogVisible.value = true;
}

async function submitReminder(): Promise<void> {
  if (!form.title.trim()) {
    notifyError(new Error('请填写提醒标题。'));
    return;
  }
  saving.value = true;
  try {
    await createReminder({
      memberId: memberId.value || null,
      title: form.title.trim(),
      remindDate: form.remindDate || null,
      content: form.content || null,
    });
    notifySuccess('提醒已添加。');
    dialogVisible.value = false;
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    saving.value = false;
  }
}

async function removeReminder(item: HealthReminder): Promise<void> {
  try {
    await ElMessageBox.confirm(`删除提醒「${item.title}」？`, '删除提醒', {
      confirmButtonText: '删除',
      cancelButtonText: '取消',
      type: 'warning',
    });
  } catch {
    return;
  }
  try {
    await deleteReminder(item.id);
    await load();
  } catch (err) {
    notifyError(err);
  }
}

onMounted(load);
watch(memberId, load);
watch(dataVersion, () => {
  if (session.unlocked) void load();
});
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">健康档案</h1>
        <p class="ht-page-desc">每位成员独立建档：基本资料、历史报告、异常指标与体检提醒。</p>
      </div>
      <el-button :disabled="!memberId" @click="openNewReminder">
        <SvgIcon name="plus" :size="15" style="margin-right: 6px" />新增体检提醒
      </el-button>
    </div>

    <div v-if="!memberId" class="ht-card ht-card-pad picker">
      <p class="picker-title">请选择要查看的成员档案</p>
      <div class="member-chips">
        <button
          v-for="m in session.members"
          :key="m.id"
          class="member-chip"
          @click="choose(m.id)"
        >
          <span class="chip-avatar">{{ m.name.slice(0, 1) }}</span>
          <span>
            <strong>{{ m.name }}</strong>
            <em>{{ m.reportCount }} 份报告</em>
          </span>
        </button>
        <div v-if="session.members.length === 0" class="ht-muted">
          还没有家庭成员，请先到「家庭成员」新增。
        </div>
      </div>
    </div>

    <template v-else>
      <div v-loading="loading" class="top-grid">
        <PanelCard title="基本资料">
          <div class="profile">
            <div class="avatar-lg">{{ member?.name?.slice(0, 1) ?? '—' }}</div>
            <div class="profile-main">
              <div class="profile-name">
                {{ member?.name }}
                <span class="ht-muted">{{ genderLabel(member?.gender ?? 'unknown') }}</span>
              </div>
              <div class="profile-meta">
                <span>{{ calcAge(member?.birthday ?? null) ?? '—' }} 岁</span>
                <span>身高 {{ member?.height ? `${member.height} cm` : '—' }}</span>
                <span>体重 {{ member?.weight ? `${member.weight} kg` : '—' }}</span>
                <span>BMI {{ bmi(member?.height ?? null, member?.weight ?? null) }}</span>
                <span>血型 {{ member?.bloodType || '未填写' }}</span>
              </div>
              <p v-if="member?.remark" class="profile-remark">{{ member.remark }}</p>
            </div>
          </div>
        </PanelCard>

        <PanelCard title="档案概览">
          <div class="stat-row">
            <div class="stat-block">
              <span class="num ht-num">{{ archive?.reportCount ?? 0 }}</span>
              <span class="lbl">历史报告</span>
            </div>
            <div class="stat-block">
              <span class="num ht-num ht-abnormal-high">{{ archive?.abnormalCount ?? 0 }}</span>
              <span class="lbl">含异常报告</span>
            </div>
            <div class="stat-block">
              <span class="num ht-num ht-abnormal-normal">{{ archive?.normalCount ?? 0 }}</span>
              <span class="lbl">全部正常</span>
            </div>
          </div>
          <div v-if="(archive?.abnormalTop?.length ?? 0) > 0" class="top-abnormal">
            <div class="top-title">高频异常项目</div>
            <div class="top-list">
              <span v-for="item in archive?.abnormalTop ?? []" :key="item.name" class="top-pill">
                {{ item.name }} · {{ item.value }} 次
              </span>
            </div>
          </div>
          <div v-else class="ht-muted" style="margin-top: 12px">暂无异常记录。</div>
        </PanelCard>
      </div>

      <div class="bottom-grid">
        <PanelCard title="健康时间轴" subtitle="报告与提醒按日期倒序排列">
          <div v-if="(archive?.timeline?.length ?? 0) > 0" class="timeline">
            <div
              v-for="(entry, index) in archive?.timeline ?? []"
              :key="index"
              class="timeline-item"
              :class="{ clickable: !!entry.reportId }"
              @click="openReport(entry.reportId)"
            >
              <div class="dot" :class="entry.kind" />
              <div class="line" />
              <div class="entry-body">
                <div class="entry-head">
                  <span class="entry-title">{{ entry.title }}</span>
                  <span class="entry-date">{{ formatDate(entry.date) }}</span>
                </div>
                <div class="entry-sub">{{ entry.subtitle }}</div>
              </div>
            </div>
          </div>
          <div v-else class="ht-empty">该成员暂无历史记录。</div>
        </PanelCard>

        <PanelCard title="体检提醒">
          <div v-if="reminders.length > 0" class="reminder-list">
            <div v-for="item in reminders" :key="item.id" class="reminder">
              <div class="reminder-main">
                <div class="reminder-title">{{ item.title }}</div>
                <div class="ht-muted">{{ formatDate(item.remindDate) }}</div>
                <div v-if="item.content" class="reminder-content">{{ item.content }}</div>
              </div>
              <el-button text size="small" type="danger" @click="removeReminder(item)">
                <SvgIcon name="trash" :size="14" />
              </el-button>
            </div>
          </div>
          <div v-else class="ht-empty">
            <p style="margin: 0 0 12px">尚未设置体检提醒。</p>
            <el-button size="small" type="primary" @click="openNewReminder">添加提醒</el-button>
          </div>
        </PanelCard>
      </div>
    </template>

    <el-dialog v-model="dialogVisible" title="新增体检提醒" width="460px" destroy-on-close>
      <el-form label-width="76px">
        <el-form-item label="标题" required>
          <el-input v-model="form.title" maxlength="50" placeholder="如：半年后复查血脂" />
        </el-form-item>
        <el-form-item label="提醒日期">
          <el-date-picker
            v-model="form.remindDate"
            type="date"
            value-format="YYYY-MM-DD"
            style="width: 100%"
          />
        </el-form-item>
        <el-form-item label="备注">
          <el-input v-model="form.content" type="textarea" :rows="3" maxlength="200" show-word-limit />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="saving" @click="submitReminder">保存</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.picker {
  max-width: 720px;
}

.picker-title {
  margin: 0 0 14px;
  font-size: 14px;
  font-weight: 600;
}

.member-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}

.member-chip {
  display: flex;
  align-items: center;
  gap: 10px;
  border: 1px solid var(--ht-border);
  background: var(--ht-card);
  border-radius: 10px;
  padding: 10px 14px;
  cursor: pointer;
  font-family: inherit;
  text-align: left;
}

.member-chip:hover {
  border-color: var(--ht-primary);
  background: var(--ht-primary-weak);
}

.chip-avatar {
  width: 30px;
  height: 30px;
  border-radius: 8px;
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 600;
}

.member-chip strong {
  display: block;
  font-size: 13px;
}

.member-chip em {
  font-style: normal;
  font-size: 11px;
  color: var(--ht-text-2);
}

.top-grid {
  display: grid;
  grid-template-columns: 1.1fr 1fr;
  gap: 16px;
  margin-bottom: 16px;
}

.profile {
  display: flex;
  gap: 14px;
}

.avatar-lg {
  width: 52px;
  height: 52px;
  border-radius: 14px;
  background: var(--ht-primary);
  color: var(--ht-on-accent);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 20px;
  font-weight: 600;
  flex: none;
}

.profile-name {
  font-size: 16px;
  font-weight: 600;
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.profile-name .ht-muted {
  font-size: 12px;
  font-weight: 400;
}

.profile-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  margin-top: 6px;
  font-size: 12.5px;
  color: var(--ht-text-3);
}

.profile-remark {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--ht-text-2);
  background: var(--ht-surface-subtle);
  border-radius: 8px;
  padding: 7px 10px;
  line-height: 1.6;
}

.stat-row {
  display: flex;
  gap: 28px;
}

.stat-block {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.stat-block .num {
  font-size: 24px;
  font-weight: 600;
}

.stat-block .lbl {
  font-size: 11.5px;
  color: var(--ht-text-2);
}

.top-abnormal {
  margin-top: 16px;
}

.top-title {
  font-size: 12.5px;
  color: var(--ht-text-2);
  margin-bottom: 8px;
}

.top-list {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.top-pill {
  font-size: 11.5px;
  background: var(--ht-high-weak);
  color: #9a5a1f;
  border-radius: 999px;
  padding: 3px 10px;
}

.bottom-grid {
  display: grid;
  grid-template-columns: 1.35fr 1fr;
  gap: 16px;
}

.timeline {
  display: flex;
  flex-direction: column;
  max-height: 420px;
  overflow-y: auto;
  padding-left: 4px;
}

.timeline-item {
  display: grid;
  grid-template-columns: 14px 1fr;
  gap: 10px;
  position: relative;
  padding: 6px 0 14px;
}

.timeline-item.clickable {
  cursor: pointer;
}

.timeline-item.clickable:hover .entry-title {
  color: var(--ht-primary);
}

.dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: var(--ht-primary);
  margin-top: 5px;
  z-index: 1;
}

.dot.reminder {
  background: var(--ht-high);
}

.line {
  position: absolute;
  left: 4px;
  top: 16px;
  bottom: -2px;
  width: 1px;
  background: var(--ht-border);
}

.timeline-item:last-child .line {
  display: none;
}

.entry-body {
  min-width: 0;
}

.entry-head {
  display: flex;
  justify-content: space-between;
  gap: 10px;
}

.entry-title {
  font-size: 13px;
  font-weight: 500;
}

.entry-date {
  font-size: 11.5px;
  color: var(--ht-text-2);
  flex: none;
}

.entry-sub {
  font-size: 11.5px;
  color: var(--ht-text-2);
  margin-top: 3px;
}

.reminder-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
  max-height: 420px;
  overflow-y: auto;
}

.reminder {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--ht-border);
  border-radius: 9px;
}

.reminder-title {
  font-size: 13px;
  font-weight: 500;
}

.reminder-content {
  margin-top: 4px;
  font-size: 11.5px;
  color: var(--ht-text-3);
  line-height: 1.6;
}

</style>
