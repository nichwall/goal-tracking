import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { createApp } from '../src/app';
import { parseGoalPlan } from '../src/adapters/goal-file';
import { SqliteCompletionStore } from '../src/adapters/completion-store';

test('SSR routes, CSRF, quota limits, backdating, and persistent history work together', async () => {
  const input = JSON.parse(readFileSync('examples/goals.json', 'utf8'));
  input.trackingYear = 2028;
  input.mainGoal = '<script>alert("goal")</script>';
  input.sections[0].tasks = [
    { id: 'main', label: 'Main task', cell: 0, frequency: { type: 'daily' } },
    { id: 'daily', label: '<b>Daily</b>', cell: 1, frequency: { type: 'daily' } },
    { id: 'interval', label: 'Interval', cell: 2, frequency: { type: 'timesPerMonth', count: 10 } },
    { id: 'monthly', label: 'Monthly', cell: 3, frequency: { type: 'twicePerMonth' } },
    { id: 'annual', label: 'Annual', cell: 4, frequency: { type: 'oncePerYear' } },
  ];
  const plan = parseGoalPlan(input, 2028);
  const sectionId = plan.sections[0]!.id;
  const dir = mkdtempSync(join(tmpdir(), 'goal-integration-'));
  const database = join(dir, 'goals.sqlite');
  let store = new SqliteCompletionStore(database);
  let today = '2028-03-01';
  const app = await createApp({ plan, store, today: () => today });
  try {
    const page = await app.inject('/days/2028-02-29');
    assert.equal(page.statusCode, 200);
    assert.ok(page.body.includes('&lt;script&gt;'));
    assert.ok(!page.body.includes('<script>alert'));
    assert.ok(page.body.includes('action="/days/2028-02-29/tasks/daily"'), 'full grid posts back to full grid route');
    const cookieHeader = page.headers['set-cookie'];
    const cookie = (Array.isArray(cookieHeader) ? cookieHeader[0]! : cookieHeader!).split(';')[0]!;
    const token = page.body.match(/name="_csrf"\s+value="([^"]+)"/)?.[1];
    assert.ok(token, 'daily SSR form includes CSRF token');
    const post = (date: string, id: string, action = 'complete', extraHeaders = {}, category?: string) => app.inject({
      method: 'POST', url: `/days/${date}${category ? `/categories/${encodeURIComponent(category)}` : ''}/tasks/${id}`,
      headers: { cookie, 'content-type': 'application/x-www-form-urlencoded', ...extraHeaders },
      payload: new URLSearchParams({ action, _csrf: token }).toString(),
    });
    assert.equal((await post('2028-02-29', 'daily')).headers.location, '/days/2028-02-29');
    await app.inject({ url: '/year', headers: { cookie } });
    assert.equal((await post('2028-02-29', 'daily', 'complete', { origin: 'https://localhost:80' })).statusCode, 303, 'TLS proxy and another open tab keep form usable');
    assert.equal((await post('2028-02-29', 'daily', 'complete', { origin: 'https://evil.example' })).statusCode, 403);
    assert.equal((await app.inject({ method: 'POST', url: '/days/2028-02-29/tasks/daily', payload: { action: 'clear' } })).statusCode, 403);
    assert.equal((await post('2028-01-02', 'interval')).statusCode, 303, 'monthly target is available on any date');
    assert.equal((await post('2028-01-04', 'interval')).statusCode, 303);
    assert.equal((await post('2028-02-28', 'monthly')).statusCode, 303);
    assert.equal((await post('2028-02-29', 'monthly')).statusCode, 303);
    assert.equal((await post('2028-02-29', 'monthly')).statusCode, 303, 'same date is idempotent');
    assert.equal((await post('2028-02-27', 'monthly')).statusCode, 303, 'period targets do not cap additional dates');
    assert.equal((await post('2028-02-28', 'monthly', 'clear')).statusCode, 303);
    assert.equal((await post('2028-02-27', 'monthly')).statusCode, 303);
    assert.equal((await post('2028-01-01', 'annual')).statusCode, 303);
    assert.equal((await post('2028-12-31', 'annual')).statusCode, 303, 'annual goal can exceed its target too');
    assert.equal((await post('2028-02-29', 'daily', 'clear', {}, sectionId)).headers.location, `/days/2028-02-29/categories/${encodeURIComponent(sectionId)}`);
    assert.equal((await post('2028-02-29', 'daily', 'complete', {}, plan.sections[1]!.id)).statusCode, 404);
    for (const url of ['/year', `/year/categories/${sectionId}`, '/tasks/daily/year', '/tasks/monthly/year', '/tasks/annual/year', `/days/2028-02-29/categories/${sectionId}`, '/static/styles.css']) {
      assert.equal((await app.inject(url)).statusCode, 200, url);
    }
    const weekly = await app.inject('/week/2028-02-27');
    assert.equal(weekly.statusCode, 200);
    assert.ok(weekly.body.includes('Times this week'));
    assert.ok(weekly.body.includes('Main task'));
    assert.ok(weekly.body.includes('>0</strong>'));
    assert.equal((await app.inject('/week/2028-02-28')).statusCode, 400, 'week start must be Sunday');
    assert.equal((await app.inject('/days/2028-02-30')).statusCode, 400);
    assert.equal((await app.inject('/days/2027-12-31')).statusCode, 400);
    assert.equal((await app.inject('/days?date=2028-02-29')).headers.location, '/days/2028-02-29');
    assert.equal((await app.inject('/tasks/unknown/year')).statusCode, 404);
    const health = await app.inject('/healthz');
    assert.equal(health.statusCode, 200);
    assert.equal(health.headers['set-cookie'], undefined);
    today = '2029-01-01';
    assert.equal((await post('2028-02-29', 'daily')).statusCode, 403);
    assert.equal((await app.inject('/')).headers.location, '/days/2028-12-31', 'home remains on the nearest daily grid at the end of a past tracking year');
    await app.close();
    store.close();
    store = new SqliteCompletionStore(database);
    assert.equal(store.getCompletions('2028-01-01', '2028-12-31').filter(row => row.taskId === 'monthly').length, 2);
  } finally {
    await app.close();
    store.close();
    rmSync(dir, { recursive: true, force: true });
  }
});
