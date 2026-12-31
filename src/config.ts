export interface AppConfig { trackingYear: number; timezone: string; }

export function readConfig(env: NodeJS.ProcessEnv = process.env): AppConfig {
  const rawYear = env.TRACKING_YEAR;
  if (!rawYear || !/^\d{4}$/.test(rawYear)) throw new Error('TRACKING_YEAR must be a four digit calendar year.');
  const trackingYear = Number(rawYear);
  if (trackingYear < 1 || trackingYear > 9999) throw new Error('TRACKING_YEAR is outside the supported range.');
  const timezone = env.TZ === undefined ? 'UTC' : env.TZ;
  if (timezone.length === 0) throw new Error('TZ must not be empty.');
  if (!isValidTimezone(timezone)) throw new Error('TZ must name a valid IANA timezone.');
  return { trackingYear, timezone };
}

export function isValidTimezone(value: string): boolean {
  try { new Intl.DateTimeFormat('en', { timeZone: value }); return true; } catch { return false; }
}
