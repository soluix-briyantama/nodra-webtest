// The only module that talks to Tauri (coding-standards section 10).
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { ActionKind } from './generated/ActionKind';
import type { EditCommand } from './generated/EditCommand';
import type { EditResultDto } from './generated/EditResultDto';
import type { ErrorCode } from './generated/ErrorCode';
import type { IpcError } from './generated/IpcError';
import type { IssueCode } from './generated/IssueCode';
import type { Param } from './generated/Param';
import type { RecentEntryDto } from './generated/RecentEntryDto';
import type { ConsoleEntry } from './generated/ConsoleEntry';
import type { Evidence as GeneratedEvidence } from './generated/Evidence';
import type { NetworkFailure } from './generated/NetworkFailure';
import type { PauseReason } from './generated/PauseReason';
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
import type { ScriptLocationDto } from './generated/ScriptLocationDto';
import type { WorkspaceInfoDto } from './generated/WorkspaceInfoDto';
import type { WorkspaceTrustDto } from './generated/WorkspaceTrustDto';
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
import type { ElementEntryDto } from './generated/ElementEntryDto';
import type { ElementUsageDto } from './generated/ElementUsageDto';
import type { LocatorTestResultDto } from './generated/LocatorTestResultDto';
import type { RecordControlDto } from './generated/RecordControlDto';
import type { RecorderDraftDto } from './generated/RecorderDraftDto';
import type { RecorderEventDto } from './generated/RecorderEventDto';
import type { SecretEntryDto } from './generated/SecretEntryDto';
import type { SecretListDto } from './generated/SecretListDto';
import type { EnvironmentDto } from './generated/EnvironmentDto';
import type { FfmpegStatusDto } from './generated/FfmpegStatusDto';
import type { LoginRateLimitDto } from './generated/LoginRateLimitDto';
import type { PruneReportDto } from './generated/PruneReportDto';
import type { SuiteDto } from './generated/SuiteDto';
import type { ElementHealthDto } from './generated/ElementHealthDto';
import type { HealProposalDto } from './generated/HealProposalDto';
import type { ImportCommitSummaryDto } from './generated/ImportCommitSummaryDto';
import type { ImportPreviewDto } from './generated/ImportPreviewDto';
import type { SnippetExport } from './generated/SnippetExport';
import type { ZipExportSummaryDto } from './generated/ZipExportSummaryDto';
import type { ZipImportSummaryDto } from './generated/ZipImportSummaryDto';
import type { ZipPreviewDto } from './generated/ZipPreviewDto';
import type { SuiteRunStartedDto } from './generated/SuiteRunStartedDto';
import type { UpdateInfoDto } from './generated/UpdateInfoDto';

export type VideoMode = 'off' | 'on-failure' | 'always';
export type ScreenshotMode = 'on-failure' | 'on-finish' | 'always';
export type ReportFormatDto = 'html' | 'junit' | 'json' | 'markdown';
export type NetworkRequestEntry = {
  method: string;
  url: string;
  resourceType?: string;
  status?: number;
  durationMs?: number;
  error?: string;
  failed: boolean;
};
export type Evidence = GeneratedEvidence & {
  pageTitle?: string | null;
  recentRequests?: NetworkRequestEntry[];
};
export type RunStartOpts = {
  environment?: string | null;
  dataPath?: string | null;
  recordVideo?: boolean;
  videoMode?: VideoMode;
  screenshotMode?: ScreenshotMode;
};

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
  ElementEntryDto,
  ElementUsageDto,
  EnvironmentDto,
  FfmpegStatusDto,
  LoginRateLimitDto,
  PruneReportDto,
  SuiteDto,
  SuiteRunStartedDto,
  LocatorTestResultDto,
  RecordControlDto,
  RecorderDraftDto,
  RecorderEventDto,
  SecretEntryDto,
  SecretListDto,
  UpdateInfoDto,
  HistoryFilterDto,
  HistoryCursorDto,
  HistoryPageDto,
  RunTestDto,
  RunDetailDto,

  EditCommand,
  EditResultDto,
  ConsoleEntry,
  ErrorCode,
  IpcError,
  NetworkFailure,
  IssueCode,
  Param,
  RecentEntryDto,
  PauseReason,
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
  ScriptLocationDto,
  WorkspaceInfoDto,
  WorkspaceTrustDto,
  ElementHealthDto,
  HealProposalDto,
  ImportCommitSummaryDto,
  ImportPreviewDto,
  SnippetExport,
  ZipExportSummaryDto,
  ZipImportSummaryDto,
  ZipPreviewDto,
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

/** `block` returns true to keep the window open. Both paths need `core:window:allow-destroy`. */
export const onWindowCloseRequested = (block: () => boolean): Promise<() => void> =>
  getCurrentWindow().onCloseRequested((e) => {
    if (block()) e.preventDefault();
  });

export const destroyWindow = (): Promise<void> => getCurrentWindow().destroy();

export const runStart = (
  path: string,
  selection: RunSelection,
  onEvent: (e: RunEvent) => void,
  opts?: RunStartOpts,
) => {
  const channel = new Channel<RunEvent>();
  channel.onmessage = onEvent;
  return call<RunStartedDto>('run_start', {
    path,
    selection,
    environment: opts?.environment ?? null,
    dataPath: opts?.dataPath ?? null,
    recordVideo: opts?.recordVideo ?? (opts?.videoMode !== undefined ? opts.videoMode !== 'off' : false),
    videoMode: opts?.videoMode ?? null,
    screenshotMode: opts?.screenshotMode ?? null,
    onEvent: channel,
  });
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

export const listSecrets = () => call<SecretListDto>('secret_list');
export const setSecret = (name: string, value: string) =>
  call<SecretEntryDto>('secret_set', { name, value });
export const bindSecret = (name: string) => call<SecretEntryDto>('secret_bind', { name });
export const deleteSecret = (name: string, unbind: boolean) =>
  call<void>('secret_delete', { name, unbind });

export const listElements = () => call<ElementEntryDto[]>('element_list');
export const saveElement = (key: string, description: string | null, locatorsJson: string) =>
  call<ElementEntryDto>('element_save', { key, description, locatorsJson });
export const deleteElement = (key: string) => call<void>('element_delete', { key });
export const elementUsage = (key: string) => call<ElementUsageDto[]>('element_usage', { key });
export const testLocator = (locatorJson: string) =>
  call<LocatorTestResultDto>('locator_test', { locatorJson });
export const tryStep = (runId: string, stepJson: string) =>
  call<void>('try_step', { runId, stepJson });
export const replaceAndResume = (runId: string, stepJson: string) =>
  call<void>('run_replace_and_resume', { runId, stepJson });
export const startPicker = () => call<void>('picker_start');
export const stopPicker = () => call<void>('picker_stop');
export const recordStart = (url: string, onEvent: (e: RecorderEventDto) => void) => {
  const onEventChannel = new Channel<RecorderEventDto>();
  onEventChannel.onmessage = onEvent;
  return call<void>('record_start', { url, onEvent: onEventChannel });
};
export const recordControl = (control: RecordControlDto) =>
  call<void>('record_control', { control });
export const listDrafts = () => call<RecorderDraftDto[]>('draft_list');
export const commitDraft = (draftId: string, testName: string) =>
  call<TestDocDto>('draft_commit', { draftId, testName });
export const discardDraft = (draftId: string) => call<void>('draft_discard', { draftId });

export const appSettingsGet = () => call<AppSettingsDto>('app_settings_get');
export const appSettingsSetUpdateCheck = (enabled: boolean) =>
  call<void>('app_settings_set_update_check', { enabled });
export const updateCheck = (manual: boolean) => call<UpdateInfoDto | null>('update_check', { manual });
export const updateInstall = () => call<void>('update_install');

export const listEnvironments = () => call<EnvironmentDto[]>('env_list');
export const saveEnvironment = (env: EnvironmentDto) => call<EnvironmentDto>('env_save', { env });
export const deleteEnvironment = (name: string) => call<void>('env_delete', { name });
export const exportReport = (runId: string, format: ReportFormatDto, destPath?: string | null) =>
  call<string>('report_export', { runId, format, destPath: destPath ?? null });
export const pruneRetention = () => call<PruneReportDto>('retention_prune');
export const detectFfmpeg = () => call<FfmpegStatusDto>('ffmpeg_detect');
export const listSuites = () => call<SuiteDto[]>('suite_list');
export const saveSuite = (suite: SuiteDto) => call<SuiteDto>('suite_save', { suite });
export const deleteSuite = (name: string) => call<void>('suite_delete', { name });
export const suiteRunStart = (
  name: string,
  onEvent: (e: RunEvent) => void,
  opts?: {
    environment?: string | null;
    profile?: string | null;
    workers?: number | null;
    recordVideo?: boolean;
    videoMode?: VideoMode;
    screenshotMode?: ScreenshotMode;
  },
) => {
  const channel = new Channel<RunEvent>();
  channel.onmessage = onEvent;
  return call<SuiteRunStartedDto>('suite_run_start', {
    name,
    environment: opts?.environment ?? null,
    profile: opts?.profile ?? null,
    workers: opts?.workers ?? null,
    recordVideo: opts?.recordVideo ?? (opts?.videoMode !== undefined ? opts.videoMode !== 'off' : false),
    videoMode: opts?.videoMode ?? null,
    screenshotMode: opts?.screenshotMode ?? null,
    onEvent: channel,
  });
};
export const baselineAccept = (name: string, pngBase64: string) =>
  call<string>('baseline_accept', { name, pngBase64 });
export const healListProposals = (runId: string) =>
  call<HealProposalDto[]>('heal_list_proposals', { runId });
export const healAcceptPromotion = (elementKey: string, locatorJson: string) =>
  call<ElementEntryDto>('heal_accept_promotion', { elementKey, locatorJson });
export const locatorHealthList = (limit?: number) =>
  call<ElementHealthDto[]>('locator_health_list', { limit: limit ?? 50 });
export const importPreviewSide = (content: string) =>
  call<ImportPreviewDto>('import_preview_side', { content });
export const importPreviewKatalon = (name: string, content: string) =>
  call<ImportPreviewDto>('import_preview_katalon', { name, content });
export const importCommit = (
  kind: 'side' | 'katalon',
  name: string | null,
  content: string,
  overwrite: Record<string, boolean>,
) => call<ImportCommitSummaryDto>('import_commit', { kind, name, content, overwrite });
export const exportSnippet = (testPath: string, language: 'playwright-ts' | 'selenium-py') =>
  call<SnippetExport>('export_snippet', { testPath, language });
export const workspaceExportZip = (outPath: string) =>
  call<ZipExportSummaryDto>('workspace_export_zip', { outPath });
export const workspacePreviewZip = (zipPath: string) =>
  call<ZipPreviewDto>('workspace_preview_zip', { zipPath });
export const workspaceImportZip = (zipPath: string, overwrite: Record<string, boolean>) =>
  call<ZipImportSummaryDto>('workspace_import_zip', { zipPath, overwrite });
export const workspaceTrustStatus = () => call<WorkspaceTrustDto>('workspace_trust_status');
export const workspaceTrustAccept = () => call<WorkspaceTrustDto>('workspace_trust_accept');
