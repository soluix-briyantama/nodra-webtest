import type { TestDocDto } from '../ipc';

export const mockDoc = (over: Partial<TestDocDto> = {}): TestDocDto => ({
  path: 'a', id: null, name: 'Valid login', description: null, tags: [], timeoutMs: null, retries: null, params: [],
  steps: [], readOnly: null, raw: null, dirty: false, ...over,
});

export const ipcMock = () => ({
  normalize: (e: unknown) => (typeof e === 'object' && e !== null && 'code' in e ? e : { code: 'INTERNAL', message: String(e), details: null }),
  listTests: () => Promise.resolve([]),
  createTest: () => Promise.resolve(null),
  readTest: () => Promise.resolve(null),
  applyEdit: () => Promise.resolve(null),
  saveTest: () => Promise.resolve(null),
  reloadTest: () => Promise.resolve(null),
  keepTestEdits: () => Promise.resolve(),
  validateTest: () => Promise.resolve([]),
});
