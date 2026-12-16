<script setup lang="ts">
import { onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { open } from '@tauri-apps/plugin-dialog';
import { ElMessage, ElMessageBox } from 'element-plus';
import PanelCard from '@/components/PanelCard.vue';
import SvgIcon from '@/components/SvgIcon.vue';
import {
  createBackup,
  deleteBackup,
  getBackupRecords,
  getBackupStatus,
  restoreBackup,
  verifyBackup,
} from '@/api/backup';
import { useSessionStore } from '@/stores/session';
import { dataVersion } from '@/utils/dataRefresh';
import { notifyError, notifySuccess } from '@/utils/feedback';
import { formatDateTime, formatFileSize, statusTagType } from '@/utils/format';
import type { BackupRecord, BackupStatus, BackupVerifyResult } from '@/types';

const router = useRouter();
const session = useSessionStore();

const status = ref<BackupStatus | null>(null);
const records = ref<BackupRecord[]>([]);
const loading = ref(false);
const backingUp = ref(false);
const restoring = ref(false);
const deletingId = ref<string | null>(null);
const includeFiles = ref(true);
const verifyResult = ref<BackupVerifyResult | null>(null);
const verifyVisible = ref(false);

async function load(): Promise<void> {
  loading.value = true;
  try {
    const [s, list] = await Promise.all([getBackupStatus(), getBackupRecords()]);
    status.value = s;
    records.value = list;
  } catch (err) {
    notifyError(err);
  } finally {
    loading.value = false;
  }
}

async function pickDirectory(): Promise<string | null> {
  try {
    const selected = await open({ directory: true, multiple: false, title: '选择备份保存目录' });
    if (!selected || Array.isArray(selected)) return null;
    return selected;
  } catch (err) {
    notifyError(err);
    return null;
  }
}

async function startBackup(): Promise<void> {
  const dir = await pickDirectory();
  if (!dir) return;
  backingUp.value = true;
  try {
    const record = await createBackup(dir, includeFiles.value);
    notifySuccess(`备份完成：${record.fileName}（${formatFileSize(record.size)}）`);
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    backingUp.value = false;
  }
}

async function quickBackup(): Promise<void> {
  backingUp.value = true;
  try {
    const record = await createBackup(null, includeFiles.value);
    notifySuccess(`备份完成：${record.fileName}（${formatFileSize(record.size)}）`);
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    backingUp.value = false;
  }
}

async function pickBackupFile(): Promise<string | null> {
  try {
    const selected = await open({
      multiple: false,
      directory: false,
      title: '选择备份文件',
      filters: [{ name: '康迹备份文件', extensions: ['htbak'] }],
    });
    if (!selected || Array.isArray(selected)) return null;
    return selected;
  } catch (err) {
    notifyError(err);
    return null;
  }
}

async function doVerify(path?: string): Promise<void> {
  const target = path ?? (await pickBackupFile());
  if (!target) return;
  try {
    const result = await verifyBackup(target);
    verifyResult.value = result;
    verifyVisible.value = true;
  } catch (err) {
    notifyError(err);
  }
}

async function doRestore(path?: string): Promise<void> {
  const target = path ?? (await pickBackupFile());
  if (!target) return;
  try {
    await ElMessageBox.confirm(
      '恢复会用备份内容替换当前数据库与报告文件。恢复前系统会自动把现有数据另存为 .bak-时间戳 文件，但仍建议先手动备份一次。确定继续？',
      '恢复备份',
      { confirmButtonText: '继续恢复', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }
  restoring.value = true;
  try {
    const outcome = await restoreBackup(target);
    ElMessage.success(outcome.message);
    await session.refreshStatus();
    await load();
    router.push({ name: 'dashboard' });
  } catch (err) {
    notifyError(err);
  } finally {
    restoring.value = false;
  }
}

/** 删除备份：物理删除本地文件并移除记录；文件缺失时仍清理记录。 */
async function doDelete(record: BackupRecord): Promise<void> {
  if (deletingId.value) return;
  try {
    await ElMessageBox.confirm(
      `将永久删除备份文件「${record.fileName}」及其记录，此操作不可恢复。确定继续？`,
      '删除备份',
      { confirmButtonText: '删除', cancelButtonText: '取消', type: 'warning' },
    );
  } catch {
    return;
  }

  deletingId.value = record.id;
  try {
    const outcome = await deleteBackup(record.id);
    if (outcome.fileMissing) {
      ElMessage.warning(`本地文件「${outcome.fileName}」可能已被手动删除，已移除对应记录。`);
    } else {
      ElMessage.success(`备份「${outcome.fileName}」已删除。`);
    }
    await load();
  } catch (err) {
    notifyError(err);
  } finally {
    deletingId.value = null;
  }
}

// 任何页面发起的备份/恢复成功后，invoke 会递增 dataVersion，此处据此刷新列表与状态。
watch(dataVersion, () => {
  if (session.unlocked) void load();
});

onMounted(load);
</script>

<template>
  <div class="ht-page">
    <div class="ht-page-head">
      <div>
        <h1 class="ht-page-title">数据备份与恢复</h1>
        <p class="ht-page-desc">
          备份为单一加密文件，内含 SQLCipher 数据库与全部加密报告文件；不含明文，可离线拷贝保存。
        </p>
      </div>
      <div class="head-actions">
        <el-checkbox v-model="includeFiles">包含报告原始文件</el-checkbox>
        <el-button :loading="backingUp" @click="startBackup">
          <SvgIcon name="folder" :size="15" style="margin-right: 6px" />选择目录备份
        </el-button>
        <el-button type="primary" :loading="backingUp" @click="quickBackup">
          <SvgIcon name="download" :size="15" style="margin-right: 6px" />立即备份
        </el-button>
      </div>
    </div>

    <div class="top-grid">
      <PanelCard title="备份状态">
        <div class="status-body">
          <div class="status-line">
            <span class="k">备份目录</span>
            <span class="v ht-mono">{{ status?.backupDir || '—' }}</span>
          </div>
          <div class="status-line">
            <span class="k">备份数量</span>
            <span class="v ht-num">{{ status?.count ?? 0 }}</span>
          </div>
          <div class="status-line">
            <span class="k">占用空间</span>
            <span class="v">{{ formatFileSize(status?.totalSize) }}</span>
          </div>
          <div class="status-line">
            <span class="k">最近备份</span>
            <span class="v">{{ status?.lastBackupAt || '尚未备份' }}</span>
          </div>
          <div class="status-line">
            <span class="k">文件位置</span>
            <span class="v ht-mono" style="max-width: 62%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap">
              {{ status?.lastBackupPath || '—' }}
            </span>
          </div>
        </div>
      </PanelCard>

      <PanelCard title="从文件恢复" subtitle="支持选择任意位置的 .htbak 备份文件">
        <p class="restore-note">
          恢复前会先校验备份结构与数据库可解密性；校验不通过会直接终止，原数据不受影响。
        </p>
        <div class="restore-actions">
          <el-button :disabled="restoring" @click="doVerify()">校验备份文件</el-button>
          <el-button type="danger" plain :loading="restoring" @click="doRestore()">
            选择文件并恢复
          </el-button>
        </div>
        <div class="tips">
          <SvgIcon name="info" :size="13" color="#8492A6" />
          备份文件使用当前主密码派生出的密钥加密；更换主密码后旧备份将无法解密。
        </div>
      </PanelCard>
    </div>

    <PanelCard title="备份记录" :subtitle="`共 ${records.length} 条`">
      <el-table v-loading="loading" :data="records" size="small" empty-text="暂无备份记录">
        <el-table-column label="文件名" min-width="240" show-overflow-tooltip>
          <template #default="{ row }">
            <div class="file-cell">
              <SvgIcon name="database" :size="14" color="#3478F6" />
              <span>{{ row.fileName }}</span>
            </div>
          </template>
        </el-table-column>
        <el-table-column label="大小" width="100">
          <template #default="{ row }">{{ formatFileSize(row.size) }}</template>
        </el-table-column>
        <el-table-column label="报告数" width="90" align="center">
          <template #default="{ row }">
            <span class="ht-num">{{ row.reportCount }}</span>
          </template>
        </el-table-column>
        <el-table-column label="文件数" width="90" align="center">
          <template #default="{ row }">
            <span class="ht-num">{{ row.fileCount }}</span>
          </template>
        </el-table-column>
        <el-table-column label="含原始文件" width="110" align="center">
          <template #default="{ row }">{{ row.includesFiles ? '是' : '否' }}</template>
        </el-table-column>
        <el-table-column label="状态" width="100">
          <template #default="{ row }">
            <el-tag size="small" :type="statusTagType(row.status)" effect="light">
              {{ row.status === 'restored' ? '已用于恢复' : '成功' }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column label="时间" width="150">
          <template #default="{ row }">{{ formatDateTime(row.createdAt) }}</template>
        </el-table-column>
        <el-table-column label="操作" width="190" fixed="right">
          <template #default="{ row: record }">
            <el-button text size="small" @click="doVerify(record.filePath)">校验</el-button>
            <el-button text size="small" type="danger" @click="doRestore(record.filePath)">恢复</el-button>
            <el-button
              text
              size="small"
              type="danger"
              :loading="deletingId === record.id"
              :disabled="deletingId !== null"
              @click="doDelete(record)"
            >删除</el-button>
          </template>
        </el-table-column>
      </el-table>
    </PanelCard>

    <el-dialog v-model="verifyVisible" title="备份校验结果" width="480px">
      <div v-if="verifyResult" class="verify">
        <div class="verify-head" :class="verifyResult.valid ? 'ok' : 'fail'">
          <SvgIcon :name="verifyResult.valid ? 'check' : 'close'" :size="18" />
          <span>{{ verifyResult.valid ? '备份完整可用' : '备份不可用' }}</span>
        </div>
        <div class="verify-line"><span>文件</span><span>{{ verifyResult.fileName }}</span></div>
        <div class="verify-line"><span>大小</span><span>{{ formatFileSize(verifyResult.size) }}</span></div>
        <div class="verify-line">
          <span>创建时间</span><span>{{ verifyResult.createdAt || '未记录' }}</span>
        </div>
        <div class="verify-line"><span>包含报告</span><span>{{ verifyResult.reportCount }} 份</span></div>
        <div class="verify-line"><span>包含文件</span><span>{{ verifyResult.fileCount }} 个</span></div>
        <div class="verify-line">
          <span>数据库可读</span><span>{{ verifyResult.databaseReadable ? '是' : '否' }}</span>
        </div>
        <p class="verify-msg">{{ verifyResult.message }}</p>
      </div>
      <template #footer>
        <el-button type="primary" @click="verifyVisible = false">知道了</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.head-actions {
  display: flex;
  align-items: center;
  gap: 10px;
}

.top-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  margin-bottom: 16px;
}

.status-body {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.status-line {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  font-size: 12.5px;
}

.status-line .k {
  color: var(--ht-text-2);
  flex: none;
}

.restore-note {
  margin: 0 0 12px;
  font-size: 12.5px;
  color: var(--ht-text-3);
  line-height: 1.7;
}

.restore-actions {
  display: flex;
  gap: 10px;
}

.tips {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 14px;
  font-size: 11.5px;
  color: var(--ht-text-2);
  line-height: 1.6;
}

.file-cell {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
}

.verify {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.verify-head {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 600;
  padding: 10px 12px;
  border-radius: 9px;
  margin-bottom: 4px;
}

.verify-head.ok {
  background: var(--ht-normal-weak);
  color: var(--ht-normal);
}

.verify-head.fail {
  background: var(--ht-danger-weak);
  color: var(--ht-danger);
}

.verify-line {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  font-size: 12.5px;
}

.verify-line span:first-child {
  color: var(--ht-text-2);
}

.verify-msg {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--ht-text-3);
  background: var(--ht-surface-subtle);
  border-radius: 8px;
  padding: 8px 10px;
  line-height: 1.6;
}

</style>
