import {
  api,
  type RequestConfigWithToastControl,
} from '../core/httpClient';

export interface Organization {
  id: string;
  character_id: string;
  name: string;
  type: string;
  purpose: string;
  member_count: number;
  power_level: number;
  location?: string;
  motto?: string;
  color?: string;
}

export interface OrganizationMember {
  id: string;
  character_id: string;
  character_name: string;
  position: string;
  rank: number;
  loyalty: number;
  contribution: number;
  status: string;
  joined_at?: string;
  left_at?: string;
  notes?: string;
}

export interface OrganizationMemberCreate {
  character_id: string;
  position: string;
  rank?: number;
  status?: string;
  joined_at?: string;
  left_at?: string;
  loyalty?: number;
  contribution?: number;
  notes?: string;
}

export interface OrganizationMemberUpdate {
  position?: string;
  rank?: number;
  status?: string;
  joined_at?: string;
  left_at?: string;
  loyalty?: number;
  contribution?: number;
  notes?: string;
}

export interface OrganizationUpdate {
  parent_org_id?: string;
  level?: number;
  power_level?: number;
  location?: string;
  motto?: string;
  color?: string;
}

export interface OrganizationDeleteResponse {
  message: string;
  id: string;
}

export interface OrganizationMemberDeleteResponse {
  message: string;
  id: string;
}

export const organizationApi = {
  getProjectOrganizations: (
    projectId: string,
    config?: RequestConfigWithToastControl,
  ) => api.get<unknown, Organization[]>(`/organizations/project/${projectId}`, config),

  getMembers: (
    organizationId: string,
    config?: RequestConfigWithToastControl,
  ) => api.get<unknown, OrganizationMember[]>(`/organizations/${organizationId}/members`, config),

  addMember: (
    organizationId: string,
    data: OrganizationMemberCreate,
    config?: RequestConfigWithToastControl,
  ) => api.post<unknown, OrganizationMember>(
    `/organizations/${organizationId}/members`,
    data,
    config,
  ),

  updateMember: (
    memberId: string,
    data: OrganizationMemberUpdate,
    config?: RequestConfigWithToastControl,
  ) => api.put<unknown, OrganizationMember>(`/organizations/members/${memberId}`, data, config),

  deleteMember: (
    memberId: string,
    config?: RequestConfigWithToastControl,
  ) => api.delete<unknown, OrganizationMemberDeleteResponse>(
    `/organizations/members/${memberId}`,
    config,
  ),

  updateOrganization: (
    organizationId: string,
    data: OrganizationUpdate,
    config?: RequestConfigWithToastControl,
  ) => api.put<unknown, Organization>(`/organizations/${organizationId}`, data, config),

  deleteOrganization: (
    organizationId: string,
    config?: RequestConfigWithToastControl,
  ) => api.delete<unknown, OrganizationDeleteResponse>(
    `/organizations/${organizationId}`,
    config,
  ),
};
