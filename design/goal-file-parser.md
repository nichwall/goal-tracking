# Goal File Parser Design

This document specifies the boundary between the runtime JSON plan and the rest of the application. It follows the v1 contract in [DESIGN.md](../DESIGN.md), especially its single-file startup loading model and its rule that the goal file is authoritative for the grid.

## Responsibilities

The parser module owns configuration checks needed to locate the plan, reading the one configured file, decoding JSON, validating the complete v1 schema and cross-field rules, and producing a normalized immutable plan for application use. It does not own completion history, scheduling decisions, HTML escaping, HTTP error handling, or database access.

The server invokes the loader once before accepting traffic. A failure aborts startup/readiness. A mounted file replacement is picked up only after restart; there is no watcher, reload route, merge, fallback plan, or directory scan.

## Typed interface

The following TypeScript shape is the intended public API. `Readonly` is recursive in the actual type declarations (for example with a small `DeepReadonly<T>` helper); callers must not be able to mutate any nested plan value.

```ts
type Frequency =
  | Readonly<{ type: "daily" }>
  | Readonly<{ type: "timesPerMonth"; count: number }>
  | Readonly<{ type: "oncePerYear" }>
  | Readonly<{ type: "oncePerMonth" }>
  | Readonly<{ type: "twicePerMonth" }>;

type Task = Readonly<{
  id: string;
  label: string;
  cell: CellPosition;
  frequency: Frequency;
}>;

type Section = Readonly<{
  id: string;
  position: SectionPosition;
  category: string;
  tasks: readonly Task[];
}>;

type GoalPlan = Readonly<{
  schemaVersion: 1;
  planId: string;
  trackingYear: number;
  mainGoal: string;
  sections: readonly Section[]; // sorted by position, 1 through 8
  sectionsByPosition: Readonly<Record<SectionPosition, Section>>;
  sectionsById: ReadonlyMap<string, Section>;
  tasksById: ReadonlyMap<string, Readonly<{ section: Section; task: Task }>>;
}>;

type GoalFileConfig = Readonly<{
  goalDataFile: '/run/config/goals.json'; // fixed container path
  trackingYear: string | undefined; // value of TRACKING_YEAR
}>;

type GoalFileErrorCode =
  | "CONFIG_MISSING" | "CONFIG_INVALID" | "FILE_UNREADABLE"
  | "JSON_INVALID" | "SCHEMA_INVALID";

class GoalFileError extends Error {
  readonly code: GoalFileErrorCode;
  readonly diagnostics: readonly GoalFileDiagnostic[];
}

function loadGoalPlan(config: GoalFileConfig): GoalPlan;
```

`SectionPosition` is the integer union `1 | 2 | 3 | 4 | 5 | 6 | 7 | 8`; `CellPosition` is `0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8`. The loader's input is explicit so startup can provide the fixed path and year without coupling schema logic to global state. File IO remains inside this loader to keep startup validation as one supported operation. The parsed document itself is not exported as `unknown` to application consumers.

The `Map` indexes are exposed as read-only by API contract and must not be mutated by application code. Since TypeScript's `ReadonlyMap` alone does not freeze a runtime `Map`, the implementation should either keep mutable maps private behind lookup methods or wrap/copy them so consumers cannot mutate the plan. `sections` and task arrays preserve deterministic order: section position ascending; tasks in source order. Index construction must point to the same frozen section/task objects found in those arrays.

## Loading and validation sequence

1. Read the plan from the fixed path `/run/config/goals.json`. The path is fixed and requires no environment validation.
2. Require `TRACKING_YEAR` to be present and parse it strictly as an integer; do not use permissive `parseInt` behavior (`2027x` is invalid). The exact textual format and supported calendar range need to be defined. Compare the resulting integer with the file's `trackingYear`.
3. Read `/run/config/goals.json` as UTF-8 from the filesystem. A directory, missing path, permission error, or invalid text encoding/read failure is a `FILE_UNREADABLE` startup error. Keep the underlying OS error available only to trusted startup logs, not the web response.
4. Decode with `JSON.parse`. A syntax error is `JSON_INVALID`; include the parser's line/column when available. JSON root must be an object, not null or an array.
5. Validate the complete object against schema version 1, then validate cross-field constraints (section count/positions, ID uniqueness, cells, and year match). Never return a partly valid plan.
6. Normalize and construct indexes, then freeze the arrays and records before publishing the `GoalPlan` to route and scheduling services.

The loader reports multiple independent schema issues in one attempt when practical, capped at a modest fixed maximum (for example 50) to avoid unbounded diagnostics from hostile input. It must never dump the full source document or goal text. Diagnostic values are field paths and rule names; offending free-text values are omitted. Configuration failures should name the setting, not echo its value. Do not include the configured file path in an HTTP response.

## Schema rules and diagnostics

All fields defined in DESIGN.md are required. The design does not specify how v1 handles unknown properties; rejecting them is a recommendation to catch misspellings early, not an existing product requirement. If adopted, reject them at each object level (including frequency variants) and reserve extensions for a future schema version. JSON's standard parser does not report duplicate object keys and resolves them to the last value. This is an acknowledged limitation of `JSON.parse`; if duplicate-key rejection is required, replace decoding with a duplicate-aware JSON parser before accepting the format. No current design requirement mandates that extra dependency.

Validation rules:

| Location | Validation |
| --- | --- |
| root | Plain object; required `schemaVersion`, `planId`, `trackingYear`, `mainGoal`, `sections`. (Recommended policy: reject unknown keys.) |
| `schemaVersion` | JSON integer exactly `1`; all other values/versions rejected. |
| `planId` | Required string and stable identifier. (Whitespace-only handling and identifier grammar are not specified.) |
| `trackingYear` | JSON integer exactly equal to configured `TRACKING_YEAR`. A safe supported range still needs to be defined. |
| `mainGoal` | Required string and non-empty text. (Whitespace-only handling/preservation is not specified.) |
| `sections` | Array of exactly eight plain objects; no nulls or sparse-like invalid entries. |
| section | Required fields `id`, `position`, `category`, `tasks`; string ID and non-empty category; integer position 1–8; unique section ID and position. (Recommended policy: reject unknown keys.) |
| `tasks` | Array with one through nine plain objects, including exactly one task at cell `0`. |
| task | Required fields `id`, `label`, `cell`, `frequency`; globally unique string ID; non-empty string label; integer cell 0–8; unique cell within its section. (Recommended policy: reject unknown keys.) |
| `frequency` | Plain object with a known `type`. `timesPerMonth.count` is a positive integer. (Recommended policy: reject unknown properties and require the variant's exact property set.) |

“Non-empty” must follow the product contract's meaning; DESIGN.md does not define whitespace treatment. One proposed interpretation is at least one non-whitespace character while preserving the original text for rendering. IDs are stable globally unique strings and are not silently lowercased or normalized. A bounded identifier format (for example ASCII letters, digits, hyphen, and underscore, with leading alphanumeric and maximum length 100) would prevent pathological IDs and route ambiguity, but DESIGN.md does not require it. Confirm this parser-level policy before implementation. If arbitrary strings are retained, route handlers must encode IDs consistently.

For each violation, emit a diagnostic with `path` (JSON Pointer style, such as `/sections/2/tasks/0/frequency/count`), a stable `rule` identifier, and a concise safe `message`. Paths use zero-based array indices because they identify the actual source location. Example:

```text
/sections/2/tasks/0/frequency/count: must be a positive integer (frequency.count.positiveInteger)
```

Diagnostics should distinguish missing, wrong type, range/enum, unknown key, duplicate ID/position/cell, count, and cross-setting mismatch. For duplicates, report both the later location and the first location where useful, without including either value. Avoid stopping at the first field error, but if a parent has the wrong type, do not generate cascading child errors for that parent. `GoalFileError` is for startup/operator diagnostics; route handlers should never serialize it directly.

## Indexed immutable output and position mapping

The final plan has eight sections in ascending `position`, while `sectionsByPosition` guarantees direct access by position and `sectionsById`/`tasksById` avoid repeated scans for route parameters and history joins. Task indexes are global by stable task ID and store the owning section for membership validation. The source order of tasks is retained because each task's `cell`, not array index, determines placement.

Grid mapping is literal and shared across views:

- Center region: section `position` 1–8 appears in the corresponding surrounding cell; the main goal is position 0.
- Outer region for a section: every cell is a task cell; the required main task occupies cell 0 and optional tasks occupy their declared cells 1–8. The category label is not repeated in the outer region; omitted optional task cells remain empty.
- Never infer a task cell from task order or compact empty positions.

Use one small pure helper in the view-model layer to map a section/task into the 3×3 region, rather than duplicating positional arithmetic in templates. The parser can expose the indexed data but should not produce HTML-specific cell markup.

## Scheduling and server integration

The startup composition root calls `loadGoalPlan` once using `/run/config/goals.json` and `process.env.TRACKING_YEAR`. It passes the resulting immutable plan to scheduling, view-model, and route services through dependency injection. `TRACKING_YEAR` validation and the file's year agreement happen before Fastify listens and before readiness can report healthy.

The scheduling layer receives `Frequency` as a discriminated union and uses the configured year for date calculations. For `timesPerMonth`, `count` is the monthly goal target, not a cap; parser validates the positive count while period progress and availability remain in domain logic. Period quota targets and completion availability also remain scheduling/domain logic, not parser transformations.

POST handlers resolve a task by `tasksById`, validate that it belongs to the route's section when the category route is used, and ask scheduling/domain logic whether the selected date permits the requested operation. The parser's indexes ensure an unknown task cannot be mistaken for a removed task still present only in SQLite. Read-only views join current plan tasks to completion rows by stable task ID; orphan completion rows remain in storage and are not exposed as grid tasks.

The web layer maps safe input errors to startup logs only, and startup failure to a generic readiness failure. `/healthz` must not include plan content, validation input, the mounted path, or history. Renderers escape every goal-file string regardless of schema validation.

## Ambiguities to resolve during implementation

1. **Identifier grammar and length:** DESIGN.md says stable unique strings but does not define allowed characters or size. A conservative ASCII route-safe format and a 100-character limit are proposals, not requirements. Confirm or explicitly document a different policy before locking fixtures.
2. **Whitespace preservation:** DESIGN.md does not state whether surrounding whitespace should be trimmed or whether whitespace-only strings are invalid. Checking for non-whitespace content and preserving the exact source string is a proposal; choose and document the rule.
3. **Duplicate JSON keys:** Native JSON decoding cannot detect them. Current recommendation is to accept standard `JSON.parse` semantics; strict duplicate rejection would require a different decoder.
4. **Supported year range:** The plan requires an integer calendar year and the app uses ISO dates, but DESIGN.md does not set a numeric range. Define a range compatible with JavaScript date handling and deployment expectations; do not accept values that cannot be represented safely by all date helpers.
5. **Unknown keys:** DESIGN.md says unknown versions and frequency types fail but is silent on extra fields. Rejecting unknown keys and frequency properties is recommended for typo detection, but remains a policy choice.

