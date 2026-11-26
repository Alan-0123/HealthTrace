import { defineStore } from 'pinia';
import {
  getAppStatus,
  initDatabase,
  lockDatabase,
  unlockDatabase,
} from '@/api/auth';
import { getFamilyMembers } from '@/api/member';
import { loadUiPreferences } from '@/utils/uiScale';
import type { AppStatus, FamilyMember } from '@/types';

/**
 * 会话状态：只保存解锁状态、成员列表与当前选中的成员 ID。
 * 医疗数据一律不入 Pinia 持久化，刷新后由 Rust 侧重新查询。
 */
export const useSessionStore = defineStore('session', {
  state: () => ({
    status: null as AppStatus | null,
    members: [] as FamilyMember[],
    currentMemberId: '',
    busy: false,
  }),
  getters: {
    initialized(state): boolean {
      return state.status?.initialized ?? false;
    },
    unlocked(state): boolean {
      return state.status?.unlocked ?? false;
    },
    currentMember(state): FamilyMember | null {
      return state.members.find((m) => m.id === state.currentMemberId) ?? null;
    },
    /** 传 null 表示“全家庭视图”，所有页面统一使用该 scope。 */
    scopeMemberId(state): string | null {
      return state.currentMemberId || null;
    },
    scopeLabel(): string {
      const member = this.currentMember as FamilyMember | null;
      return member ? member.name : '全家庭视图';
    },
  },
  actions: {
    async refreshStatus(): Promise<AppStatus | null> {
      this.status = await getAppStatus();
      if (this.status.unlocked) {
        await this.loadMembers();
        void loadUiPreferences();
      }
      return this.status;
    },
    async unlock(password: string): Promise<void> {
      this.status = await unlockDatabase(password);
      await this.loadMembers();
      void loadUiPreferences();
    },
    async init(password: string): Promise<void> {
      this.status = await initDatabase(password);
      await this.loadMembers();
      void loadUiPreferences();
    },
    async lock(): Promise<void> {
      await lockDatabase();
      this.reset();
    },
    async loadMembers(): Promise<void> {
      this.members = await getFamilyMembers();
      if (this.currentMemberId && !this.members.some((m) => m.id === this.currentMemberId)) {
        this.currentMemberId = '';
      }
    },
    setCurrentMember(memberId: string): void {
      this.currentMemberId = memberId;
    },
    reset(): void {
      this.status = null;
      this.members = [];
      this.currentMemberId = '';
      this.busy = false;
    },
  },
});
