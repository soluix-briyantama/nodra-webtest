// The only module that talks to Tauri (coding-standards section 10).
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { ErrorCode } from './generated/ErrorCode';
import type { IpcError } from './generated/IpcError';
import type { RecentEntryDto } from './generated/RecentEntryDto';
import type { WorkspaceChangedDto } from './generated/WorkspaceChangedDto';
import type { WorkspaceInfoDto } from './generated/WorkspaceInfoDto';

export type { ErrorCode, IpcError, RecentEntryDto, WorkspaceChangedDto, WorkspaceInfoDto };

const isIpcError = (e: unknown): e is IpcError =>
  typeof e === 'object' && e !== null && 'code' in e && 'message' in e && typeof e.code === 'string' && typeof e.message === 'string';

export const normalize = (e: unknown): IpcError =>
  isIpcError(e) ? e : { code: 'INTERNAL', message: e instanceof Error ? e.message : String(e), details: null };

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw normalize(e);
  }
}

export const pickFolder = () => call<string | null>('workspace_pick_folder');
export const createWorkspace = (path: string, name: string) => call<WorkspaceInfoDto>('workspace_create', { path, name });
export const openWorkspace = (path: string) => call<WorkspaceInfoDto>('workspace_open', { path });
export const listRecent = () => call<RecentEntryDto[]>('workspace_recent');
export const closeWorkspace = () => call<void>('workspace_close');
export const reloadFile = (path: string, discardEdits: boolean) => call<WorkspaceInfoDto>('file_reload', { path, discardEdits });
export const keepEdits = (path: string) => call<void>('file_keep_edits', { path });
export const onWorkspaceChanged = (cb: (c: WorkspaceChangedDto) => void): Promise<() => void> =>
  listen<WorkspaceChangedDto>('workspace-changed', (e) => cb(e.payload));
