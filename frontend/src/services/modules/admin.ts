import type { User } from '../../types';
import { api, silentRequestConfig } from '../core/httpClient';

export interface RuntimeMetrics {
  database_pool: { active: number; idle: number; total: number } | null;
  http: { requests: number; errors_4xx: number; errors_5xx: number };
  tasks: {
    active: number | null;
    rejected: number;
    sse_subscriptions: number;
    store: 'postgres' | 'local';
    limits: { global: number; model: number };
  };
  model: { in_flight: number; waiting: number; rejected: number; errors: number };
  chapter_writes: { conflicts: number; unversioned_content_attempts: number };
}

export const adminApi = {
  getRuntimeMetrics: (signal: AbortSignal) =>
    api.get<unknown, RuntimeMetrics>('/admin/runtime-metrics', silentRequestConfig({ signal })),

  getUsers: () =>
    api.get<unknown, { total: number; users: User[] }>('/admin/users'),

  createUser: (data: {
    username: string;
    display_name: string;
    password?: string;
    avatar_url?: string;
    trust_level?: number;
    is_admin?: boolean;
  }) =>
    api.post<unknown, {
      success: boolean;
      message: string;
      user: User;
      default_password?: string;
    }>('/admin/users', data),

  updateUser: (userId: string, data: {
    display_name?: string;
    avatar_url?: string;
    trust_level?: number;
  }) =>
    api.put<unknown, {
      success: boolean;
      message: string;
      user: User;
    }>(`/admin/users/${userId}`, data),

  toggleUserStatus: (userId: string, isActive: boolean) =>
    api.post<unknown, {
      success: boolean;
      message: string;
      is_active: boolean;
    }>(`/admin/users/${userId}/toggle-status`, { is_active: isActive }),

  resetPassword: (userId: string, newPassword?: string) =>
    api.post<unknown, {
      success: boolean;
      message: string;
      new_password: string;
    }>(`/admin/users/${userId}/reset-password`, { new_password: newPassword }),

  deleteUser: (userId: string) =>
    api.delete<unknown, {
      success: boolean;
      message: string;
    }>(`/admin/users/${userId}`),
};