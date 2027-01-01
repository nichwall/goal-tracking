import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { addDays, datesInYear, isDueOn, nextDueDate } from '../src/domain/calendar';
import { parseGoalPlan } from '../src/adapters/goal-file';
import { deriveDailyState } from '../src/domain/task-state';
import { buildTaskYearPage, buildYearCategoryPage, buildYearSummaryPage } from '../src/domain/view-models';

function fixture() {
  const input = JSON.parse(readFileSync('examples/goals.json', 'utf8'));
  input.trackingYear = 2028;
  input.sections[0].tasks = [
    { id: 'main', label: 'Main task', cell: 0, frequency: { type: 'daily' } },
    { id: 'interval', label: 'Interval', cell: 1, frequency: { type: 'timesPerMonth', count: 10 } },
    { id: 'monthly', label: 'Monthly quota', cell: 2, frequency: { type: 'twicePerMonth' } },
    { id: 'annual', label: 'Annual quota', cell: 3, frequency: { type: 'oncePerYear' } },
  ];
  return parseGoalPlan(input, 2028);
}

test('monthly quotas are available independently of calendar dates', () => {
  const frequency = { type: 'timesPerMonth', count: 10 } as const;
  assert.equal(isDueOn(frequency, '2028-01-01', 2028), false);
  assert.equal(isDueOn(frequency, '2028-01-04', 2028), false);
  assert.equal(isDueOn(frequency, '2028-02-29', 2028), false);
  assert.equal(addDays('2028-02-28', 1), '2028-02-29');
  assert.equal(nextDueDate(frequency, '2028-12-30', 2028), null);
  assert.equal(nextDueDate({ type: 'daily' }, '9999-12-31', 9999), null);
  assert.equal(nextDueDate(frequency, '2028-01-02', 2028), null);
  assert.equal(addDays('0004-02-28', 1), '0004-02-29');
  assert.equal(datesInYear(1)[0], '0001-01-01');
  assert.equal(datesInYear(9999).at(-1), '9999-12-31');
});

test('annual and monthly quota states close after period ends and hide dates after quota is met', () => {
  const plan = fixture();
  const interval = plan.tasksById.get('interval')!.task;
  const monthly = plan.tasksById.get('monthly')!.task;
  const annual = plan.tasksById.get('annual')!.task;
  const history = new Set(['monthly|2028-03-02', 'monthly|2028-03-20', 'annual|2028-06-10']);
  assert.equal(deriveDailyState(interval, '2028-01-01', '2028-01-02', new Set(), 2028), 'available');
  assert.equal(deriveDailyState(monthly, '2028-03-12', '2028-04-01', new Set(), 2028), 'period-missed');
  assert.equal(deriveDailyState(monthly, '2028-03-12', '2028-04-01', history, 2028), 'period-complete');
  assert.equal(deriveDailyState(monthly, '2028-03-20', '2028-04-01', history, 2028), 'done');
  assert.equal(deriveDailyState(annual, '2028-12-01', '2029-01-01', new Set(), 2028), 'period-missed');
  assert.equal(deriveDailyState(annual, '2028-12-01', '2029-01-01', history, 2028), 'period-complete');
});

test('year detail and category summaries report annual and monthly quota totals', () => {
  const plan = fixture();
  const history = new Set(['monthly|2028-03-02', 'monthly|2028-03-20', 'annual|2028-06-10']);
  const monthly = buildTaskYearPage({ plan, today: '2028-12-31', completed: history, taskId: 'monthly' }) as any;
  const annual = buildTaskYearPage({ plan, today: '2028-12-31', completed: history, taskId: 'annual' }) as any;
  assert.equal(monthly.detail.kind, 'monthly');
  assert.equal(monthly.detail.months[2].done, 2);
  assert.equal(monthly.detail.months[2].state, 'Met');
  assert.equal(monthly.summary.done, 1, 'five completions in one month contribute one month to annual progress');
  assert.equal(monthly.summary.total, 12);
  const extraDates = new Set(['monthly|2028-03-02', 'monthly|2028-03-08', 'monthly|2028-03-12', 'monthly|2028-03-20', 'monthly|2028-03-28']);
  const extraMonth = buildTaskYearPage({ plan, today: '2028-12-31', completed: extraDates, taskId: 'monthly' }) as any;
  assert.equal(extraMonth.detail.months[2].done, 5, 'the month still shows every completed date');
  assert.equal(extraMonth.summary.done, 1, 'extra dates do not increase yearly month progress');
  assert.equal(annual.detail.kind, 'annual');
  assert.equal(annual.detail.state, 'Complete');
  assert.equal(annual.detail.date, '2028-06-10');
  const sectionId = plan.sections[0]!.id;
  const category = buildYearCategoryPage({ plan, today: '2028-12-31', completed: history, sectionId }) as any;
  assert.match(category.summary, /1 quota months met/);
  assert.match(category.summary, /1 \/ 1 annual/);
  const year = buildYearSummaryPage({ plan, today: '2028-12-31', completed: history }) as any;
  assert.equal(year.cells.length, 9);
});

test('task overview calendars align weekdays and retain leap days and non-due dates', () => {
  const plan = fixture();
  const page = buildTaskYearPage({ plan, today: '2028-03-01', completed: new Set(['main|2028-01-01']), taskId: 'main' });
  const january = page.detail.months[0];
  assert.equal(january.calendar.length, 42);
  assert.deepEqual(january.calendar.slice(0, 5), [null, null, null, null, null]);
  assert.equal(january.calendar[5].date, '2028-01-01');
  assert.equal(january.calendar[5].state, 'complete');
  assert.equal(january.calendar[6].state, 'missed');
  assert.equal(january.calendar[8].state, 'missed');
  const february = page.detail.months[1].calendar.filter(Boolean);
  assert.equal(february.length, 29);
  assert.equal(february.at(-1).date, '2028-02-29');
  const today = page.detail.months[2].calendar.find((day: any) => day?.date === '2028-03-01');
  assert.equal(today.state, 'due');
  assert.equal(today.today, true);
  assert.equal(page.summary.done, 1);
  assert.equal(page.summary.lastCompletion, 'Jan 1');
});

test('times-per-month yearly progress counts each met month once and preserves every completion date', () => {
  const plan = fixture();
  const completions = new Set(['interval|2028-01-01', 'interval|2028-01-04', 'interval|2028-01-07', 'interval|2028-02-03']);
  const page = buildTaskYearPage({ plan, today: '2028-03-01', completed: completions, taskId: 'interval' }) as any;
  assert.equal(page.summary.done, 0, 'partial months do not count toward annual progress');
  assert.equal(page.summary.total, 12);
  assert.equal(page.summary.missedUnit, 'months');
  assert.equal(page.detail.months[0].done, 3, 'month detail keeps raw completed dates');
  assert.equal(page.detail.months[0].state, 'Missed', 'three of ten does not meet the month target');
  assert.equal(page.detail.months[0].percent, 30);
  assert.ok(page.detail.months[0].calendar.filter((day: any) => day?.state === 'complete').length >= 3);
});
