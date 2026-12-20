import { PRODUCT_NAME } from '../product';
import type { IpcError } from './generated/IpcError';

/** Template: `<Operation> failed: <cause> (<CODE>). <Next step>.` (ui-guidelines section 6). */
export function describeError(e: IpcError, operation = 'Request'): string {
  const f = (cause: string, next: string) => `${operation} failed: ${cause} (${e.code}). ${next}.`;
  switch (e.code) {
    case 'NOT_A_WORKSPACE':
      return f('this folder is not a workspace', 'Choose a folder that contains testlite.workspace.yml, or create a workspace there');
    case 'WORKSPACE_EXISTS':
      return f('this folder already holds a workspace', 'Open it instead, or choose another folder');
    case 'INVALID_PATH':
      return f('the path is not allowed', 'Choose a folder inside your workspace');
    case 'PARSE_ERROR':
      return f(e.message, 'Fix the file, then reload');
    case 'UNSUPPORTED_SCHEMA_VERSION':
      return f(`the file was saved by a newer ${PRODUCT_NAME}`, `Update ${PRODUCT_NAME} to edit it`);
    case 'IO':
      return f(e.message, 'Check the folder permissions, then try again');
    case 'CORRUPT':
      return f(e.message, 'Restore the file from backup or version control');
    case 'DB_LOCKED':
      return f('the history database is busy', `Close other ${PRODUCT_NAME} windows, then try again`);
    case 'HISTORY_UNAVAILABLE':
      return f(e.message, `Test files still work; restart ${PRODUCT_NAME} to retry history`);
    case 'FILE_CHANGED_ON_DISK':
      return f('the file changed on disk', 'Reload it, or keep your edits');
    case 'UNSAVED_EDITS':
      return f('there are unsaved edits', 'Save them, or discard them to reload');
    case 'INVALID_ARGUMENT':
      return f(e.message, 'Correct the input, then try again');
    case 'NO_OPEN_WORKSPACE':
      return f('no workspace is open', 'Open or create a workspace first');
    case 'CIRCULAR_CALL': {
      const cycle = typeof e.details === 'object' && e.details !== null && 'cycle' in e.details ? e.details.cycle : null;
      const cause = Array.isArray(cycle) && cycle.every((x) => typeof x === 'string') ? `circular call ${cycle.join(' -> ')}` : 'these tests call each other';
      return f(cause, 'Remove one of the run test steps in the loop, then save');
    }
    case 'TEST_NOT_FOUND':
      return f('the test file does not exist', 'Reload the test list, or create the test again');
    case 'BROWSER_UNAVAILABLE':
      return f(e.message, `Install Chrome or Edge, then reopen ${PRODUCT_NAME}, or pick another browser in the profile`);
    case 'BROWSER_LAUNCH_FAILED':
      return f(e.message, 'Check the profile flags and that no other browser uses the profile directory, then run again');
    case 'RUN_IN_PROGRESS':
      return f('another run is still active', 'Stop it or wait until it finishes, then run again');
    case 'UPDATE_FAILED':
      return f(e.message, 'Try again later or download the new version manually');
    case 'SECRET_STORE_UNAVAILABLE':
      return f(e.message, 'Check that your OS credential store is unlocked, then try again');
    case 'INTERNAL':
      return f(e.message, 'Try again; report it if it persists');
    default: {
      const unreachable: never = e.code;
      return unreachable;
    }
  }
}
