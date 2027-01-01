import { lstat, readFile } from "node:fs/promises";
import { GoalFileConfig, GoalFileError, GoalFileDiagnostic, GoalPlan, Section, SectionPosition, Task, Frequency } from "../domain/plan";

const GOAL_FILE = "/run/config/goals.json" as const;
const MAX_DIAGNOSTICS = 50;
const positions = [1, 2, 3, 4, 5, 6, 7, 8] as const;
const cellPositions = [0, 1, 2, 3, 4, 5, 6, 7, 8] as const;

function isObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

function safeMap<K, V>(source: Map<K, V>): ReadonlyMap<K, V> {
  let facade: ReadonlyMap<K, V>;
  facade = Object.freeze({
    get size() { return source.size; },
    get: (key: K) => source.get(key),
    has: (key: K) => source.has(key),
    keys: () => source.keys(),
    values: () => source.values(),
    entries: () => source.entries(),
    [Symbol.iterator]: () => source[Symbol.iterator](),
    forEach: (callback: (value: V, key: K, map: ReadonlyMap<K, V>) => void, thisArg?: unknown) => {
      source.forEach((value, key) => callback.call(thisArg, value, key, facade));
    },
  });
  return facade;
}

export function parseGoalPlan(input: unknown, trackingYear: number): GoalPlan {
  const diagnostics: GoalFileDiagnostic[] = [];
  const add = (path: string, rule: string, message: string): void => {
    if (diagnostics.length < MAX_DIAGNOSTICS) diagnostics.push(Object.freeze({ path, rule, message }));
  };
  if (!Number.isInteger(trackingYear) || trackingYear < 1 || trackingYear > 9999) {
    throw new GoalFileError("CONFIG_INVALID", "TRACKING_YEAR must be a decimal year from 0001 through 9999.");
  }
  if (!isObject(input)) {
    throw new GoalFileError("SCHEMA_INVALID", "Goal file validation failed.", [Object.freeze({ path: "", rule: "root.object", message: "must be a JSON object" })]);
  }

  const requiredString = (obj: Record<string, unknown>, key: string, path: string): string | undefined => {
    const value = obj[key];
    if (value === undefined) { add(`${path}/${key}`, "field.required", "is required"); return undefined; }
    if (typeof value !== "string") { add(`${path}/${key}`, "field.string", "must be a string"); return undefined; }
    if (value.trim().length === 0) { add(`${path}/${key}`, "field.nonEmpty", "must contain non-whitespace text"); return undefined; }
    return value;
  };
  const requiredInteger = (obj: Record<string, unknown>, key: string, path: string): number | undefined => {
    const value = obj[key];
    if (value === undefined) { add(`${path}/${key}`, "field.required", "is required"); return undefined; }
    if (typeof value !== "number" || !Number.isSafeInteger(value)) { add(`${path}/${key}`, "field.integer", "must be an integer"); return undefined; }
    return value;
  };
  const schemaVersion = requiredInteger(input, "schemaVersion", "");
  if (schemaVersion !== undefined && schemaVersion !== 1) add("/schemaVersion", "schemaVersion.supported", "must be 1");
  const planId = requiredString(input, "planId", "");
  const fileYear = requiredInteger(input, "trackingYear", "");
  if (fileYear !== undefined && (fileYear < 1 || fileYear > 9999)) add("/trackingYear", "trackingYear.range", "must be from 0001 through 9999");
  if (fileYear !== undefined && fileYear !== trackingYear) add("/trackingYear", "trackingYear.matchesConfig", "must match TRACKING_YEAR");
  const mainGoal = requiredString(input, "mainGoal", "");
  const rawSections = input.sections;
  if (rawSections === undefined) add("/sections", "field.required", "is required");
  else if (!Array.isArray(rawSections)) add("/sections", "sections.array", "must be an array");
  else if (rawSections.length !== 8) add("/sections", "sections.count", "must contain exactly eight sections");

  const sectionRows: Array<{ raw: Record<string, unknown>; path: string; id?: string; position?: SectionPosition; category?: string; tasks: Task[] }> = [];
  const sectionIds = new Map<string, string>();
  const sectionPositions = new Map<number, string>();
  const taskIds = new Map<string, string>();

  if (Array.isArray(rawSections)) {
    rawSections.forEach((raw, index) => {
      const path = `/sections/${index}`;
      if (!isObject(raw)) { add(path, "section.object", "must be an object"); return; }
      const id = requiredString(raw, "id", path);
      const rawPosition = requiredInteger(raw, "position", path);
      let position: SectionPosition | undefined;
      if (rawPosition !== undefined) {
        if (!positions.includes(rawPosition as SectionPosition)) add(`${path}/position`, "section.position.range", "must be an integer from 1 through 8");
        else {
          position = rawPosition as SectionPosition;
          const first = sectionPositions.get(position);
          if (first) add(`${path}/position`, "section.position.duplicate", `duplicates ${first}`);
          else sectionPositions.set(position, path);
        }
      }
      if (id !== undefined) {
        const first = sectionIds.get(id);
        if (first) add(`${path}/id`, "section.id.duplicate", `duplicates ${first}`);
        else sectionIds.set(id, path);
      }
      const category = requiredString(raw, "category", path);
      const rawTasks = raw.tasks;
      const tasks: Task[] = [];
      if (rawTasks === undefined) add(`${path}/tasks`, "field.required", "is required");
      else if (!Array.isArray(rawTasks)) add(`${path}/tasks`, "tasks.array", "must be an array");
      else {
        if (rawTasks.length < 1 || rawTasks.length > 9) add(`${path}/tasks`, "tasks.count", "must contain one through nine tasks");
        const cells = new Map<number, string>();
        rawTasks.forEach((rawTask, taskIndex) => {
          const taskPath = `${path}/tasks/${taskIndex}`;
          if (!isObject(rawTask)) { add(taskPath, "task.object", "must be an object"); return; }
          const taskId = requiredString(rawTask, "id", taskPath);
          const label = requiredString(rawTask, "label", taskPath);
          const cellNumber = requiredInteger(rawTask, "cell", taskPath);
          let cell: Task["cell"] | undefined;
          if (cellNumber !== undefined) {
            if (!cellPositions.includes(cellNumber as Task["cell"])) add(`${taskPath}/cell`, "task.cell.range", "must be an integer from 0 through 8");
            else {
              cell = cellNumber as Task["cell"];
              const first = cells.get(cell);
              if (first) add(`${taskPath}/cell`, "task.cell.duplicate", `duplicates ${first}`);
              else cells.set(cell, taskPath);
            }
          }
          if (taskId !== undefined) {
            const first = taskIds.get(taskId);
            if (first) add(`${taskPath}/id`, "task.id.duplicate", `duplicates ${first}`);
            else taskIds.set(taskId, taskPath);
          }
          const rawFrequency = rawTask.frequency;
          let frequency: Frequency | undefined;
          if (rawFrequency === undefined) add(`${taskPath}/frequency`, "field.required", "is required");
          else if (!isObject(rawFrequency)) add(`${taskPath}/frequency`, "frequency.object", "must be an object");
          else {
            switch (rawFrequency.type) {
              case "daily": frequency = Object.freeze({ type: "daily" }); break;
              case "oncePerYear": frequency = Object.freeze({ type: "oncePerYear" }); break;
              case "oncePerMonth": frequency = Object.freeze({ type: "oncePerMonth" }); break;
              case "twicePerMonth": frequency = Object.freeze({ type: "twicePerMonth" }); break;
              case "timesPerMonth": {
                const count = rawFrequency.count;
                if (typeof count !== "number" || !Number.isSafeInteger(count) || count <= 0) add(`${taskPath}/frequency/count`, "frequency.count.positiveInteger", "must be a positive integer");
                else frequency = Object.freeze({ type: "timesPerMonth", count });
                break;
              }
              default: add(`${taskPath}/frequency/type`, "frequency.type.known", "must be a supported frequency type");
            }
          }
          if (taskId !== undefined && label !== undefined && cell !== undefined && frequency !== undefined) {
            tasks.push(Object.freeze({ id: taskId, label, cell, frequency }));
          }
        });
        if (!cells.has(0)) add(`${path}/tasks`, "tasks.mainTask.required", "must include a task at cell 0");
      }
      sectionRows.push({ raw, path, id, position, category, tasks });
    });
  }
  if (sectionPositions.size < 8 && Array.isArray(rawSections) && rawSections.length === 8) {
    for (const position of positions) if (!sectionPositions.has(position)) add("/sections", "section.position.missing", `position ${position} is missing`);
  }
  if (diagnostics.length) throw new GoalFileError("SCHEMA_INVALID", "Goal file validation failed.", diagnostics);
  const sections: Section[] = sectionRows.map((row) => Object.freeze({
    id: row.id!, position: row.position!, category: row.category!, tasks: Object.freeze(row.tasks),
  })).sort((a, b) => a.position - b.position);
  const byPosition = {} as Record<SectionPosition, Section>;
  const byId = new Map<string, Section>();
  const tasksById = new Map<string, Readonly<{ section: Section; task: Task }>>();
  for (const section of sections) {
    byPosition[section.position] = section;
    byId.set(section.id, section);
    for (const task of section.tasks) tasksById.set(task.id, Object.freeze({ section, task }));
  }
  return Object.freeze({
    schemaVersion: 1, planId: planId!, trackingYear: fileYear!, mainGoal: mainGoal!,
    sections: Object.freeze(sections), sectionsByPosition: Object.freeze(byPosition),
    sectionsById: safeMap(byId), tasksById: safeMap(tasksById),
  });
}

function parseConfiguredYear(value: string | undefined): number {
  if (value === undefined || value.length === 0) throw new GoalFileError("CONFIG_MISSING", "TRACKING_YEAR is required.");
  if (!/^[0-9]{4}$/.test(value)) throw new GoalFileError("CONFIG_INVALID", "TRACKING_YEAR must be four decimal digits from 0001 through 9999.");
  const year = Number(value);
  if (year < 1 || year > 9999) throw new GoalFileError("CONFIG_INVALID", "TRACKING_YEAR must be four decimal digits from 0001 through 9999.");
  return year;
}

export async function loadGoalPlan(config: GoalFileConfig): Promise<GoalPlan> {
  if (config.goalDataFile !== GOAL_FILE) throw new GoalFileError("CONFIG_INVALID", "The goal file path is fixed at /run/config/goals.json.");
  const trackingYear = parseConfiguredYear(config.trackingYear);
  let content: Buffer;
  try {
    const stat = await lstat(GOAL_FILE);
    if (!stat.isFile()) throw new Error("not a regular file");
    content = await readFile(GOAL_FILE);
  } catch (error) {
    throw new GoalFileError("FILE_UNREADABLE", "The goal file is missing, unreadable, or not a regular file.", [], error);
  }
  let source: string;
  try {
    source = new TextDecoder("utf-8", { fatal: true }).decode(content);
  } catch (error) {
    throw new GoalFileError("FILE_UNREADABLE", "The goal file is not valid UTF-8.", [], error);
  }
  let parsed: unknown;
  try { parsed = JSON.parse(source); }
  catch (error) {
    const match = error instanceof Error ? error.message.match(/position (\d+)/i) : null;
    let where = "";
    if (match) {
      const before = source.slice(0, Number(match[1]));
      const lines = before.split("\n");
      where = ` at line ${lines.length}, column ${(lines[lines.length - 1] ?? "").length + 1}`;
    }
    throw new GoalFileError("JSON_INVALID", `Goal file contains invalid JSON${where}.`, [], error);
  }
  return parseGoalPlan(parsed, trackingYear);
}
