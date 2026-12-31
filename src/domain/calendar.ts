import type { Frequency } from "./plan.js";

const DAY_MS = 86_400_000;
const isoPattern = /^(\d{4})-(\d{2})-(\d{2})$/;
function utcDate(year: number, monthIndex: number, day: number): Date {
  const date = new Date(0);
  date.setUTCHours(0, 0, 0, 0);
  date.setUTCFullYear(year, monthIndex, day);
  return date;
}

export function isValidIsoDate(value: string, year?: number): boolean {
  const match = isoPattern.exec(value);
  if (!match) return false;
  const y = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (year !== undefined && y !== year) return false;
  const d = utcDate(y, month - 1, day);
  return d.getUTCFullYear() === y && d.getUTCMonth() === month - 1 && d.getUTCDate() === day;
}

export function isoDate(year: number, month: number, day: number): string {
  return `${String(year).padStart(4, "0")}-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
}

export function dateOrdinal(date: string): number {
  if (!isValidIsoDate(date)) throw new RangeError(`Invalid ISO date: ${date}`);
  const [year, month, day] = date.split("-").map(Number) as [number, number, number];
  return Math.floor(utcDate(year!, month! - 1, day!).getTime() / DAY_MS);
}

export function addDays(date: string, offset: number): string {
  if (!Number.isInteger(offset) || !isValidIsoDate(date)) throw new RangeError("Invalid date or day offset");
  const shifted = new Date((dateOrdinal(date) + offset) * DAY_MS);
  return isoDate(shifted.getUTCFullYear(), shifted.getUTCMonth() + 1, shifted.getUTCDate());
}

export function daysBetween(from: string, to: string): number {
  return dateOrdinal(to) - dateOrdinal(from);
}

export function monthBounds(year: number, month: number): readonly [string, string] {
  if (!Number.isInteger(month) || month < 1 || month > 12) throw new RangeError("Month must be 1 through 12");
  return [isoDate(year, month, 1), isoDate(year, month, utcDate(year, month, 0).getUTCDate())];
}

export function datesInYear(year: number): string[] {
  const count = utcDate(year, 1, 29).getUTCDate() === 29 ? 366 : 365;
  return Array.from({ length: count }, (_, offset) => addDays(isoDate(year, 1, 1), offset));
}

export function isDueOn(frequency: Frequency, date: string, year: number): boolean {
  if (!isValidIsoDate(date, year)) return false;
  if (frequency.type === "daily") return true;
  if (frequency.type === "everyNDays") return daysBetween(isoDate(year, 1, 1), date) % frequency.intervalDays === 0;
  return false;
}

export function nextDueDate(frequency: Frequency, date: string, year: number, includeDate = false): string | null {
  if (frequency.type !== "daily" && frequency.type !== "everyNDays") return null;
  if (!isValidIsoDate(date, year) || (!includeDate && date === isoDate(year, 12, 31))) return null;
  const start = includeDate ? date : addDays(date, 1);
  const end = isoDate(year, 12, 31);
  if (start > end) return null;
  if (frequency.type === "daily") return start;
  const offset = daysBetween(isoDate(year, 1, 1), start);
  const delta = (frequency.intervalDays - (offset % frequency.intervalDays)) % frequency.intervalDays;
  if (delta > daysBetween(start, end)) return null;
  return addDays(start, delta);
}

export function quotaTarget(frequency: Frequency): number | null {
  switch (frequency.type) {
    case "oncePerYear":
    case "oncePerMonth": return 1;
    case "twicePerMonth": return 2;
    default: return null;
  }
}

export function monthOf(date: string): number { return Number(date.slice(5, 7)); }

export function formatDate(date: string, options: Intl.DateTimeFormatOptions = { weekday: "long", month: "long", day: "numeric", year: "numeric" }): string {
  const [year, month, day] = date.split("-").map(Number) as [number, number, number];
  return new Intl.DateTimeFormat("en", { ...options, timeZone: "UTC" }).format(utcDate(year!, month! - 1, day!));
}

export const MONTHS = Object.freeze(["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]);
