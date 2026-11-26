import { call } from './invoke';
import type {
  CandidateHeaderInput,
  CandidateItem,
  CandidateItemInput,
  CandidateItemPatch,
  ConfirmOutcome,
  ReportCandidate,
  ReportFilePayload,
} from '@/types';

/** 候选数据的原始文件（受控解密，仅用于内存预览）。 */
export function getCandidateFile(candidateId: string): Promise<ReportFilePayload> {
  return call<ReportFilePayload>('get_candidate_file', { candidateId });
}

export function getCandidate(candidateId: string): Promise<ReportCandidate> {
  return call<ReportCandidate>('get_candidate', { candidateId });
}

/** 字典补充后重匹配未命中项目，返回最新候选数据。 */
export function rematchCandidateItems(candidateId: string): Promise<ReportCandidate> {
  return call<ReportCandidate>('rematch_candidate_items', { candidateId });
}

export function getPendingCandidates(memberId?: string | null): Promise<ReportCandidate[]> {
  return call<ReportCandidate[]>('get_pending_candidates', { memberId: memberId ?? null });
}

export function updateCandidateHeader(
  candidateId: string,
  data: CandidateHeaderInput,
): Promise<ReportCandidate> {
  return call<ReportCandidate>('update_candidate_header', { candidateId, data });
}

export function updateCandidateItem(
  itemId: string,
  data: CandidateItemPatch,
): Promise<CandidateItem> {
  return call<CandidateItem>('update_candidate_item', { itemId, data });
}

export function addCandidateItem(
  candidateId: string,
  data: CandidateItemInput,
): Promise<CandidateItem> {
  return call<CandidateItem>('add_candidate_item', { candidateId, data });
}

export function deleteCandidateItem(itemId: string): Promise<void> {
  return call<void>('delete_candidate_item', { itemId });
}

export function setCandidateItemConfirmed(itemId: string, confirmed: boolean): Promise<void> {
  return call<void>('set_candidate_item_confirmed', { itemId, confirmed });
}

export function confirmCandidate(
  candidateId: string,
  header?: CandidateHeaderInput | null,
): Promise<ConfirmOutcome> {
  return call<ConfirmOutcome>('confirm_candidate', { candidateId, header: header ?? null });
}

export function discardCandidate(candidateId: string): Promise<void> {
  return call<void>('discard_candidate', { candidateId });
}
