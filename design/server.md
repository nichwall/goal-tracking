# Server design

This document specifies the server-side application structure for the v1 goal tracker. [DESIGN.md](../DESIGN.md) is authoritative for product behavior, input constraints, runtime configuration, and the listed routes. This file adds implementation boundaries and data-flow detail without changing those requirements.

## Runtime and module boundaries

Use Node.js LTS and TypeScript. Fastify owns HTTP routing, request validation, security hooks, static CSS delivery, and error handling. Nunjucks renders HTML templates on the server. SQLite stores completion rows only; the mounted JSON plan remains the source of task definitions. Keep the process single-instance per deployment and use SQLite's write locking to serialize quota-affecting changes.

Suggested source layout:

```text
src/
  app.ts                 Fastify construction, plugin registration, error handler
  main.ts                configuration, startup loading, listen and shutdown
  config.ts              environment and timezone validation
  domain/
    plan.ts              parser-facing plan types and startup validation boundary
    calendar.ts          date-only operations, due schedules and periods
    task-state.ts        daily and quota state derivation
    view-models.ts       read models for each page
  adapters/
    goal-file.ts         read mounted file and call parser/validator
    completion-store.ts  SQLite schema, queries and transaction operations
  routes/
    pages.ts             GET page routes
    completions.ts       POST completion routes
    health.ts            readiness route
  security/
    csrf.ts              same-origin checks and form token handling
  templates/             Nunjucks templates and shared macros
  public/                CSS and other static assets
```

Keep domain logic independent of Fastify and SQLite. Route handlers should translate validated HTTP inputs into domain/store calls, assemble a view model, then render or redirect. Templates receive display-ready values and should not calculate schedules or quota eligibility. `completion-store` handles persistence and atomic quota enforcement; calendar logic is shared by both POST validation and page rendering.

### Parser and container interfaces

The goal-file adapter passes the fixed plan path `/run/config/goals.json` and environment value `TRACKING_YEAR` to the parser's `loadGoalPlan(config)` operation, which owns reading exactly that file at startup. The application consumes its immutable `GoalPlan`, `Section`, `Task`, and discriminated `Frequency` types, including the `sectionsByPosition`, `sectionsById`, and `tasksById` indexes described in [goal-file-parser.md](goal-file-parser.md). The parser owns structural validation and field-level diagnostics required by DESIGN.md. The following abbreviated shape documents the domain information the server needs; the parser's fuller indexed type is the integration contract.

```ts
interface GoalPlan {
  schemaVersion: 1;
  planId: string;
  trackingYear: number;
  mainGoal: string;
  sections: readonly GoalSection[];
}

interface GoalSection {
  id: string;
  position: 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;
  category: string;
  goal: string;
  tasks: readonly GoalTask[];
}

interface GoalTask {
  id: string;
  label: string;
  cell: 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;
  frequency: Frequency;
}

type Frequency =
  | { type: 'daily' }
  | { type: 'everyNDays'; intervalDays: number }
  | { type: 'oncePerYear' }
  | { type: 'oncePerMonth' }
  | { type: 'twicePerMonth' };
```

File read, JSON syntax, schema, and tracking-year mismatch errors are startup failures. Do not include raw file contents in errors or logs.

The container/config boundary supplies a validated configuration object containing `trackingYear` and timezone. The server opens SQLite at `/var/lib/goal-tracker/goals.sqlite` and reporting readiness only after plan validation and schema/database initialization complete. It must not reinterpret dates as timestamps when communicating with the parser or store.

## Startup and shutdown

1. Parse required environment values and validate `TRACKING_YEAR`, `TZ`, and paths before opening the listener. Use the process timezone setting only for determining the current local date; do not store it in SQLite.
2. Read and validate the complete plan file once, including matching its year to `TRACKING_YEAR`. Construct immutable lookup indexes.
3. Open the SQLite database at `/var/lib/goal-tracker/goals.sqlite`, enable foreign-key enforcement, set an appropriate busy timeout, and initialize the small schema. Keep only completion rows; do not snapshot labels/frequencies into the database.
4. Construct the Fastify app, register Nunjucks/static handling and routes, then listen. `/healthz` returns ready only when the validated plan and usable store are present.
5. On SIGTERM/SIGINT, stop accepting requests, allow in-flight requests to finish, and close SQLite. A mounted plan change is observed only after process restart.

A missing, unreadable, malformed, or invalid plan prevents listening/readiness. Emit a concise diagnostic identifying the file/field/constraint while excluding contents, credentials, and unrelated config. Database failures likewise prevent readiness.

## Date and schedule model

All route dates and stored dates are strict ISO calendar dates (`YYYY-MM-DD`) with no time or offset. Validate the exact string, parse its year/month/day components, and round-trip the formatted value to reject impossible dates such as February 30. Reject values outside the configured year. Do not use JavaScript `Date` parsing on bare ISO dates as a source of local-day semantics.

Implement calendar operations on date components or integer day ordinals. For every-N-days scheduling, compare the selected date's ordinal with January 1's ordinal and require a nonnegative difference divisible by `intervalDays`; this naturally handles leap years. Daily tasks are due on every date. Monthly quota periods are `(year, month)` and the annual quota period is `trackingYear`.

Resolve `today` by formatting the current instant in the configured IANA timezone. This value alone controls whether due occurrences are past/missed, whether the root chooses daily versus year, and whether a deployment is read-only (`trackingYear < local current year`). The server must avoid midnight ambiguity by comparing date-only strings/ordinals after deriving that local date. The daily route remains browsable for any configured date even when the deployment is read-only.

For scheduled daily/every-N-days tasks, derive status in this order: completion row means complete; otherwise due and earlier than local today means missed; otherwise due means incomplete; otherwise not applicable, with the next due date and days-until-due if one exists within the year. For quotas, count rows in the current period. Below target, show progress and availability for the selected date; at target, show only recorded completion dates as completed. An unmet monthly quota becomes missed only after its month ends, and annual quota only after the configured year ends. A backdated completion can change that derived result immediately. Keep these rules in domain services so route and view behavior cannot diverge.

## SQLite and transaction semantics

The v1 table needs only `task_id TEXT NOT NULL`, `completed_on TEXT NOT NULL`, and a primary key on `(task_id, completed_on)`. Store date strings exactly as validated. Task IDs intentionally need no foreign key to the current plan: removed-task rows must survive. Index `completed_on` and task/date access as useful for annual/monthly summaries. No user table or task snapshot is needed.

Read operations fetch completion rows for the configured year and derive task states against the current plan. They should query only rows relevant to visible tasks where practical, while preserving orphaned rows in storage.

A POST operation runs in a SQLite write transaction (prefer `BEGIN IMMEDIATE` so concurrent requests cannot both consume the same remaining quota). Within that transaction:

1. Recheck deployment writability and validate the action, task, section membership, route date, and task schedule against the immutable plan/current local year.
2. For `clear`, delete the `(task_id, completed_on)` row; a missing row is an idempotent clear.
3. For `complete`, first treat an existing row as idempotent success. For daily/every-N-days tasks, require the date to be due. For quota tasks, count the task's rows in the appropriate year/month; reject if the target is already met, then insert. The unique key enforces one mark per task/date and distinct dates for quota slots.
4. Commit before issuing the redirect. Roll back on validation, quota, or persistence errors.

All date validation and period counting must use calendar-date strings, not timestamps. Map uniqueness/busy errors to safe user-facing outcomes; never expose SQL or database paths. Under the single-process deployment model, the transaction provides atomic quota consumption even if the user submits twice quickly. If multiple processes share one SQLite volume, SQLite still serializes writes, but operations must retain `BEGIN IMMEDIATE` and handle busy timeout exhaustion cleanly.

## Route handling and view models

Register the exact routes in DESIGN.md. Use Fastify schemas (or equivalent explicit validators) for path parameters and form bodies; reject malformed values before database work. `sectionId` and `taskId` are looked up in the loaded plan, and nested task routes verify that the task belongs to the requested section.

`GET /` redirects to `/days/YYYY-MM-DD` when the timezone-local date is in the deployment year, otherwise `/year`. `GET /year` renders the full summary. Category and task detail routes return 404 for unknown plan IDs. `GET /days/:date` and category-day routes validate strict dates and render the selected date. Every-N-days next-occurrence search is bounded by December 31.

Each page handler builds a typed view model rather than passing database records directly to Nunjucks:

- Daily full grid: main goal, eight section cells, task cell coordinates, labels, frequency text, current status, completion form action, and CSRF token.
- Daily category overview: eight category tiles with `done/due` counts for daily/every-N-days tasks only, plus a separate list of quota progress/availability per category.
- Daily category detail: one outer 3×3 with category goal in the center and task states/forms for the selected date.
- Year summary: full-grid annual aggregates (due/completed/percentage/month strip for scheduled tasks; monthly target attainment for monthly quotas; `0/1` or `1/1` and date for annual quotas).
- Year category: the corresponding outer 3×3 annual task summary.
- Task year detail: task frequency, annual aggregate and appropriate month/date breakdown, with an explicit return link to `/year` and relevant date links.

Task detail is opened only by its year-summary preview link; daily forms only mutate state. Completion POSTs redirect (303) to the source date route, preserving category where the category route was used. Use route names/builders rather than accepting arbitrary redirect targets, preventing open redirects. On quota rejection, render a clear conflict response or redirect with a one-time message; either choice must retain the selected date/category and not change state. The precise feedback transport is an implementation choice.

Nunjucks templates use autoescaping for all goal text and task labels. Empty task cells remain empty in the wide grid and do not receive forms or links. Status includes readable text, not color alone. Responsive presentation is CSS-driven; no JavaScript is required for navigation or core forms.

## CSRF and request security

Every mutating form includes a server-generated CSRF token and submits only to same-origin POST routes. Enforce same-origin at the server using an Origin check when present plus `Sec-Fetch-Site` rejection for cross-site requests; accept clients lacking fetch metadata only when the token validates. A sessionless deployment can use a signed double-submit token: issue a random nonce in a `SameSite=Strict`, `Secure` (when HTTPS), `HttpOnly` cookie and include an HMAC-protected token derived from that nonce in each form. Use a per-process random HMAC key, constant-time comparison, and a bounded token lifetime; key rotation at restart simply invalidates old forms. No arbitrary return URL is accepted. If deployment constraints require a different CSRF mechanism, it must still meet same-origin/forgery protection without adding in-app user accounts.

Also set secure response headers appropriate for server-rendered HTML (including a restrictive content security policy compatible with local CSS), avoid embedding untrusted text as markup, and do not trust forwarded host/protocol headers unless proxy trust is explicitly configured by the container deployment.

## Errors and status codes

Use centralized error handling with a stable HTML error template for browser routes and non-sensitive status output for `/healthz`. Validation errors from path/body values are 400; syntactically valid but unknown plan IDs are 404; quota already full or an invalid completion state is 409; writes to an earlier-year deployment are 403 (or a read-only 409 if consistently presented as state conflict). Select one mapping and use it consistently. CSRF failures are 403. Unexpected errors are 500 with a request ID for operator logs and a generic user message.

Malformed/out-of-year dates receive a helpful client error, not a 500. POST errors must not partially update state. Error pages and logs must not reveal stack traces to clients, goal-file contents, database paths, secrets, or raw SQL. Startup logs may identify the invalid field/path location. `/healthz` exposes only ready/unready status; it returns no goal content or completion history.

## Ambiguities to resolve during implementation

- DESIGN.md requires same-origin/CSRF protection but does not prescribe token transport. The signed double-submit approach above is a concrete sessionless proposal; verify the final cookie/security behavior with the intended reverse-proxy HTTPS setup.
- DESIGN.md says invalid route values/dates return a client error and unknown task/non-due attempts are rejected, but does not specify exact status codes or whether POST failures render an error page versus redirect with a message. Use the mapping above consistently.
- `TZ` validity and container startup/readiness behavior are further operational details delegated to the container design. The app contract assumes the configured timezone is validated before date-dependent routes run.
- A timezone can be changed by an operator while retaining a database volume. Completion dates remain stable calendar dates, while the derived local `today` changes; this follows the stated environment-owned timezone model.
