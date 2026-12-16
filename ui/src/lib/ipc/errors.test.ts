import { expect, test } from 'vitest';
import type { ErrorCode } from './generated/ErrorCode';
import { describeError } from './errors';

const codes: ErrorCode[] = ['NOT_A_WORKSPACE', 'WORKSPACE_EXISTS', 'INVALID_PATH', 'PARSE_ERROR', 'UNSUPPORTED_SCHEMA_VERSION', 'IO', 'CORRUPT', 'DB_LOCKED', 'HISTORY_UNAVAILABLE', 'FILE_CHANGED_ON_DISK', 'UNSAVED_EDITS', 'INVALID_ARGUMENT', 'NO_OPEN_WORKSPACE', 'INTERNAL'];

test.each(codes)('%s names its code', (code) => {
  expect(describeError({ code, message: 'x', details: null }, 'Open')).toContain(`(${code})`);
});
