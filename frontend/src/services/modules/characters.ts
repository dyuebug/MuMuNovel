import type {
  Character,
  CharacterUpdate,
  GenerateCharacterRequest,
} from '../../types';
import {
  api,
  silentRequestConfig,
  type RequestConfigWithToastControl,
} from '../core/httpClient';
import { downloadBlobResponse, type BlobDownloadResponse } from '../core/fileDownload';

export const characterApi = {
  getCharacters: (
    projectId: string,
    config?: RequestConfigWithToastControl,
  ) => api.get<unknown, { total: number; items: Character[] }>(
    `/characters/project/${projectId}`,
    config,
  ).then(res => res.items),

  getCharacter: (
    id: string,
    config?: RequestConfigWithToastControl,
  ) => api.get<unknown, Character>(`/characters/${id}`, config),

  createCharacter: (data: {
    project_id: string;
    name: string;
    age?: string;
    gender?: string;
    is_organization?: boolean;
    role_type?: string;
    personality?: string;
    background?: string;
    appearance?: string;
    relationships?: string;
    organization_type?: string;
    organization_purpose?: string;
    organization_members?: string;
    traits?: string;
    avatar_url?: string;
    power_level?: number;
    location?: string;
    motto?: string;
    color?: string;
  }) =>
    api.post<unknown, Character>('/characters', data),

  updateCharacter: (id: string, data: CharacterUpdate) =>
    api.put<unknown, Character>(`/characters/${id}`, data),

  deleteCharacter: (id: string) => api.delete(`/characters/${id}`),

  generateCharacter: (data: GenerateCharacterRequest) =>
    api.post<unknown, Character>('/characters/generate', data),

  exportCharacters: async (
    characterIds: string[],
    config?: RequestConfigWithToastControl,
  ) => {
    const requestConfig = {
      ...silentRequestConfig(config),
      responseType: 'blob' as const,
      preserveResponse: true,
      headers: {
        ...(config?.headers as Record<string, string> | undefined),
        'Content-Type': 'application/json',
      },
    } as RequestConfigWithToastControl;
    const response = await api.post<Blob, BlobDownloadResponse>(
      '/characters/export',
      { character_ids: characterIds },
      requestConfig,
    );
    downloadBlobResponse(response, 'characters_export.json');
  },

  validateImportCharacters: (file: File) => {
    const formData = new FormData();
    formData.append('file', file);
    return api.post<unknown, {
      valid: boolean;
      version: string;
      statistics: { characters: number; organizations: number };
      errors: string[];
      warnings: string[];
    }>('/characters/validate-import', formData, {
      headers: { 'Content-Type': 'multipart/form-data' },
    });
  },

  importCharacters: (projectId: string, file: File) => {
    const formData = new FormData();
    formData.append('file', file);
    return api.post<unknown, {
      success: boolean;
      message: string;
      statistics: {
        total: number;
        imported: number;
        skipped: number;
        errors: number;
      };
      details: {
        imported_characters: string[];
        imported_organizations: string[];
        skipped: string[];
        errors: string[];
      };
      warnings: string[];
    }>(`/characters/import?project_id=${projectId}`, formData, {
      headers: { 'Content-Type': 'multipart/form-data' },
    });
  },
};
