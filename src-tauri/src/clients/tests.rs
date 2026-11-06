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

#[test]
fn creates_from_the_template_private_to_the_user() {
    let (_tmp, store) = store();
    let view = store.create("Acme").unwrap();
    assert_eq!(view.name.as_deref(), Some("Acme"));
    assert!(view.exists);
    assert_eq!(mode(&store.dir), 0o700);
    assert_eq!(mode(&store.dir.join("Acme.env")), 0o600);
    let text = fs::read_to_string(store.dir.join("Acme.env")).unwrap();
    assert!(text.starts_with("# Jira\nJIRA_URL=\n"), "{text}");
    for (_, _, keys) in GROUPS {
        for (k, _) in keys.iter() {
            assert!(view.vars.iter().any(|v| v.key == *k && v.empty), "{k}");
        }
    }
    assert_eq!(store.names(), ["Acme"]);
}

#[test]
fn saves_keeping_comments_and_order_and_refuses_a_stale_version() {
    let (_tmp, store) = store();
    store.ensure_dir().unwrap();
    let path = store.dir.join("Acme.env");
    fs::write(
        &path,
        "# Acme's Jira\nJIRA_URL=https://acme.example.net\n\n# keep me\nODD LINE\nJIRA_API_TOKEN='old-token-value'\n",
    )
    .unwrap();
    let view = store.read(Some("acme")).unwrap();
    let saved = store
        .save(
            Some("ACME"),
            &view.version,
            &[set("JIRA_API_TOKEN", TOKEN), set("JIRA_PROJECT", "AC")],
        )
        .unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!(
            "# Acme's Jira\nJIRA_URL=https://acme.example.net\n\n# keep me\nODD LINE\nJIRA_API_TOKEN='{TOKEN}'\nJIRA_PROJECT='AC'\n"
        )
    );
    assert_eq!(mode(&path), 0o600);
    // The version read before the save is stale now.
    let err = store
        .save(Some("Acme"), &view.version, &[set("JIRA_PROJECT", "X")])
        .unwrap_err();
    assert!(matches!(err, ClientsError::Conflict(_)));
    store
        .save(
            Some("Acme"),
            &saved.version,
            &[EnvChange::Remove {
                key: "JIRA_PROJECT".into(),
            }],
        )
        .unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("JIRA_PROJECT"));
}

#[test]
fn names_are_unique_ignoring_case_and_safe() {
    let (_tmp, store) = store();
    store.create("Chill_FE_CMS").unwrap();
    let err = store.create("CHILL_FE_CMS").unwrap_err();
    assert!(err.to_string().contains("already a Chill_FE_CMS"), "{err}");
    assert_eq!(store.find("chill_fe_cms").as_deref(), Some("Chill_FE_CMS"));
    for bad in [
        "", "../x", "a/b", ".hidden", "-dash", "shared", "SHARED", "a b", "x.env", "é",
    ] {
        assert!(store.create(bad).is_err(), "{bad:?}");
    }
    assert!(store.create(&"a".repeat(65)).is_err());
    // A symbolic link in the folder isn't a client.
    std::os::unix::fs::symlink(
        store.dir.join("Chill_FE_CMS.env"),
        store.dir.join("Link.env"),
    )
    .unwrap();
    // Nor is the shared file, or a stray file.
    fs::write(store.dir.join(SHARED_FILE), "A=1\n").unwrap();
    fs::write(store.dir.join("notes.txt"), "").unwrap();
    assert_eq!(store.names(), ["Chill_FE_CMS"]);
    assert!(store.read(Some("Link")).is_err());
}

#[test]
fn renames_and_deletes() {
    let (tmp, store) = store();
    store.create("acme").unwrap();
    store.create("Beta").unwrap();
    // Only the case changes.
    store.rename("acme", "Acme").unwrap();
    assert_eq!(store.names(), ["Acme", "Beta"]);
    assert!(store.rename("Acme", "beta").is_err(), "taken");
    assert!(store.rename("Acme", "../x").is_err());
    assert!(store.rename("Nope", "Other").is_err());
    let view = store.rename("Acme", "Acme_Ltd").unwrap();
    assert_eq!(view.name.as_deref(), Some("Acme_Ltd"));
    assert_eq!(store.names(), ["Acme_Ltd", "Beta"]);
    assert_eq!(mode(&store.dir.join("Acme_Ltd.env")), 0o600);

    let bin = tmp.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let to = store
        .delete("acme_ltd", |p| {
            let to = bin.join(p.file_name().unwrap());
            fs::rename(p, &to).map_err(|e| e.to_string())?;
            Ok(to)
        })
        .unwrap();
    assert!(to.ends_with("Acme_Ltd.env"));
    assert_eq!(store.names(), ["Beta"]);
    assert!(store.delete("Nope", |_| Ok(PathBuf::new())).is_err());
}

#[test]
fn a_client_wins_over_shared_settings_but_an_empty_value_does_not() {
    let (_tmp, store) = store();
    store.ensure_dir().unwrap();
    fs::write(
        store.dir.join(SHARED_FILE),
        format!("JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\nCLAUDE_ACCOUNT=work\n"),
    )
    .unwrap();
    fs::write(
        store.dir.join("Acme.env"),
        "JIRA_EMAIL=\nCLAUDE_ACCOUNT=acme\nREPO_DIR=~/src/acme\n",
    )
    .unwrap();
    let (name, values) = store.values("ACME").unwrap().unwrap();
    assert_eq!(name, "Acme");
    assert_eq!(values["JIRA_EMAIL"], "me@example.com");
    assert_eq!(values["CLAUDE_ACCOUNT"], "acme");
    assert_eq!(values["JIRA_API_TOKEN"], TOKEN);
    assert!(store.values("Nope").unwrap().is_none());

    let view = store.read(Some("Acme")).unwrap();
    let inherited: Vec<&str> = view.inherited.iter().map(|v| v.key.as_str()).collect();
    assert_eq!(inherited, ["JIRA_API_TOKEN", "JIRA_EMAIL"]);
}

#[test]
fn views_never_carry_a_secret() {
    let (_tmp, store) = store();
    store.ensure_dir().unwrap();
    fs::write(
        store.dir.join(SHARED_FILE),
        format!("JIRA_API_TOKEN={TOKEN}\nFIGMA_TOKEN='{OTHER_TOKEN}'\n"),
    )
    .unwrap();
    fs::write(
        store.dir.join("Acme.env"),
        format!(
            "JIRA_URL=https://acme.example.net\nJIRA_EMAIL=me@example.com\nJIRA_PROJECT=AC\nREPO_DIR=/src/acme\nGIT_SSH_KEY=~/.ssh/acme\nDATABASE_URL='{DB_URL}'\nSLACK_TOKEN=xoxb-fixture-555\nMY_API_KEY=k-fixture-777777\nCLAUDE_ACCOUNT=work\n"
        ),
    )
    .unwrap();
    // A key pasted where its path should be stays hidden.
    fs::write(
        store.dir.join("Beta.env"),
        "GIT_SSH_KEY=-----BEGIN-OPENSSH-fixture-material\n",
    )
    .unwrap();

    let list = store.list().unwrap();
    let read = store.read(Some("Acme")).unwrap();
    let beta = store.read(Some("Beta")).unwrap();
    let shared = store.read(None).unwrap();
    let json = serde_json::to_string(&(&list, &read, &beta, &shared)).unwrap();
    for secret in [
        TOKEN,
        OTHER_TOKEN,
        DB_URL,
        "pw-fixture-123",
        "xoxb-fixture-555",
        "k-fixture-777777",
        "BEGIN-OPENSSH-fixture",
    ] {
        assert!(!json.contains(secret), "{secret} leaked");
    }
    // What isn't secret is shown.
    let acme = &list.clients[0];
    assert_eq!(acme.jira_project.as_deref(), Some("AC"));
    assert_eq!(acme.repo.as_deref(), Some("/src/acme"));
    assert_eq!(acme.account.as_deref(), Some("work"));
    let ssh = read.vars.iter().find(|v| v.key == "GIT_SSH_KEY").unwrap();
    assert!(!ssh.secret);
    assert_eq!(ssh.value.as_deref(), Some("~/.ssh/acme"));
    let db = read.vars.iter().find(|v| v.key == "DATABASE_URL").unwrap();
    assert!(db.secret && db.value.is_none());
    assert_eq!(db.hint.as_deref(), Some("••••tage"));
    // Connectors are booleans and key names.
    let ready = |svc: Service| {
        list.clients[0]
            .connectors
            .iter()
            .find(|c| c.service == svc)
            .unwrap()
            .ready
    };
    assert!(ready(Service::Jira) && ready(Service::Figma) && ready(Service::Database));
    assert!(ready(Service::Github) && ready(Service::Slack));
    let beta_jira = &list.clients[1].connectors[0];
    assert_eq!(beta_jira.missing, ["JIRA_URL", "JIRA_EMAIL"]);
    assert_eq!(list.shared.set, 2);
}

#[test]
fn a_run_gets_only_the_keys_named_that_have_values() {
    let (_tmp, store) = store();
    let keys: Vec<String> = ["JIRA_EMAIL", "JIRA_API_TOKEN", "FIGMA_TOKEN"]
        .map(String::from)
        .to_vec();
    // An empty store sets nothing.
    assert!(env_for_run(&store, &keys, None).unwrap().is_empty());
    store.ensure_dir().unwrap();
    fs::write(
        store.dir.join(SHARED_FILE),
        format!("JIRA_EMAIL=me@example.com\nJIRA_API_TOKEN={TOKEN}\nFIGMA_TOKEN=\nOTHER=x\n"),
    )
    .unwrap();
    fs::write(
        store.dir.join("Acme.env"),
        format!("JIRA_API_TOKEN={OTHER_TOKEN}\n"),
    )
    .unwrap();
    let env = env_for_run(&store, &keys, None).unwrap();
    assert_eq!(
        env.keys().collect::<Vec<_>>(),
        ["JIRA_API_TOKEN", "JIRA_EMAIL"]
    );
    assert_eq!(env["JIRA_API_TOKEN"], TOKEN);
    // The run's client wins; a client not in the store gets the shared ones.
    assert_eq!(
        env_for_run(&store, &keys, Some("acme")).unwrap()["JIRA_API_TOKEN"],
        OTHER_TOKEN
    );
    assert_eq!(
        env_for_run(&store, &keys, Some("Elsewhere")).unwrap()["JIRA_API_TOKEN"],
        TOKEN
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
    assert!(!t.store.dir.exists());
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
    assert!(!t.store.dir.exists(), "a refused import writes nothing");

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
    assert!(result.shared);
    assert_eq!(mode(&t.store.dir), 0o700);
    assert_eq!(mode(&t.store.dir.join("Acme_Web.env")), 0o600);
    assert_eq!(mode(&t.store.dir.join(SHARED_FILE)), 0o600);
    let (_, values) = t.store.values("Acme_Web").unwrap().unwrap();
    assert_eq!(values["JIRA_API_TOKEN"], OTHER_TOKEN);
    assert_eq!(values["REPO_DIR"], "/src/acme");
    assert_eq!(values["REVIEW_ONLY"], "1");
    assert_eq!(values["JIRA_EMAIL"], "me@example.com", "from shared");
    assert_eq!(values["MAX_TURNS"], "40");
    assert_eq!(values["FIGMA_TOKEN"], OTHER_TOKEN);
    // Beta wasn't chosen.
    assert_eq!(t.store.names(), ["Acme_Web"]);
    assert_eq!(snapshot(&t), before, "the tools' files are untouched");

    // The plan is out of date now.
    let err = import::apply(&t.store, &files(&t), &plan.version, &[]).unwrap_err();
    assert!(matches!(err, ClientsError::Conflict(_)));
}

#[test]
fn import_never_overwrites_a_client_already_in_devspace_unless_chosen() {
    let t = tools();
    t.store.ensure_dir().unwrap();
    let mine = "# mine\nJIRA_URL=https://acme.example.net\nJIRA_API_TOKEN='tok-already-in-devspace-1111'\n";
    fs::write(t.store.dir.join("acme_web.env"), mine).unwrap();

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
    let token = acme
        .keys
        .iter()
        .find(|k| k.key == "JIRA_API_TOKEN")
        .unwrap();
    assert_eq!(token.state, KeyState::Conflict);
    assert_eq!(token.options[0].id, import::DEVSPACE);
    assert_eq!(token.default_pick.as_deref(), Some(import::DEVSPACE));
    assert_eq!(token.options.len(), 3);
    let url = acme.keys.iter().find(|k| k.key == "JIRA_URL").unwrap();
    assert_eq!(url.state, KeyState::Same);

    // Not chosen: untouched.
    let beta = ImportChoice {
        name: Some("Beta".into()),
        picks: Default::default(),
    };
    let r = import::apply(&t.store, &files(&t), &plan.version, &[beta]).unwrap();
    assert_eq!(r.created, ["Beta"]);
    assert_eq!(
        fs::read_to_string(t.store.dir.join("acme_web.env")).unwrap(),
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
    let text = fs::read_to_string(t.store.dir.join("acme_web.env")).unwrap();
    assert!(text.starts_with(mine), "{text}");
    assert!(text.contains("JIRA_PROJECT='AW'"));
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
