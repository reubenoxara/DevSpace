mod commands;
mod db;
mod error;
mod events;
mod manifest;
mod paths;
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
            commands::watch_workspaces(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running DevSpace");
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
