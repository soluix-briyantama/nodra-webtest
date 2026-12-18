import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { ProfileDto, ProfileListDto } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  detectBrowsers: vi.fn(),
  listProfiles: vi.fn(),
  saveProfile: vi.fn(),
  pickFolder: vi.fn(),
}));
import * as ipc from '../ipc';
import { browsers } from '../state/browsers.svelte';
import { profiles } from '../state/profiles.svelte';
import ProfileEditor from './ProfileEditor.svelte';

const tick = () => new Promise((r) => setTimeout(r));
const full: ProfileDto = {
  browser: 'edge', headless: true, viewport: { width: 800, height: 600 }, device: null, locale: 'id-ID', timezone: 'Asia/Jakarta',
  geolocation: { latitude: -6.2, longitude: 106.8 }, permissions: { camera: 'deny' }, flags: ['--a', '--b'], proxy: 'http://p:8080', userDataDir: 'C:\\pd',
};
const mk = (readOnly = false): ProfileListDto => ({ profiles: [{ name: 'main', profile: full }], defaultProfile: 'main', readOnly });
const q = <T extends HTMLElement>(label: string) => {
  const l = [...document.querySelectorAll('label')].find((x) => x.textContent?.trim().startsWith(label));
  return l?.querySelector('input,select,textarea') as T;
};
const btn = (t: string) => [...document.querySelectorAll('button')].find((b) => b.textContent === t) as HTMLButtonElement;
const set = (el: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement, v: string) => {
  el.value = v;
  el.dispatchEvent(new Event(el instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }));
  flushSync();
};
let app: ReturnType<typeof mount>;
async function open(list = mk()) {
  vi.mocked(ipc.listProfiles).mockResolvedValue(list);
  app = mount(ProfileEditor, { target: document.body, props: { oncancel: vi.fn() } });
  await tick();
  flushSync();
}
beforeEach(() => {
  vi.mocked(ipc.detectBrowsers).mockResolvedValue({
    browsers: [{ kind: 'chrome', name: 'Google Chrome', version: '159.0', path: 'x' }],
    noneFound: false,
  });
});
afterEach(() => {
  void unmount(app);
  profiles.list = null;
  profiles.issues = [];
  profiles.error = null;
  browsers.detection = null;
  vi.clearAllMocks();
});

test('form fills from the loaded profile', async () => {
  await open();
  expect(q<HTMLSelectElement>('Profile').value).toBe('main');
  expect(q<HTMLSelectElement>('Browser').value).toBe('edge');
  expect(q<HTMLSelectElement>('Browser').textContent).toContain('edge (not installed)');
  expect(q<HTMLInputElement>('Viewport width').value).toBe('800');
  expect(q<HTMLTextAreaElement>('Extra launch flags').value).toBe('--a\n--b');
  expect(q<HTMLInputElement>('Profile directory').value).toBe('C:\\pd');
});

test('save maps the form to the DTO', async () => {
  vi.mocked(ipc.saveProfile).mockResolvedValue({ saved: true, issues: [] });
  await open();
  set(q('Extra launch flags'), ' --x \n\n--y');
  set(q('Camera'), '');
  set(q('Notifications'), 'allow');
  btn('Save profile').click();
  await tick();
  expect(ipc.saveProfile).toHaveBeenCalledWith('main', { ...full, flags: ['--x', '--y'], permissions: { notifications: 'allow' } }, true);
  flushSync();
  expect(document.body.textContent).toContain('Profile saved');
});

test('persistent off sends null userDataDir', async () => {
  vi.mocked(ipc.saveProfile).mockResolvedValue({ saved: true, issues: [] });
  await open();
  q<HTMLInputElement>('Persistent profile').click();
  flushSync();
  expect(document.body.textContent).toContain('A fresh temporary profile is used for every run');
  btn('Save profile').click();
  await tick();
  expect(vi.mocked(ipc.saveProfile).mock.calls[0]?.[1].userDataDir).toBeNull();
});

test('half a viewport shows the field error and does not save', async () => {
  await open();
  set(q('Viewport height'), '');
  btn('Save profile').click();
  await tick();
  expect(document.querySelector('[role=alert]')?.textContent).toBe('Enter both width and height');
  expect(ipc.saveProfile).not.toHaveBeenCalled();
});

test('error issue is an alert, warning a status', async () => {
  vi.mocked(ipc.saveProfile).mockResolvedValue({
    saved: false,
    issues: [
      { field: 'flags[0]', code: 'ForbiddenFlag', severity: 'error', message: 'bad' },
      { field: 'userDataDir', code: 'PersistentProfile', severity: 'warning', message: 'careful' },
    ],
  } as never);
  await open();
  btn('Save profile').click();
  await tick();
  expect(document.querySelector('[role=alert]')?.textContent).toContain('flags[0]: bad');
  expect(document.querySelector('[role=status]')?.textContent).toContain('userDataDir: careful');
});

test('read-only disables save and controls', async () => {
  await open(mk(true));
  expect(document.body.textContent).toContain('Opened read-only: profiles cannot be edited');
  expect(btn('Save profile').disabled).toBe(true);
  expect(q('Locale').matches(':disabled')).toBe(true);
});

test('Browse fills the directory', async () => {
  vi.mocked(ipc.pickFolder).mockResolvedValue('D:\\picked');
  await open();
  btn('Browse').click();
  await tick();
  expect(q<HTMLInputElement>('Profile directory').value).toBe('D:\\picked');
});

const two = (): ProfileListDto => ({
  profiles: [{ name: 'main', profile: full }, { name: 'other', profile: { ...full, userDataDir: null } }],
  defaultProfile: 'main',
  readOnly: false,
});
const errIssue = { saved: false, issues: [{ field: 'flags[0]', code: 'ForbiddenFlag', severity: 'error', message: 'bad' }] } as never;

test('switching profile clears the previous save alert', async () => {
  vi.mocked(ipc.saveProfile).mockResolvedValue(errIssue);
  await open(two());
  btn('Save profile').click();
  await tick();
  expect(document.querySelector('[role=alert]')).not.toBeNull();
  set(q('Profile'), 'other');
  expect(document.querySelector('[role=alert]')).toBeNull();
});

test('reopening clears the previous save alert', async () => {
  vi.mocked(ipc.saveProfile).mockResolvedValue(errIssue);
  await open();
  btn('Save profile').click();
  await tick();
  expect(document.querySelector('[role=alert]')).not.toBeNull();
  void unmount(app);
  await open();
  expect(document.querySelector('[role=alert]')).toBeNull();
});

test('Escape still closes when the list turns out read-only', async () => {
  const oncancel = vi.fn();
  vi.mocked(ipc.listProfiles).mockResolvedValue(mk(true));
  app = mount(ProfileEditor, { target: document.body, props: { oncancel } });
  await tick();
  flushSync();
  const target = document.activeElement ?? document.body;
  target.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  expect(oncancel).toHaveBeenCalled();
  expect(document.querySelector('[role=status]')?.textContent).toContain('Opened read-only');
});

test('persistent with an empty directory shows a field error and does not save', async () => {
  await open();
  set(q('Profile directory'), '  ');
  btn('Save profile').click();
  await tick();
  expect(document.querySelector('[role=alert]')?.textContent).toBe('Enter a profile directory');
  expect(ipc.saveProfile).not.toHaveBeenCalled();
});
