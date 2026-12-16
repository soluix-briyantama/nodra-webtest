import { beforeEach, expect, test, vi } from 'vitest';
import type { EditResultDto, StepDto, TestDocDto } from '../ipc';

vi.mock('../ipc', () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  listTests: vi.fn().mockResolvedValue([]),
  readTest: vi.fn(),
  applyEdit: vi.fn(),
  reloadTest: vi.fn(),
  saveTest: vi.fn(),
  validateTest: vi.fn().mockResolvedValue([]),
}));
import * as ipc from '../ipc';
import { tests } from './tests.svelte';

const step = (id: string): StepDto => ({ id, action: 'click', target: '', value: '', options: '', enabled: true });
const doc = (ids: string[], dirty = true): TestDocDto => ({
  path: 'a', id: null, name: 'a', description: null, tags: [], timeoutMs: null, retries: null, params: [],
  steps: ids.map(step), readOnly: null, raw: null, dirty,
});
const res = (ids: string[]): EditResultDto => ({
  test: doc(ids), label: 'Add step',
  undo: { kind: 'deleteStep', id: 's1' }, redo: { kind: 'insertStep', index: 0, step: { id: 's1' } },
});

beforeEach(async () => {
  vi.clearAllMocks();
  tests.reset();
  vi.mocked(ipc.readTest).mockResolvedValue(doc([]));
  vi.mocked(ipc.validateTest).mockResolvedValue([]);
  vi.mocked(ipc.listTests).mockResolvedValue([]);
  await tests.open('a');
});

test('commit pushes an entry, replaces doc and selects new step', async () => {
  vi.mocked(ipc.applyEdit).mockResolvedValue(res(['s1']));
  expect(await tests.commit('a', { kind: 'addStep', after: null, action: 'click' })).toBe(true);
  expect(tests.docs['a']?.steps).toHaveLength(1);
  expect(tests.stack('a').nextUndoLabel).toBe('Add step');
  expect(tests.selectedId).toBe('s1');
  expect(tests.announcement).toBe('Add step');
});

test('undo then redo replay the stored inverse commands', async () => {
  vi.mocked(ipc.applyEdit).mockResolvedValueOnce(res(['s1']));
  await tests.commit('a', { kind: 'addStep', after: null, action: 'click' });
  vi.mocked(ipc.applyEdit).mockResolvedValueOnce(res([]));
  await tests.undo('a');
  expect(ipc.applyEdit).toHaveBeenLastCalledWith('a', { kind: 'deleteStep', id: 's1' });
  expect(tests.docs['a']?.steps).toHaveLength(0);
  expect(tests.announcement).toBe('Undid: Add step');
  expect(tests.stack('a').canRedo).toBe(true);
  vi.mocked(ipc.applyEdit).mockResolvedValueOnce(res(['s1']));
  await tests.redo('a');
  expect(ipc.applyEdit).toHaveBeenLastCalledWith('a', { kind: 'insertStep', index: 0, step: { id: 's1' } });
  expect(tests.docs['a']?.steps).toHaveLength(1);
  expect(tests.announcement).toBe('Redid: Add step');
  expect(tests.selectedId).toBe('s1');
});

test('failed undo restores the entry', async () => {
  vi.mocked(ipc.applyEdit).mockResolvedValueOnce(res(['s1']));
  await tests.commit('a', { kind: 'addStep', after: null, action: 'click' });
  vi.mocked(ipc.applyEdit).mockRejectedValueOnce({ code: 'INVALID_ARGUMENT', message: 'no', details: null });
  expect(await tests.undo('a')).toBe(false);
  expect(tests.stack('a').canUndo).toBe(true);
  expect(tests.error?.code).toBe('INVALID_ARGUMENT');
});

test('edit rejection returns the message, leaves stacks and error alone', async () => {
  vi.mocked(ipc.applyEdit).mockRejectedValueOnce({ code: 'INVALID_ARGUMENT', message: 'bad options', details: null });
  expect(await tests.edit('a', 's1', 'options', 'x')).toBe('bad options');
  expect(tests.stack('a').canUndo).toBe(false);
  expect(tests.error).toBeNull();
  vi.mocked(ipc.applyEdit).mockResolvedValueOnce(res(['s1']));
  expect(await tests.edit('a', 's1', 'value', 'x')).toBeNull();
  expect(tests.stack('a').canUndo).toBe(true);
});

test('reload clears the stack and the external change', async () => {
  vi.mocked(ipc.applyEdit).mockResolvedValueOnce(res(['s1']));
  await tests.commit('a', { kind: 'addStep', after: null, action: 'click' });
  tests.onWorkspaceChanged({ path: 'tests/a.yml', kind: 'modified', conflict: true });
  expect(tests.externalChanges['tests/a.yml']?.conflict).toBe(true);
  vi.mocked(ipc.reloadTest).mockResolvedValue(doc([], false));
  await tests.reload('a', true);
  expect(ipc.reloadTest).toHaveBeenCalledWith('a', true);
  expect(tests.stack('a').canUndo).toBe(false);
  expect(tests.externalChanges['tests/a.yml']).toBeUndefined();
  expect(tests.selectedId).toBeNull();
});

test('scheduleValidate coalesces rapid calls into at most two ipc calls', async () => {
  vi.mocked(ipc.validateTest).mockClear();
  await Promise.all([tests.scheduleValidate('a'), tests.scheduleValidate('a'), tests.scheduleValidate('a')]);
  expect(vi.mocked(ipc.validateTest).mock.calls.length).toBeLessThanOrEqual(2);
});

test('change for a closed test only refreshes the list', () => {
  vi.mocked(ipc.listTests).mockClear();
  tests.onWorkspaceChanged({ path: 'tests/zzz.yml', kind: 'modified', conflict: false });
  expect(tests.externalChanges['tests/zzz.yml']).toBeUndefined();
  expect(ipc.listTests).toHaveBeenCalled();
});

test('fileOf', () => {
  expect(tests.fileOf('x/y')).toBe('tests/x/y.yml');
});

test('watcher refresh leaves busy and error alone', async () => {
  let done!: (d: TestDocDto) => void;
  vi.mocked(ipc.saveTest).mockReturnValue(new Promise((r) => (done = r)));
  const saving = tests.save('a');
  expect(tests.busy).toBe(true);
  tests.onWorkspaceChanged({ path: 'tests/x.yml' } as never);
  await Promise.resolve();
  await Promise.resolve();
  expect(tests.busy).toBe(true);
  done(doc([]));
  await saving;
  expect(tests.busy).toBe(false);

  tests.fail({ code: 'INTERNAL', message: 'boom', details: null }, 'Save');
  vi.mocked(ipc.listTests).mockRejectedValue({ code: 'INTERNAL', message: 'other', details: null });
  tests.onWorkspaceChanged({ path: 'tests/x.yml' } as never);
  await new Promise((r) => setTimeout(r));
  expect(tests.error?.message).toBe('boom');
  expect(tests.errorOp).toBe('Save');
});

test('a burst of watcher events coalesces into at most two list calls', async () => {
  let release!: (l: never[]) => void;
  vi.mocked(ipc.listTests).mockClear();
  vi.mocked(ipc.listTests).mockReturnValueOnce(new Promise((r) => (release = r)));
  vi.mocked(ipc.listTests).mockResolvedValue([]);
  for (let i = 0; i < 50; i++) tests.onWorkspaceChanged({ path: `tests/t${i}.yml` } as never);
  release([]);
  await new Promise((r) => setTimeout(r, 10));
  expect(vi.mocked(ipc.listTests).mock.calls.length).toBe(2);
});

test('commit result for a no-longer-active test does not change selection', async () => {
  let done!: (r: EditResultDto) => void;
  vi.mocked(ipc.applyEdit).mockReturnValue(new Promise((r) => (done = r)));
  const p = tests.commit('a', { kind: 'addStep', after: null, action: 'click' });
  vi.mocked(ipc.readTest).mockResolvedValue({ ...doc([]), path: 'b' });
  await tests.open('b');
  done(res(['s1']));
  await p;
  expect(tests.selectedId).toBeNull();
});
