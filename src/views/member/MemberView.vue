<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import { useRouter } from 'vue-router';
import { ElMessage, ElMessageBox, type FormInstance, type FormRules } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import {
  createFamilyMember,
  deleteFamilyMember,
  updateFamilyMember,
} from '@/api/member';
import { useSessionStore } from '@/stores/session';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { calcAge, bmi, formatDate, genderLabel } from '@/utils/format';
import type { FamilyMember, MemberInput } from '@/types';

const router = useRouter();
const session = useSessionStore();

const loading = ref(false);
const dialogVisible = ref(false);
const submitting = ref(false);
const editingId = ref('');
const formRef = ref<FormInstance>();

const form = reactive<MemberInput>({
  name: '',
  gender: 'unknown',
  birthday: '',
  height: null,
  weight: null,
  bloodType: '',
  remark: '',
});

const rules: FormRules = {
  name: [
    { required: true, message: '请填写成员姓名', trigger: 'blur' },
    { max: 30, message: '姓名不超过 30 个字符', trigger: 'blur' },
  ],
  gender: [{ required: true, message: '请选择性别', trigger: 'change' }],
};

const deleteVisible = ref(false);
const deleteTarget = ref<FamilyMember | null>(null);
const deleteReports = ref(false);
const deleting = ref(false);

const dialogTitle = computed(() => (editingId.value ? '编辑家庭成员' : '新增家庭成员'));

const bloodTypes = ['A', 'B', 'AB', 'O', '未知'];

async function load(): Promise<void> {
  loading.value = true;
  try {
    await session.loadMembers();
  } catch (err) {
    notifyError(err);
  } finally {
    loading.value = false;
  }
}

function openCreate(): void {
  editingId.value = '';
  Object.assign(form, {
    name: '',
    gender: 'unknown',
    birthday: '',
    height: null,
    weight: null,
    bloodType: '',
    remark: '',
  });
  dialogVisible.value = true;
}

function openEdit(member: FamilyMember): void {
  editingId.value = member.id;
  Object.assign(form, {
    name: member.name,
    gender: member.gender,
    birthday: member.birthday ?? '',
    height: member.height,
    weight: member.weight,
    bloodType: member.bloodType ?? '',
    remark: member.remark ?? '',
  });
  dialogVisible.value = true;
}

async function submit(): Promise<void> {
  if (!formRef.value) return;
  const valid = await formRef.value.validate().catch(() => false);
  if (!valid) return;
  submitting.value = true;
  try {
    const payload: MemberInput = {
      name: form.name.trim(),
      gender: form.gender,
      birthday: form.birthday || null,
      height: form.height ?? null,
      weight: form.weight ?? null,
      bloodType: form.bloodType || null,
      remark: form.remark || null,
    };
    if (editingId.value) {
      await updateFamilyMember(editingId.value, payload);
      notifySuccess('成员信息已更新。');
    } else {
      await createFamilyMember(payload);
      notifySuccess('成员已创建。');
    }
    dialogVisible.value = false;
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    submitting.value = false;
  }
}

function askDelete(member: FamilyMember): void {
  deleteTarget.value = member;
  deleteReports.value = member.reportCount === 0;
  deleteVisible.value = true;
}

async function confirmDelete(): Promise<void> {
  const target = deleteTarget.value;
  if (!target) return;
  deleting.value = true;
  try {
    const result = await deleteFamilyMember(target.id, deleteReports.value);
    notifySuccess(
      `已删除成员「${target.name}」，同时删除 ${result.deletedReports} 份报告、${result.deletedFiles} 个加密文件。`,
    );
    deleteVisible.value = false;
    if (session.currentMemberId === target.id) session.setCurrentMember('');
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    deleting.value = false;
  }
}

function setCurrent(member: FamilyMember): void {
  session.setCurrentMember(member.id);
  ElMessage.success(`已切换到「${member.name}」的数据视图。`);
}

function openArchive(member: FamilyMember): void {
  session.setCurrentMember(member.id);
  router.push({ name: 'archive' });
}

async function confirmDeleteGuard(): Promise<void> {
  const target = deleteTarget.value;
  if (!target) return;
  if (target.reportCount > 0 && !deleteReports.value) {
    ElMessage.warning('该成员存在报告，请勾选“一并删除”或先单独删除报告。');
    return;
  }
  try {
    await ElMessageBox.confirm(
      '删除后不可恢复，建议先完成一次数据备份。',
      '再次确认',
      { confirmButtonText: '仍然删除', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  await confirmDelete();
}

onMounted(load);
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">家庭成员</h1>
        <p class="ht-page-desc">
          每位成员独立建档，报告与检测结果通过成员 ID 严格隔离；切换成员后各页面数据会重新加载。
        </p>
      </div>
      <el-button type="primary" @click="openCreate">
        <SvgIcon name="plus" :size="15" style="margin-right: 6px" />新增成员
      </el-button>
    </div>

    <PanelCard title="成员列表" :subtitle="`共 ${session.members.length} 位成员`">
      <el-table v-loading="loading" :data="session.members" size="default" empty-text="还没有家庭成员，请先新增">
        <el-table-column label="姓名" min-width="120">
          <template #default="{ row }">
            <div class="name-cell">
              <div class="avatar">{{ row.name.slice(0, 1) }}</div>
              <div>
                <div class="name">
                  {{ row.name }}
                  <span v-if="session.currentMemberId === row.id" class="current">当前</span>
                </div>
                <div class="ht-muted">{{ genderLabel(row.gender) }} · {{ calcAge(row.birthday) ?? '—' }} 岁</div>
              </div>
            </div>
          </template>
        </el-table-column>
        <el-table-column label="出生日期" width="120">
          <template #default="{ row }">{{ formatDate(row.birthday) }}</template>
        </el-table-column>
        <el-table-column label="身高 / 体重" width="130">
          <template #default="{ row }">
            <span class="ht-num">{{ row.height ? `${row.height} cm` : '—' }}</span>
            <span class="ht-muted"> / {{ row.weight ? `${row.weight} kg` : '—' }}</span>
          </template>
        </el-table-column>
        <el-table-column label="BMI" width="80" align="center">
          <template #default="{ row }">
            <span class="ht-num">{{ bmi(row.height, row.weight) }}</span>
          </template>
        </el-table-column>
        <el-table-column label="血型" width="80" align="center">
          <template #default="{ row }">{{ row.bloodType || '—' }}</template>
        </el-table-column>
        <el-table-column label="报告" width="80" align="center">
          <template #default="{ row }">
            <span class="ht-num">{{ row.reportCount }}</span>
          </template>
        </el-table-column>
        <el-table-column label="异常项" width="90" align="center">
          <template #default="{ row }">
            <span class="ht-num" :class="row.abnormalCount > 0 ? 'ht-abnormal-high' : ''">
              {{ row.abnormalCount }}
            </span>
          </template>
        </el-table-column>
        <el-table-column label="最近检查" width="210">
          <template #default="{ row }">{{ formatDate(row.lastExamDate) }}</template>
        </el-table-column>
        <el-table-column label="操作" width="250" fixed="right">
          <template #default="{ row }">
            <el-button text size="small" @click="setCurrent(row)">切换</el-button>
            <el-button text size="small" @click="openArchive(row)">档案</el-button>
            <el-button text size="small" @click="openEdit(row)">编辑</el-button>
            <el-button text size="small" type="danger" @click="askDelete(row)">删除</el-button>
          </template>
        </el-table-column>
      </el-table>
    </PanelCard>

    <el-dialog v-model="dialogVisible" :title="dialogTitle" width="520px" destroy-on-close>
      <el-form ref="formRef" :model="form" :rules="rules" label-width="88px">
        <el-form-item label="姓名" prop="name">
          <el-input v-model="form.name" maxlength="30" placeholder="如：张三" />
        </el-form-item>
        <el-form-item label="性别" prop="gender">
          <el-radio-group v-model="form.gender">
            <el-radio value="male">男</el-radio>
            <el-radio value="female">女</el-radio>
            <el-radio value="unknown">未填写</el-radio>
          </el-radio-group>
        </el-form-item>
        <el-form-item label="出生日期">
          <el-date-picker
            v-model="form.birthday"
            type="date"
            value-format="YYYY-MM-DD"
            placeholder="选择日期"
            style="width: 100%"
          />
        </el-form-item>
        <el-row :gutter="12">
          <el-col :span="12">
            <el-form-item label="身高">
              <el-input-number v-model="form.height" :min="30" :max="300" :precision="1" controls-position="right" style="width: 100%" />
              <span class="unit">cm</span>
            </el-form-item>
          </el-col>
          <el-col :span="12">
            <el-form-item label="体重">
              <el-input-number v-model="form.weight" :min="2" :max="500" :precision="1" controls-position="right" style="width: 100%" />
              <span class="unit">kg</span>
            </el-form-item>
          </el-col>
        </el-row>
        <el-form-item label="血型">
          <el-select v-model="form.bloodType" placeholder="可留空" clearable style="width: 100%">
            <el-option v-for="b in bloodTypes" :key="b" :value="b" :label="b" />
          </el-select>
        </el-form-item>
        <el-form-item label="备注">
          <el-input v-model="form.remark" type="textarea" :rows="2" maxlength="200" show-word-limit placeholder="既往病史、过敏史等（可选）" />
        </el-form-item>
        <p class="privacy-note">
          <SvgIcon name="shield" :size="13" color="#2ba471" />
          身份证号等敏感信息默认不采集，系统不需要也建议不要填写。
        </p>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="submitting" @click="submit">保存</el-button>
      </template>
    </el-dialog>

    <el-dialog v-model="deleteVisible" title="删除家庭成员" width="520px" destroy-on-close>
      <div v-if="deleteTarget" class="delete-body">
        <p>
          即将删除成员 <strong>{{ deleteTarget.name }}</strong>。
        </p>
        <p v-if="deleteTarget.reportCount > 0" class="warn">
          该成员下有 <strong>{{ deleteTarget.reportCount }}</strong> 份报告、
          <strong>{{ deleteTarget.abnormalCount }}</strong> 条异常记录。删除成员时必须同时处理这些报告与加密原始文件。
        </p>
        <el-checkbox v-if="deleteTarget.reportCount > 0" v-model="deleteReports">
          一并删除该成员的全部报告、检测结果与加密原始文件
        </el-checkbox>
        <p class="ht-muted" style="margin-top: 12px">
          该操作不可撤销。如不确定，请先在「数据备份」中创建一次完整备份。
        </p>
      </div>
      <template #footer>
        <el-button @click="deleteVisible = false">取消</el-button>
        <el-button type="danger" :loading="deleting" @click="confirmDeleteGuard">删除</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.name-cell {
  display: flex;
  align-items: center;
  gap: 10px;
}

.avatar {
  width: 32px;
  height: 32px;
  border-radius: 9px;
  background: var(--ht-primary-weak);
  color: var(--ht-primary);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 13px;
  font-weight: 600;
  flex: none;
}

.name {
  font-size: 13.5px;
  font-weight: 500;
  display: flex;
  align-items: center;
  gap: 6px;
}

.current {
  font-size: 10.5px;
  color: var(--ht-primary);
  background: var(--ht-primary-weak);
  border-radius: 4px;
  padding: 0 5px;
  line-height: 16px;
  font-weight: 400;
}

.unit {
  margin-left: 6px;
  color: var(--ht-text-2);
  font-size: 12px;
}

.privacy-note {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 11.5px;
  color: var(--ht-text-2);
  margin: 0;
}

.delete-body p {
  margin: 0 0 10px;
  font-size: 13px;
  line-height: 1.7;
}

.delete-body .warn {
  padding: 10px 12px;
  background: var(--ht-high-weak);
  border-radius: 8px;
  color: #9a5a1f;
}
</style>
