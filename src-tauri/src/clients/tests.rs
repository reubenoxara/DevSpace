//! Hand-written fixtures only: no real client's names or values.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::import::{self, ImportChoice, KeyState, SourceFile};
use super::*;

const TOKEN: &str = "tok-fixture-0123456789abcd";
const OTHER_TOKEN: &str = "tok-fixture-zyxwvutsrq9876";
const DB_URL: &str = "postgres://reader:pw-fixture-123@db.example.com/stage";

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::in_data_dir(tmp.path());
    (tmp, store)
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn set(key: &str, value: &str) -> EnvChange {
    EnvChange::Set {
        key: key.into(),
        value: value.into(),
    }
}

/// Writes a file in the store, making its folder.
fn put(store: &Store, rel: &str, text: &str) {
    let path = store.dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A trash that moves files into `bin` and returns where they went.
fn bin(dir: &Path) -> impl FnMut(&Path) -> Result<PathBuf, String> + '_ {
    fs::create_dir_all(dir).unwrap();
    move |p: &Path| {
        let to = dir.join(format!(
            "{}-{}",
            fs::read_dir(dir).unwrap().count(),
            p.file_name().unwrap().to_string_lossy()
        ));
        fs::rename(p, &to).map_err(|e| e.to_string())?;
        Ok(to)
    }
}

#[test]
fn creates_clients_and_repos_from_their_templates_private_to_the_user() {
    let (_tmp, store) = store();
    let view = store.create_client("Acme").unwrap();
    assert_eq!(view.kind, ViewKind::Client);
    assert_eq!(view.name.as_deref(), Some("Acme"));
    assert!(view.exists);
    assert_eq!(mode(&store.dir), 0o700);
    assert_eq!(mode(&store.dir.join("Acme")), 0o700);
    assert_eq!(mode(&store.dir.join("Acme/client.env")), 0o600);
    let text = fs::read_to_string(store.dir.join("Acme/client.env")).unwrap();
    assert!(text.starts_with("# Jira\nJIRA_URL=\n"), "{text}");
    assert!(!text.contains("JIRA_PROJECT"));

    let repo = store.create_repo("acme", "Acme_Web").unwrap();
    assert_eq!(repo.kind, ViewKind::Repo);
    assert_eq!(repo.client.as_deref(), Some("Acme"));
    assert_eq!(mode(&store.dir.join("Acme/Acme_Web.env")), 0o600);
    for (_, _, keys) in REPO_GROUPS {
        for (k, _) in keys.iter() {
            assert!(repo.vars.iter().any(|v| v.key == *k && v.empty), "{k}");
        }
    }
    assert_eq!(store.names(), ["Acme_Web"]);
    assert_eq!(store.client_names(), ["Acme"]);
    assert!(store.list().unwrap().stray_files.is_empty());
    assert!(store.create_repo("Nope", "X").is_err());
}

#[test]
fn saves_keeping_comments_and_order_and_refuses_a_stale_version() {
    let (_tmp, store) = store();
    store.create_client("Acme").unwrap();
    let path = store.dir.join("Acme/Web.env");
    put(
        &store,
        "Acme/Web.env",
        "# Acme's repo\nREPO_DIR=/src/acme\n\n# keep me\nODD LINE\nDATABASE_URL='old-value'\n",
    );
    let view = store.read_repo("web").unwrap();
    let saved = store
        .save_repo(
            "WEB",
            &view.version,
            &[set("DATABASE_URL", DB_URL), set("JIRA_PROJECT", "AC")],
        )
        .unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!(
            "# Acme's repo\nREPO_DIR=/src/acme\n\n# keep me\nODD LINE\nDATABASE_URL='{DB_URL}'\nJIRA_PROJECT='AC'\n"
        )
    );
    assert_eq!(mode(&path), 0o600);
    // The version read before the save is stale now.
    let err = store
        .save_repo("Web", &view.version, &[set("JIRA_PROJECT", "X")])
        .unwrap_err();
    assert!(matches!(err, ClientsError::Conflict(_)));
    store
        .save_repo(
            "Web",
            &saved.version,
            &[EnvChange::Remove {
                key: "JIRA_PROJECT".into(),
            }],
        )
        .unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("JIRA_PROJECT"));

    // The logins and a client's file save the same way.
    let logins = store.read_logins().unwrap();
    assert!(!logins.exists);
    store
        .save_logins(&logins.version, &[set("JIRA_EMAIL", "me@example.com")])
        .unwrap();
    assert_eq!(mode(&store.dir.join(LOGINS_FILE)), 0o600);
    let client = store.read_client("ACME").unwrap();
    store
        .save_client(
            "acme",
            &client.version,
            &[set("JIRA_URL", "https://acme.example.net")],
        )
        .unwrap();
    assert!(
        store
            .save_client("Acme", &client.version, &[set("JIRA_URL", "x")])
            .is_err()
    );
}

#[test]
fn names_are_unique_ignoring_case_safe_and_not_the_stores_own() {
    let (_tmp, store) = store();
    store.create_client("Chill").unwrap();
    store.create_client("FP").unwrap();
    store.create_repo("Chill", "Chill_FE_CMS").unwrap();
    let err = store.create_client("CHILL").unwrap_err();
    assert!(err.to_string().contains("already a Chill client"), "{err}");
    // Repo names are unique across every client.
    let err = store.create_repo("FP", "CHILL_FE_CMS").unwrap_err();
    assert!(
        err.to_string().contains("already a Chill_FE_CMS repo"),
        "{err}"
    );
    // A client may share its name with a repo.
    store.create_repo("FP", "FP").unwrap();
    assert_eq!(store.find("chill_fe_cms").as_deref(), Some("Chill_FE_CMS"));
    for bad in [
        "",
        "../x",
        "a/b",
        ".hidden",
        "-dash",
        "shared",
        "SHARED",
        "logins",
        "Client",
        "claude-accounts",
        "a b",
        "x.env",
        "é",
    ] {
        assert!(store.create_client(bad).is_err(), "{bad:?}");
        assert!(store.create_repo("FP", bad).is_err(), "{bad:?}");
    }
    assert!(store.create_client(&"a".repeat(65)).is_err());
    // Symbolic links, the store's own files and stray files aren't repos or clients.
    std::os::unix::fs::symlink(
        store.dir.join("Chill/Chill_FE_CMS.env"),
        store.dir.join("Chill/Link.env"),
    )
    .unwrap();
    std::os::unix::fs::symlink(store.dir.join("Chill"), store.dir.join("Linked")).unwrap();
    put(
        &store,
        "claude-accounts/work.env",
        "CLAUDE_CODE_OAUTH_TOKEN=x\n",
    );
    put(&store, LOGINS_FILE, "A=1\n");
    put(&store, "notes.txt", "");
    assert_eq!(store.names(), ["Chill_FE_CMS", "FP"]);
    assert_eq!(store.client_names(), ["Chill", "FP"]);
    assert!(store.read_repo("Link").is_err());
    assert!(store.read_client("Linked").is_err());
    assert!(store.read_repo("client").is_err());
}

#[test]
fn renames_moves_and_deletes() {
    let (tmp, store) = store();
    store.create_client("acme").unwrap();
    store.create_client("Beta").unwrap();
    store.create_repo("acme", "web").unwrap();
    // Only the case changes.
    store.rename_client("acme", "Acme").unwrap();
    assert_eq!(store.client_names(), ["Acme", "Beta"]);
    assert!(store.rename_client("Acme", "beta").is_err(), "taken");
    assert!(store.rename_client("Acme", "../x").is_err());
    assert!(store.rename_client("Nope", "Other").is_err());
    let view = store.rename_client("Acme", "Acme_Ltd").unwrap();
    assert_eq!(view.repos[0].name, "web");
    assert_eq!(mode(&store.dir.join("Acme_Ltd")), 0o700);

    store.rename_repo("web", "Web").unwrap();
    let view = store.rename_repo("Web", "Acme_Web").unwrap();
    assert_eq!(view.client.as_deref(), Some("Acme_Ltd"));
    assert!(store.rename_repo("Acme_Web", "shared").is_err());
    let moved = store.move_repo("acme_web", "beta").unwrap();
    assert_eq!(moved.client.as_deref(), Some("Beta"));
    assert!(store.dir.join("Beta/Acme_Web.env").is_file());
    assert_eq!(mode(&store.dir.join("Beta/Acme_Web.env")), 0o600);
    assert!(store.move_repo("Acme_Web", "Nope").is_err());

    let trash = tmp.path().join("bin");
    // A client with repos can't go.
    let err = store.delete_client("Beta", bin(&trash)).unwrap_err();
    assert!(err.to_string().contains("still has repos"), "{err}");
    let to = store.delete_repo("ACME_WEB", bin(&trash)).unwrap();
    assert!(to.ends_with("0-Acme_Web.env"));
    store.delete_client("beta", bin(&trash)).unwrap();
    store.delete_client("acme_ltd", bin(&trash)).unwrap();
    assert!(store.client_names().is_empty());
    assert!(store.delete_repo("Nope", |_| Ok(PathBuf::new())).is_err());
}

#[test]
fn a_repo_builds_on_its_client_and_the_logins_and_an_empty_value_hides_nothing() {
    let (_tmp, store) = store();
    put(
        &store,
        LOGINS_FILE,
        &format!("JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\nCLAUDE_ACCOUNT=mine\n"),
    );
    put(
        &store,
        "Acme/client.env",
        "JIRA_URL=https://acme.example.net\nCLAUDE_ACCOUNT=acme\nJIRA_EMAIL=\n",
    );
    put(
        &store,
        "Acme/Web.env",
        &format!("JIRA_PROJECT=AW\nJIRA_URL=\nJIRA_API_TOKEN={OTHER_TOKEN}\n"),
    );
    let (name, values) = store.values("WEB").unwrap().unwrap();
    assert_eq!(name, "Web");
    assert_eq!(values["JIRA_EMAIL"], "me@example.com");
    assert_eq!(values["JIRA_URL"], "https://acme.example.net");
    assert_eq!(values["CLAUDE_ACCOUNT"], "acme");
    assert_eq!(values["JIRA_API_TOKEN"], OTHER_TOKEN);
    assert_eq!(values["JIRA_PROJECT"], "AW");
    assert!(store.values("Nope").unwrap().is_none());

    let view = store.read_repo("Web").unwrap();
    let inherited: Vec<(&str, Option<ValueSource>, Option<&str>)> = view
        .inherited
        .iter()
        .map(|v| (v.var.key.as_str(), v.from, v.from_name.as_deref()))
        .collect();
    assert_eq!(
        inherited,
        [
            ("CLAUDE_ACCOUNT", Some(ValueSource::Client), Some("Acme")),
            ("JIRA_EMAIL", Some(ValueSource::Logins), None),
            ("JIRA_URL", Some(ValueSource::Client), Some("Acme")),
        ]
    );
    let client = store.read_client("Acme").unwrap();
    assert_eq!(client.repos.len(), 1);
    assert!(
        client
            .inherited
            .iter()
            .any(|v| v.var.key == "JIRA_API_TOKEN")
    );
}

#[test]
fn a_store_with_only_grouped_clients_has_no_stray_files() {
    let (_tmp, store) = store();
    // A store that doesn't exist yet lists nothing.
    let list = store.list().unwrap();
    assert!(list.clients.is_empty() && list.stray_files.is_empty());
    put(&store, LOGINS_FILE, "JIRA_EMAIL=me@example.com\n");
    put(
        &store,
        "Acme/client.env",
        "JIRA_URL=https://acme.example.net\n",
    );
    put(&store, "Acme/Acme_Web.env", "JIRA_PROJECT=AW\n");
    put(
        &store,
        "claude-accounts/work.env",
        "CLAUDE_CODE_OAUTH_TOKEN=x\n",
    );
    put(&store, "notes.txt", "");
    let list = store.list().unwrap();
    assert!(list.stray_files.is_empty(), "{:?}", list.stray_files);
    assert_eq!(list.clients.len(), 1);
    assert_eq!(list.clients[0].repos[0].client, "Acme");
    let (_, values) = store.values("acme_web").unwrap().unwrap();
    assert_eq!(values["JIRA_EMAIL"], "me@example.com");
    assert_eq!(values["JIRA_URL"], "https://acme.example.net");
}

#[test]
fn phase_16s_flat_files_are_named_but_never_read_moved_or_deleted() {
    let (_tmp, store) = store();
    let shared =
        format!("JIRA_EMAIL=old@example.com\nJIRA_API_TOKEN={TOKEN}\nCLAUDE_ACCOUNT=old\n");
    let flat = format!("JIRA_PROJECT=FLATPROJ\nDATABASE_URL={DB_URL}\n");
    put(&store, "shared.env", &shared);
    put(&store, "Flat.env", &flat);
    put(&store, "lower.env", "JIRA_PROJECT=LOWPROJ\n");
    // Not Phase 16's: hidden temporary files and other files.
    put(&store, ".x.env.tmp", "");
    put(&store, ".hidden.env", "");
    put(&store, "notes.txt", "");
    put(&store, LOGINS_FILE, "JIRA_EMAIL=me@example.com\n");
    put(&store, "Acme/client.env", "");
    put(&store, "Acme/Acme_Web.env", "JIRA_PROJECT=AW\n");

    let list = store.list().unwrap();
    assert_eq!(list.stray_files, ["Flat.env", "lower.env", "shared.env"]);
    assert_eq!(list.clients.len(), 1);
    // A flat file isn't a repo, and shared.env gives nothing to anyone.
    assert_eq!(store.names(), ["Acme_Web"]);
    assert!(store.find_repo("Flat").is_none());
    assert!(store.values("flat").unwrap().is_none());
    assert!(store.read_repo("Flat").is_err());
    assert!(store.read_client("Flat").is_err());
    assert!(store.options().iter().all(|o| o.name != "Flat"));
    let (_, values) = store.values("Acme_Web").unwrap().unwrap();
    assert_eq!(values["JIRA_EMAIL"], "me@example.com");
    assert!(!values.contains_key("JIRA_API_TOKEN"));
    assert!(!values.contains_key("CLAUDE_ACCOUNT"));
    let logins = store.read_logins().unwrap();
    assert!(logins.inherited.is_empty());
    assert!(
        !store
            .logins_values()
            .unwrap()
            .contains_key("JIRA_API_TOKEN")
    );
    // A run's environment takes nothing from them either.
    let keys = ["JIRA_API_TOKEN".to_string(), "JIRA_PROJECT".to_string()];
    assert!(env_for_run(&store, &keys, Some("Flat")).unwrap().is_empty());
    // Their values are in no view, and nothing masks or fingerprints them.
    let json = serde_json::to_string(&(
        &list,
        store.read_repo("Acme_Web").unwrap(),
        &logins,
        crate::agents::connectors::settings(&store).unwrap(),
    ))
    .unwrap();
    for value in [TOKEN, DB_URL, "old@example.com", "FLATPROJ", "LOWPROJ"] {
        assert!(!json.contains(value), "{value} in {json}");
    }
    assert!(
        store
            .files()
            .iter()
            .all(|f| f.parent() != Some(&store.dir) || f.ends_with(LOGINS_FILE))
    );
    // A repo of the same name can be made in a client, beside the flat file.
    store.create_repo("Acme", "Flat").unwrap();
    assert_eq!(store.find_repo("flat").unwrap().client, "Acme");
    // Saving, connecting and listing again leave them as they were.
    store.write_missing_connections().unwrap();
    store.list().unwrap();
    assert_eq!(
        fs::read_to_string(store.dir.join("shared.env")).unwrap(),
        shared
    );
    assert_eq!(
        fs::read_to_string(store.dir.join("Flat.env")).unwrap(),
        flat
    );
    assert_eq!(
        fs::read_to_string(store.dir.join("lower.env")).unwrap(),
        "JIRA_PROJECT=LOWPROJ\n"
    );
}

#[test]
fn views_never_carry_a_secret() {
    let (_tmp, store) = store();
    put(
        &store,
        LOGINS_FILE,
        &format!(
            "JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\nFIGMA_TOKEN='{OTHER_TOKEN}'\n"
        ),
    );
    put(
        &store,
        "Acme/client.env",
        "JIRA_URL=https://acme.example.net\nCLAUDE_ACCOUNT=work\nSLACK_TOKEN=xoxb-fixture-555\n",
    );
    put(
        &store,
        "Acme/Web.env",
        &format!(
            "JIRA_PROJECT=AC\nREPO_DIR=/src/acme\nGIT_SSH_KEY=~/.ssh/acme\nDATABASE_URL='{DB_URL}'\nMY_API_KEY=k-fixture-777777\n"
        ),
    );
    // A key pasted where its path should be stays hidden.
    put(
        &store,
        "Acme/Beta.env",
        "GIT_SSH_KEY=-----BEGIN-OPENSSH-fixture-material\n",
    );
    put(
        &store,
        "claude-accounts/work.env",
        "CLAUDE_CODE_OAUTH_TOKEN=sk-fixture-oauth-1\n",
    );

    let list = store.list().unwrap();
    let repo = store.read_repo("Web").unwrap();
    let beta = store.read_repo("Beta").unwrap();
    let client = store.read_client("Acme").unwrap();
    let logins = store.read_logins().unwrap();
    let connectors = crate::agents::connectors::settings(&store).unwrap();
    let json =
        serde_json::to_string(&(&list, &repo, &beta, &client, &logins, &connectors)).unwrap();
    for secret in [
        TOKEN,
        OTHER_TOKEN,
        DB_URL,
        "pw-fixture-123",
        "xoxb-fixture-555",
        "k-fixture-777777",
        "BEGIN-OPENSSH-fixture",
        "sk-fixture-oauth-1",
    ] {
        assert!(!json.contains(secret), "{secret} leaked");
    }
    // What isn't secret is shown.
    let web = &list.clients[0].repos[1];
    assert_eq!(web.name, "Web");
    assert_eq!(web.client, "Acme");
    assert_eq!(web.jira_project.as_deref(), Some("AC"));
    assert_eq!(web.repo.as_deref(), Some("/src/acme"));
    assert_eq!(web.account.as_deref(), Some("work"));
    assert_eq!(list.clients[0].account.as_deref(), Some("work"));
    let ssh = repo.vars.iter().find(|v| v.key == "GIT_SSH_KEY").unwrap();
    assert!(!ssh.secret);
    assert_eq!(ssh.value.as_deref(), Some("~/.ssh/acme"));
    let db = repo.vars.iter().find(|v| v.key == "DATABASE_URL").unwrap();
    assert!(db.secret && db.value.is_none());
    assert_eq!(db.hint.as_deref(), Some("••••tage"));
    let token = repo
        .inherited
        .iter()
        .find(|v| v.var.key == "JIRA_API_TOKEN")
        .unwrap();
    assert_eq!(token.var.hint.as_deref(), Some("••••abcd"));
    // Connectors are booleans and key names.
    let ready = |svc: Service| {
        web.connectors
            .iter()
            .find(|c| c.service == svc)
            .unwrap()
            .ready
    };
    assert!(ready(Service::Jira) && ready(Service::Figma) && ready(Service::Database));
    assert!(ready(Service::Github) && ready(Service::Slack));
    let beta_db = list.clients[0].repos[0]
        .connectors
        .iter()
        .find(|c| c.service == Service::Database)
        .unwrap();
    assert_eq!(beta_db.missing, ["DATABASE_URL"]);
    assert!(
        list.logins
            .iter()
            .all(|l| l.service != Service::Slack || !l.set)
    );
    assert!(
        list.logins
            .iter()
            .any(|l| l.service == Service::Jira && l.set)
    );
}

#[test]
fn connector_settings_say_where_each_repos_values_come_from() {
    let (_tmp, store) = store();
    put(
        &store,
        LOGINS_FILE,
        &format!("JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\n"),
    );
    put(
        &store,
        "Acme/client.env",
        "JIRA_URL=https://acme.example.net\n",
    );
    put(
        &store,
        "Acme/Web.env",
        &format!("JIRA_API_TOKEN={OTHER_TOKEN}\n"),
    );
    put(&store, "Beta/client.env", "");
    put(&store, "Beta/Api.env", "");
    let all = crate::agents::connectors::settings(&store).unwrap();
    let jira = all.iter().find(|c| c.id == Service::Jira).unwrap();
    assert!(jira.login_set);
    let keys: Vec<(&str, Option<ValueSource>)> = jira
        .login_keys
        .iter()
        .map(|k| (k.var.key.as_str(), k.from))
        .collect();
    assert_eq!(
        keys,
        [
            ("JIRA_EMAIL", Some(ValueSource::Logins)),
            ("JIRA_API_TOKEN", Some(ValueSource::Logins))
        ]
    );
    assert_eq!(jira.login_keys[1].var.hint.as_deref(), Some("••••abcd"));
    let web = jira.repos.iter().find(|r| r.repo == "Web").unwrap();
    assert!(web.ready);
    let from: Vec<Option<ValueSource>> = web.keys.iter().map(|k| k.from).collect();
    assert_eq!(
        from,
        [
            Some(ValueSource::Client),
            Some(ValueSource::Logins),
            Some(ValueSource::Repo)
        ]
    );
    // Api has no Jira site, so it isn't connected: offered, not listed.
    assert!(jira.repos.iter().all(|r| r.repo != "Api"));
    assert!(jira.other_repos.iter().any(|r| r.repo == "Api"));
    // Connected but missing a setting: listed, with what it needs.
    store.connect("Api", Service::Jira, &[], &[], &[]).unwrap();
    let all = crate::agents::connectors::settings(&store).unwrap();
    let jira = all.iter().find(|c| c.id == Service::Jira).unwrap();
    let api = jira.repos.iter().find(|r| r.repo == "Api").unwrap();
    assert_eq!(api.missing, ["JIRA_URL"]);
    let figma = all.iter().find(|c| c.id == Service::Figma).unwrap();
    assert!(!figma.login_set);
    assert_eq!(figma.login_keys[0].from, None);
    let db = all.iter().find(|c| c.id == Service::Database).unwrap();
    assert!(db.login_keys.is_empty() && db.login_set);
    // A test read without the login says where to set it.
    let client = crate::agents::run::Client::from_store(&store, "api").unwrap();
    let err = crate::agents::connectors::test_client(&client, Service::Figma).unwrap_err();
    assert!(
        err.contains("FIGMA_TOKEN in Settings › Connectors"),
        "{err}"
    );
}

#[test]
fn every_file_in_the_store_is_masked_and_pickers_group_repos() {
    let (_tmp, store) = store();
    for rel in [
        LOGINS_FILE,
        // Phase 16's flat files are never read, so nothing masks them.
        "shared.env",
        "Old.env",
        "Acme/client.env",
        "Acme/Web.env",
        "Acme/Api.env",
        "Beta/client.env",
        "claude-accounts/work.env",
    ] {
        put(&store, rel, "A_TOKEN=x\n");
    }
    std::os::unix::fs::symlink(
        store.dir.join("Acme/Web.env"),
        store.dir.join("Acme/Link.env"),
    )
    .unwrap();
    let mut files: Vec<String> = store
        .files()
        .iter()
        .map(|f| {
            f.strip_prefix(&store.dir)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "Acme/Api.env",
            "Acme/Web.env",
            "Acme/client.env",
            "Beta/client.env",
            "claude-accounts/work.env",
            "logins.env",
        ]
    );
    assert_eq!(
        store.options(),
        [
            ClientOption {
                name: "Api".into(),
                group: Some("Acme".into())
            },
            ClientOption {
                name: "Web".into(),
                group: Some("Acme".into())
            },
        ]
    );
}

#[test]
fn a_run_gets_only_the_keys_named_that_have_values() {
    let (_tmp, store) = store();
    let keys: Vec<String> = ["JIRA_EMAIL", "JIRA_API_TOKEN", "FIGMA_TOKEN"]
        .map(String::from)
        .to_vec();
    // An empty store sets nothing.
    assert!(env_for_run(&store, &keys, None).unwrap().is_empty());
    put(
        &store,
        LOGINS_FILE,
        &format!("JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\nFIGMA_TOKEN=\nOTHER=x\n"),
    );
    put(&store, "Acme/client.env", "FIGMA_TOKEN=fig-fixture-1\n");
    put(
        &store,
        "Acme/Web.env",
        &format!("JIRA_API_TOKEN={OTHER_TOKEN}\n"),
    );
    let env = env_for_run(&store, &keys, None).unwrap();
    assert_eq!(
        env.keys().collect::<Vec<_>>(),
        ["JIRA_API_TOKEN", "JIRA_EMAIL"]
    );
    assert_eq!(env["JIRA_API_TOKEN"], TOKEN);
    // The run's repo wins, then its client; one not in the store gets the logins.
    let web = env_for_run(&store, &keys, Some("web")).unwrap();
    assert_eq!(web["JIRA_API_TOKEN"], OTHER_TOKEN);
    assert_eq!(web["FIGMA_TOKEN"], "fig-fixture-1");
    assert_eq!(web["JIRA_EMAIL"], "me@example.com");
    assert_eq!(
        env_for_run(&store, &keys, Some("Elsewhere")).unwrap()["JIRA_API_TOKEN"],
        TOKEN
    );
    assert_eq!(
        keys_for_run(&store, &keys, Some("WEB")),
        ["JIRA_EMAIL", "JIRA_API_TOKEN", "FIGMA_TOKEN"]
    );
    assert_eq!(
        keys_for_run(&store, &keys, None),
        ["JIRA_EMAIL", "JIRA_API_TOKEN"]
    );
    assert!(env_for_run(&store, &[], None).unwrap().is_empty());
}

// ---- import ----

struct Tools {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    store: Store,
}

/// Two tools' client folders and shared files, as jira-pickup, code-review
/// and Workflows lay theirs out, with made-up clients.
fn tools() -> Tools {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let w = |p: &str, text: &str| {
        let path = root.join(p);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    w(
        "pickup/clients/Acme_Web.env",
        &format!(
            "JIRA_URL=https://acme.example.net\nJIRA_PROJECT=AW\nJIRA_API_TOKEN={TOKEN}\nREPO_DIR=/src/acme\n"
        ),
    );
    w(
        "review/clients/ACME_WEB.env",
        &format!(
            "JIRA_URL=https://acme.example.net\nJIRA_API_TOKEN={OTHER_TOKEN}\nREPO_DIR=/src/acme-review\nREVIEW_ONLY=1\n"
        ),
    );
    w("pickup/clients/Beta.env", "JIRA_PROJECT=BE\nFIGMA_TOKEN=\n");
    w("pickup/env", "JIRA_EMAIL=me@example.com\nMAX_TURNS=40\n");
    w(
        "review/env",
        &format!("JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\n"),
    );
    w(
        "workflows/.env",
        &format!("JIRA_EMAIL=me@example.com\nFIGMA_TOKEN={OTHER_TOKEN}\n"),
    );
    let store = Store::in_data_dir(&root.join("data"));
    Tools {
        _tmp: tmp,
        root,
        store,
    }
}

fn files(t: &Tools) -> Vec<SourceFile> {
    let f = |p: &str, client: Option<&str>| SourceFile {
        path: t.root.join(p),
        client: client.map(String::from),
    };
    vec![
        f("pickup/clients/Acme_Web.env", Some("Acme_Web")),
        f("pickup/clients/Beta.env", Some("Beta")),
        f("pickup/env", None),
        f("review/clients/ACME_WEB.env", Some("ACME_WEB")),
        f("review/env", None),
        f("workflows/.env", None),
    ]
}

fn snapshot(t: &Tools) -> Vec<(PathBuf, String)> {
    files(t)
        .into_iter()
        .map(|f| {
            let text = fs::read_to_string(&f.path).unwrap();
            (f.path, text)
        })
        .collect()
}

#[test]
fn finds_the_tools_files_from_the_manifests_once_each() {
    let t = tools();
    let manifests = t.root.join("manifests");
    fs::create_dir_all(&manifests).unwrap();
    fs::write(
        manifests.join("pickup.devspace.json"),
        r#"{"id":"pickup","name":"Pickup","root":"../pickup","tools":[{"id":"t","name":"T","kind":"script","command":["true"]}],
            "private":["clients/secret"],
            "configFiles":[{"path":"env","format":"dotenv"},{"path":"clients/*.env","format":"dotenv"},{"path":"settings.json","format":"json"}]}"#,
    )
    .unwrap();
    // A second manifest naming the same files, and the workflows' .env.
    fs::write(
        manifests.join("agents.devspace.json"),
        r#"{"id":"agents","name":"Agents","root":"..","tools":[{"id":"t","name":"T","kind":"script","command":["true"]}],
            "configFiles":[{"path":"pickup/clients/*.env","format":"dotenv"},{"path":"workflows/.env","format":"dotenv"},{"path":"missing/.env","format":"dotenv"}]}"#,
    )
    .unwrap();
    let projects: Vec<_> = ["agents", "pickup"]
        .iter()
        .map(|id| {
            crate::manifest::scan::load_project(&manifests.join(format!("{id}.devspace.json")), 0)
        })
        .collect();
    let found = import::find_files(&projects);
    let rel: Vec<(String, Option<String>)> = found
        .iter()
        .map(|f| {
            (
                f.path
                    .strip_prefix(&t.root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                f.client.clone(),
            )
        })
        .collect();
    assert_eq!(
        rel,
        [
            (
                "pickup/clients/Acme_Web.env".into(),
                Some("Acme_Web".into())
            ),
            ("pickup/clients/Beta.env".into(), Some("Beta".into())),
            ("workflows/.env".into(), None),
            ("pickup/env".into(), None),
        ]
    );
}

#[test]
fn import_merges_by_name_and_shows_conflicts_as_hints_only() {
    let t = tools();
    let before = snapshot(&t);
    // Phase 16's flat files left in the store don't stop an import, and
    // aren't read, changed or moved by it.
    put(
        &t.store,
        "shared.env",
        "MAX_TURNS=99\nJIRA_EMAIL=old@example.com\n",
    );
    put(&t.store, "Acme_Web.env", "JIRA_PROJECT=FLATPROJ\n");
    let plan = import::plan(&t.store, &files(&t)).unwrap();
    let json = serde_json::to_string(&plan).unwrap();
    assert!(
        !json.contains(TOKEN) && !json.contains(OTHER_TOKEN),
        "{json}"
    );

    let names: Vec<Option<&str>> = plan.targets.iter().map(|t| t.name.as_deref()).collect();
    assert_eq!(names, [None, Some("Acme_Web"), Some("Beta")]);
    let acme = &plan.targets[1];
    assert_eq!(acme.spellings, ["Acme_Web", "ACME_WEB"]);
    assert!(!acme.exists);
    // A new repo goes into the client its name suggests, made for it.
    assert_eq!(acme.client.as_deref(), Some("Acme"));
    assert!(acme.new_client);
    let key = |k: &str| acme.keys.iter().find(|x| x.key == k).unwrap();
    assert_eq!(key("JIRA_URL").state, KeyState::New);
    assert_eq!(key("JIRA_PROJECT").state, KeyState::New);
    assert_eq!(key("REVIEW_ONLY").state, KeyState::New);
    let token = key("JIRA_API_TOKEN");
    assert_eq!(token.state, KeyState::Conflict);
    assert!(token.secret);
    assert_eq!(token.default_pick, None);
    let hints: Vec<_> = token.options.iter().map(|o| o.hint.clone()).collect();
    assert_eq!(hints, [Some("••••abcd".into()), Some("••••9876".into())]);
    assert!(token.options.iter().all(|o| o.value.is_none()));
    assert!(token.options[0].from[0].ends_with("pickup/clients/Acme_Web.env"));
    assert!(token.options[1].from[0].ends_with("review/clients/ACME_WEB.env"));
    // Not secret, so both sides are shown.
    let repo = key("REPO_DIR");
    assert_eq!(repo.state, KeyState::Conflict);
    assert_eq!(repo.options[1].value.as_deref(), Some("/src/acme-review"));
    // Known keys first, in their groups' order.
    let order: Vec<&str> = acme.keys.iter().map(|k| k.key.as_str()).collect();
    assert_eq!(
        order,
        [
            "JIRA_URL",
            "JIRA_API_TOKEN",
            "JIRA_PROJECT",
            "REPO_DIR",
            "REVIEW_ONLY"
        ]
    );

    // Shared: the same email in three files, a token in one.
    let shared = &plan.targets[0];
    assert_eq!(shared.sources.len(), 3);
    let email = shared.keys.iter().find(|k| k.key == "JIRA_EMAIL").unwrap();
    assert_eq!(email.state, KeyState::New);
    assert_eq!(email.options.len(), 1);
    assert_eq!(email.options[0].from.len(), 3);

    // Nothing was written yet, and nothing in the tools ever is.
    assert!(t.store.client_names().is_empty());
    assert!(!t.store.dir.join(LOGINS_FILE).exists());
    assert_eq!(snapshot(&t), before);

    // Every conflict needs a pick.
    let choose = |picks: &[(&str, &str)]| ImportChoice {
        name: Some("acme_web".into()),
        picks: picks
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    };
    let err = import::apply(&t.store, &files(&t), &plan.version, &[choose(&[])]).unwrap_err();
    assert!(
        err.to_string().contains("Pick a value for JIRA_API_TOKEN"),
        "{err}"
    );
    let bogus = choose(&[("JIRA_API_TOKEN", "s99"), ("REPO_DIR", "s0")]);
    assert!(import::apply(&t.store, &files(&t), &plan.version, &[bogus]).is_err());
    assert!(
        t.store.client_names().is_empty() && !t.store.dir.join(LOGINS_FILE).exists(),
        "a refused import writes nothing"
    );

    let picks = choose(&[
        ("JIRA_API_TOKEN", &token.options[1].id),
        ("REPO_DIR", &repo.options[0].id),
    ]);
    let shared_choice = ImportChoice {
        name: None,
        picks: Default::default(),
    };
    let result =
        import::apply(&t.store, &files(&t), &plan.version, &[picks, shared_choice]).unwrap();
    assert_eq!(result.created, ["Acme_Web"]);
    assert_eq!(result.clients, ["Acme"]);
    assert!(result.logins);
    assert_eq!(mode(&t.store.dir), 0o700);
    assert_eq!(mode(&t.store.dir.join("Acme")), 0o700);
    assert_eq!(mode(&t.store.dir.join("Acme/Acme_Web.env")), 0o600);
    assert_eq!(mode(&t.store.dir.join(LOGINS_FILE)), 0o600);
    let (_, values) = t.store.values("Acme_Web").unwrap().unwrap();
    assert_eq!(values["JIRA_API_TOKEN"], OTHER_TOKEN);
    assert_eq!(values["REPO_DIR"], "/src/acme");
    assert_eq!(values["REVIEW_ONLY"], "1");
    assert_eq!(values["JIRA_EMAIL"], "me@example.com", "from the logins");
    assert_eq!(values["MAX_TURNS"], "40");
    assert_eq!(values["FIGMA_TOKEN"], OTHER_TOKEN);
    // Login keys went to logins.env, the rest onto the new client.
    let logins = fs::read_to_string(t.store.dir.join(LOGINS_FILE)).unwrap();
    assert!(
        logins.contains("JIRA_EMAIL") && !logins.contains("MAX_TURNS"),
        "{logins}"
    );
    let client = fs::read_to_string(t.store.dir.join("Acme/client.env")).unwrap();
    assert!(client.contains("MAX_TURNS='40'"), "{client}");
    assert!(!client.contains("JIRA_EMAIL"));
    // Beta wasn't chosen.
    assert_eq!(t.store.names(), ["Acme_Web"]);
    assert_eq!(snapshot(&t), before, "the tools' files are untouched");
    assert_eq!(
        fs::read_to_string(t.store.dir.join("shared.env")).unwrap(),
        "MAX_TURNS=99\nJIRA_EMAIL=old@example.com\n"
    );
    assert_eq!(
        fs::read_to_string(t.store.dir.join("Acme_Web.env")).unwrap(),
        "JIRA_PROJECT=FLATPROJ\n"
    );
    assert_eq!(
        t.store.list().unwrap().stray_files,
        ["Acme_Web.env", "shared.env"]
    );

    // The plan is out of date now.
    let err = import::apply(&t.store, &files(&t), &plan.version, &[]).unwrap_err();
    assert!(matches!(err, ClientsError::Conflict(_)));
}

#[test]
fn import_never_overwrites_a_repo_already_in_devspace_unless_chosen() {
    let t = tools();
    // Already grouped: the Jira site on the client, the repo's own token.
    put(
        &t.store,
        "Acme/client.env",
        "JIRA_URL=https://acme.example.net\n",
    );
    let mine = "# mine\nJIRA_API_TOKEN='tok-already-in-devspace-1111'\n";
    put(&t.store, "Acme/acme_web.env", mine);

    let plan = import::plan(&t.store, &files(&t)).unwrap();
    let acme = plan
        .targets
        .iter()
        .find(|x| x.name.as_deref() == Some("acme_web"))
        .unwrap();
    assert!(
        acme.exists,
        "matched ignoring case, under DevSpace's spelling"
    );
    assert_eq!(acme.client.as_deref(), Some("Acme"), "it keeps its client");
    let token = acme
        .keys
        .iter()
        .find(|k| k.key == "JIRA_API_TOKEN")
        .unwrap();
    assert_eq!(token.state, KeyState::Conflict);
    assert_eq!(token.options[0].id, import::DEVSPACE);
    assert_eq!(token.default_pick.as_deref(), Some(import::DEVSPACE));
    assert_eq!(token.options.len(), 3);
    // The same as it gets from its client: nothing to do.
    let url = acme.keys.iter().find(|k| k.key == "JIRA_URL").unwrap();
    assert_eq!(url.state, KeyState::Same);

    // Not chosen: untouched.
    let beta = ImportChoice {
        name: Some("Beta".into()),
        picks: Default::default(),
    };
    let r = import::apply(&t.store, &files(&t), &plan.version, &[beta]).unwrap();
    assert_eq!(r.created, ["Beta"]);
    assert_eq!(r.clients, ["Beta"]);
    assert!(t.store.dir.join("Beta/Beta.env").is_file());
    assert_eq!(
        fs::read_to_string(t.store.dir.join("Acme/acme_web.env")).unwrap(),
        mine
    );

    // Chosen with the defaults: its own values stay, new keys are added.
    let plan = import::plan(&t.store, &files(&t)).unwrap();
    let acme = ImportChoice {
        name: Some("ACME_WEB".into()),
        picks: [("REPO_DIR".to_string(), "s0".to_string())].into(),
    };
    let r = import::apply(&t.store, &files(&t), &plan.version, &[acme]).unwrap();
    assert_eq!(r.updated, ["acme_web"]);
    let text = fs::read_to_string(t.store.dir.join("Acme/acme_web.env")).unwrap();
    assert!(text.starts_with(mine), "{text}");
    assert!(text.contains("JIRA_PROJECT='AW'"));
    assert!(!text.contains("JIRA_URL"), "it comes from the client");
    assert_eq!(t.store.names(), ["acme_web", "Beta"]);
}

#[test]
fn import_refuses_a_value_it_cannot_write_before_writing_anything() {
    let t = tools();
    fs::write(t.root.join("pickup/clients/Beta.env"), "NOTE=\"it's\"\n").unwrap();
    let plan = import::plan(&t.store, &files(&t)).unwrap();
    let choices = [
        ImportChoice {
            name: None,
            picks: Default::default(),
        },
        ImportChoice {
            name: Some("Beta".into()),
            picks: Default::default(),
        },
    ];
    let err = import::apply(&t.store, &files(&t), &plan.version, &choices).unwrap_err();
    assert!(err.to_string().contains("NOTE from"), "{err}");
    assert!(!err.to_string().contains("it's"));
    assert!(!t.store.dir.exists());
}
