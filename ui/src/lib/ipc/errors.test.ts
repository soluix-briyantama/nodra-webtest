import { expect, test } from 'vitest';
import type { ErrorCode } from './generated/ErrorCode';
import { describeError } from './errors';

const codes: ErrorCode[] = ['NOT_A_WORKSPACE', 'WORKSPACE_EXISTS', 'INVALID_PATH', 'PARSE_ERROR', 'UNSUPPORTED_SCHEMA_VERSION', 'IO', 'CORRUPT', 'DB_LOCKED', 'HISTORY_UNAVAILABLE', 'FILE_CHANGED_ON_DISK', 'UNSAVED_EDITS', 'INVALID_ARGUMENT', 'NO_OPEN_WORKSPACE', 'CIRCULAR_CALL', 'TEST_NOT_FOUND', 'BROWSER_UNAVAILABLE', 'RUN_IN_PROGRESS', 'BROWSER_LAUNCH_FAILED', 'INTERNAL'];

test.each(codes)('%s names its code', (code) => {
  expect(describeError({ code, message: 'x', details: null }, 'Open')).toContain(`(${code})`);
});

test('CIRCULAR_CALL lists the cycle', () => {
  const text = describeError({ code: 'CIRCULAR_CALL', message: 'x', details: { cycle: ['a', 'b', 'a'] } }, 'Save');
  expect(text).toBe('Save failed: circular call a -> b -> a (CIRCULAR_CALL). Remove one of the run test steps in the loop, then save.');
});
