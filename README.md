# Goal Tracker

A single-user, server-rendered goal tracker for one calendar year. The goal plan is read from a mounted JSON file at startup, while completion history is kept in SQLite.

## Run locally

Use Node.js 24 or newer. Set `TRACKING_YEAR` to the same four digit year as the mounted plan. `TZ` defaults to `UTC` and must name an installed IANA timezone.

```sh
npm ci
TRACKING_YEAR=2027 TZ=America/Phoenix npm run dev
```

The server expects the complete plan at `/run/config/goals.json` and stores the database at `/var/lib/goal-tracker/goals.sqlite`. For local development, create those paths and copy [examples/goals.json](examples/goals.json) to the fixed plan path. The server does not support an alternate goal file environment variable.

Run `npm run build` to compile TypeScript and `npm test` for parser, calendar, persistence, and HTTP integration checks. The core pages, date picker, and completion forms work without JavaScript.

## Docker

Launch with Compose:

```sh
docker compose up -d --build
```

Open <http://localhost:3000>. [compose.yaml](compose.yaml) uses the included 2027 example plan and the `America/Phoenix` timezone. To use your own plan, change the bind mount's `source` and set `TRACKING_YEAR` to match its year. For a different tracking year, use a separate named data volume as well.

Completion history persists in the `goal-data-2027` named volume. Use `docker compose down` to stop and remove the container while retaining history. `docker compose down -v` also deletes that history. After changing the mounted plan, run `docker compose restart` to load it. The image's `/healthz` health check is inherited by Compose.

Build the image and run it with one read-only plan file mount and one persistent writable database volume. A new empty named volume inherits the image directory's ownership; host bind mounts must be writable by the image's non-root `node` UID/GID (`1000`).

```sh
docker build -t goal-tracker:local .
docker volume create goal-tracker-data
docker run -d \
  --name goal-tracker \
  --restart unless-stopped \
  --read-only \
  --tmpfs /tmp:rw,noexec,nosuid,size=16m \
  --publish 127.0.0.1:3000:3000 \
  --mount type=bind,src="$PWD/examples/goals.json",dst=/run/config/goals.json,readonly \
  --mount type=volume,src=goal-tracker-data,dst=/var/lib/goal-tracker \
  --env TRACKING_YEAR=2027 \
  --env TZ=America/Phoenix \
  goal-tracker:local
```

Protect the site at the network layer or with an authenticated reverse proxy. `/healthz` is the readiness endpoint. Replacing the mounted plan requires a container restart. Back up the persistent database volume separately from the image.

## Plan format

The file must contain schema version `1`, the matching `trackingYear`, one main goal, and exactly eight sections at positions `1` through `8`. Each section has a tracked main task at cell `0` and may have up to eight additional tasks at cells `1` through `8`; task `cell` values determine their placement. Category labels appear only in the center 3×3. The Weekly Summary shows each cell `0` task's completion count for the selected week. See [DESIGN.md](DESIGN.md) for the complete contract and [examples/goals.json](examples/goals.json) for a valid starter plan.

Supported years are `0001` through `9999`; `TRACKING_YEAR` uses four digits. Text must contain non-whitespace characters and is preserved as supplied. IDs are case-sensitive strings and are encoded in URLs. Unknown extra JSON properties are ignored; unknown schema versions and frequency types are rejected. Keep task IDs stable to retain completion history.
