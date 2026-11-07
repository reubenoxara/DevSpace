//! Commands for Settings › Claude accounts: DevSpace's own Claude accounts
//! (`clients::accounts`) and the fail-over setting. A token goes in (Add,
//! Replace) but never comes back out: views carry a hint at most.

use std::collections::BTreeMap;

use tauri::{AppHandle, Manager};

use crate::clients::Store;
use crate::clients::accounts::{AccountChanges, ClaudeAccount, ClaudeAccountList, local_date};
use crate::db::Db;
use crate::error::AppResult;
use crate::paths::AppPaths;
use crate::runs::slots;

fn store(app: &AppHandle) -> Store {
    Store::in_data_dir(&app.state::<AppPaths>().data_dir)
}

fn today() -> String {
    local_date(crate::home::now_secs())
}

/// Accounts paused now after a rate limit, with when that ends.
fn pauses(app: &AppHandle) -> AppResult<BTreeMap<String, String>> {
    let conn = app.state::<Db>();
    let conn = conn.lock()?;
    let now = slots::now(&conn)?;
    Ok(slots::pauses(&conn)
        .into_iter()
        .filter(|(_, until)| until.as_str() > now.as_str())
        .collect())
}

/// Every account (model, effort, when its token expires, whether it's
/// paused, who names it) and the fail-over setting; tokens as hints only.
#[tauri::command]
#[specta::specta]
pub fn list_claude_accounts(app: AppHandle) -> AppResult<ClaudeAccountList> {
    let pauses = pauses(&app)?;
    let failover = slots::failover_enabled(&*app.state::<Db>().lock()?);
    Ok(store(&app).list_accounts(&pauses, &today(), failover)?)
}

/// Adds an account with the token `claude setup-token` printed in the
/// user's own terminal.
#[tauri::command]
#[specta::specta]
pub fn add_claude_account(app: AppHandle, name: String, token: String) -> AppResult<ClaudeAccount> {
    let store = store(&app);
    let name = store.add_account(name.trim(), &token, &today())?;
    super::clients::rescan(&app);
    Ok(store.read_account(&name, &pauses(&app)?, &today())?)
}

/// Saves an account's model, effort, fail-over switch or a new token, if its
/// file hasn't changed since `version`.
#[tauri::command]
#[specta::specta]
pub fn save_claude_account(
    app: AppHandle,
    name: String,
    version: String,
    changes: AccountChanges,
) -> AppResult<ClaudeAccount> {
    let store = store(&app);
    let name = store.save_account(&name, &version, &changes, &today())?;
    Ok(store.read_account(&name, &pauses(&app)?, &today())?)
}

/// Renames an account and its config folder. Clients, schedules and agents
/// that name it keep the old name.
#[tauri::command]
#[specta::specta]
pub fn rename_claude_account(app: AppHandle, name: String, to: String) -> AppResult<ClaudeAccount> {
    let store = store(&app);
    let name = store.rename_account(&name, to.trim())?;
    super::clients::rescan(&app);
    Ok(store.read_account(&name, &pauses(&app)?, &today())?)
}

/// Moves an account's file and its config folder to the Trash.
#[tauri::command]
#[specta::specta]
pub fn remove_claude_account(app: AppHandle, name: String) -> AppResult<()> {
    store(&app).remove_account(&name, crate::trash::move_to_trash)?;
    super::clients::rescan(&app);
    Ok(())
}

/// Makes `name` the account runner agents and chats use when nothing names
/// one; `null` goes back to Claude Code's own login.
#[tauri::command]
#[specta::specta]
pub fn set_claude_default_account(
    app: AppHandle,
    name: Option<String>,
) -> AppResult<ClaudeAccountList> {
    store(&app).set_default_account(name.as_deref())?;
    list_claude_accounts(app)
}

/// Turns fail-over on or off: whether a queued runner agent run on a paused
/// account moves to another account that has room.
#[tauri::command]
#[specta::specta]
pub fn set_claude_failover(app: AppHandle, on: bool) -> AppResult<bool> {
    let db = app.state::<Db>();
    let conn = db.lock()?;
    slots::set_failover(&conn, on)?;
    Ok(slots::failover_enabled(&conn))
}
