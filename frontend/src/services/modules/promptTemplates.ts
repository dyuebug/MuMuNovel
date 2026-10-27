import {
  api,
  type RequestConfigWithToastControl,
} from '../core/httpClient';

export interface PromptTemplate {
  id: string;
  user_id: string;
  template_key: string;
  template_name: string;
  template_content: string;
  description: string;
  category: string;
  parameters: string;
  is_active: boolean;
  is_system_default: boolean;
  created_at: string;
  updated_at: string;
}

export interface PromptTemplateCategoryGroup {
  category: string;
  count: number;
  templates: PromptTemplate[];
}

export type PromptTemplateSyncStatus =
  | 'system_default'
  | 'up_to_date'
  | 'legacy_default'
  | 'customized'
  | 'system_template_missing';

export interface PromptTemplateSyncStatusItem {
  template_key: string;
  template_name: string;
  category?: string;
  has_custom_template: boolean;
  is_active: boolean;
  sync_status: PromptTemplateSyncStatus;
  is_diff_from_system: boolean;
  is_legacy_default: boolean;
  can_auto_sync: boolean;
  can_sync_to_default: boolean;
  user_content_hash?: string;
  system_content_hash?: string;
  updated_at?: string;
}

export interface PromptTemplateSyncStatusResponse {
  total: number;
  managed_only: boolean;
  items: PromptTemplateSyncStatusItem[];
}

export interface PromptTemplateUpsert {
  template_key: string;
  template_name: string;
  template_content: string;
  description: string;
  category: string;
  parameters: string;
  is_active: boolean;
}

export interface PromptTemplateSyncToDefaultResponse {
  template_key: string;
  action: 'reset_to_system_default' | 'already_system_default';
  message: string;
  status: PromptTemplateSyncStatusItem;
}

export interface PromptTemplateExportStatistics {
  total: number;
  customized: number;
  system_default: number;
}

export interface PromptTemplateExportResponse {
  templates: unknown[];
  export_time: string;
  version: string;
  statistics?: PromptTemplateExportStatistics;
}

export interface PromptTemplateImportPayload {
  templates: unknown[];
  [key: string]: unknown;
}

export interface PromptTemplateImportStatistics {
  kept_system_default: number;
  created_or_updated: number;
  converted_to_custom: number;
}

export interface PromptTemplateImportResponse {
  statistics?: PromptTemplateImportStatistics;
  converted_templates?: Array<{
    template_key: string;
    template_name: string;
  }>;
}

export const promptTemplateApi = {
  getCategories: (config?: RequestConfigWithToastControl) => (
    api.get<unknown, PromptTemplateCategoryGroup[]>('/prompt-templates/categories', config)
  ),

  getSyncStatus: (config?: RequestConfigWithToastControl) => (
    api.get<unknown, PromptTemplateSyncStatusResponse>('/prompt-templates/sync-status', {
      ...config,
      params: {
        ...(config?.params as Record<string, unknown> | undefined),
        managed_only: true,
      },
    })
  ),

  upsert: (
    data: PromptTemplateUpsert,
    config?: RequestConfigWithToastControl,
  ) => api.post<unknown, PromptTemplate>('/prompt-templates', data, config),

  syncToDefault: (
    templateKey: string,
    config?: RequestConfigWithToastControl,
  ) => api.post<unknown, PromptTemplateSyncToDefaultResponse>(
    `/prompt-templates/${templateKey}/sync-to-default`,
    undefined,
    config,
  ),

  reset: (
    templateKey: string,
    config?: RequestConfigWithToastControl,
  ) => api.post<unknown, { message: string; template_key: string }>(
    `/prompt-templates/${templateKey}/reset`,
    undefined,
    config,
  ),

  update: (
    templateKey: string,
    data: Partial<PromptTemplateUpsert>,
    config?: RequestConfigWithToastControl,
  ) => api.put<unknown, PromptTemplate>(
    `/prompt-templates/${templateKey}`,
    data,
    config,
  ),

  export: (config?: RequestConfigWithToastControl) => (
    api.post<unknown, PromptTemplateExportResponse>('/prompt-templates/export', undefined, config)
  ),

  import: (
    data: PromptTemplateImportPayload,
    config?: RequestConfigWithToastControl,
  ) => api.post<unknown, PromptTemplateImportResponse>('/prompt-templates/import', data, config),
};
