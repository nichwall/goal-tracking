import Fastify, { type FastifyInstance } from 'fastify';
import cookie from '@fastify/cookie';
import formbody from '@fastify/formbody';
import fastifyView from '@fastify/view';
import nunjucks from 'nunjucks';
import { resolve } from 'node:path';
import { existsSync } from 'node:fs';
import type { GoalPlan } from './domain/plan';
import { addDays, dateOrdinal, isValidIsoDate } from './domain/calendar';
import { buildDailyPage, buildDailyCategoryPage, buildWeeklySummaryPage, buildYearSummaryPage, buildYearCategoryPage, buildTaskYearPage } from './domain/view-models';
import { CompletionMutationError, type CompletionStore } from './adapters/completion-store';
import { CSRF_COOKIE, isSameOrigin, issueCsrf, verifyCsrfToken } from './security/csrf';

export interface CreateAppOptions { plan: GoalPlan; store: CompletionStore; today: () => string; }
export async function createApp(options: CreateAppOptions): Promise<FastifyInstance> {
  const app = Fastify({ logger: true, trustProxy: false });
  const secret = Buffer.from(cryptoRandom());
  await app.register(cookie);
  await app.register(formbody);
  const localTemplates = resolve(__dirname, 'templates');
  const templates = existsSync(localTemplates) ? localTemplates : resolve(__dirname, '..', 'templates');
  const localPublic = resolve(__dirname, 'public');
  const publicRoot = existsSync(localPublic) ? localPublic : resolve(__dirname, '..', 'public');
  await app.register(fastifyView, { engine: { nunjucks }, root: templates, options: { autoescape: true, noCache: true } });
  await app.register(import('@fastify/static'), { root: publicRoot, prefix: '/static/' });
  app.addHook('onRequest', async (request, reply) => {
    reply.header('X-Content-Type-Options', 'nosniff');
    reply.header('Referrer-Policy', 'same-origin');
    reply.header('X-Frame-Options', 'DENY');
    reply.header('Content-Security-Policy', "default-src 'self'; style-src 'self'; img-src 'self' data:; form-action 'self'; frame-ancestors 'none'; base-uri 'self'");
    const needsFormToken = request.method === 'GET' && request.url !== '/healthz' && !request.url.startsWith('/static/');
    if (needsFormToken) request.csrfToken = issueCsrf(reply, request, secret, request.cookies[CSRF_COOKIE]);
  });
  app.get('/healthz', async (_request, reply) => reply.code(200).send({ status: 'ready' }));
  app.get('/', async (_request, reply) => {
    const today = options.today();
    const year = String(options.plan.trackingYear).padStart(4, '0');
    const firstDay = `${year}-01-01`;
    const lastDay = `${year}-12-31`;
    const date = today < firstDay ? firstDay : today > lastDay ? lastDay : today;
    return reply.redirect(`/days/${date}`);
  });
  app.get('/days', async (request, reply) => {
    const dateValue = (request.query as { date?: unknown }).date;
    const date = typeof dateValue === 'string' ? dateValue : undefined;
    if (!date || !isValidIsoDate(date, options.plan.trackingYear)) return renderError(reply, 400, 'Choose a valid date in this tracking year.');
    return reply.redirect(`/days/${date}`, 303);
  });
  app.get('/year', async (request, reply) => {
    const completed = allCompletions(options.store, options.plan.trackingYear);
    return reply.view('year.njk', { ...buildYearSummaryPage({ plan: options.plan, today: options.today(), completed }), csrf: request.csrfToken });
  });
  app.get('/week', async (request, reply) => {
    const query = request.query as { weekStart?: unknown; date?: unknown };
    if (typeof query.weekStart === 'string' && isValidIsoDate(query.weekStart) && (dateOrdinal(query.weekStart) + 4) % 7 === 0) {
      return reply.redirect(`/week/${query.weekStart}`, 303);
    }
    if (typeof query.date === 'string' && isValidIsoDate(query.date)) {
      const start = addDays(query.date, -((dateOrdinal(query.date) + 4) % 7));
      return reply.redirect(`/week/${start}`, 303);
    }
    return renderError(reply, 400, 'Choose a valid date to select its week.');
  });
  app.get('/week/:weekStart', async (request, reply) => {
    const { weekStart } = request.params as { weekStart: string };
    if (!isValidIsoDate(weekStart) || (dateOrdinal(weekStart) + 4) % 7 !== 0) return renderError(reply, 400, 'Choose a valid Sunday week start.');
    const first = `${String(options.plan.trackingYear).padStart(4, '0')}-01-01`;
    const last = `${String(options.plan.trackingYear).padStart(4, '0')}-12-31`;
    const weekEnd = addDays(weekStart, 6);
    if (weekStart > last || weekEnd < first) return renderError(reply, 400, 'Choose a week that intersects this tracking year.');
    const completed = allCompletions(options.store, options.plan.trackingYear);
    return reply.view('weekly.njk', { ...buildWeeklySummaryPage({ plan: options.plan, today: options.today(), completed, weekStart }), csrf: request.csrfToken });
  });
  app.get('/year/categories/:sectionId', async (request, reply) => {
    const { sectionId } = request.params as { sectionId: string };
    if (!options.plan.sectionsById.get(sectionId)) return renderError(reply, 404, 'Category not found.');
    const completed = allCompletions(options.store, options.plan.trackingYear);
    return reply.view('year-category.njk', { ...buildYearCategoryPage({ plan: options.plan, today: options.today(), completed, sectionId }), csrf: request.csrfToken });
  });
  app.get('/tasks/:taskId/year', async (request, reply) => {
    const { taskId } = request.params as { taskId: string };
    if (!options.plan.tasksById.get(taskId)) return renderError(reply, 404, 'Task not found.');
    const completed = allCompletions(options.store, options.plan.trackingYear);
    return reply.view('task-year.njk', { ...buildTaskYearPage({ plan: options.plan, today: options.today(), completed, taskId }), csrf: request.csrfToken });
  });
  app.get('/days/:date', async (request, reply) => {
    const { date } = request.params as { date: string };
    if (!isValidIsoDate(date, options.plan.trackingYear)) return renderError(reply, 400, 'Choose a valid date in this tracking year.');
    const completed = allCompletions(options.store, options.plan.trackingYear);
    return reply.view('daily.njk', { ...buildDailyPage({ plan: options.plan, date, today: options.today(), completed, readOnly: isReadOnly(options.plan.trackingYear, options.today()) }), csrf: request.csrfToken });
  });
  app.get('/days/:date/categories/:sectionId', async (request, reply) => {
    const { date, sectionId } = request.params as { date: string; sectionId: string };
    if (!isValidIsoDate(date, options.plan.trackingYear)) return renderError(reply, 400, 'Choose a valid date in this tracking year.');
    if (!options.plan.sectionsById.get(sectionId)) return renderError(reply, 404, 'Category not found.');
    const completed = allCompletions(options.store, options.plan.trackingYear);
    return reply.view('daily-category.njk', { ...buildDailyCategoryPage({ plan: options.plan, date, today: options.today(), completed, readOnly: isReadOnly(options.plan.trackingYear, options.today()), sectionId }), csrf: request.csrfToken });
  });
  const mutate = async (request: any, reply: any, sectionId?: string) => {
    const { date, taskId } = request.params;
    if (!isValidIsoDate(date, options.plan.trackingYear)) return renderError(reply, 400, 'Choose a valid date in this tracking year.');
    const taskEntry = options.plan.tasksById.get(taskId);
    if (!taskEntry) return renderError(reply, 404, 'Task not found.');
    if (sectionId) {
      const section = options.plan.sectionsById.get(sectionId);
      if (!section) return renderError(reply, 404, 'Category not found.');
      if (!section.tasks.some((candidate: { id: string }) => candidate.id === taskId)) return renderError(reply, 404, 'Task not found in this category.');
    }
    const body = request.body as { action?: unknown; _csrf?: unknown };
    if (!isSameOrigin(request) || !verifyCsrfToken(secret, request.cookies[CSRF_COOKIE], body?._csrf)) return renderError(reply, 403, 'This form expired or failed its security check. Reload the page and try again.');
    if (body?.action !== 'complete' && body?.action !== 'clear') return renderError(reply, 400, 'Invalid completion action.');
    try {
      options.store.mutate(taskId, date, body.action, taskEntry.task.frequency, options.plan.trackingYear, !isReadOnly(options.plan.trackingYear, options.today()));
    } catch (error) {
      if (error instanceof CompletionMutationError) {
        const status = error.code === 'read-only' ? 403 : 409;
        const message = error.code === 'read-only' ? 'This tracking year is read-only.' : 'This task is not due on the selected date.';
        return renderError(reply, status, message);
      }
      throw error;
    }
    return reply.redirect(sectionId ? `/days/${date}/categories/${encodeURIComponent(sectionId)}` : `/days/${date}`, 303);
  };
  app.post('/days/:date/tasks/:taskId', (request, reply) => mutate(request, reply));
  app.post('/days/:date/categories/:sectionId/tasks/:taskId', (request, reply) => mutate(request, reply, (request.params as { sectionId: string }).sectionId));
  app.setNotFoundHandler((_request, reply) => renderError(reply, 404, 'Page not found.'));
  app.setErrorHandler((error, request, reply) => {
    const statusCode = (error as { statusCode?: unknown })?.statusCode;
    const status = typeof statusCode === 'number' && statusCode >= 400 && statusCode < 500 ? statusCode : 500;
    if (status >= 500) request.log.error({ requestId: request.id, name: error instanceof Error ? error.name : 'Error' }, 'Request failed');
    const message = status < 500 ? 'The request could not be understood or accepted. Check the address or form and try again.' : 'Something went wrong. Please try again.';
    return renderError(reply, status, message);
  });
  return app;
}

function allCompletions(store: CompletionStore, year: number): Set<string> {
  const paddedYear = String(year).padStart(4, '0');
  return new Set(store.getCompletions(`${paddedYear}-01-01`, `${paddedYear}-12-31`).map(row => `${row.taskId}|${row.completedOn}`));
}
function isReadOnly(year: number, today: string): boolean { return year < Number(today.slice(0, 4)); }
function renderError(reply: any, status: number, message: string) { return reply.code(status).view('error.njk', { status, message }); }
function cryptoRandom(): Uint8Array { return require('node:crypto').randomBytes(32); }

declare module 'fastify' { interface FastifyRequest { csrfToken: string; } }
