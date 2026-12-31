import type { Frequency, Task } from "./plan.js";
import { isDueOn, monthBounds, monthOf, quotaTarget, datesInYear } from "./calendar.js";

export type DailyTaskState = "done" | "due" | "missed" | "not-due" | "available" | "period-complete" | "period-missed";
export type CompletionSet = ReadonlySet<string>;
export const completionKey = (taskId: string, date: string): string => `${taskId}|${date}`;
export const isCompleted = (completed: CompletionSet, taskId: string, date: string): boolean => completed.has(completionKey(taskId, date));

export function periodRows(completed: CompletionSet, taskId: string, start: string, end: string): string[] {
  const rows: string[] = [];
  for (const key of completed) {
    const splitAt = key.lastIndexOf("|");
    if (key.slice(0, splitAt) === taskId) {
      const date = key.slice(splitAt + 1);
      if (date >= start && date <= end) rows.push(date);
    }
  }
  return rows.sort();
}

export function deriveDailyState(task: Task, date: string, today: string, completed: CompletionSet, year: number): DailyTaskState {
  const done = isCompleted(completed, task.id, date);
  const f = task.frequency;
  if (f.type === "daily" || f.type === "everyNDays") {
    if (done) return "done";
    if (!isDueOn(f, date, year)) return "not-due";
    return date < today ? "missed" : "due";
  }
  const bounds = f.type === "oncePerYear" ? [`${String(year).padStart(4, "0")}-01-01`, `${String(year).padStart(4, "0")}-12-31`] as const : monthBounds(year, monthOf(date));
  const target = quotaTarget(f)!;
  const rows = periodRows(completed, task.id, bounds[0], bounds[1]);
  if (done) return "done";
  if (rows.length >= target) return "period-complete";
  if (bounds[1] < today) return "period-missed";
  return "available";
}

export function stateLabel(state: DailyTaskState, dateLabel: string): string {
  switch (state) {
    case "done": return "Done";
    case "due": return `Due ${dateLabel}`;
    case "missed": return "Missed";
    case "not-due": return "Not due";
    case "available": return "Available";
    case "period-complete": return "Target met this period";
    case "period-missed": return "Missed target";
  }
}

export function dueOccurrenceDates(frequency: Frequency, year: number): string[] {
  if (frequency.type !== "daily" && frequency.type !== "everyNDays") return [];
  return datesInYear(year).filter(date => isDueOn(frequency, date, year));
}
