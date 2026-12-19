// The only module that talks to Tauri (coding-standards section 10).
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { ActionKind } from './generated/ActionKind';
import type { EditCommand } from './generated/EditCommand';
import type { EditResultDto } from './generated/EditResultDto';
import type { ErrorCode } from './generated/ErrorCode';
import type { IpcError } from './generated/IpcError';
import type { IssueCode } from './generated/IssueCode';
import type { Param } from './generated/Param';
import type { RecentEntryDto } from './generated/RecentEntryDto';
import type { Evidence } from './generated/Evidence';
import type { RunControl } from './generated/RunControl';
import type { RunError } from './generated/RunError';
import type { RunEvent } from './generated/RunEvent';
import type { RunSelection } from './generated/RunSelection';
import type { RunStartedDto } from './generated/RunStartedDto';
import type { RunStatus } from './generated/RunStatus';
import type { StepResult } from './generated/StepResult';
import type { StepStatus } from './generated/StepStatus';
import type { StepDto } from './generated/StepDto';
import type { StepField } from './generated/StepField';
import type { TestDocDto } from './generated/TestDocDto';
import type { TestMeta } from './generated/TestMeta';
import type { TestSummaryDto } from './generated/TestSummaryDto';
import type { ValidationIssueDto } from './generated/ValidationIssueDto';
import type { WorkspaceChangedDto } from './generated/WorkspaceChangedDto';
import type { WorkspaceInfoDto } from './generated/WorkspaceInfoDto';
import type { BrowserDetectionDto } from './generated/BrowserDetectionDto';
import type { DetectedBrowserDto } from './generated/DetectedBrowserDto';
import type { ProfileDto } from './generated/ProfileDto';
import type { ViewportDto } from './generated/ViewportDto';
import type { GeolocationDto } from './generated/GeolocationDto';
import type { NamedProfileDto } from './generated/NamedProfileDto';
import type { ProfileListDto } from './generated/ProfileListDto';
import type { ProfileSaveDto } from './generated/ProfileSaveDto';
import type { ProfileIssue } from './generated/ProfileIssue';
import type { RunDetailDto } from './generated/RunDetailDto';
import type { RunTestDto } from './generated/RunTestDto';
import type { HistoryPageDto } from './generated/HistoryPageDto';
import type { HistoryCursorDto } from './generated/HistoryCursorDto';
import type { HistoryFilterDto } from './generated/HistoryFilterDto';
import type { RunSummaryDto } from './generated/RunSummaryDto';
import type { AppSettingsDto } from './generated/AppSettingsDto';
import type { UpdateInfoDto } from './generated/UpdateInfoDto';

export type {
  ActionKind,
  BrowserDetectionDto,
  DetectedBrowserDto,
  ProfileDto,
  ViewportDto,
  GeolocationDto,
  NamedProfileDto,
  ProfileListDto,
  ProfileSaveDto,
  ProfileIssue,
  RunSummaryDto,
  AppSettingsDto,
  UpdateInfoDto,
  HistoryFilterDto,
  HistoryCursorDto,
  HistoryPageDto,
  RunTestDto,
  RunDetailDto,

  EditCommand,
  EditResultDto,
  ErrorCode,
  Evidence,
  IpcError,
  IssueCode,
  Param,
  RecentEntryDto,
  RunControl,
  RunError,
  RunEvent,
  RunSelection,
  RunStartedDto,
  RunStatus,
  StepResult,
  StepStatus,
  StepDto,
  StepField,
  TestDocDto,
  TestMeta,
  TestSummaryDto,
  ValidationIssueDto,
  WorkspaceChangedDto,
  WorkspaceInfoDto,
};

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
export const listTests = () => call<TestSummaryDto[]>('test_list');
export const createTest = (name: string) => call<TestDocDto>('test_create', { name });
export const readTest = (path: string) => call<TestDocDto>('test_read', { path });
export const applyEdit = (path: string, command: EditCommand) => call<EditResultDto>('test_apply_edit', { path, command });
export const saveTest = (path: string) => call<TestDocDto>('test_save', { path });
export const validateTest = (path: string) => call<ValidationIssueDto[]>('test_validate', { path });
export const reloadTest = (path: string, discardEdits: boolean) => call<TestDocDto>('test_reload', { path, discardEdits });
export const keepTestEdits = (path: string) => call<void>('test_keep_edits', { path });
export const onWorkspaceChanged = (cb: (c: WorkspaceChangedDto) => void): Promise<() => void> =>
  listen<WorkspaceChangedDto>('workspace-changed', (e) => cb(e.payload));

export const runStart = (path: string, selection: RunSelection, onEvent: (e: RunEvent) => void) => {
  const channel = new Channel<RunEvent>();
  channel.onmessage = onEvent;
  return call<RunStartedDto>('run_start', { path, selection, onEvent: channel });
};
export const runControl = (runId: string, control: RunControl) => call<void>('run_control', { runId, control });

export const detectBrowsers = () => call<BrowserDetectionDto>('browser_detect');
export const listProfiles = () => call<ProfileListDto>('profile_list');
export const saveProfile = (name: string, profile: ProfileDto, makeDefault: boolean) =>
  call<ProfileSaveDto>('profile_save', { name, profile, makeDefault });

export const listHistory = (filter: HistoryFilterDto, cursor: HistoryCursorDto | null, limit?: number) =>
  call<HistoryPageDto>('history_list', { filter, cursor, limit: limit ?? null });
export const getRun = (runId: string) => call<RunDetailDto>('run_get', { runId });
export const deleteRun = (runId: string) => call<void>('run_delete', { runId });

export const appSettingsGet = () => call<AppSettingsDto>('app_settings_get');
export const appSettingsSetUpdateCheck = (enabled: boolean) =>
  call<void>('app_settings_set_update_check', { enabled });
export const updateCheck = (manual: boolean) => call<UpdateInfoDto | null>('update_check', { manual });
export const updateInstall = () => call<void>('update_install');
