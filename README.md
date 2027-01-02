# Goal Tracker

> **Built for one family’s use case.** This is designed specifically for my family's use case and I will not be supporting feature requests. It is intentionally a small, simple Docker app to serve a simple site for older devices on a trusted home LAN. It has no authentication. Feel free to use it if it fits your needs. It may receive small updates from time to time as my family requests changes.

A single-user, server-rendered goal tracker for one calendar year. The goal plan is read from a mounted JSON file at startup. If the file is missing, the server starts in setup state: the home page shows instructions when editing is disabled and opens the blank guided editor when `ENABLE_GOAL_EDITING=true`. Restart the container after saving to load the plan. Completion history is loaded from SQLite at startup and served from memory; SQLite snapshots are written by a background worker after two seconds without completion actions.

## Run locally

Use Rust 1.85 or newer and Cargo. Set `TRACKING_YEAR` to the same four digit year as the mounted plan. `TZ` defaults to `UTC` and must name a valid IANA timezone.

```sh
TRACKING_YEAR=2027 TZ=America/Phoenix \
  GOAL_FILE=examples/goals.json \
  DATABASE_PATH=.local-data/goals.sqlite \
  cargo run --locked
```

`cargo run` uses the incremental development profile. `GOAL_FILE` and `DATABASE_PATH` are optional; without them, the server uses `/run/config/goals.json` and `/var/lib/goal-tracker/goals.sqlite`, as it does in the container.

The service is implemented in Rust and serves server-rendered HTML plus JSON endpoints. The runtime container contains the Rust executable and timezone data.

## Rust API profiling

The profiling harness calls the Rust server repeatedly across representative routes. Start the server with the example plan and a disposable local database, then run the harness in another terminal:

```sh
TRACKING_YEAR=2027 TZ=America/Phoenix \
  GOAL_FILE=examples/goals.json DATABASE_PATH=.local-data/profile.sqlite \
  PROFILE_TIMINGS=1 cargo run --release --locked
```

```sh
python3 scripts/profile_rust_api.py --base-url http://127.0.0.1:3000 \
  --year 2027 --iterations 50 --concurrency 1
```

The default run reports client-observed mean, median, p95, maximum, status counts, failures, and throughput for each route. It includes health, CSS, JSON, daily, category, weekly, yearly, and task-year reads. Use `--iterations`, `--concurrency`, `--timeout`, and `--base-url` to adjust a run.

To include completion writes, start another server using a separate disposable database path, then pass `--include-writes`:

```sh
TRACKING_YEAR=2027 TZ=America/Phoenix \
  GOAL_FILE=examples/goals.json DATABASE_PATH=.local-data/profile-writes.sqlite \
  PROFILE_TIMINGS=1 cargo run --release --locked
```

```sh
python3 scripts/profile_rust_api.py --year 2027 --iterations 30 \
  --concurrency 1 --include-writes
```

Write mode profiles both completion endpoints by pairing each `complete` request with a `clear` request for the same task and date. Those writes run serially even if read-only requests use concurrency. The script attempts cleanup if a clear request fails; use a disposable database for this profile.

With `PROFILE_TIMINGS=1`, the server writes one `PROFILE` line per request to stderr, including `handler_ms`, accumulated `state_ms` and `build_ms`, plus each phase's percentage of handler time. State timing measures in-memory completion access. Build timing covers daily, category-day, weekly, year, category-year, and task-year response work; those spans include state access made while building the response, so `state_ms` and `build_ms` overlap and their percentages should not be added. `handler_ms` ends when the server has constructed the response; client latency also includes network and response-body transfer. Profiling output is disabled by default.

## Docker

Launch with Compose:

```sh
docker compose up -d --build
```

Open <http://localhost:3000>. [compose.yaml](compose.yaml) uses the included 2027 example plan and the `America/Phoenix` timezone. To use your own plan, replace `examples/goals.json` and set `TRACKING_YEAR` to match its year. For a different tracking year, use a separate named data volume as well.

Goal editing is disabled by default. To enable the editor for setup, run `ENABLE_GOAL_EDITING=true GOAL_FILE_GID="$(id -g)" docker compose up -d` and open <http://localhost:3000/edit>. The app runs as UID `10001`; the Compose setting adds the host directory's group so the mounted `examples` directory can be written without broadening its permissions. The editor replaces `examples/goals.json` after validating the complete plan. Keep the site on a trusted network or behind an authenticated reverse proxy. Turn editing off with `ENABLE_GOAL_EDITING=false docker compose up -d` after setup. The file is written atomically; the running process continues using its startup-loaded plan until restarted.

Completion history persists in the `goal-data-2027` named volume. Completion changes are saved to SQLite two seconds after the last completion action. The server does not force a final save on shutdown, so a process exit within that two-second window can lose the latest changes. Use `docker compose down` to stop and remove the container while retaining saved history. `docker compose down -v` also deletes that history. After changing the mounted plan, run `docker compose restart` to load it. The image health check probes `/healthz`.

Build the image and run it with a mounted config directory for optional goal editing and one persistent writable database volume. A new empty named volume inherits the image directory's ownership; host bind mounts must be writable by the image's non-root UID/GID (`10001`) when editing is enabled.

```sh
docker build -t goal-tracker:local .
docker volume create goal-tracker-data
docker run -d \
  --name goal-tracker \
  --restart unless-stopped \
  --read-only \
  --tmpfs /tmp:rw,noexec,nosuid,size=16m \
  --publish 127.0.0.1:3000:3000 \
  --mount type=bind,src="$PWD/examples",dst=/run/config \
  --mount type=volume,src=goal-tracker-data,dst=/var/lib/goal-tracker \
  --env TRACKING_YEAR=2027 \
  --env TZ=America/Phoenix \
  --env ENABLE_GOAL_EDITING=false \
  goal-tracker:local
```

Protect the site at the network layer or with an authenticated reverse proxy. `/healthz` is the readiness endpoint. Replacing the mounted plan requires a container restart. Back up the persistent database volume separately from the image.

## Plan format

The file must contain schema version `1`, the matching `trackingYear`, one main goal, and exactly eight sections at positions `1` through `8`. Each section has a tracked main task at cell `0` and may have up to eight additional tasks at cells `1` through `8`; task `cell` values determine their placement. Category labels appear only in the center 3×3. The Weekly Summary shows each cell `0` task's completion count for the selected week. See [DESIGN.md](DESIGN.md) for the complete contract and [examples/goals.json](examples/goals.json) for a valid starter plan.

Supported years are `0001` through `9999`; `TRACKING_YEAR` uses four digits. Text must contain non-whitespace characters and is preserved as supplied. IDs are case-sensitive strings and are encoded in URLs. Unknown extra JSON properties are ignored; unknown schema versions and frequency types are rejected. Keep task IDs stable to retain completion history.
