import { beforeEach, expect, test, vi } from 'vitest';
import type { ProfileDto, ProfileListDto } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  listProfiles: vi.fn(),
  saveProfile: vi.fn(),
}));
import * as ipc from '../ipc';
import { profiles } from './profiles.svelte';

const dto: ProfileDto = {
  browser: null, headless: null, viewport: null, device: null, locale: null, timezone: null,
  geolocation: null, permissions: {}, flags: [], proxy: null, userDataDir: null,
};
const list: ProfileListDto = { profiles: [{ name: 'a', profile: dto }], defaultProfile: 'a', readOnly: false };
const warn = { field: 'flags[0]', code: 'RISKY_FLAG', severity: 'warning', message: 'm' } as const;

beforeEach(() => {
  vi.clearAllMocks();
});

test('load stores the list', async () => {
  vi.mocked(ipc.listProfiles).mockResolvedValue(list);
  await profiles.load();
  expect(profiles.list).toEqual(list);
});

test('saved reloads and keeps warnings', async () => {
  vi.mocked(ipc.saveProfile).mockResolvedValue({ saved: true, issues: [warn] });
  vi.mocked(ipc.listProfiles).mockResolvedValue(list);
  expect(await profiles.save('a', dto, true)).toBe(true);
  expect(ipc.saveProfile).toHaveBeenCalledWith('a', dto, true);
  expect(ipc.listProfiles).toHaveBeenCalledTimes(1);
  expect(profiles.issues).toEqual([warn]);
  expect(profiles.busy).toBe(false);
});

test('not saved keeps issues and does not reload', async () => {
  vi.mocked(ipc.saveProfile).mockResolvedValue({ saved: false, issues: [{ ...warn, severity: 'error' }] });
  expect(await profiles.save('a', dto, false)).toBe(false);
  expect(ipc.listProfiles).not.toHaveBeenCalled();
  expect(profiles.issues[0]?.severity).toBe('error');
});

test('rejection sets error and returns false', async () => {
  vi.mocked(ipc.saveProfile).mockRejectedValue({ code: 'IO', message: 'x', details: null });
  expect(await profiles.save('a', dto, false)).toBe(false);
  expect(profiles.error?.code).toBe('IO');
  expect(profiles.busy).toBe(false);
});

test('reset clears issues and error', () => {
  profiles.issues = [warn];
  profiles.error = { code: 'IO', message: 'x', details: null } as never;
  profiles.reset();
  expect(profiles.issues).toEqual([]);
  expect(profiles.error).toBeNull();
});

test('load clears a previous error', async () => {
  profiles.error = { code: 'IO', message: 'x', details: null } as never;
  vi.mocked(ipc.listProfiles).mockResolvedValue(list);
  await profiles.load();
  expect(profiles.error).toBeNull();
});
