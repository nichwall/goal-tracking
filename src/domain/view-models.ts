import type { GoalPlan, Section, Task, Frequency } from "./plan.js";
import { addDays, dateOrdinal, datesInYear, isDueOn, monthBounds, monthOf, MONTHS, nextDueDate, quotaTarget, formatDate, daysBetween } from "./calendar.js";
import { deriveDailyState, dueOccurrenceDates, isCompleted, periodRows, type CompletionSet, type DailyTaskState } from "./task-state.js";

type Input = { plan: GoalPlan; today: string; completed: CompletionSet };
type DailyInput = Input & { date: string; readOnly?: boolean };
type EmptyCell = { kind: "empty" };
type GoalCell = { kind: "goal"; label: string };
type DailyTaskCell = { kind: "task"; id: string; label: string; frequency: string; state: DailyTaskState; status: string; progress: string | null; due: boolean; done: boolean; postUrl: string; action: "complete" | "clear"; actionLabel: string; readOnly: boolean };
type DailyCategoryCell = { kind: "section"; id: string; label: string; url: string; count: string; quotaText: string };
type YearCategoryCell = { kind: "section"; id: string; label: string; url: string; summary: string };
type YearTaskCell = { kind: "task"; id: string; label: string; summary: string; detail: string; detailUrl: string; months: Array<{ name: string; state: string; label: string }> };
type AnyCell = EmptyCell | GoalCell | DailyTaskCell | DailyCategoryCell | YearCategoryCell | YearTaskCell;
const empty = (): EmptyCell => ({ kind: "empty" });
const enc = (value: string): string => encodeURIComponent(value);
const rowMajorPositions = [1, 2, 3, 8, 0, 4, 7, 6, 5] as const;
const sectionBlocks: Record<number, readonly [number, number]> = { 1: [0, 0], 2: [0, 1], 3: [0, 2], 4: [1, 2], 5: [2, 2], 6: [2, 1], 7: [2, 0], 8: [1, 0] };
const centerIndices: Record<number, number> = { 1: 30, 2: 31, 3: 32, 4: 41, 5: 50, 6: 49, 7: 48, 8: 39 };
const asBoard = (cells: Map<number, AnyCell>): AnyCell[] => rowMajorPositions.map(p => cells.get(p) ?? empty());
const dailyUrl = (date: string, sectionId?: string): string => "/days/" + date + (sectionId ? "/categories/" + enc(sectionId) : "");
const frequencyLabel = (f: Frequency): string => f.type === "daily" ? "Every day" : f.type === "timesPerMonth" ? f.count + " times per month" : f.type === "oncePerYear" ? "Once per year" : f.type === "oncePerMonth" ? "Once per month" : "Twice per month";
const yearStart = (year: number): string => String(year).padStart(4, "0") + "-01-01";
const yearEnd = (year: number): string => String(year).padStart(4, "0") + "-12-31";
const sundayOfWeek = (date: string): string => addDays(date, -((dateOrdinal(date) + 4) % 7));
const weekUrl = (date: string): string => "/week/" + sundayOfWeek(date);
const yearIsReadOnly = (plan: GoalPlan, today: string): boolean => plan.trackingYear < Number(today.slice(0, 4));
const dailyHeader = (input: DailyInput) => ({ year: input.plan.trackingYear, date: input.date, displayDate: formatDate(input.date), today: input.today, minDate: yearStart(input.plan.trackingYear), maxDate: yearEnd(input.plan.trackingYear) });

function dailyTask(task: Task, input: DailyInput, sectionId?: string): DailyTaskCell {
  const { plan, date, today, completed } = input;
  const state = deriveDailyState(task, date, today, completed, plan.trackingYear);
  const scheduled = task.frequency.type === "daily";
  const due = scheduled && isDueOn(task.frequency, date, plan.trackingYear);
  const done = isCompleted(completed, task.id, date);
  const ro = !!input.readOnly || yearIsReadOnly(plan, today);
  let status: string;
  if (state === "not-due") {
    const next = nextDueDate(task.frequency, date, plan.trackingYear);
    const days = next ? Math.round((Date.parse(next + "T00:00:00Z") - Date.parse(date + "T00:00:00Z")) / 86400000) : 0;
    status = next ? "Not due · next " + formatDate(next, { month: "short", day: "numeric" }) + " (" + days + " days)" : "Not due · no more due dates this year";
  } else if (state === "missed") status = "Missed · due date passed";
  else if (state === "due") status = "Due on this date";
  else if (state === "done") status = "Done";
  else if (state === "period-missed") status = "Missed target · backdating is available";
  else if (state === "period-complete") status = "";
  else if (task.frequency.type === "oncePerYear") {
    const remaining = daysBetween(date, yearEnd(plan.trackingYear)) + 1;
    status = remaining + (remaining === 1 ? " day left in year" : " days left in year");
  } else {
    const remaining = daysBetween(date, monthBounds(plan.trackingYear, monthOf(date))[1]) + 1;
    status = remaining + (remaining === 1 ? " day left in month" : " days left in month");
  }
  let progress: string | null = null;
  if (!scheduled) {
    const frequency = task.frequency;
    const [start, end] = frequency.type === 'oncePerYear' ? [yearStart(plan.trackingYear), yearEnd(plan.trackingYear)] : monthBounds(plan.trackingYear, monthOf(date));
    const count = periodRows(completed, task.id, start, end).length;
    const target = quotaTarget(frequency)!;
    progress = `${count}/${target} ${frequency.type === 'oncePerYear' ? 'this year' : 'this month'}`;
  }
  return { kind: "task", id: task.id, label: task.label, frequency: frequencyLabel(task.frequency), state, status, progress, due, done,
    postUrl: dailyUrl(date, sectionId) + "/tasks/" + enc(task.id), action: done ? "clear" : "complete",
    actionLabel: (done ? "Clear " : "Mark ") + task.label + (done ? " on " : " complete on ") + formatDate(date), readOnly: ro };
}
function quotaRows(section: Section, date: string, input: DailyInput) {
  return section.tasks.filter(t => quotaTarget(t.frequency) !== null).map(task => {
    const f = task.frequency;
    const bounds = f.type === "oncePerYear" ? [yearStart(input.plan.trackingYear), yearEnd(input.plan.trackingYear)] as const : monthBounds(input.plan.trackingYear, monthOf(date));
    const count = periodRows(input.completed, task.id, bounds[0], bounds[1]).length;
    const target = quotaTarget(f)!;
    const state = deriveDailyState(task, date, input.today, input.completed, input.plan.trackingYear);
    return { taskId: task.id, label: task.label, progress: count + "/" + target + (f.type === "oncePerYear" ? " this year" : " this month"),
      status: state === "done" || state === "period-complete" ? "Target met" : state === "period-missed" ? "Missed · can backdate" : "Available" };
  });
}
function counts(section: Section, date: string, input: DailyInput) {
  const dueTasks = section.tasks.filter(t => t.frequency.type === "daily" && isDueOn(t.frequency, date, input.plan.trackingYear));
  return { due: dueTasks.length, done: dueTasks.filter(t => isCompleted(input.completed, t.id, date)).length };
}
function sectionBoard(section: Section, input: DailyInput, categoryContext = true): AnyCell[] {
  const map = new Map<number, AnyCell>();
  section.tasks.forEach(t => {
    const cell = dailyTask(t, input, categoryContext ? section.id : undefined);
    map.set(t.cell, cell);
  });
  return asBoard(map);
}
function previousNext(date: string, year: number) {
  return { previousDate: date > yearStart(year) ? addDays(date, -1) : null, nextDate: date < yearEnd(year) ? addDays(date, 1) : null };
}

export function buildDailyPage(input: DailyInput) {
  const { plan, date, today, completed } = input;
  const sectionCards = plan.sections.map(section => {
    const c = counts(section, date, input);
    const quotas = quotaRows(section, date, input);
    return { kind: "section" as const, id: section.id, label: section.category, url: dailyUrl(date, section.id), count: c.done + " / " + c.due + " due",
      quotaText: quotas.map(q => q.label + ": " + q.progress).join("; "), summary: "", section };
  });
  const centerMap = new Map<number, AnyCell>([[0, { kind: "goal", label: plan.mainGoal }]]);
  sectionCards.forEach(x => centerMap.set(x.section.position, x));
  const desktop = Array.from({ length: 81 }, () => empty() as AnyCell);
  desktop[40] = { kind: "goal", label: plan.mainGoal };
  sectionCards.forEach(section => { desktop[centerIndices[section.section.position]!] = section; });
  plan.sections.forEach(section => {
    const cells = sectionBoard(section, input, false);
    const [blockRow, blockCol] = sectionBlocks[section.position]!;
    const br = blockRow * 3, bc = blockCol * 3;
    cells.forEach((cell, i) => { desktop[(br + Math.floor(i / 3)) * 9 + bc + i % 3] = cell; });
  });
  const dueTasks = plan.sections.flatMap(s => s.tasks).filter(t => t.frequency.type === "daily" && isDueOn(t.frequency, date, plan.trackingYear));
  const ro = !!input.readOnly || yearIsReadOnly(plan, today);
  return { ...dailyHeader(input), mainGoal: plan.mainGoal, cells: asBoard(centerMap), desktopCells: desktop,
    sections: sectionCards.map(({ section: _section, ...rest }) => rest), quotas: plan.sections.flatMap(s => quotaRows(s, date, input).map(q => ({ ...q, category: s.category }))),
    dueCount: dueTasks.length, doneCount: dueTasks.filter(t => isCompleted(completed, t.id, date)).length,
    ...previousNext(date, plan.trackingYear), todayUrl: today.startsWith(String(plan.trackingYear).padStart(4, "0") + "-") ? "/days/" + today : null,
    dateInput: date, dateFormUrl: "/days", dateHeading: formatDate(date), dailyUrl: "/days/" + date, weeklyUrl: weekUrl(date), yearUrl: "/year", readOnly: ro };
}
export function buildDailyCategoryPage(input: DailyInput & { sectionId: string }) {
  const section = input.plan.sectionsById.get(input.sectionId);
  if (!section) throw new Error("Unknown section");
  const c = counts(section, input.date, input);
  return { ...dailyHeader(input), mainGoal: input.plan.mainGoal, category: section.category, sectionId: section.id,
    cells: sectionBoard(section, input), dueCount: c.due, doneCount: c.done, quotas: quotaRows(section, input.date, input),
    backUrl: "/days/" + input.date, dailyUrl: "/days/" + input.date, yearUrl: "/year", todayUrl: input.today.startsWith(String(input.plan.trackingYear).padStart(4, "0") + "-") ? "/days/" + input.today : null,
    minDate: yearStart(input.plan.trackingYear), maxDate: yearEnd(input.plan.trackingYear),
    ...previousNext(input.date, input.plan.trackingYear), dateInput: input.date, dateFormUrl: "/days",
    weeklyUrl: weekUrl(input.date), readOnly: !!input.readOnly || yearIsReadOnly(input.plan, input.today) };
}

function yearTask(task: Task, input: Input): YearTaskCell {
  const year = input.plan.trackingYear, detailUrl = "/tasks/" + enc(task.id) + "/year";
  if (task.frequency.type === "daily") {
    const due = dueOccurrenceDates(task.frequency, year);
    const done = due.filter(d => isCompleted(input.completed, task.id, d)).length;
    const months = MONTHS.map((name, i) => {
      const [a, b] = monthBounds(year, i + 1), rows = due.filter(d => d >= a && d <= b);
      const finished = rows.filter(d => isCompleted(input.completed, task.id, d)).length;
      const met = finished === rows.length;
      const state = met ? 'met' : b < input.today ? 'missed' : 'future';
      return { name, state, label: name + ': ' + finished + ' of ' + rows.length + ' completed; ' + state };
    });
    return { kind: "task", id: task.id, label: task.label, summary: done + " / " + due.length, detail: Math.round(done * 100 / Math.max(1, due.length)) + "% complete", detailUrl, months };
  }
  if (task.frequency.type === "oncePerYear") {
    const rows = periodRows(input.completed, task.id, yearStart(year), yearEnd(year)), d = rows[0];
    return { kind: "task", id: task.id, label: task.label, summary: (d ? "1" : "0") + " / 1", detail: d ? "Complete " + formatDate(d, { month: "short", day: "numeric" }) : input.today > yearEnd(year) ? "Missed" : "Open", detailUrl, months: [] };
  }
  const target = quotaTarget(task.frequency)!;
  const months = MONTHS.map((name, i) => {
    const [a, b] = monthBounds(year, i + 1), count = periodRows(input.completed, task.id, a, b).length;
    return { name, state: count >= target ? "met" : b < input.today ? "missed" : "future", label: name + ": " + count + " of " + target };
  });
  const completedMonths = months.filter(month => month.state === "met").length;
  return { kind: "task", id: task.id, label: task.label, summary: completedMonths + " / 12 months", detail: months.filter(m => m.state === "met").length + " / 12 months met", detailUrl, months };
}
function yearSectionBoard(section: Section, input: Input): AnyCell[] {
  const map = new Map<number, AnyCell>();
  section.tasks.forEach(t => map.set(t.cell, yearTask(t, input)));
  return asBoard(map);
}
function categorySummary(section: Section, input: Input): string {
  const scheduled = section.tasks.filter(t => t.frequency.type === "daily");
  const due = scheduled.reduce((s, t) => s + dueOccurrenceDates(t.frequency, input.plan.trackingYear).length, 0);
  const done = scheduled.reduce((s, t) => s + dueOccurrenceDates(t.frequency, input.plan.trackingYear).filter(d => isCompleted(input.completed, t.id, d)).length, 0);
  const monthly = section.tasks.filter(t => t.frequency.type !== "daily" && t.frequency.type !== "oncePerYear");
  const annual = section.tasks.filter(t => t.frequency.type === "oncePerYear");
  const met = monthly.reduce((s, t) => s + yearTask(t, input).months.filter(m => m.state === "met").length, 0);
  const annualDone = annual.filter(t => periodRows(input.completed, t.id, yearStart(input.plan.trackingYear), yearEnd(input.plan.trackingYear)).length > 0).length;
  return done + " / " + due + " scheduled" + (monthly.length ? " · " + met + " quota months met" : "") + (annual.length ? " · " + annualDone + " / " + annual.length + " annual" : "");
}
export function buildYearSummaryPage(input: Input) {
  const center = new Map<number, AnyCell>([[0, { kind: "goal", label: input.plan.mainGoal }]]);
  input.plan.sections.forEach(s => center.set(s.position, { kind: "section", id: s.id, label: s.category, url: "/year/categories/" + enc(s.id), summary: categorySummary(s, input) }));
  const desktop = Array.from({ length: 81 }, () => empty() as AnyCell);
  desktop[40] = { kind: "goal", label: input.plan.mainGoal };
  input.plan.sections.forEach(section => { desktop[centerIndices[section.position]!] = { kind: "section", id: section.id, label: section.category, url: "/year/categories/" + enc(section.id), summary: categorySummary(section, input) }; });
  input.plan.sections.forEach(section => {
    const cells = yearSectionBoard(section, input), [blockRow, blockCol] = sectionBlocks[section.position]!, br = blockRow * 3, bc = blockCol * 3;
    cells.forEach((cell, i) => { desktop[(br + Math.floor(i / 3)) * 9 + bc + i % 3] = cell; });
  });
  return { year: input.plan.trackingYear, today: input.today, mainGoal: input.plan.mainGoal, cells: asBoard(center), desktopCells: desktop,
    yearUrl: "/year", weeklyUrl: weekUrl(input.today.startsWith(String(input.plan.trackingYear).padStart(4, "0") + "-") ? input.today : yearStart(input.plan.trackingYear)), dailyUrl: input.today.startsWith(String(input.plan.trackingYear).padStart(4, "0") + "-") ? "/days/" + input.today : "/days/" + yearStart(input.plan.trackingYear) };
}
export function buildYearCategoryPage(input: Input & { sectionId: string }) {
  const section = input.plan.sectionsById.get(input.sectionId);
  if (!section) throw new Error("Unknown section");
  const currentDate = input.today.startsWith(String(input.plan.trackingYear).padStart(4, "0") + "-") ? input.today : yearStart(input.plan.trackingYear);
  return { year: input.plan.trackingYear, today: input.today, category: section.category, sectionId: section.id, cells: yearSectionBoard(section, input), summary: categorySummary(section, input), backUrl: "/year", yearUrl: "/year", weeklyUrl: weekUrl(currentDate), dailyUrl: "/days/" + currentDate };
}

export function buildWeeklySummaryPage(input: Input & { weekStart: string }) {
  const start = input.weekStart;
  const end = addDays(start, 6);
  const first = yearStart(input.plan.trackingYear), last = yearEnd(input.plan.trackingYear);
  const intersectsYear = start <= last && end >= first;
  if (!intersectsYear || sundayOfWeek(start) !== start) throw new Error("Invalid week start");
  const dates = Array.from({ length: 7 }, (_, offset) => addDays(start, offset));
  const weekOptions: Array<{ value: string; label: string }> = [];
  for (let optionStart = sundayOfWeek(first); optionStart <= last; optionStart = addDays(optionStart, 7)) {
    const optionEnd = addDays(optionStart, 6);
    weekOptions.push({ value: optionStart, label: `${formatDate(optionStart, { month: "short", day: "numeric" })} – ${formatDate(optionEnd, { month: "short", day: "numeric" })}` });
  }
  const rows = input.plan.sections.map(section => {
    const task = section.tasks.find(candidate => candidate.cell === 0)!;
    const count = dates.filter(date => date >= first && date <= last && isCompleted(input.completed, task.id, date)).length;
    return { id: task.id, label: task.label, category: section.category, count };
  });
  const prevStart = addDays(start, -7), nextStart = addDays(start, 7);
  return { year: input.plan.trackingYear, weekStart: start, weekEnd: end, weekOptions,
    heading: `${formatDate(start, { month: "short", day: "numeric" })} – ${formatDate(end, { month: "short", day: "numeric", year: "numeric" })}`,
    rows, previousUrl: prevStart <= last && addDays(prevStart, 6) >= first ? "/week/" + prevStart : null,
    nextUrl: nextStart <= last && addDays(nextStart, 6) >= first ? "/week/" + nextStart : null,
    dailyUrl: input.today >= first && input.today <= last ? "/days/" + input.today : "/days/" + first,
    weeklyUrl: "/week/" + start, yearUrl: "/year" };
}

export function buildTaskYearPage(input: Input & { taskId: string }) {
  const found = input.plan.tasksById.get(input.taskId);
  if (!found) throw new Error("Unknown task");
  const task = found.task, year = input.plan.trackingYear, frequency = frequencyLabel(task.frequency);
  const allDates = datesInYear(year);
  const history = periodRows(input.completed, task.id, yearStart(year), yearEnd(year));
  const calendarMonth = (month: number) => {
    const dates = allDates.filter(date => monthOf(date) === month);
    const offset = ((dateOrdinal(dates[0]!) + 3) % 7 + 7) % 7;
    const days = dates.map(date => {
      const state = deriveDailyState(task, date, input.today, input.completed, year);
      const scheduled = task.frequency.type === 'daily';
      const status = state === 'done' ? 'Completed' : state === 'not-due' ? 'Not scheduled' : scheduled ? date < input.today ? 'Missed' : date === input.today ? 'Due today' : 'Upcoming' : state === 'period-complete' ? 'Period target met' : 'Available in this period';
      return { date, day: Number(date.slice(8)), state: state === 'done' ? 'complete' : state === 'missed' ? 'missed' : state === 'due' && date === input.today ? 'due' : state === 'not-due' ? 'not-due' : 'upcoming', today: date === input.today, label: formatDate(date) + ': ' + status };
    });
    return [...Array.from({ length: offset }, () => null), ...days, ...Array.from({ length: 42 - offset - days.length }, () => null)];
  };
  let detail: any;
  if (task.frequency.type === "daily") {
    const due = dueOccurrenceDates(task.frequency, year);
    detail = { kind: "scheduled", done: due.filter(d => isCompleted(input.completed, task.id, d)).length, due: due.length,
      months: MONTHS.map((name, i) => {
        const [a, b] = monthBounds(year, i + 1), dates = due.filter(d => d >= a && d <= b);
        const done = dates.filter(d => isCompleted(input.completed, task.id, d)).length;
        const monthMet = done === dates.length;
        return { name, done, due: dates.length, monthMet, calendar: calendarMonth(i + 1), percent: Math.round(done * 100 / Math.max(1, dates.length)), missed: dates.filter(d => d < input.today && !isCompleted(input.completed, task.id, d)).length,
          upcoming: dates.filter(d => d >= input.today && !isCompleted(input.completed, task.id, d)).length,
          dates: dates.map(d => ({ date: d, label: formatDate(d, { month: "short", day: "numeric" }), status: isCompleted(input.completed, task.id, d) ? "Done" : d < input.today ? "Missed" : "Due", url: "/days/" + d })) };
      }) };
  } else if (task.frequency.type === "oncePerYear") {
    const rows = periodRows(input.completed, task.id, yearStart(year), yearEnd(year));
    detail = { kind: "annual", state: rows.length ? "Complete" : input.today > yearEnd(year) ? "Missed" : "Open", date: rows[0] || null, dateLabel: rows[0] ? formatDate(rows[0]) : "" };
  } else {
    const target = quotaTarget(task.frequency)!;
    detail = { kind: "monthly", target, months: MONTHS.map((name, i) => {
      const [a, b] = monthBounds(year, i + 1), rows = periodRows(input.completed, task.id, a, b);
      return { name, done: rows.length, target, calendar: calendarMonth(i + 1), percent: Math.min(100, Math.round(rows.length * 100 / target)), state: rows.length >= target ? "Met" : b < input.today ? "Missed" : "In progress",
        dates: rows.map(d => ({ date: d, label: formatDate(d, { month: "short", day: "numeric" }), url: "/days/" + d })) };
    }) };
  }
  const scheduled = detail.kind === 'scheduled';
  const done = scheduled ? detail.done : detail.kind === 'annual' ? Math.min(history.length, 1) : detail.months.filter((month: { state: string }) => month.state === 'Met').length;
  const total = scheduled ? detail.due : detail.kind === 'annual' ? 1 : 12;
  const missed = scheduled ? detail.months.reduce((sum: number, month: { missed: number }) => sum + month.missed, 0) : detail.kind === 'annual' ? detail.state === 'Missed' ? 1 : 0 : detail.months.filter((month: { state: string }) => month.state === 'Missed').length;
  const currentDate = input.today.startsWith(String(year).padStart(4, "0") + "-") ? input.today : yearStart(year);
  return { year, label: task.label, category: found.section.category, frequency, backUrl: "/year", weeklyUrl: weekUrl(currentDate), dailyUrl: "/days/" + currentDate, detail,
    summary: { done, total, percent: Math.min(100, Math.round(done * 100 / Math.max(1, total))), missed, missedUnit: scheduled ? 'occurrences' : detail.kind === 'monthly' ? 'months' : 'years', lastCompletion: history.length ? formatDate(history.at(-1)!, { month: 'short', day: 'numeric' }) : 'None yet' } };
}
