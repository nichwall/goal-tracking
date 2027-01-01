#!/usr/bin/env python3
"""Repeat read-only requests against the Rust goal-tracker and summarize latency."""

from __future__ import annotations

import argparse
import concurrent.futures
import http.client
import math
import re
import statistics
import time
from collections import defaultdict
from urllib.parse import urlencode
from urllib.parse import urlsplit


def percentile(values: list[float], p: float) -> float:
    ordered = sorted(values)
    return ordered[max(0, math.ceil(p * len(ordered)) - 1)]


def request(
    base: str,
    path: str,
    timeout: float,
    method: str = "GET",
    body: str | None = None,
    extra_headers: dict[str, str] | None = None,
) -> tuple[float, int | None, str | None]:
    parsed = urlsplit(base)
    conn_type = http.client.HTTPSConnection if parsed.scheme == "https" else http.client.HTTPConnection
    port = parsed.port
    conn = conn_type(parsed.hostname, port, timeout=timeout)
    target = (parsed.path.rstrip("/") if parsed.path else "") + path
    started = time.perf_counter()
    try:
        headers = {"Connection": "close", "User-Agent": "goal-tracker-profile/1"}
        headers.update(extra_headers or {})
        conn.request(method, target, body=body, headers=headers)
        response = conn.getresponse()
        response.read()
        return (time.perf_counter() - started) * 1000, response.status, None
    except Exception as exc:  # report individual failures and continue collecting samples
        return (time.perf_counter() - started) * 1000, None, f"{type(exc).__name__}: {exc}"
    finally:
        conn.close()


def write_context(base: str, page_path: str, task_id: str, timeout: float) -> tuple[str, str, str]:
    parsed = urlsplit(base)
    conn_type = http.client.HTTPSConnection if parsed.scheme == "https" else http.client.HTTPConnection
    conn = conn_type(parsed.hostname, parsed.port, timeout=timeout)
    target = (parsed.path.rstrip("/") if parsed.path else "") + page_path
    try:
        conn.request("GET", target, headers={"Connection": "close", "User-Agent": "goal-tracker-profile/1"})
        response = conn.getresponse()
        html = response.read().decode("utf-8")
        if response.status != 200:
            raise RuntimeError(f"could not prepare write session: HTTP {response.status} for {page_path}")
        cookie_header = response.getheader("Set-Cookie", "")
        cookie = cookie_header.split(";", 1)[0]
        for form in re.finditer(r'<form\b[^>]*action="([^"]+)"[^>]*>(.*?)</form>', html, re.DOTALL):
            action, contents = form.groups()
            token = re.search(r'<input\b[^>]*name="_csrf"[^>]*value="([^"]+)"', contents)
            if task_id in action and token:
                return action, token.group(1), cookie
        raise RuntimeError(f"could not find CSRF form for task {task_id} on {page_path}")
    finally:
        conn.close()


def write_request(base: str, path: str, token: str, cookie: str, action: str, timeout: float) -> tuple[float, int | None, str | None]:
    origin = urlsplit(base)
    body = urlencode({"action": action, "_csrf": token})
    headers = {
        "Content-Type": "application/x-www-form-urlencoded",
        "Cookie": cookie,
        "Origin": f"{origin.scheme}://{origin.netloc}",
    }
    return request(base, path, timeout, "POST", body, headers)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default="http://127.0.0.1:3000", help="running Rust server URL")
    parser.add_argument("--year", type=int, default=2027, help="TRACKING_YEAR configured on the server")
    parser.add_argument("--iterations", type=int, default=20, help="requests per route")
    parser.add_argument("--concurrency", type=int, default=1, help="simultaneous requests")
    parser.add_argument("--timeout", type=float, default=10.0, help="per-request timeout in seconds")
    parser.add_argument("--include-writes", action="store_true", help="profile complete/clear POST pairs; use a disposable database")
    args = parser.parse_args()
    if args.iterations < 1 or args.concurrency < 1 or args.timeout <= 0:
        parser.error("iterations and concurrency must be positive; timeout must be greater than zero")
    if urlsplit(args.base_url).scheme not in {"http", "https"} or not urlsplit(args.base_url).hostname:
        parser.error("base-url must be an absolute http:// or https:// URL")

    # Keep these representative routes read-only and independent of the current date.
    routes = [
        ("health", "/healthz"),
        ("css", "/static/styles.css"),
        ("plan_json", "/api/plan"),
        ("completions_json", "/api/completions"),
        ("daily", f"/days/{args.year}-01-15"),
        ("daily_category", f"/days/{args.year}-01-15/categories/health"),
        ("weekly", f"/week/{args.year}-01-03"),
        ("year", "/year"),
        ("year_category", "/year/categories/health"),
        ("task_year", "/tasks/health-main/year"),
    ]
    write_routes: list[tuple[str, str, str, str]] = []
    if args.include_writes:
        write_routes = [
            ("post_task", f"/days/{args.year}-01-15", "walk-outdoors", f"/days/{args.year}-01-15/tasks/walk-outdoors"),
            ("post_category", f"/days/{args.year}-01-15/categories/health", "walk-outdoors", f"/days/{args.year}-01-15/categories/health/tasks/walk-outdoors"),
        ]
    samples: dict[str, list[float]] = defaultdict(list)
    statuses: dict[str, dict[int, int]] = defaultdict(lambda: defaultdict(int))
    failures: dict[str, list[str]] = defaultdict(list)
    jobs = [(name, path) for _ in range(args.iterations) for name, path in routes]

    def run_job(job: tuple[str, str]) -> tuple[str, float, int | None, str | None]:
        name, path = job
        elapsed, status, error = request(args.base_url, path, args.timeout)
        return name, elapsed, status, error

    wall_start = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.concurrency) as pool:
        for name, elapsed, status, error in pool.map(run_job, jobs):
            samples[name].append(elapsed)
            if status is not None:
                statuses[name][status] += 1
                if status < 200 or status >= 400:
                    failures[name].append(f"HTTP {status}")
            if error:
                failures[name].append(error)
    write_contexts: dict[str, tuple[str, str, str]] = {}
    if args.include_writes:
        for name, page_path, task_id, _ in write_routes:
            path, token, cookie = write_context(args.base_url, page_path, task_id, args.timeout)
            write_contexts[name] = (path, token, cookie)

        # Keep mutations serial even when read-only sampling uses concurrency.
        for _ in range(args.iterations):
            for name, _, _, _ in write_routes:
                path, token, cookie = write_contexts[name]
                for action in ("complete", "clear"):
                    label = f"{name}_{action}"
                    elapsed, status, error = write_request(args.base_url, path, token, cookie, action, args.timeout)
                    samples[label].append(elapsed)
                    if status is not None:
                        statuses[label][status] += 1
                        if status < 200 or status >= 400:
                            failures[label].append(f"HTTP {status}")
                    if error:
                        failures[label].append(error)
                    if action == "clear" and (status is None or status < 200 or status >= 400):
                        _, cleanup_status, cleanup_error = write_request(
                            args.base_url, path, token, cookie, "clear", args.timeout
                        )
                        if cleanup_error or cleanup_status is None or cleanup_status >= 400:
                            failures[label].append(
                                f"cleanup failed: {cleanup_error or f'HTTP {cleanup_status}'}"
                            )
    wall_seconds = time.perf_counter() - wall_start

    print(f"Rust API profile: {args.base_url} | {args.iterations} requests/route | concurrency {args.concurrency}")
    print("Client latency includes network and response-body transfer.")
    print(f"{'route':<20} {'n':>5} {'mean':>9} {'median':>9} {'p95':>9} {'max':>9} {'status':<18} failures")
    for name, _ in routes + [(f"{route}_{action}", "") for route, _, _, _ in write_routes for action in ("complete", "clear")]:
        values = samples[name]
        status_text = ",".join(f"{code}:{count}" for code, count in sorted(statuses[name].items())) or "none"
        print(f"{name:<20} {len(values):>5} {statistics.mean(values):>8.2f}ms {statistics.median(values):>8.2f}ms {percentile(values, .95):>8.2f}ms {max(values):>8.2f}ms {status_text:<18} {len(failures[name])}")
        if failures[name]:
            print(f"  errors: {'; '.join(failures[name][:3])}")
    total = len(jobs) + len(write_routes) * 2 * args.iterations
    print(f"Total: {total} requests in {wall_seconds:.2f}s ({total / wall_seconds:.1f} req/s)")
    print("For server phases, enable PROFILE_TIMINGS=1 and inspect matching PROFILE log lines.")
    return 1 if any(failures.values()) else 0


if __name__ == "__main__":
    raise SystemExit(main())
