import { call } from './invoke';
import type { DeleteMemberResult, FamilyMember, MemberInput } from '@/types';

export function getFamilyMembers(): Promise<FamilyMember[]> {
  return call<FamilyMember[]>('get_family_members');
}

export function createFamilyMember(data: MemberInput): Promise<FamilyMember> {
  return call<FamilyMember>('create_family_member', { data });
}

export function updateFamilyMember(memberId: string, data: MemberInput): Promise<FamilyMember> {
  return call<FamilyMember>('update_family_member', { memberId, data });
}

export function deleteFamilyMember(
  memberId: string,
  deleteReports: boolean,
): Promise<DeleteMemberResult> {
  return call<DeleteMemberResult>('delete_family_member', { memberId, deleteReports });
}
