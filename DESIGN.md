# Goal Tracker Design

## 1. Purpose and scope

This document defines the first version of a single-user goal tracker. It is a server-rendered website in a Docker container. Each deployment is associated with one tracking year, one runtime-mounted JSON plan for that year, one timezone configured through the container environment, and one SQLite database containing that year's completion history.

The first version does not include a PWA, offline use, a separate frontend application, in-app authentication, or goal editing in the website. The goal file is the authoritative source for the grid and its tasks.

## 2. Product model

### 2.1 Harada-inspired grid

The grid has nine 3×3 regions arranged as a 9×9 matrix:

- The center region contains the main goal in its center and eight category labels in the surrounding cells.
- Each of the eight surrounding regions corresponds spatially to one category. Its center cell contains that category's goal; its eight surrounding cells contain optional trackable tasks.
- A category can have zero to eight tasks. Empty task cells are visible as empty cells and cannot be checked off.
- The main goal, category labels, and category goals provide structure. Only outer task cells have frequency rules and completion state.

The JSON file uses positions `1` through `8` for the surrounding cells, clockwise beginning at the top-left. Position `0` is reserved for a region's center. The same position identifies a category's location in the center region and its corresponding outer region.

### 2.2 Daily view and year overview

The deployment serves one configured calendar year only. Its year overview links to each date in that year, and previous/next-day controls and a date picker stay within that year. There is no in-app year selector or cross-deployment history view. A separate deployment and goal file can be associated with another year. A deployment whose tracking year is earlier than the current year in the `TZ` timezone is read-only; a deployment for the current or a future year can record changes.

The daily view opens on today's date when today is in the configured year. Otherwise, the root page opens the yearly summary. Day navigation is bounded by January 1 and December 31 of the configured year. The Daily Grid has a date selector and previous/next-day controls so the user can record or clear a completion for today or backdate it to another date in the deployment year.

The upper-right view switch has exactly two options: `Daily Grid` and `Year Summary`. Daily Grid opens the selected date; Year Summary opens the full yearly grid summary. Selecting a task's preview icon in Year Summary opens its task year detail. That detail has one return navigation target: Year Summary.

On wide screens, the daily view renders the full 9×9 grid. At a narrow-screen breakpoint of 48rem (768px) or less, it renders only the center 3×3: the main goal is at the center, and each of the eight category cells shows `tasks done / tasks due` for that date. The count includes only daily and every-N-days tasks due on the selected date. Period-quota tasks are excluded from this count and shown separately with their current period progress and availability or completion state. A category tile links to a view of its corresponding outer 3×3 section; that view keeps the selected date and has a link back to the main category grid. The layout is selected with responsive CSS; JavaScript may enhance navigation but is not required for the server-rendered route to work.

For a task with a scheduled occurrence:

- A due date with no completion is incomplete. If that date is earlier than today in the configured timezone, it is shown as missed. Missed is a derived display state, not a stored result.
- A recorded completion is complete. The user can add or clear completion for any date in the selected year, including a past date.
- A non-due date is not applicable and shows the next due date when one exists in that year, as well as a "days until due" label.

Each task/date completion is boolean: done or not done. There are no partial completion values or multiple marks for one task on the same date. A task that is not due on a selected date is not applicable; period quotas are calculated by counting the task's completed dates in the relevant period.

Period-quota tasks do not have fixed due dates. A `oncePerYear` task has a target of one completion in the configured year. A `oncePerMonth` task has a target of one completion in the selected calendar month; a `twicePerMonth` task has a target of two completions in that month. They are available on any date in their period until their target is met. Once the target is met, they appear only on their recorded completion dates. A twice-per-month task requires two distinct dates because each task/date has one complete/incomplete state.

If the end of a monthly period passes before its target is met, the task is shown as missed for that month. Backdated completion is allowed, so filling the remaining quota can resolve that missed status. An unfinished annual quota is shown as missed after the configured year ends. Period progress is shown separately from daily due-task counts, such as `1/2 this month`.

The yearly grid summary keeps the full 9×9 layout on wide screens and summarizes each task cell over the deployment year. Daily and every-N-days tasks show completed occurrences out of due occurrences, a completion percentage, and a twelve-month progress strip. Monthly quota tasks show completed occurrences against their monthly target and which months met target. `oncePerYear` tasks show `0/1` or `1/1` and their completion date when complete. On narrow screens, Year Summary shows the center 3×3 with annual totals for each category; selecting a category opens its corresponding outer 3×3 with annual task summaries. Only Year Summary task cells have a distinct preview icon; selecting it opens that task's year detail without changing completion state. Daily Grid task cells have completion controls only. The daily category counts exclude period-quota tasks; their current period progress and available/completed state are shown separately.

The task year detail focuses on one selected task. For daily or every-N-days tasks it shows the annual completion total and month-by-month daily status; for monthly quota tasks it shows each month's quota progress; for an annual event it shows whether it is open, missed, or complete and its completion date. On mobile, month details stack vertically. It is opened from the task preview icon and links back only to the full yearly grid.

### 2.3 Interaction

Use server-rendered HTML forms. Completing or clearing a task submits a POST request and redirects back to the selected date and, when applicable, the selected category. The upper-right switch has only the Daily Grid and Year Summary destinations on those views. Task year detail returns only to Year Summary. JavaScript is allowed for navigation enhancements, while the server-rendered views and links remain functional without it. Keep empty task positions visually empty in the wide grid. Show status as readable text as well as visual styling.

## 3. Goal source file

### 3.1 Runtime contract

The container receives exactly one complete JSON plan file at runtime. The host mounts the file read-only at the fixed container path `/run/config/goals.json`. Directory mounts and multiple-file catalogs are unsupported.

The server reads and validates the file during startup. A missing, unreadable, malformed, or invalid file prevents the server from becoming ready; the error identifies the invalid field or constraint without dumping unrelated secrets. Changes to the mounted file take effect after the container restarts. The app does not write to this file or reload it in place.

### 3.2 JSON shape

The top-level object has:

| Field | Type | Rules |
| --- | --- | --- |
| `schemaVersion` | integer | Required; `1` for this design. |
| `planId` | string | Required, stable identifier for this plan. |
| `trackingYear` | integer | Required; must match the container's `TRACKING_YEAR` setting. |
| `mainGoal` | string | Required, non-empty text for the center of the center region. |
| `sections` | array | Exactly eight category sections. |

Each section has `id` (stable unique string), `position` (unique integer `1`–`8`), `category` (non-empty label for the center region), `goal` (non-empty category goal for the corresponding outer region's center), and `tasks` (zero to eight task definitions).

Each task has:

| Field | Type | Rules |
| --- | --- | --- |
| `id` | string | Stable and globally unique across all sections. Never reuse an ID for a different task. |
| `label` | string | Required, non-empty display text. |
| `cell` | integer | Unique within its section; `1`–`8`, following the position order above. |
| `frequency` | object | One of the frequency variants below. |

Frequency variants are:

```json
{ "type": "daily" }
{ "type": "everyNDays", "intervalDays": 3 }
{ "type": "oncePerYear" }
{ "type": "oncePerMonth" }
{ "type": "twicePerMonth" }
```

`intervalDays` must be a positive integer. The deployment's `trackingYear` is evaluated independently: daily tasks are due every date in that year; every-N-days tasks are due on January 1 and every Nth day thereafter (January 1 + N days, +2N days, and so on). Period-quota tasks can be completed on any date in their year or month. Their targets are fixed by type: one in the year, one in each month, or two on distinct dates in each month.

The complete file must have exactly eight sections with unique positions, no duplicate IDs, no more than eight tasks in a section, and no duplicate task cells in a section. Unknown schema versions and unknown frequency types are startup errors. Text is plain text, escaped by the renderer; source data cannot supply markup or executable content.

Example fragment (a complete file still needs all eight sections):

```json
{
  "schemaVersion": 1,
  "planId": "annual-plan",
  "trackingYear": 2027,
  "mainGoal": "Improve my health and wellbeing",
  "sections": [
    {
      "id": "movement",
      "position": 1,
      "category": "Physical health",
      "goal": "Build a consistent movement practice",
      "tasks": [
        {
          "id": "walk-outdoors",
          "label": "Walk outdoors",
          "cell": 1,
          "frequency": { "type": "daily" }
        },
        {
          "id": "schedule-checkup",
          "label": "Schedule an annual checkup",
          "cell": 2,
          "frequency": { "type": "oncePerYear" }
        }
      ]
    }
  ]
}
```

Task IDs are the link between source definitions and completion history. Renaming a task or changing its frequency keeps its ID and retains its completion rows within this deployment's year. Removing a task from the mounted source file leaves its rows in SQLite but hides that task from the grid. Reintroducing the same ID restores its history. Reusing an ID for a different task is invalid by policy. V1 does not store historical snapshots of task labels or frequency definitions.

## 4. User data and persistence

There is exactly one logical user. No username, password, account table, in-app sign-in, settings page, or user-editable settings exist. The deployment must protect the site at the network or hosting layer, such as a private network or an authenticated reverse proxy. The process timezone comes only from the `TZ` environment variable; it is not stored in SQLite or editable in the website.

The server stores data for the deployment's `trackingYear` only:

1. Completion records keyed by `(task_id, completed_on)`, where `completed_on` is an ISO calendar date (`YYYY-MM-DD`) and not a timestamp. A row means complete; no row for a due occurrence means incomplete. Clearing a completion deletes the row.

Before inserting a period-quota completion, the application transaction checks the task's completion count in the relevant year or month against its target. The database primary key prevents duplicate completion for the same task and date. For `twicePerMonth`, two rows for the same task must have different dates. Clearing a completion frees that quota slot. Dates are interpreted as calendar dates; timestamps are not used to determine whether a task is due or missed.

Completion rows are retained if a task disappears from the mounted file. They do not appear in the grid until a matching task ID is present again. Each deployment has a separate SQLite database volume; an older year's deployment and its goal file are kept separately for read-only review. Database backups are the operator's responsibility; back up each persistent data volume.

## 5. Server and HTTP interface

### 5.1 Technology and rendering

Use Node.js LTS with TypeScript, Fastify for HTTP handling, Nunjucks for server-rendered templates, and SQLite for user data. Build TypeScript into the server image. There is no separate frontend build, SPA, client-side application, or PWA service worker. CSS is served by the same container.

### 5.2 Routes

| Method and path | Behavior |
| --- | --- |
| `GET /` | Redirect to today's daily view if today is in `TRACKING_YEAR`; otherwise redirect to `/year`. |
| `GET /year` | Render the full 9×9 yearly grid summary for the deployment's tracking year. |
| `GET /year/categories/:sectionId` | Render one category's 3×3 yearly summary for a valid section. |
| `GET /tasks/:taskId/year` | Render annual detail for one task, with a link back to the yearly grid and links to relevant daily dates. |
| `GET /days/:date` | Render the responsive daily view for a valid ISO date within `TRACKING_YEAR`: full grid on wide screens, center 3×3 category overview on narrow screens. |
| `GET /days/:date/categories/:sectionId` | Render the selected category's 3×3 section for a valid date, with a link back to that date's category overview. |
| `POST /days/:date/tasks/:taskId` | Form action `complete` or `clear` from the full grid; validate task/date/frequency, update history, then redirect to the same day. |
| `POST /days/:date/categories/:sectionId/tasks/:taskId` | Form action `complete` or `clear` from a category view; validate task/date/frequency and section membership, update history, then redirect to that category on the same day. |
| `GET /healthz` | Return health/readiness status without returning goal contents or user history. |

Dates must be valid ISO dates within `TRACKING_YEAR`. Invalid route values or dates outside the configured year return a client error page. Unknown task IDs and attempts to complete a scheduled task on a non-due date are rejected with a clear message. Period-quota tasks accept completion on any date in their period until the target is met; attempts beyond the quota are rejected. Completion POST requests to a past-year deployment return a read-only response and do not modify SQLite.

Mutating forms use same-origin/CSRF protection. All rendered goal text is escaped. Error pages do not expose stack traces, mounted-file contents, database paths, or secrets.

## 6. Docker runtime and configuration

The container runs one server process and serves both HTML and CSS. It runs as a non-root user. The goal file mount is read-only; the database directory is writable and persistent.

| Setting | Default / requirement | Purpose |
| --- | --- | --- |
| — | Fixed path | Complete JSON plan mounted read-only at `/run/config/goals.json`. |
| `TRACKING_YEAR` | Required | The one calendar year served by this deployment; must match `trackingYear` in the JSON file. |
| — | Fixed path | SQLite database is stored at `/var/lib/goal-tracker/goals.sqlite`; mount persistent writable storage at `/var/lib/goal-tracker`. |
| `TZ` | `UTC` | Valid IANA timezone used for today, calendar boundaries, and missed-date calculations. Invalid values prevent startup. |
| — | Fixed port | HTTP listens on port `3000` inside the container; Docker port mapping selects the host port. |

The image exposes port `3000`. Operators should bind it only to a trusted network or place it behind a reverse proxy that enforces their access policy. `/healthz` is the container health-check target. Persist the `/var/lib/goal-tracker` mount across container replacement; the mounted goal file can be replaced independently, followed by a restart to load it. A past-year deployment should retain its own goal-file mount and database volume and expose the app read-only.

## 7. Acceptance scenarios

These scenarios are design acceptance criteria, not a request to create or run automated tests:

- A valid file with eight sections and zero through eight tasks per section loads and renders in the specified positions.
- A task due every three days is due January 1, January 4, January 7, and so on, including in leap years.
- A due task left incomplete is shown incomplete on its date and missed after that date passes in the configured timezone; an intervening date shows not applicable and the next due date.
- A `oncePerYear` task can be completed on any date in the deployment year, appears only on its completion date afterward, and can be completed once in a separate deployment for another year.
- A `oncePerMonth` task permits one completion on any date in each month; a `twicePerMonth` task permits completions on two distinct dates. Both show period progress, become missed after an unmet month ends, and allow backdated completions to fill the quota.
- A completion can be added or cleared for a past date, and the redirect returns to that date's view.
- Selecting a task's preview icon opens its year detail without toggling completion; returning from the detail restores the full yearly grid.
- At or below the narrow-screen breakpoint, the daily page shows the center 3×3 with one done/due count per category; opening a category shows its corresponding 3×3 and keeps the selected date.
- At or below the narrow-screen breakpoint, Year Summary shows the center 3×3 with annual category totals; opening a category shows its corresponding task summary grid, and selecting a task preview opens the task year detail.
- Missing or invalid mounted JSON prevents readiness with a useful validation error; editing a valid mounted file requires a restart before the new plan appears.
- A JSON `trackingYear` that does not match `TRACKING_YEAR` prevents startup; a deployment for a year before the current user-local year allows browsing but rejects completion changes.
- Replacing or restarting the container while retaining the database volume preserves completion history; setting `TZ` controls all date calculations without creating a user setting.
- A removed task is absent from the grid while its stored completion rows remain available if that stable task ID is later restored.
