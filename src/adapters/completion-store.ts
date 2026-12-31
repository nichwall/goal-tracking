import Database from 'better-sqlite3';
import { mkdirSync, chmodSync } from 'node:fs';
import { dirname } from 'node:path';
import type { Frequency } from '../domain/plan';
import { isDueOn } from '../domain/calendar';

export interface Completion { taskId: string; completedOn: string; }
export type MutationErrorCode = 'quota-full' | 'not-due' | 'read-only';
export class CompletionMutationError extends Error {
  constructor(readonly code: MutationErrorCode) { super(code); }
}
export interface CompletionStore {
  getCompletions(startDate: string, endDate: string, taskIds?: readonly string[]): readonly Completion[];
  mutate(taskId: string, date: string, action: 'complete' | 'clear', frequency: Frequency, year: number, writable: boolean): void;
  close(): void;
}

export class SqliteCompletionStore implements CompletionStore {
  private readonly db: Database.Database;
  constructor(path = '/var/lib/goal-tracker/goals.sqlite') {
    mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
    this.db = new Database(path, { timeout: 5000 });
    chmodSync(path, 0o600);
    this.db.pragma('journal_mode = WAL');
    this.db.pragma('foreign_keys = ON');
    this.db.pragma('busy_timeout = 5000');
    this.db.exec(`CREATE TABLE IF NOT EXISTS completions (
      task_id TEXT NOT NULL,
      completed_on TEXT NOT NULL,
      PRIMARY KEY(task_id, completed_on)
    ); CREATE INDEX IF NOT EXISTS completions_date_idx ON completions(completed_on);`);
  }
  getCompletions(startDate: string, endDate: string, taskIds?: readonly string[]): readonly Completion[] {
    if (taskIds && taskIds.length === 0) return [];
    const rows = taskIds
      ? this.db.prepare(`SELECT task_id AS taskId, completed_on AS completedOn FROM completions WHERE completed_on BETWEEN ? AND ? AND task_id IN (${taskIds.map(() => '?').join(',')})`).all(startDate, endDate, ...taskIds)
      : this.db.prepare('SELECT task_id AS taskId, completed_on AS completedOn FROM completions WHERE completed_on BETWEEN ? AND ?').all(startDate, endDate);
    return rows as Completion[];
  }
  mutate(taskId: string, date: string, action: 'complete' | 'clear', frequency: Frequency, year: number, writable: boolean): void {
    const run = this.db.transaction(() => {
      if (!writable) throw new CompletionMutationError('read-only');
      if (action === 'clear') {
        this.db.prepare('DELETE FROM completions WHERE task_id = ? AND completed_on = ?').run(taskId, date);
        return;
      }
      const existing = this.db.prepare('SELECT 1 FROM completions WHERE task_id = ? AND completed_on = ?').get(taskId, date);
      if (existing) return;
      if ((frequency.type === 'daily' || frequency.type === 'everyNDays') && !this.isDue(frequency, year, date)) throw new CompletionMutationError('not-due');
      let target: number | undefined;
      let start: string | undefined;
      if (frequency.type === 'oncePerYear') { target = 1; start = `${String(year).padStart(4, '0')}-01-01`; }
      if (frequency.type === 'oncePerMonth') { target = 1; start = `${date.slice(0, 7)}-01`; }
      if (frequency.type === 'twicePerMonth') { target = 2; start = `${date.slice(0, 7)}-01`; }
      if (target !== undefined && start) {
        const end = frequency.type === 'oncePerYear'
          ? `${String(year).padStart(4, '0')}-12-31`
          : `${date.slice(0, 7)}-31`;
        const count = (this.db.prepare('SELECT COUNT(*) AS count FROM completions WHERE task_id = ? AND completed_on BETWEEN ? AND ?').get(taskId, start, end) as { count: number }).count;
        if (count >= target) throw new CompletionMutationError('quota-full');
      }
      this.db.prepare('INSERT INTO completions(task_id, completed_on) VALUES (?, ?)').run(taskId, date);
    });
    run.immediate();
  }
  private isDue(frequency: Frequency, year: number, date: string): boolean { return isDueOn(frequency, date, year); }
  close(): void { this.db.close(); }
}
