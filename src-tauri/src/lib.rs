mod agentlogs;
mod agents;
mod apps;
mod clients;
mod commands;
mod config;
mod db;
mod envfile;
mod error;
mod events;
mod home;
mod login;
mod manifest;
mod notify;
mod orchestrations;
mod outputs;
mod paths;
mod pipelines;
mod runs;
mod schedule;
mod services;
mod settings;
mod shell_env;
mod trash;
mod tray;
mod workspaces;

use tauri::Manager;

/// Builds the typed command and event set. `src/lib/bindings.ts` is generated from this.
fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            commands::app_info,
            commands::list_workspaces,
            commands::pick_workspace,
            commands::pick_file,
            commands::remove_workspace,
            commands::list_projects,
            commands::rescan_projects,
            commands::clients::list_clients,
            commands::clients::read_logins,
            commands::clients::save_logins,
            commands::clients::read_client,
            commands::clients::save_client,
            commands::clients::new_client,
            commands::clients::rename_client,
            commands::clients::delete_client,
            commands::clients::read_repo,
            commands::clients::save_repo,
            commands::clients::new_repo,
            commands::clients::rename_repo,
            commands::clients::move_repo,
            commands::clients::delete_repo,
            commands::clients::grouping_plan,
            commands::clients::group_clients,
            commands::clients::client_import_plan,
            commands::clients::import_clients,
            commands::clients::connector_settings,
            commands::clients::test_client_connector,
            commands::clients::connect_repo,
            commands::clients::disconnect_repo,
            commands::accounts::list_claude_accounts,
            commands::accounts::add_claude_account,
            commands::accounts::save_claude_account,
            commands::accounts::rename_claude_account,
            commands::accounts::remove_claude_account,
            commands::accounts::set_claude_failover,
            commands::accounts::set_claude_default_account,
            commands::config::list_config_files,
            commands::config::read_dotenv,
            commands::config::save_dotenv,
            commands::config::make_config_private,
            commands::config::new_client_file,
            commands::config::read_json_config,
            commands::config::save_json_config,
            commands::outputs::list_outputs,
            commands::outputs::read_output,
            commands::outputs::read_tool_preview,
            commands::outputs::read_tool_preview_image,
            commands::outputs::list_worktrees,
            commands::outputs::worktree_diff,
            commands::outputs::show_output,
            commands::outputs::open_url,
            commands::agentlogs::list_agent_sessions,
            commands::agentlogs::agent_session,
            commands::agentlogs::agent_last_run,
            commands::agents::agent_files,
            commands::agents::save_agent_files,
            commands::agents::create_agent,
            commands::agents::delete_agent,
            commands::agents::open_agent_file,
            commands::agents::run_refusals,
            commands::agents::tool_library,
            commands::agents::agent_connector_lines,
            commands::agents::save_tool,
            commands::agents::connector_library,
            commands::agents::test_connector,
            commands::agents::duplicate_agent,
            commands::agents::agent_versions,
            commands::agents::agent_version_files,
            commands::evaluate::agent_tests,
            commands::evaluate::save_agent_tests,
            commands::evaluate::estimate_evaluation,
            commands::evaluate::start_evaluation,
            commands::evaluate::list_evaluations,
            commands::evaluate::stop_evaluation,
            commands::evaluate::rate_run,
            commands::evaluate::evaluation_view,
            commands::evaluate::compare_with_last_attempt,
            commands::orchestrations::list_orchestrators,
            commands::orchestrations::start_orchestration,
            commands::orchestrations::list_orchestrations,
            commands::orchestrations::get_orchestration,
            commands::orchestrations::decide_orchestration_item,
            commands::orchestrations::allow_more_orchestration,
            commands::orchestrations::stop_orchestration,
            commands::runs::run_queue,
            commands::runs::set_run_limits,
            commands::runs::resume_account,
            commands::pipelines::continue_lanes,
            commands::pipelines::pipeline_lanes,
            commands::pipelines::list_pipelines,
            commands::pipelines::get_pipeline,
            commands::pipelines::save_pipeline,
            commands::pipelines::delete_pipeline,
            commands::pipelines::start_pipeline,
            commands::pipelines::list_pipeline_runs,
            commands::pipelines::pipeline_run_view,
            commands::pipelines::continue_pipeline_step,
            commands::pipelines::start_pipeline_step,
            commands::pipelines::decide_pipeline_step,
            commands::pipelines::stop_pipeline_run,
            commands::pipelines::retry_pipeline_step,
            commands::pipelines::skip_pipeline_step,
            commands::plugins::plugin_library,
            commands::plugins::find_plugins,
            commands::plugins::add_plugin,
            commands::plugins::download_plugin,
            commands::plugins::check_plugin_update,
            commands::plugins::update_plugin,
            commands::plugins::remove_plugin,
            commands::plugins::plugin_item,
            commands::services::list_services,
            commands::services::start_service,
            commands::services::stop_service,
            commands::services::restart_service,
            commands::services::service_log,
            commands::schedules::list_schedules,
            commands::schedules::save_schedule,
            commands::schedules::set_schedule_enabled,
            commands::schedules::delete_schedule,
            commands::schedules::run_schedule_now,
            commands::schedules::schedule_log,
            commands::app::notification_settings,
            commands::app::set_notification_settings,
            commands::app::notifications_from_app,
            commands::app::take_navigation,
            commands::app::launch_at_login,
            commands::app::set_launch_at_login,
            commands::app::open_login_items_settings,
            commands::app::favourites,
            commands::app::set_favourite,
            commands::runs::shell_env_status,
            commands::runs::preview_command,
            commands::runs::last_inputs,
            commands::runs::list_param_files,
            commands::runs::start_run,
            commands::runs::stop_run,
            commands::runs::get_run,
            commands::runs::list_runs,
            commands::runs::run_facets,
            commands::runs::delete_run,
            commands::runs::history_settings,
            commands::runs::set_retention,
            commands::runs::stream_run,
            commands::runs::cancel_stream,
            commands::runs::send_run_input,
            commands::runs::resize_run,
            commands::runs::reveal_run_log,
            commands::runs::run_report,
            commands::runs::run_reads,
            commands::home::home_summary,
            commands::home::mark_run_seen,
            commands::home::mark_refusals_seen,
            commands::apps::list_apps,
            commands::apps::read_app_file,
            commands::apps::write_app_file,
            commands::apps::list_app_files,
            commands::apps::app_file_path,
            commands::apps::list_agent_outputs,
            commands::apps::read_agent_output,
            commands::apps::waiting_pull_requests,
            commands::apps::app_chat_send,
            commands::apps::app_chat_stop,
        ])
        .events(tauri_specta::collect_events![
            events::ProjectsChanged,
            events::ServicesChanged,
            events::Navigate
        ])
}

/// Writes `src/lib/bindings.ts`. Runs on every debug start and from the
/// `export_bindings` test, so `pnpm typecheck` sees the current commands.
pub fn export_bindings() {
    specta_builder()
        .export(
            specta_typescript::Typescript::default(),
            concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lib/bindings.ts"),
        )
        .expect("failed to export TypeScript bindings");
}

/// Writes `schemas/devspace.schema.json` from the manifest types, and
/// `schemas/pipeline.schema.json` from the pipeline types.
pub fn export_schema() {
    let schema = schemars::schema_for!(manifest::types::Manifest);
    let json = serde_json::to_string_pretty(&schema).expect("schema serialises") + "\n";
    std::fs::write(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../schemas/devspace.schema.json"
        ),
        json,
    )
    .expect("failed to write the manifest schema");
    let schema = schemars::schema_for!(pipelines::PipelineDef);
    let json = serde_json::to_string_pretty(&schema).expect("schema serialises") + "\n";
    std::fs::write(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../schemas/pipeline.schema.json"
        ),
        json,
    )
    .expect("failed to write the pipeline schema");
}

/// `DevSpace __run <id> --db <path>`: run one tool without the UI. See `runs::runner`.
pub fn run_runner(args: &[String]) -> i32 {
    runs::runner::main(args)
}

pub use agents::AGENT_ARG;
pub use agents::connect::CONNECTOR_ARG;
pub use agents::evaluate::EVALUATE_ARG;
pub use notify::NOTIFY_ARG;
pub use orchestrations::ORCHESTRATE_ARG;
pub use pipelines::coordinator::PIPELINE_ARG;
pub use runs::runner::RUNNER_ARG;
pub use schedule::launchd::SCHEDULE_ARG;

/// `DevSpace __notify <run id> --db <path>`.
pub fn run_notify(args: &[String]) -> i32 {
    notify::main(args)
}

/// Runs a runner agent: `DevSpace __agent <id> --manifest <path> --client <name> [--target <KEY>]`.
pub fn run_agent(args: &[String]) -> i32 {
    agents::run::main(args)
}

/// Serves a runner agent's connectors to Claude Code over stdio:
/// `DevSpace __connector --manifest <path> --client <name> --reads <ids> [--repo <owner/name>]`.
pub fn run_connector(args: &[String]) -> i32 {
    agents::connect::main(args)
}

/// Drives an orchestration: `DevSpace __orchestrate <id> --db <path>`.
pub fn run_orchestrate(args: &[String]) -> i32 {
    orchestrations::main(args)
}

/// Drives a pipeline run: `DevSpace __pipeline <id> --db <path>`.
pub fn run_pipeline(args: &[String]) -> i32 {
    pipelines::coordinator::main(args)
}

/// Coordinates a comparison: `DevSpace __evaluate <id> --db <path>`.
pub fn run_evaluate(args: &[String]) -> i32 {
    agents::evaluate::main(args)
}

/// `DevSpace __schedule <id> --db <path>`, run by a schedule's LaunchAgent.
pub fn run_schedule(args: &[String]) -> i32 {
    schedule::fire::main(args)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(debug_assertions)]
    export_bindings();

    let builder = specta_builder();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            let paths = paths::AppPaths::new(app.path().data_dir()?);
            paths.ensure()?;
            let conn = db::open(&paths.db_path())?;
            app.manage(db::Db::new(conn));
            let service_records = paths.data_dir.join("services");
            app.manage(schedule::launchd::Agents {
                dir: paths::home_dir().join("Library/LaunchAgents"),
                logs_dir: paths.data_dir.join("schedules"),
                exe: std::env::current_exe()?,
                db_path: paths.db_path(),
                launchctl: Box::new(schedule::launchd::System),
            });
            app.manage(paths);
            app.manage(manifest::Registry::default());
            app.manage(manifest::watch::Watcher::default());
            app.manage(shell_env::ShellEnv::default());
            app.manage(apps::github::WaitingPullsCache::default());
            app.manage(runs::launch::InputPipes::default());
            app.manage(runs::launch::Streams::default());
            app.manage(agentlogs::sessions::AgentLogs::default());
            app.manage(services::Services::with_records(service_records));
            app.manage(apps::chat::Chats::default());
            commands::watch_workspaces(app.handle())?;
            app.manage(commands::app::PendingNavigation::default());

            // Everything the page's commands need is managed; now the window,
            // which can call them as soon as it loads, and the menu bar.
            create_main_window(app.handle())?;
            // A click on a run's notification opens the run, even if it launched the app.
            let handle = app.handle().clone();
            notify::un::listen_for_clicks(move |run_id| {
                let path = if let Some(id) = run_id.strip_prefix(notify::PIPELINE_PREFIX) {
                    format!("/pipelines/runs/{id}")
                } else if let Some(id) = run_id.strip_prefix(notify::ORCHESTRATION_PREFIX) {
                    format!("/pipelines/orchestrations/{id}")
                } else {
                    format!("/runs/{run_id}")
                };
                commands::app::navigate(&handle, path)
            });
            notify::un::request_permission();
            tray::create(app.handle())?;

            // Runs whose runner died while the app was closed show as lost.
            runs::reconcile(&*app.state::<db::Db>().lock()?)?;
            // Repos without a list of connectors yet get the services they
            // have every setting for, written down once.
            let store = clients::Store::in_data_dir(&app.state::<paths::AppPaths>().data_dir);
            if let Err(e) = store.write_missing_connections() {
                eprintln!("DevSpace: couldn't write the repos' connectors: {e}");
            }
            // Read the login shell now, so the first run doesn't wait for it,
            // and trim run history to the retention setting.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // Services a killed or crashed DevSpace left running.
                let stopped = handle.state::<services::Services>().stop_leftovers();
                if stopped > 0 {
                    eprintln!("DevSpace: stopped {stopped} service(s) left from the last session");
                }
                handle.state::<shell_env::ShellEnv>().get();
                // Schedules' LaunchAgents: written, loaded and pointing at this binary.
                match commands::schedules::repair_agents(&handle) {
                    Ok(r) if !r.errors.is_empty() => {
                        eprintln!(
                            "DevSpace: some schedules couldn't be repaired: {}",
                            r.errors.join("; ")
                        )
                    }
                    Err(e) => eprintln!("DevSpace: couldn't check schedules: {e}"),
                    _ => {}
                }
                if let Err(e) = clean_up_history(&handle) {
                    eprintln!("DevSpace: run history cleanup failed: {e}");
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building DevSpace")
        .run(|app, event| match event {
            // Closing the window keeps DevSpace in the menu bar; Quit exits.
            tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } if label == "main" => {
                api.prevent_close();
                hide_main_window(app);
            }
            // Clicking the Dock icon (or opening the app again) shows the window.
            tauri::RunEvent::Reopen { .. } => show_main_window(app),
            // Services and chats belong to the app, unlike runs: stop them
            // when it quits.
            tauri::RunEvent::Exit => {
                app.state::<services::Services>().stop_all();
                app.state::<apps::chat::Chats>().stop_all();
            }
            _ => {}
        });
}

/// Shows the main window and puts DevSpace back in the Dock and app switcher.
pub fn show_main_window(app: &tauri::AppHandle) {
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Hides the window and the Dock icon; DevSpace stays in the menu bar.
pub fn hide_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

/// The main window, from its entry in `tauri.conf.json` (`create: false`), so
/// it can handle new-window requests: a link that would open a new window
/// (`target="_blank"`, `window.open`, such as "open on GitHub" in an embedded
/// service) opens in the default browser instead, and DevSpace never opens a
/// second webview.
fn create_main_window(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .ok_or("tauri.conf.json has no main window")?;
    tauri::WebviewWindowBuilder::from_config(app, &config)?
        .on_new_window(|url, _features| {
            if let Err(e) = commands::outputs::open_in_browser(url.as_str()) {
                eprintln!(
                    "DevSpace: didn't open a new window for {}: {e}",
                    url.scheme()
                );
            }
            tauri::webview::NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

fn clean_up_history(app: &tauri::AppHandle) -> Result<(), error::AppError> {
    let runs_dir = app.state::<paths::AppPaths>().runs_dir();
    let db = app.state::<db::Db>();
    let conn = db.lock()?;
    let retention = runs::history::retention(&conn)?;
    runs::history::cleanup(&conn, &runs_dir, &retention, runs::history::ORPHAN_AGE)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_bindings() {
        super::export_bindings();
    }

    #[test]
    fn export_schema() {
        super::export_schema();
    }
}
