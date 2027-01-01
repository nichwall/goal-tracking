# Website design specification

This document translates [DESIGN.md](../DESIGN.md) into page templates, responsive behavior, and route view models. The SVGs in `design/mockups/` are visual references; the runtime plan and completion history are the only source for rendered content. No app code is specified here.

## Design direction and asset review

Use the existing mockups' quiet, paper-like surface (`#F4F5F1`), dark blue-green text (`#183437`), teal navigation/accent (`#1D716E`), pale teal category tiles, and green/amber/blue-gray state fills. Use system sans-serif fonts (the SVGs name Inter first, followed by system fallbacks); do not require a remote font. Keep the square, tightly joined 9×9 board as the visual anchor, with cards/panels and rounded controls outside it. Match the proportions and hierarchy of the desktop and phone SVGs while letting content drive card height and line wrapping.

Existing references:

- `desktop-daily-grid.svg`: full daily board, date navigation, daily count and period-goal strip.
- `mobile-category-overview.svg`, `mobile-category-detail.svg`: responsive daily center board and selected section.
- `yearly-grid-summary.svg`: full year board, task totals, month strips, and task cells that open details.
- `mobile-yearly-summary.svg`, `mobile-yearly-category-summary.svg`: responsive year summary and section.
- `year-overview.svg`, `mobile-task-year-detail.svg`: task annual detail (the desktop filename says “year-overview” but the drawing is task detail).

Treat SVG labels, example tasks, counts, and dates as sample content, not fixed UI strings. The daily desktop sample labels its status strip “TODAY” even though the page supports browsing/backdating; render “SELECTED DAY” or the actual selected date unless selected date is today. Design.md requires missed state as well as due/done/not-due states; the mockups mostly show due/done and need a missed treatment. The mockup task cells communicate status but do not clearly show a keyboard-operable form action; implementation must provide an explicit complete/clear button or an equivalently obvious native form control. Make each Year Summary task cell a keyboard-operable link to details; it must never submit completion. The desktop year mockup uses miniature month blocks and legible labels should be preserved at responsive widths (do not shrink the 9×9 board until text becomes unusable).

## Shared shell and navigation

Every page uses a centered main container with a header. At desktop, place the small grid mark and “yeargrid” wordmark at top left and a three-option segmented switch at top right: **Daily Grid**, **Weekly Summary**, and **Year Summary**. Active state is clear by fill and text; all options are ordinary links. On phone, retain compact branding and the same switch, allowing it to wrap/stack without horizontal overflow. There is no global category menu or year selector.

The switch destinations are `/days/:date`, `/week/:weekStart`, and `/year`. On daily pages, switching to Year Summary opens `/year`; Weekly Summary opens the selected week. Task detail always returns to `/year`. On category daily/year pages, include a visible back link to the parent route. Provide breadcrumb text for context (e.g. `Daily Grid / Physical health`) but only links required by the route contract. The wordmark may link to `/`.

At or below 48rem, CSS chooses the center-board and category-section templates; this must not require JS or alter route semantics. Above 48rem, daily/year summary use the full board. All content stays in document flow, with no fixed overlays. The board can scroll vertically on phones as page content. Use a max-width content column around 94rem; grid cells are equal squares, board gaps are zero or a thin border, and the 9×9 grid remains proportionate.

## Templates

### Daily Grid (`GET /days/:date`)

Use a compact toolbar with the date picker, day navigation, and inline scheduled completion count. Keep a semantic page heading available to assistive technology without rendering an oversized title. The main goal is already shown in the grid. Date controls provide previous day, native date input/form, Today (only when today is in the configured year), and next day. Disable or omit controls that would leave the configured year. Do not silently substitute today when a user-selected date is invalid.

The toolbar shows the scheduled completed/due count. Every goal remains visible in its grid cell on every date, including period-quota tasks after their target is met. Quota cards show current period progress and status; the completion form remains available so additional completions can be recorded. Period-quota tasks do not affect daily due counts. For a read-only past-year deployment, show a persistent “Read-only year” note near the date controls; status and browsing remain available, while mutation controls are disabled/absent.

On wide screens render all 81 cells in source spatial order: center-region category labels surround the main goal; each outer 3×3 region has its tracked cell `0` main task in the center and up to eight additional task positions around it. Do not repeat the category label in the outer region. Keep missing optional task positions visibly empty, without a dot/button that suggests an action. Daily task cells display label and readable status, plus a native POST form control for complete or clear. A due but unrecorded occurrence says “Due today” (or selected date); an overdue uncompleted due occurrence says “Missed”; a completed occurrence says “Done”; an off-cycle task says “Not due” and the next due date plus days remaining if one exists this year. An available monthly quota shows the number of days left in that month, counting the selected date; an available annual quota shows days left in the year. Label all controls based on task and selected date. Every outer cell is a task cell and can carry completion state.

At phone widths render only the center 3×3. Center cell is main goal. The eight category links show category label and `done / due` for only daily tasks due on the selected date. If a category has no daily scheduled task due, show `0 / 0 due`; quota tasks appear within the selected category’s grid.

### Daily category (`GET /days/:date/categories/:sectionId`)

Keep the date and global switch. A compact context row pairs the category name with its back link; the date picker supplies date context. Provide “Back to categories” linking to `/days/:date`. Render this section as a 3×3 square board with the tracked main task in cell `0` and additional task cells in positions `1`–`8`. Do not render the category label in the board. Use the same daily state/form rules and empty optional task cells as the wide board. Summarize this category's due/done counts and quota tasks in a compact band. Desktop may use the same section template for consistency; the small view is mandatory on phones.

### Year Summary (`GET /year`)

The compact statistics bar names the configured year; omit the large heading and explanatory introduction. Summary band aggregates scheduled action completions/due occurrences, monthly target months met, and annual events complete. Treat aggregate figures as derived model data, not template calculations.

Wide layout is the full 9×9 board, aligned with Daily Grid. Scheduled task cells show `completed / due`, percentage, and a 12-month strip whose accessible month labels and status distinguish met/completed, missed/incomplete, and future/not-yet-evaluated months. Monthly goal cells show months meeting target out of twelve; extra completed dates in a month appear in that month’s detail but do not add more than one month to annual progress. Annual goal cells show `0/1` or `1/1`, and completion date when complete. Preview icon is a separate accessible link to `/tasks/:taskId/year`; it must not overlap or trigger any mutation. Empty optional task positions remain empty. Center-region main goal and category-label cells retain their structural role and styling.

On phone render the center 3×3 only. Center is main goal; each category tile shows annual category totals (scheduled completed/due and quota summary as separate concise values). Link category tile to `/year/categories/:sectionId`. Category annual page mirrors the daily category 3×3 but its task cells carry annual summaries and link across the full cell to task details. The only return destination is `/year`.

### Weekly Summary (`GET /week/:weekStart`)

Render a read-only chart with one row for every section's cell `0` task. Label each row with its main task label and show the number of distinct completion dates for that task during the selected week. Show zero when it was not completed that week. Count only dates in the configured year. Place the week selector and previous/next-week controls together on one toolbar row, wrapping as needed on narrow screens; omit a separate selected-date range heading. The chart does not include other task positions and has no completion controls.

### Task year detail (`GET /tasks/:taskId/year`)

Follow the calendar and statistics layout in `design/mockups/year-overview.svg`, with a compact task name, frequency badge, category, and return link in one wrapping toolbar rather than the mockup’s large heading and explanatory lines, an annual statistics bar (completion and percentage, past due, last completion), and twelve compact month calendar cards. Each month uses a Monday-first calendar with colored, labeled day cells and progress alongside it, rather than a list of dates. Day cells are informational and do not navigate. Distinguish completed, missed, due today, and upcoming/available dates. Daily tasks show completed occurrences out of due occurrences; monthly quota tasks show each month's completion count/target and period state. Annual quota tasks show completion state/date or missed/open state. Use four month cards across on wide screens, fewer columns at intermediate widths, and vertically stacked cards on phones. Keep the task header and annual statistics sticky on phones so the month cards scroll beneath them. Keep one explicit return target to `/year`, with no daily/year switch or completion controls on task detail.

## State and component presentation

Keep state text visible in every state; color and icons supplement it. Suggested state treatment consistent with SVG palette: done/met green (`#E5F2E9`, dark green text), due/available/missed amber (`#FBF0DF`, dark amber text), not-due/annual information blue-gray (`#E8EFF1`, dark blue-gray text), structural category pale teal (`#DDEEEA`), main goal dark blue-green. Distinguish “Missed” from “Due” in text and icon/state marker; missed is derived from configured local date and is still editable by backdating. Empty task positions are neutral white and not focusable.

Reusable conceptual components: site header/view switch; date navigator; page heading; summary band; 9×9/3×3 board; structural goal/category cell; task status cell; completion form button; annual month strip; full-cell task detail link; quota progress row; inline notice/error panel; back link. Form POST redirects should return to the originating day or category, and server validation messages should render as a clear page/inline notice without losing selected date/category context. Error/invalid date/unknown IDs should use a consistent page shell and provide a valid route back to Daily Grid or Year Summary. A stale/invalid form or quota conflict must not visually claim success.

## Accessibility and content rules

- Use semantic `header`, `nav`, `main`, headings, lists, and forms. Give the view switch an accessible name and `aria-current="page"` on its active link.
- Give the board a clear accessible description; implement cells as grid semantics only if keyboard reading order remains clear. Source spatial order is position order, but DOM order should be row-major so screen readers encounter the visible board naturally. Announce each task label, frequency/state, and available action together.
- Make each clickable category tile a real anchor with its category name, count/summary, and destination in its accessible name. Preview controls use a descriptive label such as “View annual details for Morning walk”; do not use an unlabeled eye icon.
- Complete/clear actions are native buttons in POST forms, large enough for touch, with visible keyboard focus. Do not make a whole cell an ambiguous nested clickable region. Disabled read-only actions have text explaining why.
- Do not encode state by color alone. Month strips have a textual legend and accessible labels per month. Maintain contrast for text, borders, and focus indicators; respect browser zoom and reduced motion (no required motion).
- Use escaped plain-text plan labels; wrap long labels naturally without clipping. Keep controls usable at 200% zoom and avoid horizontal page scrolling. Date controls have explicit labels and keyboard operation.
- Place validation/error feedback near the relevant context and expose it as an alert/status as appropriate; preserve focus order and avoid relying on transient color-only notices.

## Route view-model needs

Templates should receive prepared, typed presentation data. They should not infer frequency schedules, periods, missed state, counts, or permission from raw rows. Suggested view models:

- `SiteShell`: tracking year, current local date, read-only flag, current view, route-specific active navigation.
- `DailyPage`: ISO selected date, display date, prev/next/today URLs and enabled flags, main goal, board regions/cells, due/completed totals, category counts, period-task rows, read-only notice.
- `DailyCategoryPage`: same date navigation/context, section ID/name, back URL, 3×3 task cells including the cell `0` main task, category due/completed count, period tasks.
- `TaskCell`: stable task ID, label, frequency display, due/completed/missed/not-due/available/period-complete state, status text, next due date/days (where applicable), completion action and accessible label, allowed-to-mutate flag. Structural/empty cell variants do not carry actions.
- `YearSummaryPage`: year, board, aggregate counters, category URLs and task detail URLs. Year task summaries include scheduled numerator/denominator/percentage and 12 month status values, monthly quota target/met months and per-month status, or annual event state/date.
- `YearCategoryPage`: section identity, back URL, annual task cells including the cell `0` main task, each linking to task details.
- `WeeklySummaryPage`: selected Sunday week start, previous/next-week URLs, week options, and one labeled row per cell `0` task with its completion count for that week.
- `TaskYearPage`: task identity/label/category/frequency/year, back URL, and variant detail: scheduled monthly counts/status/date links, per-month quota progress, or annual event result.
- `PageNotice`: safe user-facing validation, read-only, or mutation result message with status/severity and whether it should receive focus.

URL builders should use stable section/task IDs and ISO dates; do not build links from visible labels. Daily action forms must include only the contract action (`complete`/`clear`) and CSRF token, with the exact route differing for full grid vs selected category.

## Unresolved choices for implementation

1. **Wide category route presentation:** DESIGN.md specifies the same category endpoint and a section view, while the narrow breakpoint requires the center board and category drill-in. This spec recommends using the same 3×3 category template at all widths for predictable links and simpler route behavior.
2. **Summary of monthly quota years:** The brief says monthly tasks show completed occurrences against monthly target and which months met target. The UI can show `completed / (12 × target)` plus met-month count and 12 statuses; confirm the desired numerator label for an in-progress year so future months are not implied missed.
3. **Daily not-due next occurrence:** If no next due date exists in the remaining configured year, show “No more due dates this year”; there is no cross-year navigation. Exact copy can be settled during implementation.
4. **Task-detail date links:** Link only to relevant dates with a completion row or due occurrence; avoid a 365-link calendar for daily tasks. This keeps the mobile page usable while meeting the “links to relevant daily dates” contract.
5. **Mobile Year Summary category totals:** One compact value per category may be insufficient when scheduled and quota tasks coexist. Preferred presentation is scheduled `done/due` plus a second short quota `met/total` label where applicable, while preserving the category tile link.

## Compact headers and tablet use

Keep branding and the view switch together in a short header that wraps only when needed. Remove oversized page titles, repeated goal subtitles, and introductory copy. Retain semantic page headings, visible category/task context, date controls, and back links. Use touch-friendly navigation controls and responsive grids; let long content scroll naturally rather than clipping it to force a fixed-height page. Daily period-goal details belong in a native expandable panel below the board. Keep the stronger calendar status colors when adjusting layout.
