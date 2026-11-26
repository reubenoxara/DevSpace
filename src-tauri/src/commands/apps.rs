//! Commands for Apps (`apps`): finding them, their own data folder (by path
//! inside it only) and their agents' reports and PR files, read-only. These
//! hold client data: shown in the app, never sent anywhere.

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::apps::chat::{self, ChatContext, ChatEvent, ChatSetup, Chats};
use crate::apps::github::{self, Gh, WaitingPulls, WaitingPullsCache};
use crate::apps::{self, AppFileEntry, AppFileSaved, AppFileText, AppSummary, Located};
use crate::clients::Store;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::manifest::Registry;
use crate::paths::AppPaths;
use crate::shell_env::ShellEnv;

fn locate(app: &AppHandle, project_id: &str, app_id: &str) -> AppResult<Located> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    Ok(apps::locate(&projects, project_id, app_id)?)
}

/// Every App the manifests' `apps` globs find, with what's wrong with each.
#[tauri::command]
#[specta::specta]
pub fn list_apps(app: AppHandle) -> AppResult<Vec<AppSummary>> {
    let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
    Ok(apps::list(&projects))
}

/// A text file in the App's data folder; `null` when there's none.
#[tauri::command]
#[specta::specta]
pub fn read_app_file(
    app: AppHandle,
    project_id: String,
    app_id: String,
    path: String,
) -> AppResult<Option<AppFileText>> {
    Ok(locate(&app, &project_id, &app_id)?.read_file(&path)?)
}

/// Writes a text file in the App's data folder. With a `version`, only over
/// the file as it was then (else a `conflict`); `null` creates or overwrites.
#[tauri::command]
#[specta::specta]
pub fn write_app_file(
    app: AppHandle,
    project_id: String,
    app_id: String,
    path: String,
    text: String,
    version: Option<String>,
) -> AppResult<AppFileSaved> {
    Ok(locate(&app, &project_id, &app_id)?.write_file(&path, &text, version.as_deref())?)
}

/// A folder in the App's data folder (`""` for the folder itself).
#[tauri::command]
#[specta::specta]
pub fn list_app_files(
    app: AppHandle,
    project_id: String,
    app_id: String,
    dir: String,
) -> AppResult<Vec<AppFileEntry>> {
    Ok(locate(&app, &project_id, &app_id)?.list_files(&dir)?)
}

/// A file's absolute path in the App's data folder, to give it to a run.
#[tauri::command]
#[specta::specta]
pub fn app_file_path(
    app: AppHandle,
    project_id: String,
    app_id: String,
    path: String,
) -> AppResult<String> {
    Ok(locate(&app, &project_id, &app_id)?
        .data_path(&path)?
        .to_string_lossy()
        .into_owned())
}

/// A folder under one of the App's agents' `reports/` or `pulls/`.
#[tauri::command]
#[specta::specta]
pub fn list_agent_outputs(
    app: AppHandle,
    project_id: String,
    app_id: String,
    agent_id: String,
    dir: String,
) -> AppResult<Vec<AppFileEntry>> {
    Ok(locate(&app, &project_id, &app_id)?.list_agent_outputs(&agent_id, &dir)?)
}

/// A file under one of the App's agents' `reports/` or `pulls/`; `null` when
/// there's none.
#[tauri::command]
#[specta::specta]
pub fn read_agent_output(
    app: AppHandle,
    project_id: String,
    app_id: String,
    agent_id: String,
    path: String,
) -> AppResult<Option<AppFileText>> {
    Ok(locate(&app, &project_id, &app_id)?.read_agent_output(&agent_id, &path)?)
}

/// A file's absolute path under one of the App's agents' `reports/` or
/// `pulls/`, to copy.
#[tauri::command]
#[specta::specta]
pub fn agent_output_path(
    app: AppHandle,
    project_id: String,
    app_id: String,
    agent_id: String,
    path: String,
) -> AppResult<String> {
    Ok(locate(&app, &project_id, &app_id)?
        .agent_output_path(&agent_id, &path)?
        .to_string_lossy()
        .into_owned())
}

/// The open pull requests waiting on the user's review (requested or
/// assigned) in every repo of DevSpace's clients with a GitHub `origin`,
/// read with the user's own `gh`. Kept for five minutes; `refresh` reads
/// again. A repo that can't be read says why in its `error`.
#[tauri::command]
#[specta::specta]
pub async fn waiting_pull_requests(app: AppHandle, refresh: bool) -> AppResult<WaitingPulls> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = Store::in_data_dir(&app.state::<AppPaths>().data_dir);
        let env = app.state::<ShellEnv>().get();
        app.state::<WaitingPullsCache>()
            .get(refresh, |slugs| github::read(&store, &Gh::new(env), slugs))
    })
    .await
    .map_err(|e| AppError::Io(format!("Couldn't read the pull requests: {e}")))
}

/// One turn of a chat about a suggested comment (the code review App's Ask):
/// adds `message` to the chat file at `chat_path` in the App's data folder
/// (`chats/…/<id>.json`), runs Claude Code read-only on it with the runner's
/// guardrails, streams the answer to `on_event` and saves it. `context`'s
/// `prompt` opens a new chat. Refused while the chat has a turn going.
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn app_chat_send(
    app: AppHandle,
    project_id: String,
    app_id: String,
    agent_id: String,
    chat_path: String,
    context: ChatContext,
    message: String,
    on_event: Channel<ChatEvent>,
) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let projects = app.state::<Registry>().get_or_scan(&app.state::<Db>())?;
        let located = apps::locate(&projects, &project_id, &app_id)?;
        let data_dir = app.state::<AppPaths>().data_dir.clone();
        let setup = ChatSetup {
            claude: "claude".into(),
            worktrees: data_dir.join("worktrees"),
            store: Store::in_data_dir(&data_dir),
            env: app.state::<ShellEnv>().get(),
            timeout: chat::TURN_TIMEOUT,
        };
        let turn = chat::prepare(
            &setup,
            &projects,
            &located,
            &project_id,
            &agent_id,
            &chat_path,
            &context,
            &message,
        )?;
        app.state::<Chats>().start(turn, located, move |event| {
            let _ = on_event.send(event);
        })?;
        Ok(())
    })
    .await
    .map_err(|e| AppError::Io(format!("Couldn't start the chat: {e}")))?
}

/// Stops the chat's turn, if one is going: SIGTERM to Claude Code's process
/// group, SIGKILL after 5 seconds. Whether one was going.
#[tauri::command]
#[specta::specta]
pub fn app_chat_stop(
    app: AppHandle,
    project_id: String,
    app_id: String,
    chat_path: String,
) -> AppResult<bool> {
    let file = locate(&app, &project_id, &app_id)?.data_path(&chat_path)?;
    Ok(app.state::<Chats>().stop(&file))
}
