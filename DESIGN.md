# Goal Tracker Design

## 1. Purpose and scope

This document defines the first version of a single-user goal tracker. It is a server-rendered website in a Docker container. Each deployment is associated with one tracking year, one runtime-mounted JSON plan for that year, one timezone configured through the container environment, and one SQLite database containing that year's completion history.

The application does not include a PWA, offline use, a separate frontend application, or in-app authentication. The goal file is the authoritative source for the grid and its tasks; an optional environment-gated editor can replace it during annual setup.

## 2. Product model

### 2.1 Harada-inspired grid

The grid has nine 3×3 regions arranged as a 9×9 matrix:

- The center region contains the main goal in its center and eight category labels in the surrounding cells.
- Each of the eight surrounding regions corresponds spatially to one category. Its center cell (position `0`) contains that category's tracked main task; positions `1`–`8` contain additional optional trackable tasks. The category label appears only in the center region and is not repeated in the outer region.
- A category has one to nine task definitions, including its main task at position `0`. Any omitted task positions are visible as empty cells and cannot be checked off.
- The main goal and category labels provide structure. Every task cell in an outer region, including its center cell, has frequency rules and completion state.

The JSON file uses positions `0` through `8` for each outer region: position `0` is its center, and positions `1` through `8` are the surrounding cells, clockwise beginning at the top-left. In the center region, positions `1` through `8` identify the category labels; position `0` contains the main goal. A category's position identifies its corresponding outer region.

### 2.2 Daily view and year overview

The deployment serves one configured calendar year only. Previous/next-day controls and the Daily Grid date picker stay within that year. There is no in-app year selector or cross-deployment history view. A separate deployment and goal file can be associated with another year. A deployment whose tracking year is earlier than the current year in the `TZ` timezone is read-only; a deployment for the current or a future year can record changes.

The daily view opens on today's date when today is in the configured year. Otherwise, the root page opens the yearly summary. Day navigation is bounded by January 1 and December 31 of the configured year. The Daily Grid has a date selector and previous/next-day controls so the user can record or clear a completion for today or backdate it to another date in the deployment year.

The upper-right view switch has three options: `Daily Grid`, `Weekly Summary`, and `Year Summary`. Daily Grid opens the selected date; Weekly Summary opens the selected week; Year Summary opens the full yearly grid summary. Tapping a task cell in Year Summary opens its task year detail. That detail has one return navigation target: Year Summary.

On wide screens, the daily view renders the full 9×9 grid. At a narrow-screen breakpoint of 48rem (768px) or less, it renders only the center 3×3: the main goal is at the center, and each of the eight category cells shows `tasks done / tasks due` for that date. The count includes only daily tasks. Monthly-goal tasks (`timesPerMonth`, `oncePerMonth`, `twicePerMonth`) and annual-goal tasks are excluded from this count and remain visible in their category grid with period progress. A category tile links to a view of its corresponding outer 3×3 section; that view keeps the selected date and has a link back to the main category grid. The layout is selected with responsive CSS; JavaScript may enhance navigation but is not required for the server-rendered route to work.

For a task with a scheduled occurrence:

- A due date with no completion is incomplete. If that date is earlier than today in the configured timezone, it is shown as missed. Missed is a derived display state, not a stored result.
- A recorded completion is complete. The user can add or clear completion for any date in the selected year, including a past date.
- A non-due date is not applicable and shows the next due date when one exists in that year, as well as a "days until due" label.

Each task/date completion is boolean: done or not done. There are no partial completion values or multiple marks for one task on the same date. Scheduled tasks can be marked complete on any date, though only due dates contribute to scheduled totals; period quotas are calculated by counting the task's completed dates in the relevant period.

Period-goal tasks do not have fixed due dates. A `oncePerYear` task has a target of one completion in the configured year. A `oncePerMonth` task has a target of one completion in the selected calendar month; a `twicePerMonth` task has a target of two completions in that month. The target is a progress goal, never a completion limit: each task can be completed on every date in its period, including after meeting the target. A twice-per-month task can therefore show progress such as `31/2 this month`; each task/date still has one boolean completion state.

If the end of a monthly period passes before its target is met, the task is shown as missed for that month. Backdated completion is allowed, so filling the remaining quota can resolve that missed status. An unfinished annual quota is shown as missed after the configured year ends. Period progress is shown separately from daily due-task counts, such as `1/2 this month`.

The yearly grid summary keeps the full 9×9 layout on wide screens and summarizes each task cell over the deployment year. Daily tasks show completed occurrences out of due occurrences, a completion percentage, and a twelve-month progress strip. Monthly goal tasks, including `timesPerMonth`, show how many distinct months met target out of twelve; extra completion dates within a month do not increase yearly progress beyond one met month, while month detail shows every completed date and its raw count. `oncePerYear` tasks show `0/1` or `1/1` and their completion date when complete. On narrow screens, Year Summary shows the center 3×3 with annual totals for each category; selecting a category opens its corresponding outer 3×3 with annual task summaries. Tapping any Year Summary task cell opens its task year detail without changing completion state. Daily Grid task cells have completion controls only. The daily category counts exclude period-goal tasks; their current period progress and availability state are shown separately.

Weekly Summary is a chart with one row for each section's task at cell `0`, labeled with that task's label, and a count of how many distinct dates it was completed during the selected week. Show `0` when it was not completed that week. The count includes only dates in the configured year; dates outside it contribute zero. The chart does not include other task positions. A week selector and previous/next-week controls let the user browse weeks in the configured year. The view is read-only; users add or clear completions in Daily Grid or a category view.

The task year detail focuses on one selected task. For daily tasks it shows the annual completion total and month-by-month daily status; for monthly goal tasks it shows each month's goal progress and checked dates; for an annual event it shows whether it is open, missed, or complete and its completion date. On mobile, month details stack vertically. It is opened by tapping a task cell and links back only to the full yearly grid.

### 2.3 Interaction

Use server-rendered HTML forms. Completing or clearing a task submits a POST request and redirects back to the selected date and, when applicable, the selected category. The upper-right switch links to Daily Grid, Weekly Summary, and Year Summary. Task year detail returns only to Year Summary. JavaScript is allowed for navigation enhancements, while the server-rendered views and links remain functional without it. Keep empty task positions visually empty in the wide grid. Show status as readable text as well as visual styling.

## 3. Goal source file

### 3.1 Runtime contract

The container receives exactly one complete JSON plan file at runtime at `/run/config/goals.json`. The host mounts the containing directory. The directory must be writable by the app process only when the optional editor is enabled; directory mounts and multiple-file catalogs remain unsupported as plan sources.

The server reads and validates the file during startup. An unreadable, malformed, or invalid existing file prevents startup; errors identify the invalid field or constraint without dumping unrelated secrets. If the file is missing, the server starts without a loaded plan. With editing disabled, the home page explains how to provide a plan or enable editing; with editing enabled, the home page opens the blank guided editor. The editor validates the complete plan and atomically writes the mounted file. The running process continues serving its startup-loaded state until restarted.

### 3.2 JSON shape

The top-level object has:

| Field | Type | Rules |
| --- | --- | --- |
| `schemaVersion` | integer | Required; `1` for this design. |
| `planId` | string | Required, stable identifier for this plan. |
| `trackingYear` | integer | Required; must match the container's `TRACKING_YEAR` setting. |
| `mainGoal` | string | Required, non-empty text for the center of the center region. |
| `sections` | array | Exactly eight category sections. |

Each section has `id` (stable unique string), `position` (unique integer `1`–`8`), `category` (non-empty label shown in the center region), and `tasks` (one to nine task definitions, including a required task at cell `0`). The category label is not rendered in its outer region.

Each task has:

| Field | Type | Rules |
| --- | --- | --- |
| `id` | string | Stable and globally unique across all sections. Never reuse an ID for a different task. |
| `label` | string | Required, non-empty display text. |
| `cell` | integer | Unique within its section; `0`–`8`, following the position order above. Every section must have a task at cell `0`; it is the category's main task. |
| `frequency` | object | One of the frequency variants below. |

Frequency variants are:

```json
{ "type": "daily" }
{ "type": "timesPerMonth", "count": 10 }
{ "type": "oncePerYear" }
{ "type": "oncePerMonth" }
{ "type": "twicePerMonth" }
```

`count` must be a positive integer. `timesPerMonth` is a monthly goal with that many completions as its target; for example, a former “every 3 days” cadence is represented as `10 times per month`. The count is a goal, not a cap. Daily tasks are due every date in the deployment year. Monthly-goal tasks can be completed on any date in their month, and annual-goal tasks on any date in their year. Their targets are `count` per month, one per month, two per month, or one per year according to type. Every task/date remains a boolean completion.

The complete file must have exactly eight sections with unique positions, no duplicate IDs, one task at cell `0` in every section, no more than nine tasks in a section, and no duplicate task cells in a section. Unknown schema versions and unknown frequency types are startup errors. Text is plain text, escaped by the renderer; source data cannot supply markup or executable content.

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
      "tasks": [
        {
          "id": "movement-main",
          "label": "Build a consistent movement practice",
          "cell": 0,
          "frequency": { "type": "daily" }
        },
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

When inserting a period-goal completion, the database primary key prevents duplicate completion for the same task and date. Additional distinct dates can always be recorded, including after the displayed target is reached. Clearing a completion deletes only that date's row. Dates are interpreted as calendar dates; timestamps are not used to determine whether a task is due or missed.

Completion rows are retained if a task disappears from the mounted file. They do not appear in the grid until a matching task ID is present again. Each deployment has a separate SQLite database volume; an older year's deployment and its goal file are kept separately for read-only review. Database backups are the operator's responsibility; back up each persistent data volume.

## 5. Server and HTTP interface

### 5.1 Technology and rendering

Use Rust with Axum for HTTP handling, server-rendered HTML templates, and SQLite for user data. Build the Rust executable into the server image. There is no separate frontend build, SPA, client-side application, or PWA service worker. CSS is served by the same container.

### 5.2 Routes

| Method and path | Behavior |
| --- | --- |
| `GET /` | Redirect to today's daily view if today is in `TRACKING_YEAR`; otherwise redirect to the nearest day at the edge of `TRACKING_YEAR`. |
| `GET /week?date=:date` or `/week?weekStart=:weekStart` | Resolve a selected date to its Sunday-start week, or redirect a valid Sunday `weekStart` to the route below. |
| `GET /week/:weekStart` | Render the weekly summary for a valid Sunday date whose week intersects `TRACKING_YEAR`, with one row per section's cell `0` task and the number of distinct completion dates during that week. Out-of-year dates do not count. |
| `GET /year` | Render the full 9×9 yearly grid summary for the deployment's tracking year. |
| `GET /year/categories/:sectionId` | Render one category's 3×3 yearly summary for a valid section. |
| `GET /tasks/:taskId/year` | Render annual detail for one task, with a link back to the yearly grid and links to relevant daily dates. |
| `GET /days/:date` | Render the responsive daily view for a valid ISO date within `TRACKING_YEAR`: full grid on wide screens, center 3×3 category overview on narrow screens. |
| `GET /days/:date/categories/:sectionId` | Render the selected category's 3×3 section for a valid date, with a link back to that date's category overview. |
| `POST /days/:date/tasks/:taskId` | Form action `complete` or `clear` from the full grid; validate task/date/frequency, update history, then redirect to the same day. |
| `POST /days/:date/categories/:sectionId/tasks/:taskId` | Form action `complete` or `clear` from a category view; validate task/date/frequency and section membership, update history, then redirect to that category on the same day. |
| `GET /healthz` | Return health/readiness status without returning goal contents or user history. |

Dates must be valid ISO dates within `TRACKING_YEAR`. Invalid route values or dates outside the configured year return a client error page. Unknown task IDs are rejected with a clear message. Completion actions are allowed on any date in the configured year; scheduled counts and summaries include a completion only when its date matches the task's current schedule. Period-goal tasks accept completion on any date in their period without a cap. Completion POST requests to a past-year deployment return a read-only response and do not modify SQLite.

Mutating forms use same-origin/CSRF protection. All rendered goal text is escaped. Error pages do not expose stack traces, mounted-file contents, database paths, or secrets.

## 6. Docker runtime and configuration

The container runs one server process and serves both HTML and CSS. It runs as a non-root user. The mounted config directory is writable only when the editor is enabled; the database directory is writable and persistent.

| Setting | Default / requirement | Purpose |
| --- | --- | --- |
| — | Fixed path | Complete JSON plan at `/run/config/goals.json`, supplied through a mounted directory. |
| `TRACKING_YEAR` | Required | The one calendar year served by this deployment; must match `trackingYear` in the JSON file. |
| — | Fixed path | SQLite database is stored at `/var/lib/goal-tracker/goals.sqlite`; mount persistent writable storage at `/var/lib/goal-tracker`. |
| `TZ` | `UTC` | Valid IANA timezone used for today, calendar boundaries, and missed-date calculations. Invalid values prevent startup. |
| `ENABLE_GOAL_EDITING` | `false` | Set to `true` or `1` to expose the guided plan editor and permit validated writes to the mounted plan file. |
| — | Fixed port | HTTP listens on port `3000` inside the container; Docker port mapping selects the host port. |

The image exposes port `3000`. Operators should bind it only to a trusted network or place it behind a reverse proxy that enforces their access policy. `/healthz` is the container health-check target. Persist the `/var/lib/goal-tracker` mount across container replacement. Keep `ENABLE_GOAL_EDITING` disabled outside annual setup. A past-year deployment should retain its own goal-file mount and database volume and expose the app read-only.

## 7. Acceptance scenarios

These scenarios are design acceptance criteria, not a request to create or run automated tests:

- A valid file with eight sections and one through nine tasks per section, including a task at cell `0` in every section, loads and renders in the specified positions; omitted optional positions remain empty.
- Weekly Summary shows one row per cell `0` task with its number of completions during the selected week, counting only dates in the configured year.
- A `timesPerMonth` task with target `10` accepts ten or more distinct completion dates in each month, with progress shown against ten.
- A due task left incomplete is shown incomplete on its date and missed after that date passes in the configured timezone; an intervening date shows not applicable and the next due date.
- A `oncePerYear` task can be completed on any date in the deployment year, appears only on its completion date afterward, and can be completed once in a separate deployment for another year.
- `oncePerMonth`, `twicePerMonth`, and `oncePerYear` tasks permit completion on any distinct date in the period without a cap. They show count against the goal (which can exceed it), become missed after an unmet period ends, and allow backdated completions.
- A completion can be added or cleared for a past date, and the redirect returns to that date's view.
- Tapping a task cell opens its year detail without toggling completion; returning from the detail restores the full yearly grid.
- At or below the narrow-screen breakpoint, the daily page shows the center 3×3 with one done/due count per category; opening a category shows its corresponding 3×3 and keeps the selected date.
- At or below the narrow-screen breakpoint, Year Summary shows the center 3×3 with annual category totals; opening a category shows its corresponding task summary grid, and tapping a task cell opens the task year detail.
- A missing plan file starts in setup state: the home page shows setup instructions when editing is disabled and opens the blank editor when enabled. Invalid existing JSON prevents startup with a useful validation error.
- With editing enabled and no existing plan file, a valid submission creates the mounted JSON file; restarting loads it into the tracker.
- A JSON `trackingYear` that does not match `TRACKING_YEAR` prevents startup; a deployment for a year before the current user-local year opens on its final day, allows browsing, and rejects completion changes.
- Replacing or restarting the container while retaining the database volume preserves completion history; setting `TZ` controls all date calculations without creating a user setting.
- A removed task is absent from the grid while its stored completion rows remain available if that stable task ID is later restored.
