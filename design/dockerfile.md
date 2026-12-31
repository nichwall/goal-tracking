# Docker image and deployment design

This proposal implements the container contract in [DESIGN.md](../DESIGN.md) and the startup lifecycle in [server.md](server.md). It is a deployment design; the illustrative Dockerfile assumes a conventional npm project layout and should be adjusted to the final package scripts and asset paths.

## Requirements from the product design

- Use Node.js LTS, TypeScript, Fastify, Nunjucks, and SQLite. Compile TypeScript into the image; serve HTML and CSS from the same process/container.
- Require `TRACKING_YEAR`. `TZ` defaults to `UTC`.
- Load and validate one complete goal JSON file during startup. It is a read-only runtime mount; edits are picked up after restart.
- Keep the SQLite database at `/var/lib/goal-tracker/goals.sqlite` on a persistent writable mount. A past-year deployment is read-only at the application level.
- Run the process as a non-root user. `/healthz` is the health-check endpoint, and the server must handle SIGTERM/SIGINT by draining requests and closing SQLite.
- Bind the service only to a trusted network or protect it with a network-layer/reverse-proxy access policy.

## Recommended image layout

Use three stages based on the same pinned Node LTS Debian family: dependency/build, production dependency preparation, and runtime. The example uses Node 24 on Debian Bookworm; pin the chosen patch or image digest in release builds if reproducible base-image updates are required.

The builder installs development and production dependencies from the lockfile, compiles TypeScript, and prepares static assets. The production stage starts from the same base family, installs only production dependencies, and compiles any native addon against that stage's Node ABI and libc. The runtime stage copies compiled output, templates/static files, and production dependencies only. This leaves compilers and headers out of the final image.

Example for `better-sqlite3` (or another native SQLite binding):

```dockerfile
FROM node:24-bookworm-slim AS build
WORKDIR /app
RUN apt-get update \
    && apt-get install -y --no-install-recommends python3 make g++ \
    && rm -rf /var/lib/apt/lists/*

COPY package.json package-lock.json ./
RUN npm ci

COPY tsconfig.json ./
COPY src ./src
COPY templates ./templates
COPY public ./public
RUN npm run build

FROM node:24-bookworm-slim AS production-deps
WORKDIR /app
RUN apt-get update \
    && apt-get install -y --no-install-recommends python3 make g++ \
    && rm -rf /var/lib/apt/lists/*
COPY package.json package-lock.json ./
RUN npm ci --omit=dev

FROM node:24-bookworm-slim AS runtime
ENV NODE_ENV=production \
    TZ=UTC
WORKDIR /app

COPY --from=production-deps --chown=node:node /app/node_modules ./node_modules
COPY --from=production-deps --chown=node:node /app/package.json ./package.json
COPY --from=build --chown=node:node /app/dist ./dist
COPY --from=build --chown=node:node /app/templates ./templates
COPY --from=build --chown=node:node /app/public ./public

USER node
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s --retries=3 \
  CMD node -e "fetch('http://127.0.0.1:3000/healthz').then(r => process.exit(r.ok ? 0 : 1)).catch(() => process.exit(1))"
CMD ["node", "dist/main.js"]
```

The illustrative builder assumes `npm run build` writes to `dist/` and runtime paths resolve from `/app`. The server design places templates and public assets under `src/`; with that layout, change the example's source COPY paths to `src/templates` and `src/public`, staging them at `/app/templates` and `/app/public`. If the package compiles templates or CSS into `dist`, copy that output instead of the source directories. Do not copy the goal file or a database into the image. Keep the package lockfile committed and install with `npm ci` in both dependency stages. Both dependency-install stages include a toolchain because either install may compile native SQLite dependencies.

### Native SQLite considerations

Prefer a maintained binding with a supported prebuilt binary for the selected Node LTS and Linux architecture. If prebuilds are unavailable, the production dependency stage needs a compiler toolchain (`python3`, `make`, `g++`) for node-gyp. Keep builder and runtime on the same Debian release, architecture, and Node major; Alpine/musl builds are not interchangeable with Debian/glibc builds. Copy the compiled `node_modules` output into the matching runtime base. If the addon dynamically links system SQLite or other shared libraries, include its runtime shared-library packages in the final image. Validate native module loading during application startup so an incompatible binary fails before readiness.

Do not install toolchains in the runtime stage. Pin exact image versions/digests for controlled deployments and rebuild regularly to receive Node and OS security fixes. A multi-architecture image must build native dependencies separately per target architecture.

## Runtime files, identity, and persistence

The built-in `node` user should own application files only for reading/execution. It should not own the database mount. At runtime, mount a host-managed data directory or named volume at `/var/lib/goal-tracker`, writable by the container's effective UID/GID,  The application should create its database file at `/var/lib/goal-tracker/goals.sqlite` with restrictive permissions (for example `0600`) and keep SQLite journal/WAL sidecars in that same directory. Do not solve a mount-permission problem by running the container as root; provision the volume for the configured UID/GID instead.

Mount the single plan file at the fixed path `/run/config/goals.json` with read-only access. The app should open/read it at startup and never attempt to write it. Mounting the containing directory or passing a directory path is outside the supported contract. The image filesystem can be read-only because runtime writes belong only at `/var/lib/goal-tracker/goals.sqlite`; any SQLite temporary files must also be directed to that writable directory or avoided.

Use a separate plan mount and data volume for each tracking year. Old-year write prevention is enforced in the server/domain layer; a read-only volume is an optional extra operator safeguard, since SQLite may need to create journal files even for a deployment intended to receive no changes.

## Environment validation and startup

The app, rather than Docker's `ENV`, owns validation of configuration. Before listening it should:

1. Require integer `TRACKING_YEAR`. Non-blank path checks and a four-digit supported-year range are recommended policies, to be settled consistently with the parser design rather than additional requirements from DESIGN.md.
3. Validate `TZ` against an installed IANA timezone database entry, defaulting to `UTC`; reject invalid values instead of silently using the host timezone. Debian slim should retain the timezone data package needed by the runtime (install `tzdata` if the selected base does not provide it).
4. Load and validate the goal file, including the match between its year and `TRACKING_YEAR`.
5. Open/initialize the SQLite database at `/var/lib/goal-tracker/goals.sqlite`, then register routes and listen on `0.0.0.0:3000`.

Any configuration, goal-file, SQLite, or native-addon startup failure should exit nonzero and keep `/healthz` unhealthy/unavailable. Startup diagnostics may identify the failing setting or field but must not print goal contents, secrets, or database contents. Once ready, `/healthz` should report only the minimal ready status.

## Health checks and signal handling

Use the image health check above as a liveness/readiness probe against `/healthz`; the endpoint should be successful only after goal validation and database initialization complete. Docker `HEALTHCHECK` changes container health status but does not restart a failed process by itself, so deployment tooling should restart an exited container according to its policy.

Use exec-form `CMD` so Node receives SIGTERM directly as PID 1. The Fastify shutdown hook should stop accepting requests, wait for in-flight requests, and close SQLite cleanly on SIGTERM and SIGINT. Do not wrap startup in a shell script unless it uses `exec` to replace itself with Node. Keep shutdown bounded by the orchestrator's grace period.

## Example run command

This command binds only to loopback on the host; put the service behind the intended authenticated proxy or expose it on an explicitly trusted private interface. The host paths are examples and should be replaced with the operator's real files/directories.

```sh
docker run -d \
  --name goal-tracker-2027 \
  --restart unless-stopped \
  --read-only \
  --tmpfs /tmp:rw,noexec,nosuid,size=16m \
  --publish 127.0.0.1:3000:3000 \
  --mount type=bind,src=/srv/goal-tracker/2027/goals.json,dst=/run/config/goals.json,readonly \
  --mount type=volume,src=goal-tracker-2027-data,dst=/var/lib/goal-tracker \
  --env TRACKING_YEAR=2027 \
  --env TZ=America/Phoenix \
  goal-tracker:latest
```

The named volume must be provisioned with permissions for the image's non-root UID/GID before starting the container. The `--read-only` root filesystem is recommended hardening; confirm that the selected SQLite binding and any temporary-file behavior are compatible with the mounted data directory and `/tmp` tmpfs. Back up the persistent volume independently of the container image.

## Open implementation choices

- Select the SQLite binding based on maintenance status, Node LTS support, and target architecture; this proposal uses `better-sqlite3` only as the native-addon example.
- Decide whether the release pipeline pins a Node patch tag or immutable image digest and how it schedules base-image refreshes.
- Set the exact supported `TRACKING_YEAR` range in application config validation, consistent with the goal-file parser and date helpers.
- Add an explicit runtime shared-library install step only if the chosen SQLite addon needs libraries beyond those present in the slim base.
