//! Claude accounts owned by DevSpace: one file each in the store's
//! `claude-accounts/` folder, so the deny lists and masking that cover the
//! store cover them too:
//!
//! ```text
//! clients/claude-accounts/<name>.env
//!   CLAUDE_CODE_OAUTH_TOKEN   from `claude setup-token`, run by the user
//!   MODEL                     a default model (e.g. `opus`); empty for Claude Code's
//!   EFFORT                    a default effort (`EFFORTS`); empty for Claude Code's
//!   ADDED                     when the token was saved (YYYY-MM-DD, local)
//!   FAILOVER                  1 when a queued run may move onto it, else 0 (on when missing)
//!   DEFAULT                   1 on the one account runs use when nothing names one
//! ```
//!
//! The user runs `claude setup-token` in their own terminal and pastes the
//! token, so it's never in a run's output. Tokens last a year from `ADDED`;
//! Home warns `EXPIRY_WARNING_DAYS` before. The default account is a flag on
//! its file, not in the database, so agent mode reads it on its own; only
//! runner agents and App chats use it, never the hand-written tools. Without
//! one, runs use Claude Code's own login, whose queue slot is `default`, so
//! no account may have that name. Models are picked from one list, `MODELS`,
//! everywhere a model is chosen.
//!
//! A run gives Claude Code the token as `CLAUDE_CODE_OAUTH_TOKEN` and a
//! config folder of the account's own (`claude-config/<name>/` in the data
//! folder, `700`), made on first use and holding no credentials. Like the
//! store, that folder is on every agent's deny list.
//!
//! The token never leaves this module but to agent mode, which hands it to
//! Claude Code (or pi's Claude Code child) in its environment: views carry a
//! hint at most.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    ACCOUNTS_DIR, ClientsError, ClientsResult, Store, check_name, ensure_private_dir, env_names,
    rename_via_tmp, values_of,
};
use crate::envfile;
use crate::paths::tilde;

/// The token's key, as Claude Code reads it from its environment.
pub const TOKEN_KEY: &str = "CLAUDE_CODE_OAUTH_TOKEN";
pub const MODEL_KEY: &str = "MODEL";
pub const EFFORT_KEY: &str = "EFFORT";
pub const ADDED_KEY: &str = "ADDED";
pub const FAILOVER_KEY: &str = "FAILOVER";
/// `1` on the one account runs use when nothing names one.
pub const DEFAULT_KEY: &str = "DEFAULT";
/// The efforts Claude Code's `--effort` takes, as the agent settings form
/// offers them.
pub const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];
/// The models an account, a run or an agent can choose, as Claude Code's
/// `--model` takes them: the aliases for the latest of each, then the ones
/// pinned to a version. A model saved before this list (any one word) still
/// works and is shown as it is.
pub const MODELS: &[(&str, &str)] = &[
    ("fable", "Fable (latest)"),
    ("opus", "Opus (latest)"),
    ("sonnet", "Sonnet (latest)"),
    ("haiku", "Haiku (latest)"),
    ("claude-fable-5-1", "Fable 5.1"),
    ("claude-opus-5-5", "Opus 5.5"),
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-haiku-5-5", "Haiku 5.5"),
];
/// The accounts' Claude Code config folders, in DevSpace's data folder.
pub const CONFIG_DIR: &str = "claude-config";
/// How long a `claude setup-token` token lasts.
pub const TOKEN_DAYS: i64 = 365;
/// How long before a token expires Home and the account's row warn.
pub const EXPIRY_WARNING_DAYS: i64 = 30;
/// Longest model name taken.
const MAX_MODEL: usize = 100;

/// One account as runs use it, with its token. Never sent to the window:
/// views are [`ClaudeAccount`].
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub token: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// YYYY-MM-DD.
    pub added: Option<String>,
    pub failover: bool,
    /// The account runs use when neither the run, the agent nor the client
    /// names one (Settings › Claude accounts).
    pub is_default: bool,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("name", &self.name)
            .field("token", &self.token.as_ref().map(|_| "••••"))
            .field("model", &self.model)
            .field("effort", &self.effort)
            .field("added", &self.added)
            .field("failover", &self.failover)
            .field("is_default", &self.is_default)
            .finish()
    }
}

impl Account {
    fn from_values(name: String, values: &BTreeMap<String, String>) -> Account {
        let get = |k: &str| {
            values
                .get(k)
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        Account {
            token: get(TOKEN_KEY),
            model: get(MODEL_KEY),
            effort: get(EFFORT_KEY),
            added: get(ADDED_KEY).filter(|d| parse_date(d).is_some()),
            // On unless it says otherwise.
            failover: get(FAILOVER_KEY).is_none_or(|v| v != "0"),
            is_default: get(DEFAULT_KEY).is_some_and(|v| v == "1"),
            name,
        }
    }

    /// When its token stops working: a year after it was saved.
    pub fn expires_on(&self) -> Option<String> {
        self.added
            .as_deref()
            .and_then(parse_date)
            .map(|d| format_date(d + TOKEN_DAYS))
    }

    /// Days from `today` (YYYY-MM-DD) until the token expires; negative once
    /// it has.
    pub fn days_left(&self, today: &str) -> Option<i64> {
        let added = parse_date(self.added.as_deref()?)?;
        Some(added + TOKEN_DAYS - parse_date(today)?)
    }
}

/// An account for Settings › Claude accounts: its token as a hint at most.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAccount {
    pub name: String,
    /// Its default model; `None` for Claude Code's.
    pub model: Option<String>,
    /// Its default effort; `None` for Claude Code's.
    pub effort: Option<String>,
    /// When the token was saved (YYYY-MM-DD).
    pub added: Option<String>,
    /// A year after `added` (YYYY-MM-DD).
    pub expires_on: Option<String>,
    /// Within 30 days of `expires_on`, or past it.
    pub expires_soon: bool,
    pub expired: bool,
    /// A queued run may move onto it when fail-over is on.
    pub failover: bool,
    /// Runs use it when nothing else names an account.
    pub is_default: bool,
    pub token_set: bool,
    /// `••••` and the token's last four characters.
    pub token_hint: Option<String>,
    /// While it's paused after a rate limit, when that ends (ISO).
    pub paused_until: Option<String>,
    /// The clients and repos whose own settings name it (`CLAUDE_ACCOUNT`).
    pub used_by: Vec<String>,
    /// The file's version, for saving.
    pub version: String,
    pub display_path: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAccountList {
    pub accounts: Vec<ClaudeAccount>,
    /// The fail-over setting (`claudeFailover`).
    pub failover: bool,
    /// The models an account, a run or an agent can choose (`MODELS`).
    pub models: Vec<ModelChoice>,
    /// The efforts an account, a run or an agent can choose.
    pub efforts: Vec<String>,
    pub display_dir: String,
}

/// One of `MODELS`: what Claude Code is given, and what the dropdown says.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ModelChoice {
    pub value: String,
    pub label: String,
}

/// A model's name from `MODELS`, else the model as it was saved.
pub fn model_label(model: &str) -> String {
    MODELS
        .iter()
        .find(|(value, _)| *value == model)
        .map_or_else(|| model.to_string(), |(_, label)| label.to_string())
}

/// Refuses an account name the store or the run queue keeps: `default` is
/// the slot of runs that use no account.
fn check_account_name(name: &str) -> ClientsResult<()> {
    check_name(name)?;
    if name.eq_ignore_ascii_case(crate::runs::slots::DEFAULT_ACCOUNT) {
        return Err(ClientsError::Invalid(
            "`default` means Claude Code's own login on this Mac; pick another name.".into(),
        ));
    }
    Ok(())
}

/// `MODELS` for the UI.
pub fn model_choices() -> Vec<ModelChoice> {
    MODELS
        .iter()
        .map(|(value, label)| ModelChoice {
            value: value.to_string(),
            label: label.to_string(),
        })
        .collect()
}

/// What Save changes on an account; a field left out stays as it is.
#[derive(Debug, Clone, Default, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountChanges {
    /// Empty for Claude Code's default.
    #[serde(default)]
    pub model: Option<String>,
    /// Empty for Claude Code's default, else one of `EFFORTS`.
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub failover: Option<bool>,
    /// A new token from `claude setup-token`; `ADDED` becomes today.
    #[serde(default)]
    pub token: Option<String>,
}

/// Refuses a token that's empty, has a line break or a space in it.
fn check_token(token: &str) -> ClientsResult<String> {
    let token = token.trim();
    if token.is_empty() {
        return Err(ClientsError::Invalid(
            "Paste the token `claude setup-token` printed.".into(),
        ));
    }
    if token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ClientsError::Invalid(
            "The token is one line with no spaces: paste only the token.".into(),
        ));
    }
    Ok(token.to_string())
}

fn check_model(model: &str) -> ClientsResult<String> {
    let model = model.trim();
    if model.len() > MAX_MODEL || model.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ClientsError::Invalid(
            "A model is one word, e.g. opus, sonnet or claude-opus-5-5.".into(),
        ));
    }
    Ok(model.to_string())
}

fn check_effort(effort: &str) -> ClientsResult<String> {
    let effort = effort.trim();
    if !effort.is_empty() && !EFFORTS.contains(&effort) {
        return Err(ClientsError::Invalid(format!(
            "The effort is one of: {}.",
            EFFORTS.join(", ")
        )));
    }
    Ok(effort.to_string())
}

impl Store {
    pub(crate) fn accounts_dir(&self) -> PathBuf {
        self.dir.join(ACCOUNTS_DIR)
    }

    fn account_path(&self, name: &str) -> PathBuf {
        self.accounts_dir().join(format!("{name}.env"))
    }

    /// The accounts' Claude Code config folders, beside the store in the
    /// data folder.
    pub fn claude_config_root(&self) -> PathBuf {
        self.dir.parent().unwrap_or(Path::new("/")).join(CONFIG_DIR)
    }

    /// Every account's name, sorted ignoring case. A symbolic link is never
    /// listed, nor is a folder that is one.
    pub fn account_names(&self) -> Vec<String> {
        let dir = self.accounts_dir();
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_dir()) {
            return Vec::new();
        }
        env_names(&dir)
    }

    /// The account's name as the store spells it, matched ignoring case.
    pub fn find_account(&self, name: &str) -> Option<String> {
        self.account_names()
            .into_iter()
            .find(|n| n.eq_ignore_ascii_case(name))
    }

    /// One account with its token, found ignoring case.
    pub fn account(&self, name: &str) -> ClientsResult<Option<Account>> {
        let Some(found) = self.find_account(name) else {
            return Ok(None);
        };
        let values = values_of(&Self::read_file(&self.account_path(&found))?);
        Ok(Some(Account::from_values(found, &values)))
    }

    /// Every account with its token.
    pub fn accounts(&self) -> ClientsResult<Vec<Account>> {
        self.account_names()
            .into_iter()
            .map(|n| {
                let values = values_of(&Self::read_file(&self.account_path(&n))?);
                Ok(Account::from_values(n, &values))
            })
            .collect()
    }

    /// The account runs use when nothing names one, if one is set.
    pub fn default_account(&self) -> Option<Account> {
        self.accounts().ok()?.into_iter().find(|a| a.is_default)
    }

    /// Makes `name` the default account (`None` for Claude Code's own
    /// login): `DEFAULT=1` on its file, and off on every other.
    pub fn set_default_account(&self, name: Option<&str>) -> ClientsResult<Option<String>> {
        let chosen = match name.map(str::trim).filter(|n| !n.is_empty()) {
            None => None,
            Some(n) => Some(
                self.find_account(n)
                    .ok_or_else(|| ClientsError::NotFound(format!("Claude account called {n}")))?,
            ),
        };
        for n in self.account_names() {
            let path = self.account_path(&n);
            let mut file = Self::read_file(&path)?;
            let on = chosen.as_deref() == Some(n.as_str());
            let was = values_of(&file)
                .get(DEFAULT_KEY)
                .is_some_and(|v| v.trim() == "1");
            if on != was {
                file.set(DEFAULT_KEY, if on { "1" } else { "0" })?;
                envfile::write_atomic(&path, &file.render(), 0o600)?;
            }
        }
        Ok(chosen)
    }

    /// The clients and repos whose own settings name `account`.
    fn account_users(&self, account: &str) -> Vec<String> {
        let names_it = |path: &Path| {
            Self::read_file(path).is_ok_and(|f| {
                values_of(&f)
                    .get("CLAUDE_ACCOUNT")
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case(account))
            })
        };
        let mut out: Vec<String> = self
            .client_names()
            .into_iter()
            .filter(|c| names_it(&self.client_file(c)))
            .collect();
        out.extend(
            self.repos()
                .into_iter()
                .filter(|r| names_it(&r.path))
                .map(|r| r.name),
        );
        out
    }

    fn account_view(
        &self,
        account: &Account,
        pauses: &BTreeMap<String, String>,
        today: &str,
    ) -> ClaudeAccount {
        let path = self.account_path(&account.name);
        let days = account.days_left(today);
        ClaudeAccount {
            name: account.name.clone(),
            model: account.model.clone(),
            effort: account.effort.clone(),
            added: account.added.clone(),
            expires_on: account.expires_on(),
            expires_soon: days.is_some_and(|d| d <= EXPIRY_WARNING_DAYS),
            expired: days.is_some_and(|d| d < 0),
            failover: account.failover,
            is_default: account.is_default,
            token_set: account.token.is_some(),
            token_hint: account
                .token
                .as_deref()
                .and_then(crate::config::secret_hint),
            paused_until: pauses.get(&account.name).cloned(),
            used_by: self.account_users(&account.name),
            version: crate::config::version(&path),
            display_path: tilde(&path),
        }
    }

    /// Every account for its page. `pauses` are the accounts paused now
    /// (`runs::slots::pauses`, past ones left out); `today` is YYYY-MM-DD.
    pub fn list_accounts(
        &self,
        pauses: &BTreeMap<String, String>,
        today: &str,
        failover: bool,
    ) -> ClientsResult<ClaudeAccountList> {
        Ok(ClaudeAccountList {
            accounts: self
                .accounts()?
                .iter()
                .map(|a| self.account_view(a, pauses, today))
                .collect(),
            failover,
            models: model_choices(),
            efforts: EFFORTS.iter().map(|e| e.to_string()).collect(),
            display_dir: tilde(&self.accounts_dir()),
        })
    }

    /// One account for its page.
    pub fn read_account(
        &self,
        name: &str,
        pauses: &BTreeMap<String, String>,
        today: &str,
    ) -> ClientsResult<ClaudeAccount> {
        let account = self
            .account(name)?
            .ok_or_else(|| ClientsError::NotFound(format!("Claude account called {name}")))?;
        Ok(self.account_view(&account, pauses, today))
    }

    /// Adds an account with the token `claude setup-token` printed, today as
    /// its `ADDED` and fail-over on. Names are unique ignoring case.
    pub fn add_account(&self, name: &str, token: &str, today: &str) -> ClientsResult<String> {
        check_account_name(name)?;
        if let Some(existing) = self.find_account(name) {
            return Err(ClientsError::Invalid(format!(
                "There's already a {existing} account."
            )));
        }
        let token = check_token(token)?;
        let path = self.account_path(name);
        if fs::symlink_metadata(&path).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&path)
            )));
        }
        let mut file = envfile::parse(
            "# A Claude account: its token from `claude setup-token`, its defaults,\n\
             # and whether a queued run may move onto it when another hits its limit.\n",
        );
        file.set(TOKEN_KEY, &token)?;
        file.set(MODEL_KEY, "")?;
        file.set(EFFORT_KEY, "")?;
        file.set(ADDED_KEY, today)?;
        file.set(FAILOVER_KEY, "1")?;
        self.ensure_dir()?;
        ensure_private_dir(&self.accounts_dir())?;
        envfile::write_atomic(&path, &file.render(), 0o600)?;
        Ok(name.to_string())
    }

    /// Saves an account's model, effort, fail-over switch or a new token, if
    /// its file hasn't changed since `version_seen`.
    pub fn save_account(
        &self,
        name: &str,
        version_seen: &str,
        changes: &AccountChanges,
        today: &str,
    ) -> ClientsResult<String> {
        let found = self
            .find_account(name)
            .ok_or_else(|| ClientsError::NotFound(format!("Claude account called {name}")))?;
        let path = self.account_path(&found);
        if crate::config::version(&path) != version_seen {
            return Err(ClientsError::Conflict(format!("The {found} account")));
        }
        let mut file = Self::read_file(&path)?;
        if let Some(model) = &changes.model {
            file.set(MODEL_KEY, &check_model(model)?)?;
        }
        if let Some(effort) = &changes.effort {
            file.set(EFFORT_KEY, &check_effort(effort)?)?;
        }
        if let Some(on) = changes.failover {
            file.set(FAILOVER_KEY, if on { "1" } else { "0" })?;
        }
        if let Some(token) = &changes.token {
            file.set(TOKEN_KEY, &check_token(token)?)?;
            file.set(ADDED_KEY, today)?;
        }
        envfile::write_atomic(&path, &file.render(), 0o600)?;
        Ok(found)
    }

    /// Renames an account's file and its config folder. Changing only the
    /// case is allowed. Clients that name it keep the old name.
    pub fn rename_account(&self, from: &str, to: &str) -> ClientsResult<String> {
        check_account_name(to)?;
        let found = self
            .find_account(from)
            .ok_or_else(|| ClientsError::NotFound(format!("Claude account called {from}")))?;
        if found == to {
            return Ok(found);
        }
        if let Some(other) = self.find_account(to)
            && other != found
        {
            return Err(ClientsError::Invalid(format!(
                "There's already a {other} account."
            )));
        }
        let target = self.account_path(to);
        if !found.eq_ignore_ascii_case(to) && fs::symlink_metadata(&target).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&target)
            )));
        }
        let config = self.claude_config_root();
        let (old_dir, new_dir) = (config.join(&found), config.join(to));
        let moves_dir = fs::symlink_metadata(&old_dir).is_ok_and(|m| m.file_type().is_dir());
        if moves_dir && !found.eq_ignore_ascii_case(to) && fs::symlink_metadata(&new_dir).is_ok() {
            return Err(ClientsError::Invalid(format!(
                "{} is in the way.",
                tilde(&new_dir)
            )));
        }
        rename_via_tmp(&self.account_path(&found), &target)?;
        if moves_dir {
            rename_via_tmp(&old_dir, &new_dir)?;
        }
        Ok(to.to_string())
    }

    /// Removes an account: its file and its config folder go to `trash` (the
    /// Trash, in the app). Returns where the file went.
    pub fn remove_account(
        &self,
        name: &str,
        trash: impl Fn(&Path) -> Result<PathBuf, String>,
    ) -> ClientsResult<PathBuf> {
        let found = self
            .find_account(name)
            .ok_or_else(|| ClientsError::NotFound(format!("Claude account called {name}")))?;
        let moved = trash(&self.account_path(&found)).map_err(ClientsError::Invalid)?;
        let config = self.claude_config_root().join(&found);
        if fs::symlink_metadata(&config).is_ok_and(|m| m.file_type().is_dir()) {
            trash(&config).map_err(ClientsError::Invalid)?;
        }
        Ok(moved)
    }

    /// The account's Claude Code config folder (`claude-config/<name>/`),
    /// made private to the user on first use. Holds no credentials: the
    /// token travels in the environment.
    pub fn account_config_dir(&self, name: &str) -> ClientsResult<PathBuf> {
        let found = self
            .find_account(name)
            .ok_or_else(|| ClientsError::NotFound(format!("Claude account called {name}")))?;
        let root = self.claude_config_root();
        ensure_private_dir(&root)?;
        let dir = root.join(&found);
        ensure_private_dir(&dir)?;
        Ok(dir)
    }

    /// Whether the account's file is there (for tests and checks).
    #[cfg(test)]
    pub fn account_exists(&self, name: &str) -> bool {
        self.find_account(name)
            .is_some_and(|n| super::is_regular_file(&self.account_path(&n)))
    }
}

// ---- dates ----

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYY-MM-DD` as days since 1970, if it's a real date.
pub fn parse_date(text: &str) -> Option<i64> {
    let mut parts = text.trim().splitn(3, '-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    (civil_from_days(days) == (y, m, d)).then_some(days)
}

pub fn format_date(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The local date of `secs` (seconds since 1970) as YYYY-MM-DD.
pub fn local_date(secs: i64) -> String {
    let t = secs as libc::time_t;
    // SAFETY: localtime_r writes only into the struct we pass.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!(
        "{:04}-{:02}-{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::in_data_dir(tmp.path());
        (tmp, store)
    }

    const TOKEN: &str = "sk-ant-oat01-fixture-token-1234";

    #[test]
    fn works_out_dates() {
        assert_eq!(parse_date("1970-01-01"), Some(0));
        assert_eq!(
            format_date(parse_date("2026-11-06").unwrap() + 365),
            "2027-11-06"
        );
        assert_eq!(
            format_date(parse_date("2028-02-29").unwrap() + 365),
            "2029-02-28"
        );
        assert_eq!(parse_date("2026-02-30"), None);
        assert_eq!(parse_date("nope"), None);
        assert_eq!(local_date(0).len(), 10);
    }

    #[test]
    fn adds_lists_saves_renames_and_removes_accounts() {
        let (_tmp, store) = store();
        assert!(store.account_names().is_empty());
        store.add_account("work", TOKEN, "2026-11-06").unwrap();

        // Private, and the token never in a view.
        let dir = store.accounts_dir();
        let mode = |p: &Path| {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(p).unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join("work.env")), 0o600);
        let list = store
            .list_accounts(&BTreeMap::new(), "2026-11-06", false)
            .unwrap();
        let text = serde_json::to_string(&list).unwrap();
        assert!(!text.contains(TOKEN), "{text}");
        let a = &list.accounts[0];
        assert_eq!(a.name, "work");
        assert!(a.token_set && a.failover && !a.expires_soon && !a.expired);
        assert_eq!(a.token_hint.as_deref(), Some("••••1234"));
        assert_eq!(a.added.as_deref(), Some("2026-11-06"));
        assert_eq!(a.expires_on.as_deref(), Some("2027-11-06"));
        assert_eq!(list.efforts, EFFORTS);
        assert_eq!(list.models.len(), MODELS.len());
        assert_eq!(list.models[1].value, "opus");
        assert_eq!(model_label("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_label("claude-opus-4-1"), "claude-opus-4-1");
        assert!(!format!("{:?}", store.account("work").unwrap()).contains(TOKEN));

        // Names: unique ignoring case, the store's own names refused.
        for bad in ["WORK", "claude-accounts", "Default", "a/b", ""] {
            assert!(
                store.add_account(bad, TOKEN, "2026-11-06").is_err(),
                "{bad}"
            );
        }
        // Tokens: one line, not empty.
        for bad in ["", "  ", "abc\ndef", "abc def"] {
            assert!(
                store.add_account("spare", bad, "2026-11-06").is_err(),
                "{bad:?}"
            );
        }

        // Model, effort, fail-over, a new token; a changed file is a conflict.
        let version = a.version.clone();
        let changes = AccountChanges {
            model: Some("opus".into()),
            effort: Some("high".into()),
            failover: Some(false),
            token: None,
        };
        store
            .save_account("Work", &version, &changes, "2026-12-01")
            .unwrap();
        assert!(matches!(
            store.save_account("work", &version, &changes, "2026-12-01"),
            Err(ClientsError::Conflict(_))
        ));
        let acct = store.account("work").unwrap().unwrap();
        assert_eq!(acct.model.as_deref(), Some("opus"));
        assert_eq!(acct.effort.as_deref(), Some("high"));
        assert!(!acct.failover);
        assert_eq!(acct.added.as_deref(), Some("2026-11-06"), "same token");
        let v = crate::config::version(&dir.join("work.env"));
        assert!(
            store
                .save_account(
                    "work",
                    &v,
                    &AccountChanges {
                        effort: Some("extreme".into()),
                        ..Default::default()
                    },
                    "2026-12-01"
                )
                .is_err()
        );
        store
            .save_account(
                "work",
                &v,
                &AccountChanges {
                    token: Some(" sk-ant-oat01-new-token-5678 ".into()),
                    model: Some(String::new()),
                    ..Default::default()
                },
                "2026-12-01",
            )
            .unwrap();
        let acct = store.account("work").unwrap().unwrap();
        assert_eq!(acct.token.as_deref(), Some("sk-ant-oat01-new-token-5678"));
        assert_eq!(acct.added.as_deref(), Some("2026-12-01"));
        assert_eq!(acct.model, None, "back to Claude Code's default");

        // Who names it.
        fs::create_dir_all(store.dir.join("Chill")).unwrap();
        fs::write(store.dir.join("Chill/client.env"), "CLAUDE_ACCOUNT=work\n").unwrap();
        fs::write(store.dir.join("Chill/Chill_Web.env"), "JIRA_PROJECT=CW\n").unwrap();
        fs::write(store.dir.join("Chill/FP_BAU.env"), "CLAUDE_ACCOUNT=WORK\n").unwrap();
        let view = store
            .read_account("work", &BTreeMap::new(), "2026-12-01")
            .unwrap();
        assert_eq!(view.used_by, ["Chill", "FP_BAU"]);
        // Accounts aren't clients or repos.
        assert!(!store.client_names().iter().any(|c| c == ACCOUNTS_DIR));
        assert!(store.find_repo("work").is_none());

        // Its config folder: made on first use, private, renamed with it.
        let config = store.account_config_dir("WORK").unwrap();
        assert_eq!(
            config,
            store.dir.parent().unwrap().join("claude-config/work")
        );
        assert_eq!(mode(&config), 0o700);
        assert_eq!(mode(config.parent().unwrap()), 0o700);
        assert_eq!(store.rename_account("work", "main").unwrap(), "main");
        assert!(store.account_exists("main") && !store.account_exists("work"));
        assert!(store.claude_config_root().join("main").is_dir());
        assert!(!config.exists());
        store.add_account("spare", TOKEN, "2026-11-06").unwrap();
        assert!(store.rename_account("spare", "MAIN").is_err());
        assert_eq!(store.rename_account("main", "Main").unwrap(), "Main");
        assert_eq!(store.account_names(), ["Main", "spare"]);

        // Remove: the file and its config folder, to the Trash.
        let trashed = std::cell::RefCell::new(Vec::new());
        let trash_dir = store.dir.parent().unwrap().join("trash");
        fs::create_dir_all(&trash_dir).unwrap();
        let trash = |p: &Path| {
            let to = trash_dir.join(p.file_name().unwrap());
            fs::rename(p, &to).map_err(|e| e.to_string())?;
            trashed.borrow_mut().push(to.clone());
            Ok(to)
        };
        store.remove_account("main", trash).unwrap();
        assert_eq!(trashed.borrow().len(), 2);
        assert_eq!(store.account_names(), ["spare"]);
        assert!(store.remove_account("main", trash).is_err());
    }

    #[test]
    fn warns_a_month_before_a_token_expires() {
        let (_tmp, store) = store();
        store.add_account("old", TOKEN, "2025-11-20").unwrap();
        store.add_account("new", TOKEN, "2026-11-01").unwrap();
        store.add_account("gone", TOKEN, "2025-01-01").unwrap();
        let list = store
            .list_accounts(&BTreeMap::new(), "2026-11-06", true)
            .unwrap();
        let by = |n: &str| list.accounts.iter().find(|a| a.name == n).unwrap();
        assert!(by("old").expires_soon && !by("old").expired);
        assert!(!by("new").expires_soon);
        assert!(by("gone").expires_soon && by("gone").expired);
        assert!(list.failover);
        let mut pauses = BTreeMap::new();
        pauses.insert("new".to_string(), "2026-11-06T12:00:00Z".to_string());
        let list = store.list_accounts(&pauses, "2026-11-06", true).unwrap();
        assert_eq!(
            list.accounts
                .iter()
                .find(|a| a.name == "new")
                .unwrap()
                .paused_until
                .as_deref(),
            Some("2026-11-06T12:00:00Z")
        );
    }
}
