import { readConfig } from './config';
import { loadGoalPlan } from './adapters/goal-file';
import { SqliteCompletionStore } from './adapters/completion-store';
import { createApp } from './app';

function localDate(timezone: string): string {
  const parts = new Intl.DateTimeFormat('en-CA', { timeZone: timezone, year: 'numeric', month: '2-digit', day: '2-digit' }).formatToParts(new Date());
  const part = (type: string) => parts.find(p => p.type === type)?.value;
  return `${part('year')?.padStart(4, '0')}-${part('month')}-${part('day')}`;
}

async function main(): Promise<void> {
  const config = readConfig();
  const plan = await loadGoalPlan({ goalDataFile: '/run/config/goals.json', trackingYear: String(config.trackingYear).padStart(4, '0') });
  const store = new SqliteCompletionStore('/var/lib/goal-tracker/goals.sqlite');
  const app = await createApp({ plan, store, today: () => localDate(config.timezone) });
  let closing = false;
  const shutdown = async (signal: string) => {
    if (closing) return;
    closing = true;
    app.log.info({ signal }, 'Shutting down');
    try { await app.close(); } finally { store.close(); }
  };
  process.once('SIGTERM', () => { void shutdown('SIGTERM').then(() => process.exit(0), () => process.exit(1)); });
  process.once('SIGINT', () => { void shutdown('SIGINT').then(() => process.exit(0), () => process.exit(1)); });
  await app.listen({ host: '0.0.0.0', port: 3000 });
}

main().catch(error => {
  const message = error instanceof Error ? error.message : 'Unknown startup failure';
  process.stderr.write(`Startup failed: ${message}\n`);
  const diagnostics = (error as { diagnostics?: readonly { path: string; rule: string; message: string }[] } | null)?.diagnostics;
  for (const diagnostic of diagnostics ?? []) process.stderr.write(`${diagnostic.path} (${diagnostic.rule}): ${diagnostic.message}\n`);
  process.exitCode = 1;
});
