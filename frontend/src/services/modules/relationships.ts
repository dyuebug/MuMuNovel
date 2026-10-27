import {
  api,
  type RequestConfigWithToastControl,
} from '../core/httpClient';

export interface Relationship {
  id: string;
  project_id: string;
  character_from_id: string;
  character_to_id: string;
  relationship_type_id?: number | null;
  relationship_name: string | null;
  intimacy_level: number;
  status: string;
  description?: string | null;
  started_at?: string | null;
  ended_at?: string | null;
  source: string;
  created_at?: string;
  updated_at?: string | null;
}

export interface RelationshipType {
  id: number;
  name: string;
  category: string;
  reverse_name?: string | null;
  icon?: string | null;
}

export interface RelationshipCreate {
  project_id: string;
  character_from_id: string;
  character_to_id: string;
  relationship_type_id?: number;
  relationship_name?: string;
  intimacy_level?: number;
  description?: string;
}

export interface RelationshipUpdate {
  relationship_name?: string;
  intimacy_level?: number;
  status?: string;
  description?: string;
}

export interface RelationshipDeleteResponse {
  message: string;
  id: string;
}

export const relationshipApi = {
  getProjectRelationships: (
    projectId: string,
    config?: RequestConfigWithToastControl,
  ) => api.get<unknown, Relationship[]>(`/relationships/project/${projectId}`, config),

  getRelationshipTypes: <T = RelationshipType>(config?: RequestConfigWithToastControl) => (
    api.get<unknown, T[]>('/relationships/types', config)
  ),

  getRelationshipGraph: <T = unknown>(
    projectId: string,
    config?: RequestConfigWithToastControl,
  ) => api.get<unknown, T>(`/relationships/graph/${projectId}`, config),

  createRelationship: (
    data: RelationshipCreate,
    config?: RequestConfigWithToastControl,
  ) => api.post<unknown, Relationship>('/relationships', data, config),

  updateRelationship: (
    relationshipId: string,
    data: RelationshipUpdate,
    config?: RequestConfigWithToastControl,
  ) => api.put<unknown, Relationship>(`/relationships/${relationshipId}`, data, config),

  deleteRelationship: (
    relationshipId: string,
    config?: RequestConfigWithToastControl,
  ) => api.delete<unknown, RelationshipDeleteResponse>(
    `/relationships/${relationshipId}`,
    config,
  ),
};
