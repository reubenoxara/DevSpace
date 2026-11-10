//! The menu-bar icon: how many things need the user (opens Home), runs that
//! are going (open or stop each), favourite tools to run with their last
//! inputs, Open DevSpace and Quit. The icon is a
//! monochrome template of the sidebar logo (a rounded square with `>_` cut
//! out), with a dot while anything runs.
//!
//! Runs start and end in their own processes, so a background thread looks at
//! the database every two seconds and rebuilds the menu when something changed
//! (and every ten seconds while runs are going, for their elapsed time).

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use rusqlite::Connection;
use tauri::image::Image;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use crate::db::Db;
use crate::manifest::{Registry, command};
use crate::paths::AppPaths;
use crate::runs::{self, Run, RunFilter, RunStatus, Trigger, launch};
use crate::settings;
use crate::shell_env::ShellEnv;

const TRAY_ID: &str = "main";
const FAVOURITES_KEY: &str = "favourites";
/// Icon size in pixels: 18pt at 2x.
const SIZE: u32 = 36;

pub fn favourites(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    Ok(settings::get(conn, FAVOURITES_KEY)?.unwrap_or_default())
}

pub fn set_favourite(
    conn: &Connection,
    project_id: &str,
    tool_id: &str,
    on: bool,
) -> rusqlite::Result<()> {
    let key = crate::notify::tool_key(project_id, tool_id);
    let mut list = favourites(conn)?;
    list.retain(|k| k != &key);
    if on {
        list.push(key);
    }
    settings::set(conn, FAVOURITES_KEY, &list)
}

/// The template icon: the sidebar logo, a rounded square with the `>_`
/// prompt cut out, and a dot at its top right while something runs. Drawn at
/// 4x and averaged down for smooth edges.
fn icon(running: bool) -> Image<'static> {
    const SS: u32 = 4;
    // The logo's 24-unit grid (src/app/Sidebar.tsx) on 30 of the 36 pixels.
    const ORIGIN: f32 = 3.0;
    const UNIT: f32 = 30.0 / 24.0;
    let at = |x: f32, y: f32| (ORIGIN + x * UNIT, ORIGIN + y * UNIT);
    // A little bolder than the logo's 1.75, to read at menu-bar size.
    let half_stroke = 2.25 * UNIT / 2.0;
    let strokes = [
        (at(7.0, 8.5), at(10.5, 12.0)),
        (at(10.5, 12.0), at(7.0, 15.5)),
        (at(12.5, 15.5), at(17.0, 15.5)),
    ];
    let in_square = |x: f32, y: f32| {
        let (lo, hi, r) = (ORIGIN, ORIGIN + 24.0 * UNIT, 6.0 * UNIT);
        if x < lo || x > hi || y < lo || y > hi {
            return false;
        }
        let cx = x.clamp(lo + r, hi - r);
        let cy = y.clamp(lo + r, hi - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    let on_stroke = |x: f32, y: f32| {
        strokes.iter().any(|&((ax, ay), (bx, by))| {
            let (dx, dy) = (bx - ax, by - ay);
            let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            (x - (ax + t * dx)).powi(2) + (y - (ay + t * dy)).powi(2) <= half_stroke * half_stroke
        })
    };
    let inside = |x: f32, y: f32| -> bool {
        let logo = in_square(x, y) && !on_stroke(x, y);
        if !running {
            return logo;
        }
        // The dot, with a clear ring between it and the square.
        let dist = ((x - 30.5).powi(2) + (y - 5.5).powi(2)).sqrt();
        dist <= 4.5 || (logo && dist > 7.75)
    };
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut hits = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    if inside(x, y) {
                        hits += 1;
                    }
                }
            }
            let alpha = (hits * 255 / (SS * SS)) as u8;
            rgba.extend_from_slice(&[0, 0, 0, alpha]);
        }
    }
    Image::new_owned(rgba, SIZE, SIZE)
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let state = State::read(app);
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon(!state.running.is_empty()))
        .icon_as_template(true)
        .tooltip("DevSpace")
        .menu(&menu(app, &state)?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .build(app)?;

    let handle = app.clone();
    std::thread::spawn(move || {
        let mut last = State::read(&handle);
        let mut drawn_at = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let now = State::read(&handle);
            let stale = !now.running.is_empty() && drawn_at.elapsed() >= Duration::from_secs(10);
            if now.key() != last.key() || stale {
                draw(&handle, &now);
                drawn_at = Instant::now();
                last = now;
            }
        }
    });
    Ok(())
}

/// Redraws the menu now, e.g. after a favourite changed.
pub fn refresh(app: &AppHandle) {
    draw(app, &State::read(app));
}

fn draw(app: &AppHandle, state: &State) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    if let Ok(menu) = menu(app, state) {
        let _ = tray.set_menu(Some(menu));
    }
    let _ = tray.set_icon(Some(icon(!state.running.is_empty())));
    let _ = tray.set_icon_as_template(true);
}

/// What the menu shows.
struct State {
    running: Vec<Run>,
    /// How many rows Home's Needs you lists (`home::needs_you`).
    needs_you: usize,
    /// The first few of them, `(title, link)`: each opens the page where
    /// it's answered, never answers it (a gate's Continue is only on the
    /// pipeline run's page).
    needs: Vec<(String, String)>,
    /// `(key, name, opens the app instead of running)`.
    favourites: Vec<(String, String, bool)>,
}

impl State {
    fn read(app: &AppHandle) -> State {
        let db = app.state::<Db>();
        let runs_dir = app.state::<AppPaths>().runs_dir();
        let (running, needs, keys) = match db.lock() {
            Ok(conn) => {
                let _ = runs::reconcile(&conn);
                let filter = RunFilter {
                    statuses: vec![RunStatus::Queued, RunStatus::Running],
                    ..Default::default()
                };
                (
                    runs::list(&conn, &filter, 20).unwrap_or_default(),
                    crate::home::needs_you(&conn, &runs_dir, crate::home::now_secs())
                        .unwrap_or_default(),
                    favourites(&conn).unwrap_or_default(),
                )
            }
            Err(_) => (Vec::new(), Vec::new(), Vec::new()),
        };
        let needs_you = needs.len();
        let needs = needs
            .into_iter()
            .take(MAX_NEEDS)
            .map(|n| (need_label(&n), n.link))
            .collect();
        let projects = app.state::<Registry>().get_or_scan(&db).unwrap_or_default();
        let favourites = keys
            .into_iter()
            .filter_map(|key| {
                let (project_id, tool_id) = key.split_once('/')?;
                let project = projects
                    .iter()
                    .find(|p| p.id == project_id && p.errors.is_empty())?;
                let tool = project
                    .manifest
                    .as_ref()?
                    .tools
                    .iter()
                    .find(|t| t.id == tool_id)?;
                Some((
                    key.clone(),
                    tool.name.clone(),
                    tool.interactive || tool.confirm.is_some(),
                ))
            })
            .collect();
        State {
            running,
            needs_you,
            needs,
            favourites,
        }
    }

    /// Changes when the menu needs redrawing (elapsed times aside).
    fn key(&self) -> String {
        let runs: Vec<_> = self
            .running
            .iter()
            .map(|r| format!("{}:{:?}", r.id, r.status))
            .collect();
        let favs: Vec<_> = self.favourites.iter().map(|f| f.0.as_str()).collect();
        let needs: Vec<_> = self.needs.iter().map(|n| n.1.as_str()).collect();
        format!(
            "{}|{}|{}|{}",
            runs.join(","),
            favs.join(","),
            self.needs_you,
            needs.join(",")
        )
    }
}

fn menu(app: &AppHandle, state: &State) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let separator = || PredefinedMenuItem::separator(app);

    if !state.running.is_empty() || state.needs_you > 0 {
        let queued = state
            .running
            .iter()
            .filter(|r| r.status == RunStatus::Queued)
            .count();
        // With something waiting on the user, the header opens Home.
        menu.append(&MenuItem::with_id(
            app,
            if state.needs_you > 0 {
                "home"
            } else {
                "h-running"
            },
            header(state.needs_you, state.running.len() - queued, queued),
            state.needs_you > 0,
            None::<&str>,
        )?)?;
        for (label, link) in &state.needs {
            menu.append(&MenuItem::with_id(
                app,
                format!("go:{link}"),
                label,
                true,
                None::<&str>,
            )?)?;
        }
        if state.needs_you > state.needs.len() {
            menu.append(&MenuItem::with_id(
                app,
                "home-more",
                format!("{} more on Home…", state.needs_you - state.needs.len()),
                true,
                None::<&str>,
            )?)?;
        }
        for run in &state.running {
            let label = match run.started_at.as_deref().and_then(elapsed) {
                Some(e) => format!("{} · {e}", run.tool_name),
                None if run.status == RunStatus::Queued => format!("{} · queued", run.tool_name),
                None => format!("{} · starting", run.tool_name),
            };
            let open =
                MenuItem::with_id(app, format!("open:{}", run.id), "Open", true, None::<&str>)?;
            let stop =
                MenuItem::with_id(app, format!("stop:{}", run.id), "Stop", true, None::<&str>)?;
            let items: [&dyn IsMenuItem<Wry>; 2] = [&open, &stop];
            menu.append(&Submenu::with_items(app, label, true, &items)?)?;
        }
        menu.append(&separator()?)?;
    }

    if !state.favourites.is_empty() {
        menu.append(&MenuItem::with_id(
            app,
            "h-favourites",
            "Favourites",
            false,
            None::<&str>,
        )?)?;
        for (key, name, opens_app) in &state.favourites {
            // Tools that ask first or ask questions open their Run tab instead.
            let label = if *opens_app {
                format!("{name}…")
            } else {
                format!("Run {name}")
            };
            menu.append(&MenuItem::with_id(
                app,
                format!("fav:{key}"),
                label,
                true,
                None::<&str>,
            )?)?;
        }
        menu.append(&separator()?)?;
    }

    menu.append(&MenuItem::with_id(
        app,
        "open",
        "Open DevSpace",
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        "Quit DevSpace",
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}

fn on_menu(app: &AppHandle, id: &str) {
    if id == "open" {
        crate::show_main_window(app);
    } else if id == "home" || id == "home-more" {
        crate::commands::app::navigate(app, "/".into());
    } else if id == "quit" {
        app.exit(0);
    } else if let Some(run_id) = id.strip_prefix("open:") {
        crate::commands::app::navigate(app, format!("/runs/{run_id}"));
    } else if let Some(run_id) = id.strip_prefix("stop:") {
        if let Ok(conn) = app.state::<Db>().lock() {
            let _ = launch::stop(&conn, run_id);
        }
        refresh(app);
    } else if let Some(link) = id.strip_prefix("go:") {
        // Only DevSpace's own pages.
        if link.starts_with('/') && !link.starts_with("//") {
            crate::commands::app::navigate(app, link.to_string());
        }
    } else if let Some(key) = id.strip_prefix("fav:") {
        run_favourite(app, key);
    }
}

/// Runs a favourite with its last inputs, or opens its Run tab when it needs
/// the form: it asks first, asks questions, or its last inputs don't fit.
fn run_favourite(app: &AppHandle, key: &str) {
    let Some((project_id, tool_id)) = key.split_once('/') else {
        return;
    };
    let run_tab = format!("/tools/{project_id}/{tool_id}?tab=run");
    let Ok((project, tool)) =
        app.state::<Registry>()
            .find_tool(&app.state::<Db>(), project_id, tool_id)
    else {
        return crate::commands::app::navigate(app, "/tools".into());
    };
    let db = app.state::<Db>();
    let Ok(conn) = db.lock() else {
        return;
    };
    let inputs = runs::last_inputs(&conn, project_id, tool_id).ok().flatten();
    let usable = inputs
        .as_ref()
        .filter(|i| command::build(&tool, &project.client_options, i).is_ok());
    let (Some(inputs), false) = (usable, tool.interactive || tool.confirm.is_some()) else {
        drop(conn);
        return crate::commands::app::navigate(app, run_tab);
    };
    let env = app.state::<ShellEnv>().get();
    let paths = app.state::<AppPaths>();
    let exe = std::env::current_exe().unwrap_or_else(|_| Path::new("DevSpace").to_path_buf());
    let setup = launch::RunnerSetup {
        exe: &exe,
        db_path: &paths.db_path(),
        runs_dir: &paths.runs_dir(),
        shell_env: &env,
    };
    let started = launch::start(
        &conn,
        &setup,
        &project,
        &tool,
        inputs.clone(),
        Trigger::Tray,
        None,
    );
    drop(conn);
    match started {
        Ok(_) => refresh(app),
        Err(_) => crate::commands::app::navigate(app, run_tab),
    }
}

/// The header above the running runs: `3 need you · 2 running · 1 queued`,
/// or `Running` when only runs are going.
/// The most rows of Needs you the menu lists before "N more on Home".
const MAX_NEEDS: usize = 5;

/// A Needs you row as a menu item: what it is, then what it waits on.
fn need_label(n: &crate::home::NeedsYou) -> String {
    let mut label = n.title.clone();
    if let Some(detail) = n.detail.as_deref().filter(|d| !d.is_empty()) {
        label.push_str(" · ");
        label.push_str(detail);
    }
    if let Some(ticket) = &n.ticket
        && !label.contains(ticket.as_str())
    {
        label.push_str(" · ");
        label.push_str(ticket);
    }
    format!("{label}…")
}

fn header(needs_you: usize, running: usize, queued: usize) -> String {
    if needs_you == 0 && queued == 0 {
        return "Running".into();
    }
    let mut parts = Vec::new();
    match needs_you {
        0 => {}
        1 => parts.push("1 needs you".to_string()),
        n => parts.push(format!("{n} need you")),
    }
    if running > 0 || queued > 0 {
        parts.push(format!("{running} running"));
    }
    if queued > 0 {
        parts.push(format!("{queued} queued"));
    }
    parts.join(" · ")
}

/// `2m 14s` since an ISO time like `2026-11-03T15:59:36.182Z`.
fn elapsed(iso: &str) -> Option<String> {
    let start = runs::iso_seconds(iso)?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    let s = (now - start).max(0);
    Some(if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_template_icon_with_and_without_the_dot() {
        let alpha = |img: &Image, x: u32, y: u32| img.rgba()[((y * SIZE + x) * 4 + 3) as usize];
        let idle = icon(false);
        let busy = icon(true);
        assert_eq!((idle.width(), idle.height()), (SIZE, SIZE));
        // Black only: macOS tints template images.
        assert!(idle.rgba().chunks(4).all(|p| p[..3] == [0, 0, 0]));
        assert_eq!(alpha(&idle, 1, 1), 0, "outside the square");
        assert_eq!(alpha(&idle, 18, 28), 255, "the square, below the prompt");
        // The `>` and `_` are cut out: (10.5, 12) and (15, 15.5) in logo units.
        assert_eq!(alpha(&idle, 16, 18), 0, "the tip of the >");
        assert_eq!(alpha(&idle, 21, 22), 0, "the _");
        assert_eq!(alpha(&busy, 30, 5), 255, "the dot");
        assert_eq!(alpha(&busy, 26, 9), 0, "the gap around the dot");
        assert_eq!(alpha(&idle, 26, 9), 255);
    }

    #[test]
    fn says_what_needs_the_user_beside_what_runs() {
        assert_eq!(header(0, 2, 0), "Running");
        assert_eq!(header(0, 2, 3), "2 running · 3 queued");
        assert_eq!(header(1, 0, 0), "1 needs you");
        assert_eq!(header(3, 2, 0), "3 need you · 2 running");
        assert_eq!(header(3, 2, 1), "3 need you · 2 running · 1 queued");
    }

    #[test]
    fn labels_a_waiting_gate_without_offering_continue() {
        let n = crate::home::NeedsYou {
            key: "gate:r1:pickup".into(),
            kind: crate::home::NeedKind::Gate,
            title: "Bug to draft PR waits for Continue".into(),
            detail: Some("Step pickup".into()),
            ticket: Some("DE-1".into()),
            since: None,
            until: None,
            link: "/pipelines/runs/r1".into(),
            action: None,
            scheduled: false,
        };
        assert_eq!(
            need_label(&n),
            "Bug to draft PR waits for Continue · Step pickup · DE-1…"
        );
    }

    #[test]
    fn keeps_favourites_once_each() {
        let dir = tempfile::tempdir().unwrap();
        let conn = crate::db::open(&dir.path().join("t.db")).unwrap();
        set_favourite(&conn, "jira-pickup", "pickup", true).unwrap();
        set_favourite(&conn, "jira-pickup", "pickup", true).unwrap();
        set_favourite(&conn, "fp-bau", "sync", true).unwrap();
        assert_eq!(
            favourites(&conn).unwrap(),
            ["jira-pickup/pickup", "fp-bau/sync"]
        );
        set_favourite(&conn, "jira-pickup", "pickup", false).unwrap();
        assert_eq!(favourites(&conn).unwrap(), ["fp-bau/sync"]);
    }
}
