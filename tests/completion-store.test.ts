import { strict as assert } from 'node:assert';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, test } from 'node:test';
import { CompletionMutationError, SqliteCompletionStore } from '../src/adapters/completion-store';

const dirs: string[] = [];
afterEach(() => { for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true }); });
function setup() {
  const dir = mkdtempSync(join(tmpdir(), 'goal-store-'));
  dirs.push(dir);
  const store = new SqliteCompletionStore(join(dir, 'goals.sqlite'));
  return { store, dir };
}

test('quota writes are atomic, use distinct dates, and clearing frees a slot', () => {
  const { store } = setup();
  try {
    const twice = { type: 'twicePerMonth' } as const;
    store.mutate('task', '2027-03-05', 'complete', twice, 2027, true);
    store.mutate('task', '2027-03-05', 'complete', twice, 2027, true); // same task/date is idempotent
    store.mutate('task', '2027-03-12', 'complete', twice, 2027, true);
    assert.throws(() => store.mutate('task', '2027-03-20', 'complete', twice, 2027, true), (error: unknown) => error instanceof CompletionMutationError && error.code === 'quota-full');
    store.mutate('task', '2027-03-05', 'clear', twice, 2027, true);
    store.mutate('task', '2027-03-20', 'complete', twice, 2027, true);
    assert.deepEqual(store.getCompletions('2027-03-01', '2027-03-31').map(row => row.completedOn), ['2027-03-12', '2027-03-20']);
  } finally { store.close(); }
});

test('past year is read only and every-N-day dates follow January 1 anchor', () => {
  const { store } = setup();
  try {
    assert.throws(() => store.mutate('task', '2027-01-01', 'complete', { type: 'daily' }, 2027, false), (error: unknown) => error instanceof CompletionMutationError && error.code === 'read-only');
    const frequency = { type: 'everyNDays', intervalDays: 3 } as const;
    assert.throws(() => store.mutate('task', '2027-01-02', 'complete', frequency, 2027, true), (error: unknown) => error instanceof CompletionMutationError && error.code === 'not-due');
    store.mutate('task', '2027-01-04', 'complete', frequency, 2027, true);
    assert.equal(store.getCompletions('2027-01-01', '2027-01-31').length, 1);
  } finally { store.close(); }
});
