mod commands;
mod db;
mod error;
mod paths;

use tauri::Manager;

/// Builds the typed command set. `src/lib/bindings.ts` is generated from this.
fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![commands::app_info])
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(debug_assertions)]
    export_bindings();

    let builder = specta_builder();

    tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);

            let paths = paths::AppPaths::new(app.path().data_dir()?);
            paths.ensure()?;
            let conn = db::open(&paths.db_path())?;
            app.manage(db::Db::new(conn));
            app.manage(paths);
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
}
