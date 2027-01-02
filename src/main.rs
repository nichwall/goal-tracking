use axum::{
    extract::Request,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Form, Json, Router,
};
use chrono::{Datelike, NaiveDate};
use hmac::{Hmac, Mac};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    env, fs,
    net::SocketAddr,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender},
        Arc, RwLock,
    },
    thread,
    time::{Duration, Instant},
};
type HmacSha256 = Hmac<Sha256>;

#[derive(Clone, Default)]
struct RequestProfile {
    state_ns: Arc<AtomicU64>,
    build_ns: Arc<AtomicU64>,
}
tokio::task_local! { static REQUEST_PROFILE: RequestProfile; }

fn add_profile_time(target: fn(&RequestProfile) -> &AtomicU64, start: Instant) {
    let elapsed = start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    let _ = REQUEST_PROFILE.try_with(|p| target(p).fetch_add(elapsed, Ordering::Relaxed));
}
fn build_timed<T>(f: impl FnOnce() -> T) -> T {
    if REQUEST_PROFILE.try_with(|_| ()).is_err() {
        return f();
    }
    let start = Instant::now();
    let result = f();
    add_profile_time(|p| &p.build_ns, start);
    result
}
struct StateTimer(Option<Instant>);
impl StateTimer {
    fn start() -> Self {
        Self(REQUEST_PROFILE.try_with(|_| Instant::now()).ok())
    }
}
impl Drop for StateTimer {
    fn drop(&mut self) {
        if let Some(start) = self.0 {
            add_profile_time(|p| &p.state_ns, start);
        }
    }
}
struct BuildTimer(Option<Instant>);
impl BuildTimer {
    fn start() -> Self {
        Self(REQUEST_PROFILE.try_with(|_| Instant::now()).ok())
    }
}
impl Drop for BuildTimer {
    fn drop(&mut self) {
        if let Some(start) = self.0 {
            add_profile_time(|p| &p.build_ns, start);
        }
    }
}
async fn profile_request(req: Request, next: Next) -> Response {
    let enabled =
        env::var("PROFILE_TIMINGS").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !enabled {
        return next.run(req).await;
    }
    let method = req.method().to_string();
    let route = req.uri().path().to_string();
    let profile = RequestProfile::default();
    let start = Instant::now();
    let response = REQUEST_PROFILE.scope(profile.clone(), next.run(req)).await;
    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
    let state = profile.state_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0;
    let build = profile.build_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0;
    let state_pct = if elapsed > 0.0 {
        state / elapsed * 100.0
    } else {
        0.0
    };
    let build_pct = if elapsed > 0.0 {
        build / elapsed * 100.0
    } else {
        0.0
    };
    eprintln!("PROFILE method={method} route={route} status={} handler_ms={elapsed:.3} state_ms={state:.3} state_pct={state_pct:.1} build_ms={build:.3} build_pct={build_pct:.1}", response.status().as_u16());
    response
}

#[derive(Clone, Deserialize, Serialize)]
struct Plan {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    #[serde(rename = "planId")]
    plan_id: String,
    #[serde(rename = "trackingYear")]
    tracking_year: i32,
    #[serde(rename = "mainGoal")]
    main_goal: String,
    sections: Vec<Section>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Section {
    id: String,
    position: u8,
    category: String,
    tasks: Vec<Task>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Task {
    id: String,
    label: String,
    cell: u8,
    frequency: Frequency,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Frequency {
    Daily,
    OncePerYear,
    OncePerMonth,
    TwicePerMonth,
    TimesPerMonth { count: u32 },
    DaysOfWeek { days: Vec<String> },
}
#[derive(Clone)]
struct App {
    plan: Plan,
    plan_present: bool,
    goal_file: std::path::PathBuf,
    editing_enabled: bool,
    edit_draft: Arc<RwLock<Plan>>,
    completions: Arc<RwLock<CompletionState>>,
    persist_tx: SyncSender<()>,
    year: i32,
    secret: Arc<Vec<u8>>,
    timezone: chrono_tz::Tz,
}
impl App {
    fn today(&self) -> NaiveDate {
        chrono::Utc::now()
            .with_timezone(&self.timezone)
            .date_naive()
    }
}
#[derive(Deserialize)]
struct DateQuery {
    date: Option<String>,
}
#[derive(Deserialize)]
struct WeekQuery {
    date: Option<String>,
    #[serde(rename = "weekStart")]
    week_start: Option<String>,
}
#[derive(Deserialize)]
struct Mutation {
    action: String,
    _csrf: Option<String>,
}
#[derive(Deserialize)]
struct EditorMainForm {
    _csrf: Option<String>,
    plan_id: String,
    main_goal: String,
}
#[derive(Deserialize)]
struct EditorCategoryForm {
    _csrf: Option<String>,
    category: String,
    id: String,
    task_id_0: String,
    task_id_1: String,
    task_id_2: String,
    task_id_3: String,
    task_id_4: String,
    task_id_5: String,
    task_id_6: String,
    task_id_7: String,
    task_id_8: String,
    task_label_0: String,
    task_label_1: String,
    task_label_2: String,
    task_label_3: String,
    task_label_4: String,
    task_label_5: String,
    task_label_6: String,
    task_label_7: String,
    task_label_8: String,
    task_frequency_0: String,
    task_frequency_1: String,
    task_frequency_2: String,
    task_frequency_3: String,
    task_frequency_4: String,
    task_frequency_5: String,
    task_frequency_6: String,
    task_frequency_7: String,
    task_frequency_8: String,
    task_count_0: String,
    task_count_1: String,
    task_count_2: String,
    task_count_3: String,
    task_count_4: String,
    task_count_5: String,
    task_count_6: String,
    task_count_7: String,
    task_count_8: String,
    task_days_0: String,
    task_days_1: String,
    task_days_2: String,
    task_days_3: String,
    task_days_4: String,
    task_days_5: String,
    task_days_6: String,
    task_days_7: String,
    task_days_8: String,
}
#[derive(Deserialize)]
struct EditorSaveForm {
    _csrf: Option<String>,
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("Startup failed: {e}");
        std::process::exit(1);
    }
}
async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let year_raw = env::var("TRACKING_YEAR").map_err(|_| "TRACKING_YEAR is required")?;
    if year_raw.len() != 4 || !year_raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err("TRACKING_YEAR must be four digits".into());
    }
    let year: i32 = year_raw.parse()?;
    if !(1..=9999).contains(&year) {
        return Err("TRACKING_YEAR outside supported range".into());
    }
    let goal_file = env::var("GOAL_FILE").unwrap_or_else(|_| "/run/config/goals.json".into());
    let editing_enabled =
        env::var("ENABLE_GOAL_EDITING").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let (mut plan, plan_present) = match fs::read_to_string(&goal_file) {
        Ok(source) => {
            let plan: Plan = serde_json::from_str(&source)?;
            validate_plan(&plan, year)?;
            (plan, true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (empty_plan(year), false),
        Err(error) => return Err(Box::new(error)),
    };
    plan.sections.sort_by_key(|section| section.position);
    let local_database = env::var_os("DATABASE_PATH").is_some();
    let database_path =
        env::var("DATABASE_PATH").unwrap_or_else(|_| "/var/lib/goal-tracker/goals.sqlite".into());
    let database_parent = std::path::Path::new(&database_path)
        .parent()
        .unwrap_or(std::path::Path::new("."));
    if !database_parent.as_os_str().is_empty() {
        fs::create_dir_all(database_parent)?;
    }
    #[cfg(unix)]
    if !local_database {
        use std::os::unix::fs::PermissionsExt;
        if !database_parent.as_os_str().is_empty() {
            fs::set_permissions(database_parent, fs::Permissions::from_mode(0o700))?;
        }
    }
    let db = Connection::open(&database_path)?;
    #[cfg(unix)]
    if !local_database {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&database_path, fs::Permissions::from_mode(0o600))?;
    }
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS completions(task_id TEXT NOT NULL, completed_on TEXT NOT NULL, PRIMARY KEY(task_id,completed_on)); CREATE INDEX IF NOT EXISTS completions_date_idx ON completions(completed_on);")?;
    let completions = load_completions(&db)?;
    let completions = Arc::new(RwLock::new(completions));
    let persist_tx = start_persistence_worker(db, Arc::clone(&completions))?;
    let timezone = env::var("TZ").unwrap_or_else(|_| "UTC".into());
    let tz: chrono_tz::Tz = timezone
        .parse()
        .map_err(|_| "TZ must name a valid IANA timezone")?;
    let state = App {
        edit_draft: Arc::new(RwLock::new(plan.clone())),
        plan,
        plan_present,
        goal_file: std::path::PathBuf::from(goal_file),
        editing_enabled,
        completions,
        persist_tx,
        year,
        secret: Arc::new(rand_secret()),
        timezone: tz,
    };
    let app = Router::new()
        .route("/healthz", get(health))
        .route("/static/styles.css", get(styles))
        .route("/static/scroll-restoration.js", get(scroll_restoration))
        .route("/static/weekday-editor.js", get(weekday_editor))
        .route("/", get(home))
        .route("/days", get(days_query))
        .route("/days/:date", get(day))
        .route("/days/:date/categories/:section", get(day_category))
        .route("/days/:date/tasks/:task", post(mutate))
        .route(
            "/days/:date/categories/:section/tasks/:task",
            post(mutate_category),
        )
        .route("/year", get(year_page))
        .route("/year/categories/:section", get(year_category))
        .route("/tasks/:task/year", get(task_year))
        .route("/week", get(week_query))
        .route("/week/:start", get(week))
        .route("/api/plan", get(api_plan))
        .route("/api/completions", get(api_completions))
        .route("/edit", get(editor_start))
        .route("/edit/main", get(editor_main).post(editor_main_submit))
        .route(
            "/edit/categories/:position",
            get(editor_category).post(editor_category_submit),
        )
        .route("/edit/review", get(editor_review))
        .route("/edit/save", post(editor_save))
        .fallback(not_found)
        .layer(middleware::from_fn_with_state(state.clone(), require_plan))
        .layer(middleware::from_fn(profile_request))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], 3000))).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut terminate =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("install SIGTERM handler");
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
#[derive(Default)]
struct CompletionState {
    by_task: HashMap<String, BTreeSet<String>>,
    by_date: BTreeMap<String, HashSet<String>>,
    last_mutation: Option<Instant>,
}

impl CompletionState {
    fn insert(&mut self, task_id: String, completed_on: String) {
        self.by_task
            .entry(task_id.clone())
            .or_default()
            .insert(completed_on.clone());
        self.by_date
            .entry(completed_on)
            .or_default()
            .insert(task_id);
    }

    fn remove(&mut self, task_id: &str, completed_on: &str) {
        if let Some(days) = self.by_task.get_mut(task_id) {
            days.remove(completed_on);
            if days.is_empty() {
                self.by_task.remove(task_id);
            }
        }
        if let Some(tasks) = self.by_date.get_mut(completed_on) {
            tasks.remove(task_id);
            if tasks.is_empty() {
                self.by_date.remove(completed_on);
            }
        }
    }

    fn count(&self, task_id: &str, start: &str, end: &str) -> usize {
        self.by_task
            .get(task_id)
            .map(|days| days.range(start.to_owned()..=end.to_owned()).count())
            .unwrap_or(0)
    }

    fn first(&self, task_id: &str, start: &str, end: &str) -> Option<&str> {
        self.by_task
            .get(task_id)?
            .range(start.to_owned()..=end.to_owned())
            .next()
            .map(String::as_str)
    }

    fn last(&self, task_id: &str, start: &str, end: &str) -> Option<&str> {
        self.by_task
            .get(task_id)?
            .range(start.to_owned()..=end.to_owned())
            .next_back()
            .map(String::as_str)
    }

    fn day(&self, day: &str) -> impl Iterator<Item = &str> {
        self.by_date
            .get(day)
            .into_iter()
            .flat_map(|tasks| tasks.iter().map(String::as_str))
    }

    fn rows_between(&self, start: &str, end: &str) -> Vec<(String, String)> {
        self.by_date
            .range(start.to_owned()..=end.to_owned())
            .flat_map(|(day, tasks)| tasks.iter().map(move |task| (task.clone(), day.clone())))
            .collect()
    }

    fn rows(&self) -> impl Iterator<Item = (&str, &str)> {
        self.by_task
            .iter()
            .flat_map(|(task, days)| days.iter().map(move |day| (task.as_str(), day.as_str())))
    }

    fn mark_mutated(&mut self) {
        self.last_mutation = Some(Instant::now());
    }
}

fn load_completions(db: &Connection) -> rusqlite::Result<CompletionState> {
    let mut stmt = db.prepare("SELECT task_id, completed_on FROM completions")?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut completions = CompletionState::default();
    for row in rows {
        let (task_id, completed_on) = row?;
        completions.insert(task_id, completed_on);
    }
    Ok(completions)
}

fn start_persistence_worker(
    mut db: Connection,
    completions: Arc<RwLock<CompletionState>>,
) -> std::io::Result<SyncSender<()>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("completion-persistence".into())
        .spawn(move || loop {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(()) => continue,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let snapshot: Vec<_> = {
                        let state = completions.read().unwrap();
                        let Some(last_mutation) = state.last_mutation else {
                            continue;
                        };
                        if last_mutation.elapsed() < Duration::from_secs(2) {
                            continue;
                        }
                        state
                            .rows()
                            .map(|(task, day)| (task.to_owned(), day.to_owned()))
                            .collect()
                    };
                    if let Err(err) = write_completions(&mut db, &snapshot) {
                        eprintln!("Failed to persist completion snapshot: {err}");
                    }
                }
                // Process exit intentionally does not force a final write.
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        })?;
    Ok(tx)
}

fn write_completions(
    db: &mut Connection,
    completions: &[(String, String)],
) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    tx.execute("DELETE FROM completions", [])?;
    {
        let mut insert =
            tx.prepare("INSERT INTO completions(task_id, completed_on) VALUES (?, ?)")?;
        for (task_id, completed_on) in completions {
            insert.execute(params![task_id, completed_on])?;
        }
    }
    tx.commit()
}

fn validate_plan(p: &Plan, year: i32) -> Result<(), String> {
    if p.schema_version != 1
        || p.tracking_year != year
        || p.sections.len() != 8
        || p.main_goal.trim().is_empty()
        || p.plan_id.trim().is_empty()
    {
        return Err("Goal file validation failed: schemaVersion, trackingYear, mainGoal, planId, or sections".into());
    }
    let mut pos = HashSet::new();
    let mut ids = HashSet::new();
    let mut task_ids = HashSet::new();
    for s in &p.sections {
        if !(1..=8).contains(&s.position)
            || !pos.insert(s.position)
            || s.id.trim().is_empty()
            || !ids.insert(s.id.clone())
            || s.category.trim().is_empty()
            || s.tasks.is_empty()
            || s.tasks.len() > 9
        {
            return Err("Goal file validation failed: invalid section".into());
        }
        let mut cells = HashSet::new();
        for t in &s.tasks {
            if t.cell > 8
                || !cells.insert(t.cell)
                || !task_ids.insert(t.id.clone())
                || t.id.trim().is_empty()
                || t.label.trim().is_empty()
            {
                return Err("Goal file validation failed: invalid task".into());
            }
            if let Frequency::TimesPerMonth { count } = t.frequency {
                if count == 0 {
                    return Err(
                        "Goal file validation failed: frequency count must be a positive integer"
                            .into(),
                    );
                }
            }
            if let Frequency::DaysOfWeek { ref days } = t.frequency {
                if !valid_days(days) {
                    return Err("Goal file validation failed: weekday list must contain unique weekday names".into());
                }
            }
        }
        if !cells.contains(&0) {
            return Err("Goal file validation failed: section requires cell 0 task".into());
        }
    }
    if pos.len() != 8 {
        return Err("Goal file validation failed: section positions must be 1 through 8".into());
    }
    Ok(())
}
fn empty_plan(year: i32) -> Plan {
    Plan {
        schema_version: 1,
        plan_id: String::new(),
        tracking_year: year,
        main_goal: String::new(),
        sections: (1..=8)
            .map(|position| Section {
                id: format!("category-{position}"),
                position,
                category: String::new(),
                tasks: vec![Task {
                    id: String::new(),
                    label: String::new(),
                    cell: 0,
                    frequency: Frequency::Daily,
                }],
            })
            .collect(),
    }
}
fn rand_secret() -> Vec<u8> {
    let mut b = vec![0u8; 32];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut b);
    }
    b
}
async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({"status":"ready"}))
}
async fn require_plan(State(s): State<App>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    if s.plan_present
        || path == "/"
        || path == "/healthz"
        || path.starts_with("/static/")
        || path.starts_with("/edit")
    {
        next.run(req).await
    } else {
        no_goal_file_response(&s)
    }
}
async fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "Page not found.")
}
fn no_goal_file_response(s: &App) -> Response {
    let message = if s.editing_enabled {
        "No goal file is present. Create a plan in edit mode, then restart the server to load it."
    } else {
        "No goal file is present. Restart the server with edit mode enabled, or add a goals JSON file and restart the server."
    };
    let body = if s.editing_enabled {
        format!(
            "<section class='error-card'><span class='eyebrow'>Goal plan needed</span><h1>No goal file present</h1><p>{}</p><a class='button-link' href='/edit/main'>Open goal editor</a></section>",
            esc(message)
        )
    } else {
        format!(
            "<section class='error-card'><span class='eyebrow'>Goal plan needed</span><h1>No goal file present</h1><p>{}</p></section>",
            esc(message)
        )
    };
    let mut response = html_page("No goal file present", &body, HeaderMap::new());
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response
}
async fn styles() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("public/styles.css"),
    )
}
async fn scroll_restoration() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("public/scroll-restoration.js"),
    )
}
async fn weekday_editor() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("public/weekday-editor.js"),
    )
}
async fn home(State(s): State<App>) -> Response {
    if !s.plan_present {
        return if s.editing_enabled {
            Redirect::to("/edit/main").into_response()
        } else {
            no_goal_file_response(&s)
        };
    }
    let first = date(s.year, 1, 1);
    let last = date(s.year, 12, 31);
    let d = s.today().max(first).min(last);
    Redirect::temporary(&format!("/days/{d}")).into_response()
}
async fn days_query(State(s): State<App>, Query(q): Query<DateQuery>) -> Response {
    match q.date {
        Some(d) if parse_date(&d).is_some_and(|date| date.year() == s.year) => {
            Redirect::to(&format!("/days/{d}")).into_response()
        }
        _ => error(
            StatusCode::BAD_REQUEST,
            "Choose a valid date in this tracking year.",
        ),
    }
}
async fn day(State(s): State<App>, Path(ds): Path<String>, mut headers: HeaderMap) -> Response {
    let Some(d) = parse_date(&ds).filter(|d| d.year() == s.year) else {
        return error(
            StatusCode::BAD_REQUEST,
            "Choose a valid date in this tracking year.",
        );
    };
    let _build_timer = BuildTimer::start();
    if headers
        .get(header::COOKIE)
        .and_then(|x| x.to_str().ok())
        .and_then(cookie_nonce)
        .is_none()
    {
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("goal_csrf={}", random_nonce())).unwrap(),
        );
    }
    let rows = read_for_day(&s, &ds);
    let daily_count = due_counts(&s, &ds);
    let mut body = format!("<h1 class='visually-hidden'>Daily Grid · {}</h1>{}<p class='inline-total'><strong>{} / {}</strong> scheduled tasks done</p>", d.format("%A, %B %-d, %Y"), date_controls(&s, &ds), daily_count.1, daily_count.0);
    if s.year < s.today().year() {
        body.push_str("<p class='notice'>This tracking year is read-only.</p>");
    }
    let mut grid = vec!["<div class='board-cell empty-cell'></div>".to_string(); 81];
    grid[40] = format!("<div class='board-cell goal-cell'><span class='cell-kicker'>MAIN GOAL</span><strong>{}</strong></div>",esc(&s.plan.main_goal));
    for section in &s.plan.sections {
        let center = [30usize, 31, 32, 41, 50, 49, 48, 39][section.position as usize - 1];
        grid[center]=format!("<a class='board-cell category-cell' href='/days/{ds}/categories/{}'><strong>{}</strong><span>{} tasks</span></a>",enc(&section.id),esc(&section.category),section.tasks.len());
        let (br, bc) = section_block(section.position);
        for task in &section.tasks {
            let task_pos = row_order()
                .iter()
                .position(|cell| *cell == task.cell)
                .unwrap();
            let ix = (br * 3 + task_pos / 3) * 9 + bc * 3 + task_pos % 3;
            let done = rows.contains(&format!("{}|{}", task.id, ds));
            let token = csrf_token(
                &s,
                headers
                    .get(header::COOKIE)
                    .and_then(|x| x.to_str().ok())
                    .and_then(cookie_nonce),
            );
            grid[ix] = render_task_cell(
                task,
                &ds,
                done,
                &s,
                token.as_str(),
                &format!("/days/{ds}/tasks/{}", enc(&task.id)),
            );
        }
    }
    body.push_str("<div class='daily-desktop board'>");
    for cell in &grid {
        body.push_str(cell);
    }
    body.push_str(
        "</div><div class='daily-mobile daily-section-list' aria-label='Daily tasks by category'>",
    );
    body.push_str(&format!("<div class='daily-goal-banner'><span class='cell-kicker'>MAIN GOAL</span><strong>{}</strong></div>",esc(&s.plan.main_goal)));
    for section in &s.plan.sections {
        let (due, done) = section_due_counts(&s, &section.id, &ds);
        body.push_str(&format!("<section class='daily-list-section'><h2><a href='/days/{ds}/categories/{}'>{}</a><span>{done} / {due} due</span></h2><div class='daily-task-list'>",enc(&section.id),esc(&section.category)));
        for task in &section.tasks {
            let done = rows.contains(&format!("{}|{}", task.id, ds));
            let token = csrf_token(
                &s,
                headers
                    .get(header::COOKIE)
                    .and_then(|x| x.to_str().ok())
                    .and_then(cookie_nonce),
            );
            body.push_str(&render_task_cell(
                task,
                &ds,
                done,
                &s,
                &token,
                &format!("/days/{ds}/tasks/{}", enc(&task.id)),
            ));
        }
        body.push_str("</div></section>");
    }
    body.push_str("</div>");
    html_page(&format!("Daily goals · {ds}"), &body, headers)
}
async fn year_page(State(s): State<App>, headers: HeaderMap) -> Response {
    let body = build_timed(|| render_year_summary(&s));
    html_page(&format!("{} Year Summary", s.year), &body, headers)
}
async fn day_category(
    State(s): State<App>,
    Path((ds, section_id)): Path<(String, String)>,
    mut headers: HeaderMap,
) -> Response {
    let Some(_d) = parse_date(&ds).filter(|d| d.year() == s.year) else {
        return error(
            StatusCode::BAD_REQUEST,
            "Choose a valid date in this tracking year.",
        );
    };
    let Some(section) = s.plan.sections.iter().find(|x| x.id == section_id) else {
        return error(StatusCode::NOT_FOUND, "Category not found.");
    };
    if headers
        .get(header::COOKIE)
        .and_then(|x| x.to_str().ok())
        .and_then(cookie_nonce)
        .is_none()
    {
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("goal_csrf={}", random_nonce())).unwrap(),
        );
    }
    let _build_timer = BuildTimer::start();
    let done = read_for_day(&s, &ds);
    let (due_count, done_count) = section_due_counts(&s, &section.id, &ds);
    let mut body = format!("<div class='context-toolbar'><a class='back-link' href='/days/{ds}'>← Categories</a><h1>{}</h1></div><section class='page-toolbar' aria-label='Day navigation'>{}<p class='inline-total'><strong>{done_count} / {due_count}</strong> scheduled tasks done</p></section>", esc(&section.category), date_controls(&s, &ds));
    if s.year < s.today().year() {
        body.push_str("<p class='notice' role='status'><strong>Read-only year.</strong> Completion history is available to browse but cannot be changed.</p>");
    }
    body.push_str(&format!("<section><h2 class='visually-hidden'>Tasks in {}</h2><div class='board board-daily-section' role='group' aria-label='{} daily grid'>",esc(&section.category),esc(&section.category)));
    for cell in row_order() {
        if let Some(task) = section.tasks.iter().find(|t| t.cell == cell) {
            let is_done = done.contains(&format!("{}|{}", task.id, ds));
            let token = csrf_token(
                &s,
                headers
                    .get(header::COOKIE)
                    .and_then(|x| x.to_str().ok())
                    .and_then(cookie_nonce),
            );
            let url = format!(
                "/days/{ds}/categories/{}/tasks/{}",
                enc(&section.id),
                enc(&task.id)
            );
            body.push_str(&render_task_cell(task, &ds, is_done, &s, &token, &url));
        } else {
            body.push_str("<div class='board-cell empty-cell'></div>");
        }
    }
    body.push_str("</div></section>");
    html_page(&format!("{} · {ds}", section.category), &body, headers)
}
async fn year_category(
    State(s): State<App>,
    Path(section_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(section) = s.plan.sections.iter().find(|x| x.id == section_id) else {
        return error(StatusCode::NOT_FOUND, "Category not found.");
    };
    let body = build_timed(|| {
        format!("<div class='context-toolbar'><a class='back-link' href='/year'>← Year Summary</a><h1>{}</h1><span class='context-year'>{}</span></div><section><h2 class='visually-hidden'>Annual task summaries</h2>{}</section>",esc(&section.category),s.year,render_year_board(&s,section,"year-section",&format!("{} annual task grid",section.category)))
    });
    html_page(
        &format!("{} · {} Summary", section.category, s.year),
        &body,
        headers,
    )
}
async fn task_year(
    State(s): State<App>,
    Path(task_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(section) = s
        .plan
        .sections
        .iter()
        .find(|sec| sec.tasks.iter().any(|t| t.id == task_id))
    else {
        return error(StatusCode::NOT_FOUND, "Task not found.");
    };
    let task = section.tasks.iter().find(|t| t.id == task_id).unwrap();
    let body = build_timed(|| render_task_year(&s, section, task));
    html_page(
        &format!("{} · {} details", task.label, s.year),
        &body,
        headers,
    )
}
async fn week_query(State(s): State<App>, Query(q): Query<WeekQuery>) -> Response {
    if let Some(value) = q.week_start {
        if let Some(d) = parse_date(&value) {
            if d.weekday().num_days_from_sunday() == 0 {
                return Redirect::to(&format!("/week/{d}")).into_response();
            }
        }
    }
    let Some(value) = q.date else {
        let date = s.today().max(date(s.year, 1, 1)).min(date(s.year, 12, 31));
        let start = date - chrono::Duration::days(date.weekday().num_days_from_sunday() as i64);
        return Redirect::to(&format!("/week/{start}")).into_response();
    };
    let Some(d) = parse_date(&value) else {
        return error(
            StatusCode::BAD_REQUEST,
            "Choose a valid date to select its week.",
        );
    };
    let start = d - chrono::Duration::days(d.weekday().num_days_from_sunday() as i64);
    Redirect::to(&format!("/week/{start}")).into_response()
}
async fn week(State(s): State<App>, Path(start): Path<String>, headers: HeaderMap) -> Response {
    let Some(d) = parse_date(&start) else {
        return error(StatusCode::BAD_REQUEST, "Choose a valid week start.");
    };
    if d.weekday().num_days_from_sunday() != 0 {
        return error(StatusCode::BAD_REQUEST, "Choose a valid Sunday week start.");
    }
    let end = d + chrono::Duration::days(6);
    if end.year() < s.year || d.year() > s.year {
        return error(
            StatusCode::BAD_REQUEST,
            "Choose a week that intersects this tracking year.",
        );
    }
    let _build_timer = BuildTimer::start();
    let first = date(s.year, 1, 1);
    let last = date(s.year, 12, 31);
    let mut options = String::new();
    let mut option_start =
        first - chrono::Duration::days(first.weekday().num_days_from_sunday() as i64);
    while option_start <= last {
        let option_end = option_start + chrono::Duration::days(6);
        options.push_str(&format!(
            "<option value='{option_start}'{}>{} – {}</option>",
            if option_start == d { " selected" } else { "" },
            option_start.format("%b %-d"),
            option_end.format("%b %-d")
        ));
        option_start += chrono::Duration::days(7);
    }
    let previous = d - chrono::Duration::days(7);
    let next = d + chrono::Duration::days(7);
    let previous_link = if previous + chrono::Duration::days(6) >= first {
        format!("<a class='round-link' href='/week/{previous}'>← Previous week</a>")
    } else {
        "<span class='round-link disabled' aria-disabled='true'>← Previous week</span>".into()
    };
    let next_link = if next <= last {
        format!("<a class='round-link' href='/week/{next}'>Next week →</a>")
    } else {
        "<span class='round-link disabled' aria-disabled='true'>Next week →</span>".into()
    };
    let weekly_counts = {
        let _state_timer = StateTimer::start();
        let completions = s.completions.read().unwrap();
        let week_start = d.to_string();
        let week_end = end.to_string();
        s.plan
            .sections
            .iter()
            .map(|sec| {
                let t = sec.tasks.iter().find(|t| t.cell == 0).unwrap();
                completions.count(&t.id, &week_start, &week_end) as i64
            })
            .collect::<Vec<_>>()
    };
    let mut body=format!("<h1 class='visually-hidden'>Weekly Summary</h1><section class='weekly-toolbar' aria-label='Week navigation'><form class='week-picker' method='get' action='/week'><label for='week-start'>Choose a week</label><select id='week-start' name='weekStart'>{options}</select><button type='submit'>Go</button></form><nav class='week-nav' aria-label='Week navigation'>{previous_link}{next_link}</nav></section><div class='weekly-table-wrap'><table class='weekly-table'><caption class='visually-hidden'>Cell 0 main task completion counts for the selected week</caption><thead><tr><th scope='col'>Main task</th><th scope='col'>Times this week</th></tr></thead><tbody>");
    for (sec, n) in s.plan.sections.iter().zip(weekly_counts) {
        let t = sec.tasks.iter().find(|t| t.cell == 0).unwrap();
        body.push_str(&format!(
            "<tr><th scope='row'>{}</th><td><strong class='week-count' aria-label='{n} completion{}'>{n}</strong></td></tr>",
            esc(&t.label),
            if n==1{""}else{"s"}
        ))
    }
    body.push_str("</tbody></table></div>");
    html_page("Weekly summary", &body, headers)
}
async fn api_plan(State(s): State<App>) -> Json<Plan> {
    Json(s.plan)
}
async fn editor_start(State(s): State<App>) -> Response {
    if !s.editing_enabled {
        return error(StatusCode::NOT_FOUND, "Page not found.");
    }
    Redirect::to("/edit/main").into_response()
}
async fn editor_main(State(s): State<App>, headers: HeaderMap) -> Response {
    if !s.editing_enabled {
        return error(StatusCode::NOT_FOUND, "Page not found.");
    }
    let plan = s.edit_draft.read().unwrap().clone();
    let (headers, csrf) = editor_headers(&s, headers);
    let body = format!(
        "<section class='editor-wrap'><span class='eyebrow'>Goal setup · Step 1 of 10</span><h1>Your main goal</h1><p class='lede'>Set the goal at the center of your year grid.</p><form class='editor-form' method='post' action='/edit/main'><input type='hidden' name='_csrf' value='{csrf}'><label>Plan ID<input name='plan_id' required maxlength='120' value='{}'></label><label>Main goal<textarea name='main_goal' required rows='3' maxlength='500'>{}</textarea></label><div class='editor-actions'><button type='submit'>Save and continue</button></div></form></section>",
        esc(&plan.plan_id), esc(&plan.main_goal)
    );
    html_page("Edit goals · Main goal", &body, headers)
}
async fn editor_main_submit(
    State(s): State<App>,
    headers: HeaderMap,
    Form(form): Form<EditorMainForm>,
) -> Response {
    if !s.editing_enabled {
        return error(StatusCode::NOT_FOUND, "Page not found.");
    }
    if !editor_request_ok(&s, &headers, &form._csrf) {
        return editor_security_error(&headers);
    }
    if form.plan_id.trim().is_empty() || form.main_goal.trim().is_empty() {
        return error(StatusCode::BAD_REQUEST, "Enter a plan ID and a main goal.");
    }
    {
        let mut draft = s.edit_draft.write().unwrap();
        draft.plan_id = form.plan_id;
        draft.main_goal = form.main_goal;
    }
    Redirect::to("/edit/categories/1").into_response()
}
async fn editor_category(
    State(s): State<App>,
    Path(position): Path<u8>,
    headers: HeaderMap,
) -> Response {
    if !s.editing_enabled {
        return error(StatusCode::NOT_FOUND, "Page not found.");
    }
    if !(1..=8).contains(&position) {
        return error(StatusCode::NOT_FOUND, "Category not found.");
    }
    let draft = s.edit_draft.read().unwrap();
    let section = draft
        .sections
        .iter()
        .find(|x| x.position == position)
        .unwrap();
    let mut fields = String::new();
    for cell in 0..=8 {
        let task = section.tasks.iter().find(|task| task.cell == cell);
        let id = task.map(|x| x.id.as_str()).unwrap_or("");
        let label = task.map(|x| x.label.as_str()).unwrap_or("");
        let (frequency, count, days) = task
            .map(|task| frequency_editor_values(&task.frequency))
            .unwrap_or(("daily", "".into(), "".into()));
        let chosen: HashSet<_> = days.split(',').collect();
        let day_picker = WEEKDAYS.iter().map(|day| format!("<label><input type='checkbox' class='weekday-choice' value='{day}' {}>{}</label>", if chosen.contains(day) { "checked" } else { "" }, title_day(day))).collect::<String>();
        fields.push_str(&format!(
            "<fieldset class='editor-task'><legend>{}</legend><label>Task label<input name='task_label_{cell}' maxlength='300' value='{}' {}></label><input type='hidden' name='task_id_{cell}' value='{}'><label>Frequency<select class='task-frequency' name='task_frequency_{cell}'>{}</select></label><label class='frequency-count'>Times per month<input type='number' name='task_count_{cell}' min='1' max='1000' value='{}'></label><input type='hidden' class='weekday-values' name='task_days_{cell}' value='{}'><div class='weekday-picker'><span>Days of week</span><div>{}</div></div></fieldset>",
            if cell == 0 { "Main task · center cell".to_string() } else { format!("Task cell {cell} · optional") },
            esc(label), if cell == 0 { "required" } else { "" }, esc(id), frequency_options(frequency), esc(&count), esc(&days), day_picker
        ));
    }
    let (headers, csrf) = editor_headers(&s, headers);
    let back = if position == 1 {
        "/edit/main".to_string()
    } else {
        format!("/edit/categories/{}", position - 1)
    };
    let body = format!(
        "<section class='editor-wrap'><span class='eyebrow'>Goal setup · Step {} of 10</span><h1>Category {position}</h1><p class='lede'>Add a category and its tasks. Leave optional task labels empty to keep those cells empty.</p><form class='editor-form' method='post' action='/edit/categories/{position}'><input type='hidden' name='_csrf' value='{csrf}'><label>Category label<input name='category' maxlength='200' required value='{}'></label><input type='hidden' name='id' value='{}'>{fields}<div class='editor-actions'><a class='round-link' href='{back}'>Back</a><button type='submit'>{}</button></div></form><script src='/static/weekday-editor.js' defer></script></section>",
        position + 1, esc(&section.category), esc(&section.id), if position == 8 { "Review plan" } else { "Save and continue" }
    );
    html_page("Edit goals · Category", &body, headers)
}
async fn editor_category_submit(
    State(s): State<App>,
    Path(position): Path<u8>,
    headers: HeaderMap,
    Form(form): Form<EditorCategoryForm>,
) -> Response {
    if !s.editing_enabled {
        return error(StatusCode::NOT_FOUND, "Page not found.");
    }
    if !(1..=8).contains(&position) {
        return error(StatusCode::NOT_FOUND, "Category not found.");
    }
    if !editor_request_ok(&s, &headers, &form._csrf) {
        return editor_security_error(&headers);
    }
    let task_ids = [
        &form.task_id_0,
        &form.task_id_1,
        &form.task_id_2,
        &form.task_id_3,
        &form.task_id_4,
        &form.task_id_5,
        &form.task_id_6,
        &form.task_id_7,
        &form.task_id_8,
    ];
    let task_labels = [
        &form.task_label_0,
        &form.task_label_1,
        &form.task_label_2,
        &form.task_label_3,
        &form.task_label_4,
        &form.task_label_5,
        &form.task_label_6,
        &form.task_label_7,
        &form.task_label_8,
    ];
    let task_frequencies = [
        &form.task_frequency_0,
        &form.task_frequency_1,
        &form.task_frequency_2,
        &form.task_frequency_3,
        &form.task_frequency_4,
        &form.task_frequency_5,
        &form.task_frequency_6,
        &form.task_frequency_7,
        &form.task_frequency_8,
    ];
    let task_counts = [
        &form.task_count_0,
        &form.task_count_1,
        &form.task_count_2,
        &form.task_count_3,
        &form.task_count_4,
        &form.task_count_5,
        &form.task_count_6,
        &form.task_count_7,
        &form.task_count_8,
    ];
    let task_days = [
        &form.task_days_0,
        &form.task_days_1,
        &form.task_days_2,
        &form.task_days_3,
        &form.task_days_4,
        &form.task_days_5,
        &form.task_days_6,
        &form.task_days_7,
        &form.task_days_8,
    ];
    if form.category.trim().is_empty() || task_labels[0].trim().is_empty() {
        return error(
            StatusCode::BAD_REQUEST,
            "Enter a category and its required main task.",
        );
    }
    let mut tasks = Vec::new();
    for cell in 0..9 {
        let label = task_labels[cell].trim();
        if label.is_empty() {
            continue;
        }
        let frequency = match parse_editor_frequency(
            task_frequencies[cell],
            task_counts[cell],
            task_days[cell],
        ) {
            Some(frequency) => frequency,
            None => {
                return error(
                    StatusCode::BAD_REQUEST,
                    "Choose a valid frequency and positive monthly count.",
                )
            }
        };
        let id = if task_ids[cell].trim().is_empty() {
            editor_id(&form.id, label)
        } else {
            task_ids[cell].clone()
        };
        tasks.push(Task {
            id,
            label: label.to_string(),
            cell: cell as u8,
            frequency,
        });
    }
    let mut draft = s.edit_draft.write().unwrap();
    let Some(section) = draft.sections.iter_mut().find(|x| x.position == position) else {
        return error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The draft plan is unavailable.",
        );
    };
    section.id = if form.id.trim().is_empty() {
        editor_id("category", &form.category)
    } else {
        form.id
    };
    section.category = form.category.trim().to_string();
    section.tasks = tasks;
    drop(draft);
    if position == 8 {
        Redirect::to("/edit/review").into_response()
    } else {
        Redirect::to(&format!("/edit/categories/{}", position + 1)).into_response()
    }
}
async fn editor_review(State(s): State<App>, headers: HeaderMap) -> Response {
    if !s.editing_enabled {
        return error(StatusCode::NOT_FOUND, "Page not found.");
    }
    let plan = s.edit_draft.read().unwrap().clone();
    let (headers, csrf) = editor_headers(&s, headers);
    let mut summary = format!(
        "<p><strong>Main goal:</strong> {}</p><ol class='editor-review-list'>",
        esc(&plan.main_goal)
    );
    for section in &plan.sections {
        summary.push_str(&format!("<li><strong>{}</strong><span>{} tasks</span><a href='/edit/categories/{}'>Edit</a></li>", esc(&section.category), section.tasks.len(), section.position));
    }
    summary.push_str("</ol>");
    let body = format!(
        "<section class='editor-wrap'><span class='eyebrow'>Goal setup · Step 10 of 10</span><h1>Review your plan</h1><p class='lede'>Saving replaces the mounted JSON file. Restart the container to load this plan into the tracker.</p>{summary}<form method='post' action='/edit/save'><input type='hidden' name='_csrf' value='{csrf}'><div class='editor-actions'><a class='round-link' href='/edit/categories/8'>Back</a><button type='submit'>Validate and save plan</button></div></form></section>"
    );
    html_page("Edit goals · Review", &body, headers)
}
async fn editor_save(
    State(s): State<App>,
    headers: HeaderMap,
    Form(form): Form<EditorSaveForm>,
) -> Response {
    if !s.editing_enabled {
        return error(StatusCode::NOT_FOUND, "Page not found.");
    }
    if !editor_request_ok(&s, &headers, &form._csrf) {
        return editor_security_error(&headers);
    }
    let plan = s.edit_draft.read().unwrap().clone();
    if let Err(message) = validate_plan(&plan, s.year) {
        let body = format!("<section class='editor-wrap'><span class='eyebrow'>Plan not saved</span><h1>Fix the plan before saving</h1><p class='notice'>{}</p><a class='button-link' href='/edit/main'>Return to editor</a></section>", esc(&message));
        return html_page("Edit goals · Validation error", &body, headers);
    }
    if atomic_write_plan(&s.goal_file, &plan).is_err() {
        let body = "<section class='editor-wrap'><span class='eyebrow'>Plan not saved</span><h1>Could not write the goals file</h1><p class='notice'>Check that the mounted config directory is writable by the goal-tracker process, then try again.</p><a class='button-link' href='/edit/review'>Return to review</a></section>";
        return html_page("Edit goals · Save error", body, headers);
    }
    let body = "<section class='editor-wrap'><span class='eyebrow'>Plan saved</span><h1>Your goals file is updated</h1><p class='lede'>Restart the container to load the new plan. The tracker is still using the plan that was loaded at startup.</p><a class='button-link' href='/edit/main'>Continue editing</a></section>";
    html_page("Edit goals · Saved", body, headers)
}
fn editor_headers(s: &App, mut headers: HeaderMap) -> (HeaderMap, String) {
    let cookie_nonce = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(cookie_nonce)
        .filter(|nonce| valid_nonce(nonce));
    let nonce = cookie_nonce
        .map(str::to_string)
        .unwrap_or_else(random_nonce);
    if cookie_nonce.is_none() {
        headers.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("goal_csrf={nonce}")).unwrap(),
        );
    }
    let csrf = csrf_token(s, Some(&nonce));
    (headers, csrf)
}
fn editor_request_ok(s: &App, headers: &HeaderMap, token: &Option<String>) -> bool {
    same_origin(headers) && check_csrf(s, headers, token)
}
fn editor_security_error(headers: &HeaderMap) -> Response {
    let mut response = error(
        StatusCode::FORBIDDEN,
        "This form expired or failed its security check. Reload the page and try again.",
    );
    let has_valid_cookie = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(cookie_nonce)
        .is_some_and(valid_nonce);
    if has_valid_cookie {
        // `error` builds a page without request headers and therefore creates
        // a new CSRF cookie. Keep the submitted request's cookie instead, so
        // a reload can render a token bound to the cookie already in the jar.
        response.headers_mut().remove(header::SET_COOKIE);
    }
    response
}
fn frequency_editor_values(frequency: &Frequency) -> (&'static str, String, String) {
    match frequency {
        Frequency::Daily => ("daily", String::new(), String::new()),
        Frequency::OncePerYear => ("oncePerYear", String::new(), String::new()),
        Frequency::OncePerMonth => ("oncePerMonth", String::new(), String::new()),
        Frequency::TwicePerMonth => ("twicePerMonth", String::new(), String::new()),
        Frequency::TimesPerMonth { count } => ("timesPerMonth", count.to_string(), String::new()),
        Frequency::DaysOfWeek { days } => {
            ("daysOfWeek", String::new(), ordered_days(days).join(","))
        }
    }
}
fn frequency_options(selected: &str) -> String {
    [
        ("daily", "Daily"),
        ("oncePerYear", "Once per year"),
        ("oncePerMonth", "Once per month"),
        ("twicePerMonth", "Twice per month"),
        ("timesPerMonth", "Times per month"),
        ("daysOfWeek", "Days of week"),
    ]
    .iter()
    .map(|(value, label)| {
        format!(
            "<option value='{value}' {}>{label}</option>",
            if *value == selected { "selected" } else { "" }
        )
    })
    .collect()
}
fn parse_editor_frequency(value: &str, count: &str, days: &str) -> Option<Frequency> {
    match value {
        "daily" => Some(Frequency::Daily),
        "oncePerYear" => Some(Frequency::OncePerYear),
        "oncePerMonth" => Some(Frequency::OncePerMonth),
        "twicePerMonth" => Some(Frequency::TwicePerMonth),
        "timesPerMonth" => count
            .parse::<u32>()
            .ok()
            .filter(|count| *count > 0)
            .map(|count| Frequency::TimesPerMonth { count }),
        "daysOfWeek" => {
            let names = if days.trim().is_empty() {
                Vec::new()
            } else {
                days.split(',').map(str::trim).map(str::to_string).collect()
            };
            valid_days(&names).then_some(Frequency::DaysOfWeek {
                days: ordered_days(&names),
            })
        }
        _ => None,
    }
}
const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
fn valid_days(days: &[String]) -> bool {
    !days.is_empty()
        && days.iter().all(|day| WEEKDAYS.contains(&day.as_str()))
        && days.iter().collect::<HashSet<_>>().len() == days.len()
}
fn ordered_days(days: &[String]) -> Vec<String> {
    WEEKDAYS
        .iter()
        .filter(|day| days.iter().any(|selected| selected == **day))
        .map(|day| (*day).to_string())
        .collect()
}
fn is_due(frequency: &Frequency, date: NaiveDate) -> bool {
    match frequency {
        Frequency::Daily => true,
        Frequency::DaysOfWeek { days } => days
            .iter()
            .any(|day| WEEKDAYS[date.weekday().num_days_from_monday() as usize] == day),
        _ => false,
    }
}
fn quota_date_is_upcoming(
    frequency: &Frequency,
    date: NaiveDate,
    today: NaiveDate,
    period_count: i64,
) -> bool {
    !matches!(frequency, Frequency::Daily | Frequency::DaysOfWeek { .. })
        && date >= today
        && period_count < quota_target(frequency) as i64
}
fn title_day(day: &str) -> String {
    let mut chars = day.chars();
    chars
        .next()
        .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
        .unwrap_or_default()
}
fn year_due_count(s: &App, frequency: &Frequency) -> i64 {
    (1..=12)
        .map(|month| month_due_count(s, frequency, month))
        .sum()
}
fn month_due_count(s: &App, frequency: &Frequency, month: u32) -> i64 {
    (1..=month_days(s.year, month))
        .map(|day| date(s.year, month, day))
        .filter(|date| is_due(frequency, *date))
        .count() as i64
}
fn editor_id(prefix: &str, label: &str) -> String {
    fn slug(text: &str) -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .split('-')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
    }
    let prefix = slug(prefix);
    let label = slug(label);
    format!(
        "{}-{}",
        if prefix.is_empty() { "goal" } else { &prefix },
        if label.is_empty() { "item" } else { &label }
    )
}
fn atomic_write_plan(path: &std::path::Path, plan: &Plan) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        random_nonce()
    ));
    let bytes = serde_json::to_vec_pretty(plan).map_err(std::io::Error::other)?;
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        use std::io::Write;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
async fn api_completions(State(s): State<App>) -> Json<Vec<(String, String)>> {
    let _state_timer = StateTimer::start();
    let start = date(s.year, 1, 1).to_string();
    let end = date(s.year, 12, 31).to_string();
    let mut rows = s.completions.read().unwrap().rows_between(&start, &end);
    rows.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    Json(rows)
}
async fn mutate(
    State(s): State<App>,
    Path((ds, id)): Path<(String, String)>,
    headers: HeaderMap,
    Form(m): Form<Mutation>,
) -> Response {
    let Some(d) = parse_date(&ds).filter(|d| d.year() == s.year) else {
        return error(
            StatusCode::BAD_REQUEST,
            "Choose a valid date in this tracking year.",
        );
    };
    let Some(task) = s
        .plan
        .sections
        .iter()
        .flat_map(|x| x.tasks.iter())
        .find(|t| t.id == id)
    else {
        return error(StatusCode::NOT_FOUND, "Task not found.");
    };
    if !same_origin(&headers) || !check_csrf(&s, &headers, &m._csrf) {
        return error(
            StatusCode::FORBIDDEN,
            "This form expired or failed its security check. Reload the page and try again.",
        );
    }
    if m.action != "complete" && m.action != "clear" {
        return error(StatusCode::BAD_REQUEST, "Invalid completion action.");
    }
    if s.year < s.today().year() {
        return error(StatusCode::FORBIDDEN, "This tracking year is read-only.");
    }
    let _state_timer = StateTimer::start();
    let mut completions = s.completions.write().unwrap();
    if m.action == "complete" {
        completions.insert(task.id.clone(), ds.clone());
    } else {
        completions.remove(&task.id, &ds);
    }
    completions.mark_mutated();
    drop(completions);
    let _ = s.persist_tx.try_send(());
    let _ = d;
    Redirect::to(&format!("/days/{ds}")).into_response()
}
async fn mutate_category(
    State(s): State<App>,
    Path((ds, section_id, id)): Path<(String, String, String)>,
    headers: HeaderMap,
    Form(m): Form<Mutation>,
) -> Response {
    let Some(d) = parse_date(&ds).filter(|d| d.year() == s.year) else {
        return error(
            StatusCode::BAD_REQUEST,
            "Choose a valid date in this tracking year.",
        );
    };
    let Some(section) = s.plan.sections.iter().find(|x| x.id == section_id) else {
        return error(StatusCode::NOT_FOUND, "Category not found.");
    };
    let Some(task) = section.tasks.iter().find(|t| t.id == id) else {
        return error(StatusCode::NOT_FOUND, "Task not found in this category.");
    };
    if !same_origin(&headers) || !check_csrf(&s, &headers, &m._csrf) {
        return error(
            StatusCode::FORBIDDEN,
            "This form expired or failed its security check. Reload the page and try again.",
        );
    }
    if m.action != "complete" && m.action != "clear" {
        return error(StatusCode::BAD_REQUEST, "Invalid completion action.");
    }
    if s.year < s.today().year() {
        return error(StatusCode::FORBIDDEN, "This tracking year is read-only.");
    }
    let _state_timer = StateTimer::start();
    let mut completions = s.completions.write().unwrap();
    if m.action == "complete" {
        completions.insert(task.id.clone(), ds.clone());
    } else {
        completions.remove(&task.id, &ds);
    }
    completions.mark_mutated();
    drop(completions);
    let _ = s.persist_tx.try_send(());
    let _ = d;
    Redirect::to(&format!("/days/{ds}/categories/{}", enc(&section_id))).into_response()
}
fn read_for_day(s: &App, d: &str) -> HashSet<String> {
    let _state_timer = StateTimer::start();
    s.completions
        .read()
        .unwrap()
        .day(d)
        .map(|id| format!("{id}|{d}"))
        .collect()
}
fn section_center_index(position: u8) -> usize {
    [30usize, 31, 32, 41, 50, 49, 48, 39][position as usize - 1]
}
fn mobile_section_index(position: u8) -> usize {
    row_order().iter().position(|x| *x == position).unwrap()
}
fn completion_count(s: &App, task: &Task, start: NaiveDate, end: NaiveDate) -> i64 {
    let _state_timer = StateTimer::start();
    let start = start.to_string();
    let end = end.to_string();
    s.completions.read().unwrap().count(&task.id, &start, &end) as i64
}
fn section_due_counts(s: &App, section_id: &str, day: &str) -> (usize, usize) {
    let Some(section) = s.plan.sections.iter().find(|x| x.id == section_id) else {
        return (0, 0);
    };
    let completed = read_for_day(s, day);
    let daily: Vec<_> = section
        .tasks
        .iter()
        .filter(|t| is_due(&t.frequency, parse_date(day).unwrap()))
        .collect();
    (
        daily.len(),
        daily
            .iter()
            .filter(|t| completed.contains(&format!("{}|{day}", t.id)))
            .count(),
    )
}
fn due_counts(s: &App, day: &str) -> (usize, usize) {
    let total = s
        .plan
        .sections
        .iter()
        .map(|sec| section_due_counts(s, &sec.id, day).0)
        .sum();
    let done = s
        .plan
        .sections
        .iter()
        .map(|sec| section_due_counts(s, &sec.id, day).1)
        .sum();
    (total, done)
}
fn date_controls(s: &App, day: &str) -> String {
    let d = parse_date(day).unwrap();
    let first = date(s.year, 1, 1);
    let last = date(s.year, 12, 31);
    let previous = if d > first {
        format!("<a class=\"round-link\" href=\"/days/{}\" aria-label=\"Previous day\">← <span>Previous</span></a>", d - chrono::Duration::days(1))
    } else {
        "<span class=\"round-link disabled\" aria-disabled=\"true\">← <span>Previous</span></span>"
            .into()
    };
    let today = s.today();
    let today_link = if today.year() == s.year {
        format!("<a class=\"round-link\" href=\"/days/{today}\">Today</a>")
    } else {
        String::new()
    };
    let next = if d < last {
        format!("<a class=\"round-link\" href=\"/days/{}\" aria-label=\"Next day\"><span>Next</span> →</a>", d + chrono::Duration::days(1))
    } else {
        "<span class=\"round-link disabled\" aria-disabled=\"true\"><span>Next</span> →</span>"
            .into()
    };
    format!("<div class=\"date-tools\"><div class=\"day-links\">{previous}{today_link}{next}</div><form class=\"date-picker\" method=\"get\" action=\"/days\"><label for=\"selected-date\">Go to date</label><input id=\"selected-date\" type=\"date\" name=\"date\" value=\"{day}\" min=\"{first}\" max=\"{last}\" required><button type=\"submit\">Go</button></form></div>")
}
fn month_name(month: u32) -> &'static str {
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][month as usize - 1]
}
fn percent(done: i64, total: i64) -> i64 {
    if total <= 0 {
        0
    } else {
        (done * 100 + total / 2) / total
    }
}
fn year_task_cell(s: &App, task: &Task) -> String {
    let year_start = date(s.year, 1, 1);
    let year_end = date(s.year, 12, 31);
    let url = format!("/tasks/{}/year", enc(&task.id));
    let (summary, detail, months) = match task.frequency.clone() {
        Frequency::Daily => {
            let due = year_due_count(s, &task.frequency);
            let done = completion_count(s, task, year_start, year_end);
            let mut statuses = Vec::new();
            for m in 1..=12 {
                let a = date(s.year, m, 1);
                let b = date(s.year, m, month_days(s.year, m));
                let count = completion_count(s, task, a, b);
                let total = month_due_count(s, &task.frequency, m);
                let state = if count == total {
                    "met"
                } else if b < s.today() {
                    "missed"
                } else {
                    "future"
                };
                statuses.push((
                    state,
                    format!(
                        "{}: {} of {} completed; {}",
                        month_name(m),
                        count,
                        total,
                        state
                    ),
                ));
            }
            (
                format!("{} / {}", done, due),
                format!("{}% complete", percent(done, due)),
                statuses,
            )
        }
        Frequency::OncePerYear => {
            let count = completion_count(s, task, year_start, year_end);
            let text = if count > 0 {
                format!(
                    "Complete {}",
                    first_completion_date(s, task, year_start, year_end)
                        .unwrap()
                        .format("%b %-d")
                )
            } else if s.today() > year_end {
                "Missed".into()
            } else {
                "Open".into()
            };
            (format!("{} / 1", i64::from(count > 0)), text, Vec::new())
        }
        Frequency::DaysOfWeek { .. } => {
            let due = year_due_count(s, &task.frequency);
            let done = task_completion_dates(s, task)
                .into_iter()
                .filter(|d| is_due(&task.frequency, *d))
                .count() as i64;
            let mut statuses = Vec::new();
            for m in 1..=12 {
                let total = month_due_count(s, &task.frequency, m);
                let completed = task_completion_dates(s, task)
                    .into_iter()
                    .filter(|d| d.month() == m && is_due(&task.frequency, *d))
                    .count() as i64;
                let state = if completed >= total {
                    "met"
                } else if date(s.year, m, month_days(s.year, m)) < s.today() {
                    "missed"
                } else {
                    "future"
                };
                statuses.push((
                    state,
                    format!(
                        "{}: {} of {} completed; {}",
                        month_name(m),
                        completed,
                        total,
                        state
                    ),
                ));
            }
            (
                format!("{} / {}", done, due),
                format!("{}% complete", percent(done, due)),
                statuses,
            )
        }
        f => {
            let target = quota_target(&f) as i64;
            let mut statuses = Vec::new();
            let mut met = 0;
            for m in 1..=12 {
                let a = date(s.year, m, 1);
                let b = date(s.year, m, month_days(s.year, m));
                let count = completion_count(s, task, a, b);
                let state = if count >= target {
                    "met"
                } else if b < s.today() {
                    "missed"
                } else {
                    "future"
                };
                if state == "met" {
                    met += 1
                }
                statuses.push((state, format!("{}: {} of {}", month_name(m), count, target)));
            }
            (
                format!("{} / 12 months", met),
                format!("{} / 12 months met", met),
                statuses,
            )
        }
    };
    let strip = months
        .iter()
        .map(|(state, label)| {
            format!(
                "<span class='month {state}' title='{}' aria-label='{}'></span>",
                esc(label),
                esc(label)
            )
        })
        .collect::<String>();
    format!("<a class='board-cell task-cell state-summary' href='{url}' aria-label='{}: {}, {}. View annual details.'><strong>{}</strong><span class='status'>{summary}</span><small>{detail}</small><div class='month-strip' aria-label='Monthly progress'>{strip}</div></a>",esc(&task.label),esc(&summary),esc(&detail),esc(&task.label))
}
fn first_completion_date(
    s: &App,
    task: &Task,
    start: NaiveDate,
    end: NaiveDate,
) -> Option<NaiveDate> {
    let _state_timer = StateTimer::start();
    let start = start.to_string();
    let end = end.to_string();
    s.completions
        .read()
        .unwrap()
        .first(&task.id, &start, &end)
        .and_then(parse_date)
}
fn last_completion_date(
    s: &App,
    task: &Task,
    start: NaiveDate,
    end: NaiveDate,
) -> Option<NaiveDate> {
    let _state_timer = StateTimer::start();
    let start = start.to_string();
    let end = end.to_string();
    s.completions
        .read()
        .unwrap()
        .last(&task.id, &start, &end)
        .and_then(parse_date)
}
fn task_completion_dates(s: &App, task: &Task) -> HashSet<NaiveDate> {
    let _state_timer = StateTimer::start();
    let start = date(s.year, 1, 1).to_string();
    let end = date(s.year, 12, 31).to_string();
    s.completions
        .read()
        .unwrap()
        .by_task
        .get(&task.id)
        .into_iter()
        .flat_map(|days| days.range(start.clone()..=end.clone()))
        .filter_map(|day| parse_date(day))
        .collect()
}
fn render_year_board(s: &App, section: &Section, mode: &str, label: &str) -> String {
    let mut cells =
        vec!["<div class='board-cell empty-cell' aria-hidden='true'></div>".to_string(); 9];
    for task in &section.tasks {
        let index = row_order().iter().position(|x| *x == task.cell).unwrap();
        cells[index] = year_task_cell(s, task);
    }
    format!(
        "<div class='board board-{mode}' role='group' aria-label='{}'>{}</div>",
        esc(label),
        cells.concat()
    )
}
fn category_summary(s: &App, section: &Section) -> String {
    let start = date(s.year, 1, 1);
    let end = date(s.year, 12, 31);
    let scheduled: Vec<_> = section
        .tasks
        .iter()
        .filter(|t| matches!(t.frequency, Frequency::Daily | Frequency::DaysOfWeek { .. }))
        .collect();
    let due = scheduled
        .iter()
        .map(|task| year_due_count(s, &task.frequency))
        .sum::<i64>();
    let done = scheduled
        .iter()
        .map(|t| {
            task_completion_dates(s, t)
                .into_iter()
                .filter(|d| is_due(&t.frequency, *d))
                .count() as i64
        })
        .sum::<i64>();
    let monthly: Vec<_> = section
        .tasks
        .iter()
        .filter(|t| {
            !matches!(
                t.frequency,
                Frequency::Daily | Frequency::DaysOfWeek { .. } | Frequency::OncePerYear
            )
        })
        .collect();
    let met = monthly
        .iter()
        .map(|t| {
            (1..=12)
                .filter(|m| {
                    completion_count(
                        s,
                        t,
                        date(s.year, *m, 1),
                        date(s.year, *m, month_days(s.year, *m)),
                    ) >= quota_target(&t.frequency) as i64
                })
                .count()
        })
        .sum::<usize>();
    let annual: Vec<_> = section
        .tasks
        .iter()
        .filter(|t| matches!(t.frequency, Frequency::OncePerYear))
        .collect();
    let annual_done = annual
        .iter()
        .filter(|t| completion_count(s, t, start, end) > 0)
        .count();
    format!(
        "{done} / {due} scheduled{}{}",
        if monthly.is_empty() {
            String::new()
        } else {
            format!(" · {met} quota months met")
        },
        if annual.is_empty() {
            String::new()
        } else {
            format!(" · {annual_done} / {} annual", annual.len())
        }
    )
}
fn render_year_summary(s: &App) -> String {
    let mut desktop =
        vec!["<div class='board-cell empty-cell' aria-hidden='true'></div>".to_string(); 81];
    desktop[40]=format!("<div class='board-cell goal-cell'><span class='cell-kicker'>GOAL</span><strong>{}</strong></div>",esc(&s.plan.main_goal));
    let mut mobile =
        vec!["<div class='board-cell empty-cell' aria-hidden='true'></div>".to_string(); 9];
    mobile[4]=format!("<div class='board-cell goal-cell'><span class='cell-kicker'>GOAL</span><strong>{}</strong></div>",esc(&s.plan.main_goal));
    for section in &s.plan.sections {
        let summary = category_summary(s, section);
        let center = section_center_index(section.position);
        let href = format!("/year/categories/{}", enc(&section.id));
        let category=format!("<a class='board-cell category-cell' href='{href}' aria-label='{}: {}. Open category.'><strong>{}</strong><span>{}</span></a>",esc(&section.category),esc(&summary),esc(&section.category),esc(&summary));
        desktop[center] = category.clone();
        mobile[mobile_section_index(section.position)] = category;
        let (br, bc) = section_block(section.position);
        for task in &section.tasks {
            let i = row_order().iter().position(|x| *x == task.cell).unwrap();
            let ix = (br * 3 + i / 3) * 9 + bc * 3 + i % 3;
            desktop[ix] = year_task_cell(s, task);
        }
    }
    format!("<h1 class='visually-hidden'>{} Year Summary</h1><section class='year-mobile'><h2 class='visually-hidden'>Category annual summaries</h2><div class='board board-year' role='group' aria-label='Main goal and annual category summaries'>{}</div></section><section class='year-desktop'><h2 class='visually-hidden'>The full year grid</h2><div class='board board-year' role='group' aria-label='Full annual goal grid'>{}</div></section>",s.year,mobile.concat(),desktop.concat())
}
fn task_period_count(s: &App, task: &Task, day: NaiveDate) -> i64 {
    let (a, b) = if matches!(task.frequency, Frequency::OncePerYear) {
        (date(s.year, 1, 1), date(s.year, 12, 31))
    } else {
        (
            date(s.year, day.month(), 1),
            date(s.year, day.month(), month_days(s.year, day.month())),
        )
    };
    completion_count(s, task, a, b)
}
fn render_task_calendar(s: &App, task: &Task, month: u32) -> String {
    let first = date(s.year, month, 1);
    let offset = first.weekday().num_days_from_monday() as usize;
    let mut html=String::from("<div class='mini-calendar'><div class='calendar-weekdays' aria-hidden='true'><span>M</span><span>T</span><span>W</span><span>T</span><span>F</span><span>S</span><span>S</span></div><div class='calendar-days'>");
    for _ in 0..offset {
        html.push_str("<span class='calendar-blank' aria-hidden='true'></span>")
    }
    for day in 1..=month_days(s.year, month) {
        let d = date(s.year, month, day);
        let completed = completion_count(s, task, d, d) > 0;
        let state = if completed {
            "complete"
        } else if is_due(&task.frequency, d) {
            if d < s.today() {
                "missed"
            } else if d == s.today() {
                "due"
            } else {
                "upcoming"
            }
        } else if quota_date_is_upcoming(
            &task.frequency,
            d,
            s.today(),
            task_period_count(s, task, d),
        ) {
            "upcoming"
        } else {
            "not-scheduled"
        };
        let status = if completed {
            "Completed"
        } else if is_due(&task.frequency, d) {
            if d < s.today() {
                "Missed"
            } else if d == s.today() {
                "Due today"
            } else {
                "Upcoming"
            }
        } else if matches!(task.frequency, Frequency::DaysOfWeek { .. }) {
            "Not scheduled"
        } else if task_period_count(s, task, d) >= quota_target(&task.frequency) as i64 {
            "Period target met"
        } else {
            "Available in this period"
        };
        let today = if d == s.today() {
            " calendar-today"
        } else {
            ""
        };
        html.push_str(&format!("<span class='calendar-day calendar-{state}{today}' title='{}: {status}' aria-label='{}: {status}'{}>{day}</span>",d.format("%A, %B %-d, %Y"),d.format("%A, %B %-d, %Y"),if d==s.today(){" aria-current='date'"}else{""}));
    }
    let trailing_blanks = 42 - offset - month_days(s.year, month) as usize;
    for _ in 0..trailing_blanks {
        html.push_str("<span class='calendar-blank' aria-hidden='true'></span>");
    }
    html.push_str("</div></div>");
    html
}
fn render_task_year(s: &App, section: &Section, task: &Task) -> String {
    let start = date(s.year, 1, 1);
    let end = date(s.year, 12, 31);
    let first = first_completion_date(s, task, start, end);
    let last = last_completion_date(s, task, start, end);
    let scheduled = matches!(
        task.frequency,
        Frequency::Daily | Frequency::DaysOfWeek { .. }
    );
    let annual = matches!(task.frequency, Frequency::OncePerYear);
    let history = if scheduled {
        task_completion_dates(s, task)
            .into_iter()
            .filter(|d| is_due(&task.frequency, *d))
            .count() as i64
    } else {
        completion_count(s, task, start, end)
    };
    let mut months = String::new();
    let mut met = 0i64;
    let mut missed = 0i64;
    if scheduled {
        for m in 1..=12 {
            let done = task_completion_dates(s, task)
                .into_iter()
                .filter(|d| d.month() == m && is_due(&task.frequency, *d))
                .count() as i64;
            let due = month_due_count(s, &task.frequency, m);
            let history_dates = task_completion_dates(s, task);
            let month_missed = (1..=month_days(s.year, m))
                .filter(|day| {
                    let d = date(s.year, m, *day);
                    is_due(&task.frequency, d) && d < s.today() && !history_dates.contains(&d)
                })
                .count() as i64;
            let upcoming = (1..=month_days(s.year, m))
                .filter(|day| {
                    let d = date(s.year, m, *day);
                    is_due(&task.frequency, d) && d >= s.today() && !history_dates.contains(&d)
                })
                .count() as i64;
            if done == due {
                met += 1
            } else {
                missed += month_missed;
            }
            let pct = percent(done, due);
            months.push_str(&format!("<section class='task-month-card' aria-label='{} {}'><h2>{}</h2><div class='task-month-body'>{}<div class='month-stat'><strong>{done} / {due}</strong><span>occurrences complete</span><progress max='100' value='{pct}' aria-label='{} completion percentage'>{pct}%</progress><b>{pct}% completion</b><small>{done} checked · {month_missed} missed · {upcoming} upcoming</small></div></div></section>",month_name(m),s.year,month_name(m),render_task_calendar(s,task,m),month_name(m)));
        }
    } else if !annual {
        let target = quota_target(&task.frequency) as i64;
        for m in 1..=12 {
            let a = date(s.year, m, 1);
            let b = date(s.year, m, month_days(s.year, m));
            let done = completion_count(s, task, a, b);
            let month_state = if done >= target {
                "Met"
            } else if b < s.today() {
                "Missed"
            } else {
                "In progress"
            };
            if month_state == "Met" {
                met += 1
            } else if month_state == "Missed" {
                missed += 1
            }
            let pct = percent(done.min(target), target);
            months.push_str(&format!("<section class='task-month-card' aria-label='{} {}'><h2>{}</h2><div class='task-month-body'>{}<div class='month-stat'><strong>{done} / {target}</strong><span>period completions</span><progress max='100' value='{pct}' aria-label='{} completion percentage'>{pct}%</progress><b>{pct}% completion</b><small>{month_state}</small></div></div></section>",month_name(m),s.year,month_name(m),render_task_calendar(s,task,m),month_name(m)));
        }
    }
    let done = if scheduled {
        history
    } else if annual {
        i64::from(history > 0)
    } else {
        met
    };
    let total = if scheduled {
        year_due_count(s, &task.frequency)
    } else if annual {
        1
    } else {
        12
    };
    if annual && end < s.today() && history == 0 {
        missed = 1;
    }
    let unit = if scheduled {
        "occurrences"
    } else if annual {
        "completions"
    } else {
        "months"
    };
    let missed_unit = if scheduled {
        "occurrences"
    } else if annual {
        "years"
    } else {
        "months"
    };
    let last_text = last
        .map(|d| d.format("%b %-d").to_string())
        .unwrap_or_else(|| "None yet".into());
    let pct = percent(done, total).min(100);
    let mut body=format!("<div class='task-year-sticky'><section class='context-toolbar task-context'><a class='back-link' href='/year'>‹ Year Summary</a><h1>{}</h1><span class='frequency-badge'>{}</span><span class='task-category'>{}</span></section><section class='task-year-stats' aria-label='Annual task statistics'><div class='completion-stat'><div><span class='eyebrow'>YEAR COMPLETION</span><strong>{done} / {total} <small>{unit}</small></strong></div><div class='stat-progress'><progress max='100' value='{pct}' aria-label='Annual completion percentage'>{pct}%</progress><span>{pct}%</span></div></div><div><span class='eyebrow'>PAST DUE</span><strong class='missed-text'>{missed} <small>{missed_unit}</small></strong></div><div><span class='eyebrow'>LAST COMPLETION</span><strong>{last_text}</strong></div></section></div>",esc(&task.label),frequency(&task.frequency),esc(&section.category));
    if annual {
        let state = if history > 0 {
            "Complete"
        } else if end < s.today() {
            "Missed"
        } else {
            "Open"
        };
        body.push_str(&format!(
            "<section class='annual-result'><h2>{state}</h2>{}</section>",
            first
                .map(|d| format!("<p>Completed {}</p>", d.format("%B %-d, %Y")))
                .unwrap_or_else(|| format!(
                    "<p>One completion can be recorded during {}.</p>",
                    s.year
                ))
        ));
    } else {
        body.push_str(&format!("<div class='task-month-grid'>{months}</div>"));
    }
    body
}

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}
fn row_order() -> [u8; 9] {
    [1, 2, 3, 8, 0, 4, 7, 6, 5]
}
fn section_block(position: u8) -> (usize, usize) {
    match position {
        1 => (0, 0),
        2 => (0, 1),
        3 => (0, 2),
        4 => (1, 2),
        5 => (2, 2),
        6 => (2, 1),
        7 => (2, 0),
        _ => (1, 0),
    }
}
fn month_days(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
fn render_task_cell(
    task: &Task,
    day: &str,
    done: bool,
    state: &App,
    token: &str,
    action_url: &str,
) -> String {
    let d = parse_date(day).unwrap();
    let today = state.today();
    let daily = matches!(
        task.frequency,
        Frequency::Daily | Frequency::DaysOfWeek { .. }
    );
    let due_today = is_due(&task.frequency, d);
    let mut class = if done {
        "done"
    } else if daily && due_today && d < today {
        "missed"
    } else if daily && due_today {
        "due"
    } else {
        "available"
    };
    let mut status = if done {
        "Done".to_string()
    } else if daily && due_today && d < today {
        "Missed · due date passed".to_string()
    } else if daily && due_today {
        "Due on this date".to_string()
    } else {
        "Available".to_string()
    };
    if daily && !due_today && !done {
        let next = (1..=(date(state.year, 12, 31) - d).num_days())
            .map(|offset| d + chrono::Duration::days(offset))
            .find(|candidate| is_due(&task.frequency, *candidate));
        status = next
            .map(|candidate| format!("Next due {}", candidate.format("%A, %B %-d")))
            .unwrap_or_else(|| "No more occurrences this year".into());
    }
    let mut progress = String::new();
    if !daily {
        let (start, end, target) = match task.frequency.clone() {
            Frequency::OncePerYear => (date(state.year, 1, 1), date(state.year, 12, 31), 1),
            Frequency::OncePerMonth => (
                date(state.year, d.month(), 1),
                date(state.year, d.month(), month_days(state.year, d.month())),
                1,
            ),
            Frequency::TwicePerMonth => (
                date(state.year, d.month(), 1),
                date(state.year, d.month(), month_days(state.year, d.month())),
                2,
            ),
            Frequency::TimesPerMonth { count } => (
                date(state.year, d.month(), 1),
                date(state.year, d.month(), month_days(state.year, d.month())),
                count,
            ),
            Frequency::Daily => unreachable!(),
            Frequency::DaysOfWeek { .. } => unreachable!(),
        };
        let count = completion_count(state, task, start, end);
        class = if done {
            "done"
        } else if count >= target as i64 {
            "period-complete"
        } else if end < today {
            "period-missed"
        } else {
            "available"
        };
        status = if done {
            "Done".into()
        } else if count >= target as i64 {
            String::new()
        } else if end < state.today() {
            "Missed target · backdating is available".into()
        } else {
            let remaining = (end - d).num_days() + 1;
            format!(
                "{remaining} {} left in {}",
                if remaining == 1 { "day" } else { "days" },
                if matches!(task.frequency, Frequency::OncePerYear) {
                    "year"
                } else {
                    "month"
                }
            )
        };
        progress = format!(
            "<span class='quota-progress'>{count}/{target} {}</span>",
            if matches!(task.frequency, Frequency::OncePerYear) {
                "this year"
            } else {
                "this month"
            }
        );
    }
    let action = if done { "clear" } else { "complete" };
    let action_label = format!(
        "{} {}{}{}",
        if done { "Clear" } else { "Mark" },
        esc(&task.label),
        if done { " on " } else { " complete on " },
        d.format("%A, %B %-d, %Y")
    );
    if state.year < today.year() {
        format!("<article class='board-cell task-cell state-{class}'><strong>{}</strong><small>{}</small>{progress}<span class='status'>{status}</span><span class='readonly-action'>Read-only year</span></article>",esc(&task.label),frequency(&task.frequency))
    } else {
        format!("<form class=\"board-cell task-cell task-action state-{class}\" method=\"post\" action=\"{action_url}\" aria-label=\"{action_label}\"><input type=\"hidden\" name=\"_csrf\" value=\"{token}\"><input type=\"hidden\" name=\"action\" value=\"{action}\"><button class=\"task-card-button\" type=\"submit\" aria-label=\"{action_label}\"><strong>{}</strong><small>{}</small>{progress}<span class=\"status\">{status}</span></button></form>",esc(&task.label),frequency(&task.frequency))
    }
}
fn parse_date(x: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(x, "%Y-%m-%d")
        .ok()
        .filter(|d| d.format("%Y-%m-%d").to_string() == x)
}
fn frequency(f: &Frequency) -> String {
    match f {
        Frequency::Daily => "Every day".into(),
        Frequency::OncePerYear => "Once per year".into(),
        Frequency::OncePerMonth => "Once per month".into(),
        Frequency::TwicePerMonth => "Twice per month".into(),
        Frequency::TimesPerMonth { count } => format!("{count} times per month"),
        Frequency::DaysOfWeek { days } => {
            let ordered = ordered_days(days);
            if ordered == ["monday", "tuesday", "wednesday", "thursday", "friday"] {
                "Every weekday".into()
            } else if ordered.len() == 1 {
                format!("Every {}", title_day(&ordered[0]))
            } else {
                format!(
                    "Every {}",
                    ordered
                        .iter()
                        .map(|day| title_day(day))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
    }
}
fn quota_target(f: &Frequency) -> u32 {
    match f {
        Frequency::OncePerYear | Frequency::OncePerMonth => 1,
        Frequency::TwicePerMonth => 2,
        Frequency::TimesPerMonth { count } => *count,
        Frequency::Daily => 0,
        Frequency::DaysOfWeek { .. } => 0,
    }
}
fn esc(x: &str) -> String {
    x.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn enc(x: &str) -> String {
    urlencoding::encode(x).into_owned()
}
fn error(status: StatusCode, msg: &str) -> Response {
    let body=format!("<section class='error-card'><p class='eyebrow'>YEARGRID</p><h1>This page is unavailable</h1><p>{}</p><p><a class='button-link' href='/year'>Year Summary</a> <a class='button-link secondary' href='/'>Daily Grid</a></p></section>",esc(msg));
    let mut response = html_page(
        "This page is unavailable · Yeargrid",
        &body,
        HeaderMap::new(),
    );
    *response.status_mut() = status;
    response
}
fn html_page(title: &str, content: &str, headers: HeaderMap) -> Response {
    let nonce = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(cookie_nonce)
        .map(str::to_owned)
        .unwrap_or_else(random_nonce);
    let active = if title.contains("Weekly") {
        "weekly"
    } else if title.contains("Daily")
        || title
            .rsplit('·')
            .next()
            .is_some_and(|s| parse_date(s.trim()).is_some())
    {
        "daily"
    } else if title.contains("Year") || title.contains("Summary") {
        "year"
    } else {
        ""
    };
    let nav = if title.ends_with(" details") {
        let year = title
            .rsplit('·')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .next()
            .unwrap_or("");
        format!("<span class='deployment-badge'>{year} deployment</span>")
    } else if title.contains("unavailable") {
        String::new()
    } else {
        let editor = env::var("ENABLE_GOAL_EDITING")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        format!("<nav class='view-switch' aria-label='View'><a href='/' {}>Daily Grid</a><a href='/week' {}>Weekly Summary</a><a href='/year' {}>Year Summary</a>{}</nav>",if active=="daily"{"aria-current='page'"}else{""},if active=="weekly"{"aria-current='page'"}else{""},if active=="year"{"aria-current='page'"}else{""},if editor{"<a href='/edit'>Edit goals</a>"}else{""})
    };
    let html=format!("<!doctype html><html lang='en'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'><meta name='color-scheme' content='light'><title>{}</title><link rel='stylesheet' href='/static/styles.css'><script src='/static/scroll-restoration.js' defer></script></head><body><header class='site-header'><a class='brand' href='/' aria-label='Yeargrid home'><span class='brand-mark' aria-hidden='true'><i></i><i></i><i></i><i></i></span><span>yeargrid</span></a>{nav}</header><main id='main-content'>{}</main></body></html>",esc(title),content);
    let mut response = Html(html).into_response();
    for (k,v) in [("X-Content-Type-Options","nosniff"),("Referrer-Policy","same-origin"),("X-Frame-Options","DENY"),("Content-Security-Policy","default-src 'self'; style-src 'self'; img-src 'self' data:; form-action 'self'; frame-ancestors 'none'; base-uri 'self'")]{response.headers_mut().insert(k,HeaderValue::from_static(v));}
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&format!(
            "goal_csrf={nonce}; Path=/; HttpOnly; SameSite=Strict; Max-Age=3600"
        ))
        .unwrap(),
    );
    response
}
fn cookie_nonce(x: &str) -> Option<&str> {
    x.split(';')
        .find_map(|part| part.trim().strip_prefix("goal_csrf="))
}
fn random_nonce() -> String {
    let b = rand_secret();
    hex::encode(&b[..21])
}
fn csrf_token(s: &App, h: Option<&str>) -> String {
    let n = h.filter(|x| valid_nonce(x)).unwrap_or("");
    let nonce = if n.is_empty() {
        random_nonce()
    } else {
        n.to_string()
    };
    let mut mac = HmacSha256::new_from_slice(&s.secret).unwrap();
    mac.update(nonce.as_bytes());
    format!("{}.{}", nonce, hex::encode(mac.finalize().into_bytes()))
}
fn valid_nonce(nonce: &str) -> bool {
    nonce.len() >= 40
        && nonce.len() <= 50
        && nonce
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn check_csrf(s: &App, h: &HeaderMap, token: &Option<String>) -> bool {
    let Some(c) = h
        .get(header::COOKIE)
        .and_then(|x| x.to_str().ok())
        .and_then(cookie_nonce)
    else {
        return false;
    };
    let Some(t) = token else { return false };
    let Some((n, sig)) = t.split_once('.') else {
        return false;
    };
    if n != c {
        return false;
    }
    let mut mac = HmacSha256::new_from_slice(&s.secret).unwrap();
    mac.update(n.as_bytes());
    mac.verify_slice(&hex::decode(sig).unwrap_or_default())
        .is_ok()
}
fn same_origin(h: &HeaderMap) -> bool {
    if let Some(origin) = h.get(header::ORIGIN).and_then(|x| x.to_str().ok()) {
        if let Some(host) = h.get(header::HOST).and_then(|x| x.to_str().ok()) {
            let authority = origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"))
                .and_then(|rest| rest.split('/').next());
            if authority != Some(host) {
                return false;
            }
        }
    }
    h.get("sec-fetch-site").and_then(|x| x.to_str().ok()) != Some("cross-site")
}

#[cfg(test)]
mod weekday_tests {
    use super::*;

    #[test]
    fn weekday_schedule_uses_calendar_days_and_round_trips_in_order() {
        let schedule = Frequency::DaysOfWeek {
            days: vec!["friday".into(), "monday".into(), "wednesday".into()],
        };
        assert!(is_due(
            &schedule,
            NaiveDate::from_ymd_opt(2024, 1, 1).unwrap()
        ));
        assert!(!is_due(
            &schedule,
            NaiveDate::from_ymd_opt(2024, 1, 6).unwrap()
        ));
        assert_eq!(
            frequency_editor_values(&schedule).2,
            "monday,wednesday,friday"
        );
        assert_eq!(
            parse_editor_frequency("daysOfWeek", "", "friday,monday"),
            Some(Frequency::DaysOfWeek {
                days: vec!["monday".into(), "friday".into()]
            })
        );
    }

    #[test]
    fn weekday_validation_rejects_empty_unknown_and_duplicate_days() {
        assert!(parse_editor_frequency("daysOfWeek", "", "").is_none());
        assert!(parse_editor_frequency("daysOfWeek", "", "monday,funday").is_none());
        assert!(parse_editor_frequency("daysOfWeek", "", "sunday,sunday").is_none());
        let sunday = Frequency::DaysOfWeek {
            days: vec!["sunday".into()],
        };
        assert!(is_due(
            &sunday,
            NaiveDate::from_ymd_opt(2023, 1, 1).unwrap()
        ));
        assert!(is_due(
            &sunday,
            NaiveDate::from_ymd_opt(2023, 12, 31).unwrap()
        ));
    }

    #[test]
    fn weekday_frequency_labels_have_expected_special_cases() {
        let weekdays = Frequency::DaysOfWeek {
            days: WEEKDAYS[..5].iter().map(|day| (*day).into()).collect(),
        };
        assert_eq!(frequency(&weekdays), "Every weekday");
        let sunday = Frequency::DaysOfWeek {
            days: vec!["sunday".into()],
        };
        assert_eq!(frequency(&sunday), "Every Sunday");
    }

    #[test]
    fn quota_calendar_only_highlights_unmet_future_period_dates() {
        let today = NaiveDate::from_ymd_opt(2027, 6, 15).unwrap();
        let yesterday = today.pred_opt().unwrap();
        let tomorrow = today.succ_opt().unwrap();
        let monthly = Frequency::OncePerMonth;
        assert!(!quota_date_is_upcoming(&monthly, yesterday, today, 0));
        assert!(quota_date_is_upcoming(&monthly, today, today, 0));
        assert!(quota_date_is_upcoming(&monthly, tomorrow, today, 0));
        assert!(!quota_date_is_upcoming(&monthly, tomorrow, today, 1));
        let yearly = Frequency::OncePerYear;
        assert!(!quota_date_is_upcoming(&yearly, tomorrow, today, 1));
    }
}
