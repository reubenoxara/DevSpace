mod commands;
mod config;
mod db;
mod envfile;
mod error;
mod events;
mod manifest;
mod paths;
mod runs;
mod settings;
mod shell_env;
mod workspaces;

use tauri::Manager;

/// Builds the typed command and event set. `src/lib/bindings.ts` is generated from this.
fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            commands::app_info,
            commands::list_workspaces,
            commands::pick_workspace,
            commands::remove_workspace,
            commands::list_projects,
            commands::rescan_projects,
            commands::config::list_config_files,
            commands::config::read_dotenv,
            commands::config::save_dotenv,
            commands::config::make_config_private,
            commands::config::new_client_file,
            commands::config::read_json_config,
            commands::config::save_json_config,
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
        ])
        .events(tauri_specta::collect_events![events::ProjectsChanged])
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

/// Writes `schemas/devspace.schema.json` from the manifest types.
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
}

/// `DevSpace __run <id> --db <path>`: run one tool without the UI. See `runs::runner`.
pub fn run_runner(args: &[String]) -> i32 {
    runs::runner::main(args)
}

pub use runs::runner::RUNNER_ARG;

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
            app.manage(paths);
            app.manage(manifest::Registry::default());
            app.manage(manifest::watch::Watcher::default());
            app.manage(shell_env::ShellEnv::default());
            app.manage(runs::launch::InputPipes::default());
            app.manage(runs::launch::Streams::default());
            commands::watch_workspaces(app.handle())?;

            // Runs whose runner died while the app was closed show as lost.
            runs::reconcile(&*app.state::<db::Db>().lock()?)?;
            // Read the login shell now, so the first run doesn't wait for it,
            // and trim run history to the retention setting.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                handle.state::<shell_env::ShellEnv>().get();
                if let Err(e) = clean_up_history(&handle) {
                    eprintln!("DevSpace: run history cleanup failed: {e}");
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running DevSpace");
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
