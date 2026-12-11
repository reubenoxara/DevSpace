//! Parsing and validation. Every problem is reported as `field.path: message`
//! (e.g. `tools[0].params[1].flag: …`) so the Tools page can say exactly what
//! to fix: among them placeholders that aren't declared, params the command
//! doesn't use, and programs given as paths (`./run.sh`) that are missing or
//! not executable. A manifest with `services` is refused, saying DevSpace no
//! longer runs them. A test keeps every file in `manifests/` valid.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path};
use std::sync::OnceLock;

use regex::Regex;

use super::types::{CommandPart, DefaultValue, Manifest, Param, ParamType, Scalar, Tool};

/// Parses a manifest, naming the field that failed, e.g.
/// `tools[0].kind: unknown variant `bot`, expected `script` or `agent``.
pub fn parse(text: &str) -> Result<Manifest, String> {
    let de = &mut serde_json::Deserializer::from_str(text);
    serde_path_to_error::deserialize(de).map_err(|err| {
        let path = err.path().to_string();
        let inner = err.into_inner();
        if path == "services" && inner.to_string().starts_with("unknown field `services`") {
            return REMOVED_SERVICES.into();
        }
        if path == "." {
            inner.to_string()
        } else {
            format!("{path}: {inner}")
        }
    })
}

/// Services (long-running processes shown in a frame) were removed in Phase 24.
pub const REMOVED_SERVICES: &str = "services: DevSpace no longer runs services; remove this field \
     (a tool that needs a page of its own can be an App)";

/// Checks that don't touch the filesystem.
pub fn validate(m: &Manifest) -> Vec<String> {
    let mut issues = Vec::new();

    if !is_slug(&m.id) {
        issues.push("id: use lowercase letters, digits and dashes, e.g. `jira-pickup`".into());
    }
    if m.name.trim().is_empty() {
        issues.push("name: can't be empty".into());
    }
    if m.tools.is_empty() && m.agents.is_none() && m.pipelines.is_none() && m.apps.is_none() {
        issues.push("tools: add at least one tool".into());
    }

    let mut tool_ids = HashSet::new();
    for (i, tool) in m.tools.iter().enumerate() {
        let at = format!("tools[{i}]");
        if !tool_ids.insert(tool.id.as_str()) {
            issues.push(format!("{at}.id: `{}` is used by another tool", tool.id));
        }
        validate_tool(m, tool, &at, &mut issues);
    }

    for (i, pattern) in m.clients.iter().enumerate() {
        check_glob(pattern, &format!("clients[{i}]"), &mut issues);
    }
    for (i, file) in m.config_files.iter().enumerate() {
        let at = format!("configFiles[{i}].path");
        check_glob(&file.path, &at, &mut issues);
        if file.path.contains(['*', '?', '['])
            && crate::config::client_pattern(&file.path).is_none()
        {
            issues.push(format!(
                "{at}: only the file name can have a wildcard, as one `*` (e.g. `clients/*.env`)"
            ));
        }
    }
    if let Some(pattern) = &m.worktrees {
        check_glob(pattern, "worktrees", &mut issues);
        if crate::config::client_pattern(pattern).is_none() {
            issues.push("worktrees: use one `*` in the last part, e.g. `worktrees/*`".into());
        }
    }
    for (i, output) in m.outputs.iter().enumerate() {
        check_glob(&output.glob, &format!("outputs[{i}].glob"), &mut issues);
    }
    if let Some(pattern) = &m.agent_logs {
        check_glob(pattern, "agentLogs", &mut issues);
    }
    if let Some(pattern) = &m.agents {
        check_glob(pattern, "agents", &mut issues);
    }
    if let Some(pattern) = &m.apps {
        check_glob(pattern, "apps", &mut issues);
    }
    if let Some(dir) = &m.pipelines
        && (!is_relative(dir) || dir.contains(['*', '?', '[']))
    {
        issues.push("pipelines: must be a relative folder, e.g. `../pipelines`".into());
    }
    for (i, path) in m.private.iter().enumerate() {
        let at = format!("private[{i}]");
        if !is_relative(path)
            || Path::new(path)
                .components()
                .any(|c| c == Component::ParentDir)
        {
            issues.push(format!("{at}: must be a path inside `root`, without `..`"));
        }
    }

    issues
}

fn validate_tool(m: &Manifest, tool: &Tool, at: &str, issues: &mut Vec<String>) {
    if !is_slug(&tool.id) {
        issues.push(format!("{at}.id: use lowercase letters, digits and dashes"));
    }
    if tool.name.trim().is_empty() {
        issues.push(format!("{at}.name: can't be empty"));
    }
    if let Some(cwd) = &tool.cwd
        && !is_relative(cwd)
    {
        issues.push(format!("{at}.cwd: must be a relative path"));
    }
    if let Some(preview) = &tool.preview
        && !crate::outputs::preview::is_preview_path(preview)
    {
        issues.push(format!(
            "{at}.preview: must be a `.json` file inside the tool's folder, e.g. `out/preview.json`"
        ));
    }
    crate::runs::concurrency::validate(tool, at, issues);
    if let Some(p) = tool
        .only
        .as_ref()
        .and_then(|s| s.problem(&format!("{at}.")))
    {
        issues.push(p);
    }

    let mut names = HashSet::new();
    for (i, param) in tool.params.iter().enumerate() {
        let p_at = format!("{at}.params[{i}]");
        if !is_ident(&param.name) {
            issues.push(format!(
                "{p_at}.name: use letters, digits and underscores, starting with a letter"
            ));
        }
        if !names.insert(param.name.as_str()) {
            issues.push(format!("{p_at}.name: `{}` is declared twice", param.name));
        }
        validate_param(m, tool, param, &p_at, false, issues);
    }

    let mut env_names = HashSet::new();
    for (i, param) in tool.env.iter().enumerate() {
        let p_at = format!("{at}.env[{i}]");
        if !is_env_name(&param.name) {
            issues.push(format!(
                "{p_at}.name: environment variables use capitals, digits and underscores"
            ));
        }
        if !env_names.insert(param.name.as_str()) {
            issues.push(format!("{p_at}.name: `{}` is declared twice", param.name));
        }
        validate_param(m, tool, param, &p_at, true, issues);
    }
    for key in tool.set_env.keys() {
        if !is_env_name(key) {
            issues.push(format!("{at}.setEnv: `{key}` isn't a valid variable name"));
        } else if env_names.contains(key.as_str()) {
            issues.push(format!("{at}.setEnv: `{key}` is also an env input"));
        }
    }
    let mut from_clients = HashSet::new();
    for (i, key) in tool.env_from_clients.iter().enumerate() {
        if !is_env_name(key) || key.starts_with("DEVSPACE_") {
            issues.push(format!(
                "{at}.envFromClients[{i}]: `{key}` isn't a valid variable name"
            ));
        } else if !from_clients.insert(key.as_str()) {
            issues.push(format!("{at}.envFromClients[{i}]: `{key}` is listed twice"));
        }
    }

    validate_command(tool, at, issues);
}

fn validate_command(tool: &Tool, at: &str, issues: &mut Vec<String>) {
    let params: HashMap<&str, &Param> = tool.params.iter().map(|p| (p.name.as_str(), p)).collect();
    let mut used = HashSet::new();

    match tool.command.first() {
        None => issues.push(format!("{at}.command: can't be empty")),
        Some(CommandPart::Arg(program)) if program.is_empty() || has_placeholder(program) => issues
            .push(format!(
                "{at}.command[0]: the program must be a fixed name, e.g. `node` or `./run.sh`"
            )),
        Some(CommandPart::Group(_)) => {
            issues.push(format!("{at}.command[0]: the program can't be a group"))
        }
        Some(CommandPart::Arg(_)) => {}
    }

    for (i, part) in tool.command.iter().enumerate() {
        let c_at = format!("{at}.command[{i}]");
        let args: &[String] = match part {
            CommandPart::Arg(arg) => std::slice::from_ref(arg),
            CommandPart::Group(group) => {
                if group.is_empty() {
                    issues.push(format!("{c_at}: a group can't be empty"));
                }
                group
            }
        };

        let mut multiples = 0;
        for arg in args {
            for name in placeholders(arg) {
                used.insert(name);
                match params.get(name) {
                    None => issues.push(format!("{c_at}: `{{{name}}}` isn't a declared param")),
                    Some(p) if p.multiple => {
                        multiples += 1;
                        if matches!(part, CommandPart::Arg(_)) && arg != &format!("{{{name}}}") {
                            issues.push(format!(
                                "{c_at}: `{{{name}}}` takes several values, so it must be a whole argument or inside a group"
                            ));
                        }
                    }
                    Some(_) => {}
                }
            }
        }
        if multiples > 1 {
            issues.push(format!(
                "{c_at}: a group can hold only one `multiple` param"
            ));
        }
    }

    for (i, param) in tool.params.iter().enumerate() {
        // A client param can only pick whose values the run takes from
        // DevSpace's clients (`envFromClients`).
        let picks_values = param.kind == ParamType::Client && !tool.env_from_clients.is_empty();
        if !used.contains(param.name.as_str()) && !picks_values {
            issues.push(format!(
                "{at}.params[{i}]: `{{{}}}` isn't used in the command",
                param.name
            ));
        }
    }
}

fn validate_param(
    m: &Manifest,
    tool: &Tool,
    p: &Param,
    at: &str,
    is_env: bool,
    issues: &mut Vec<String>,
) {
    if !p.options.is_empty() && p.kind != ParamType::Enum {
        issues.push(format!("{at}.options: only `enum` params have options"));
    }
    if p.flag.is_some() && p.kind != ParamType::Boolean {
        issues.push(format!("{at}.flag: only `boolean` params have a flag"));
    }
    if p.glob.is_some() && p.kind != ParamType::File {
        issues.push(format!("{at}.glob: only `file` params have a glob"));
    }

    match p.kind {
        ParamType::Boolean => {
            if p.multiple {
                issues.push(format!(
                    "{at}.multiple: a boolean can't take several values"
                ));
            }
            match (is_env, &p.flag) {
                (false, None) => issues.push(format!(
                    "{at}.flag: boolean params need the argument to insert, e.g. `--dry-run`"
                )),
                (true, Some(_)) => issues.push(format!(
                    "{at}.flag: env inputs are set to `1` when on, so they don't take a flag"
                )),
                _ => {}
            }
        }
        ParamType::Enum => {
            if p.options.is_empty() {
                issues.push(format!("{at}.options: an enum needs at least one option"));
            }
            let mut values = HashSet::new();
            for option in &p.options {
                if !values.insert(option.value()) {
                    issues.push(format!(
                        "{at}.options: `{}` is listed twice",
                        option.value()
                    ));
                }
            }
        }
        ParamType::Client => {
            // A tool that takes values from DevSpace's clients picks from
            // its repos, and so do runner agents' projects (`scan` offers
            // them DevSpace's clients), so they need no globs of their own.
            if m.clients.is_empty() && tool.env_from_clients.is_empty() && m.agents.is_none() {
                issues.push(format!(
                    "{at}.type: `client` params need the project's `clients` globs"
                ));
            }
        }
        ParamType::File => {
            if let Some(glob) = &p.glob {
                check_glob(glob, &format!("{at}.glob"), issues);
            }
        }
        ParamType::String | ParamType::Number => {}
    }

    if let Some(default) = &p.default {
        let values: &[Scalar] = match (p.multiple, default) {
            (true, DefaultValue::Many(items)) => items,
            (false, DefaultValue::One(value)) => std::slice::from_ref(value),
            (true, DefaultValue::One(_)) => {
                issues.push(format!(
                    "{at}.default: must be an array, since `multiple` is on"
                ));
                return;
            }
            (false, DefaultValue::Many(_)) => {
                issues.push(format!(
                    "{at}.default: must be a single value, since `multiple` is off"
                ));
                return;
            }
        };
        for value in values {
            let ok = match (p.kind, value) {
                (ParamType::Boolean, Scalar::Bool(_)) => true,
                (ParamType::Number, Scalar::Number(_)) => true,
                (ParamType::Enum, Scalar::Text(v)) => p.options.iter().any(|o| o.value() == v),
                (ParamType::String | ParamType::Client | ParamType::File, Scalar::Text(_)) => true,
                _ => false,
            };
            if !ok {
                let expected = match p.kind {
                    ParamType::Boolean => "true or false",
                    ParamType::Number => "a number",
                    ParamType::Enum => "one of the options",
                    _ => "a string",
                };
                issues.push(format!("{at}.default: must be {expected}"));
            }
        }
    }
}

/// Checks against the files next to the manifest: working directories exist and
/// programs given as paths (`./run.sh`) exist and are executable. Bare program
/// names (`node`) are looked up on `PATH` at run time.
pub fn check_files(m: &Manifest, dir: &Path) -> Vec<String> {
    let mut issues = Vec::new();
    for (i, tool) in m.tools.iter().enumerate() {
        let program = match tool.command.first() {
            Some(CommandPart::Arg(p)) => Some(p.as_str()),
            _ => None,
        };
        check_program(
            dir,
            tool.cwd.as_deref(),
            program,
            &format!("tools[{i}]"),
            &mut issues,
        );
    }
    issues
}

fn check_program(
    dir: &Path,
    cwd: Option<&str>,
    program: Option<&str>,
    at: &str,
    issues: &mut Vec<String>,
) {
    let cwd_path = dir.join(cwd.unwrap_or("."));
    if !cwd_path.is_dir() {
        issues.push(format!(
            "{at}.cwd: folder `{}` not found",
            cwd.unwrap_or(".")
        ));
        return;
    }
    let Some(program) = program.filter(|p| p.contains('/') && !has_placeholder(p)) else {
        return;
    };
    match std::fs::metadata(cwd_path.join(program)) {
        Err(_) => issues.push(format!("{at}.command[0]: `{program}` not found")),
        Ok(meta) if !meta.is_file() => {
            issues.push(format!("{at}.command[0]: `{program}` isn't a file"))
        }
        Ok(meta) if meta.permissions().mode() & 0o111 == 0 => issues.push(format!(
            "{at}.command[0]: `{program}` isn't executable (run `chmod +x {program}`)"
        )),
        Ok(_) => {}
    }
}

/// Client names: the file names (without extension) matched by the `clients` globs.
/// Names differing only in case are one client, as macOS file names ignore case;
/// the spelling from the earliest glob wins.
pub fn resolve_clients(m: &Manifest, dir: &Path) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut names = BTreeSet::new();
    for pattern in &m.clients {
        let full = dir.join(pattern);
        let Ok(paths) = glob::glob(&full.to_string_lossy()) else {
            continue;
        };
        for path in paths.flatten().filter(|p| p.is_file()) {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && seen.insert(stem.to_lowercase())
            {
                names.insert(stem.to_string());
            }
        }
    }
    names.into_iter().collect()
}

/// `{name}` placeholders in an argument, in order.
pub fn placeholders(arg: &str) -> impl Iterator<Item = &str> {
    placeholder_re()
        .captures_iter(arg)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
}

fn has_placeholder(arg: &str) -> bool {
    placeholder_re().is_match(arg)
}

fn placeholder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\{([A-Za-z][A-Za-z0-9_]*)\}").expect("valid regex"))
}

fn check_glob(pattern: &str, at: &str, issues: &mut Vec<String>) {
    if !is_relative(pattern) {
        issues.push(format!("{at}: must be a relative path"));
    } else if let Err(err) = glob::Pattern::new(pattern) {
        issues.push(format!("{at}: invalid glob ({err})"));
    }
}

fn is_relative(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('/') && !path.starts_with('~')
}

fn is_slug(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_env_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn manifest(value: Value) -> Manifest {
        serde_json::from_value(value).expect("test manifest parses")
    }

    fn minimal() -> Value {
        json!({
            "id": "demo",
            "name": "Demo",
            "tools": [{ "id": "run", "name": "Run", "kind": "script", "command": ["node", "run.js"] }]
        })
    }

    fn issues_for(value: Value) -> Vec<String> {
        validate(&manifest(value))
    }

    fn assert_issue(issues: &[String], needle: &str) {
        assert!(
            issues.iter().any(|i| i.contains(needle)),
            "expected an issue containing {needle:?}, got {issues:#?}"
        );
    }

    #[test]
    fn accepts_a_minimal_manifest() {
        assert_eq!(issues_for(minimal()), Vec::<String>::new());
    }

    #[test]
    fn env_from_clients_takes_variable_names_once_each() {
        let mut m = minimal();
        m["tools"][0]["envFromClients"] = json!(["JIRA_EMAIL", "JIRA_API_TOKEN"]);
        assert_eq!(issues_for(m.clone()), Vec::<String>::new());
        m["tools"][0]["envFromClients"] = json!([
            "jira",
            "JIRA_EMAIL",
            "JIRA_EMAIL",
            "DEVSPACE_ENV_FROM_CLIENTS"
        ]);
        let issues = issues_for(m);
        assert_issue(&issues, "tools[0].envFromClients[0]: `jira` isn't a valid");
        assert_issue(
            &issues,
            "tools[0].envFromClients[2]: `JIRA_EMAIL` is listed twice",
        );
        assert_issue(
            &issues,
            "tools[0].envFromClients[3]: `DEVSPACE_ENV_FROM_CLIENTS`",
        );
    }

    #[test]
    fn parse_errors_name_the_field() {
        let err = parse(
            r#"{"id":"d","name":"D","tools":[{"id":"r","name":"R","kind":"bot","command":["x"]}]}"#,
        )
        .unwrap_err();
        assert!(
            err.starts_with("tools[0].kind: unknown variant `bot`"),
            "{err}"
        );
    }

    #[test]
    fn parse_rejects_unknown_fields() {
        let err = parse(r#"{"id":"d","name":"D","tools":[],"tool":[]}"#).unwrap_err();
        assert!(err.contains("unknown field `tool`"), "{err}");
    }

    #[test]
    fn rejects_bad_ids_and_duplicate_tools() {
        let mut m = minimal();
        m["id"] = json!("Demo Tools");
        m["tools"] = json!([
            { "id": "run", "name": "Run", "kind": "script", "command": ["node"] },
            { "id": "run", "name": "Again", "kind": "agent", "command": ["node"] }
        ]);
        let issues = issues_for(m);
        assert_issue(&issues, "id: use lowercase letters");
        assert_issue(&issues, "tools[1].id: `run` is used by another tool");
    }

    #[test]
    fn placeholders_must_be_declared_and_params_must_be_used() {
        let mut m = minimal();
        m["tools"][0]["command"] = json!(["./run.sh", "{client}"]);
        m["tools"][0]["params"] = json!([{ "name": "ticket", "type": "string" }]);
        let issues = issues_for(m);
        assert_issue(
            &issues,
            "tools[0].command[1]: `{client}` isn't a declared param",
        );
        assert_issue(
            &issues,
            "tools[0].params[0]: `{ticket}` isn't used in the command",
        );
    }

    #[test]
    fn a_client_param_can_just_pick_the_repo_whose_values_a_script_takes() {
        let tool = |env_from_clients: Value| {
            json!({
                "id": "p", "name": "P",
                "tools": [{
                    "id": "t", "name": "T", "kind": "script",
                    "command": ["node", "t.js"],
                    "envFromClients": env_from_clients,
                    "params": [{ "name": "client", "type": "client" }]
                }]
            })
        };
        assert_eq!(issues_for(tool(json!(["REPO_DIR"]))), Vec::<String>::new());
        let issues = issues_for(tool(json!([])));
        assert_issue(&issues, "`{client}` isn't used in the command");
        assert_issue(
            &issues,
            "`client` params need the project's `clients` globs",
        );
    }

    #[test]
    fn runner_agents_pick_from_devspaces_clients_without_globs() {
        let mut m = minimal();
        m["agents"] = json!("*/agent.json");
        m["tools"][0]["command"] = json!(["true", "{client}"]);
        m["tools"][0]["params"] = json!([{ "name": "client", "type": "client" }]);
        let issues = issues_for(m);
        assert!(
            !issues.iter().any(|i| i.contains("`clients` globs")),
            "{issues:?}"
        );
    }

    #[test]
    fn the_program_must_be_fixed() {
        let mut m = minimal();
        m["tools"][0]["command"] = json!(["{program}"]);
        m["tools"][0]["params"] = json!([{ "name": "program", "type": "string" }]);
        assert_issue(
            &issues_for(m),
            "tools[0].command[0]: the program must be a fixed name",
        );
    }

    #[test]
    fn multiple_params_must_be_whole_arguments_or_grouped() {
        let mut m = minimal();
        m["tools"][0]["command"] = json!(["./run.sh", "--keys={keys}"]);
        m["tools"][0]["params"] = json!([{ "name": "keys", "type": "string", "multiple": true }]);
        assert_issue(
            &issues_for(m.clone()),
            "must be a whole argument or inside a group",
        );

        m["tools"][0]["command"] = json!(["./run.sh", ["--key", "{keys}"]]);
        assert_eq!(issues_for(m), Vec::<String>::new());
    }

    #[test]
    fn booleans_need_a_flag_but_env_booleans_must_not_have_one() {
        let mut m = minimal();
        m["tools"][0]["command"] = json!(["node", "run.js", "{dryRun}"]);
        m["tools"][0]["params"] = json!([{ "name": "dryRun", "type": "boolean" }]);
        m["tools"][0]["env"] = json!([{ "name": "DRY_RUN", "type": "boolean", "flag": "1" }]);
        let issues = issues_for(m);
        assert_issue(
            &issues,
            "params[0].flag: boolean params need the argument to insert",
        );
        assert_issue(&issues, "env[0].flag: env inputs are set to `1` when on");
    }

    #[test]
    fn env_names_must_be_capitals() {
        let mut m = minimal();
        m["tools"][0]["env"] = json!([{ "name": "dry_run", "type": "boolean" }]);
        assert_issue(
            &issues_for(m),
            "env[0].name: environment variables use capitals",
        );
    }

    #[test]
    fn enum_defaults_must_be_an_option() {
        let mut m = minimal();
        m["tools"][0]["command"] = json!(["node", "run.js", "{mode}"]);
        m["tools"][0]["params"] = json!([{
            "name": "mode", "type": "enum", "default": "--everything",
            "options": ["--print", { "value": "--jira", "label": "Sync to Jira" }]
        }]);
        assert_issue(
            &issues_for(m),
            "params[0].default: must be one of the options",
        );
    }

    #[test]
    fn multiple_defaults_must_be_arrays() {
        let mut m = minimal();
        m["tools"][0]["command"] = json!(["node", "{keys}"]);
        m["tools"][0]["params"] =
            json!([{ "name": "keys", "type": "string", "multiple": true, "default": "A-1" }]);
        assert_issue(&issues_for(m), "default: must be an array");
    }

    #[test]
    fn client_params_need_client_globs() {
        let mut m = minimal();
        m["tools"][0]["command"] = json!(["./run.sh", "{client}"]);
        m["tools"][0]["params"] = json!([{ "name": "client", "type": "client" }]);
        assert_issue(
            &issues_for(m.clone()),
            "`client` params need the project's `clients` globs",
        );

        m["clients"] = json!(["clients/*.env"]);
        assert_eq!(issues_for(m), Vec::<String>::new());
    }

    #[test]
    fn config_file_wildcards_are_only_in_the_file_name() {
        let mut m = minimal();
        m["configFiles"] = json!([
            { "path": "clients/*.env", "format": "dotenv" },
            { "path": "*/x.env", "format": "dotenv" },
            { "path": "a*b*.env", "format": "dotenv" }
        ]);
        let issues = issues_for(m);
        assert!(!issues.iter().any(|i| i.starts_with("configFiles[0]")));
        assert_issue(
            &issues,
            "configFiles[1].path: only the file name can have a wildcard",
        );
        assert_issue(
            &issues,
            "configFiles[2].path: only the file name can have a wildcard",
        );
    }

    #[test]
    fn paths_must_be_relative_and_private_paths_stay_inside() {
        let mut m = minimal();
        m["outputs"] = json!([{ "label": "Reports", "glob": "/tmp/*.md" }]);
        m["agentLogs"] = json!("~/logs/*.jsonl");
        m["private"] = json!(["../other"]);
        let issues = issues_for(m);
        assert_issue(&issues, "outputs[0].glob: must be a relative path");
        assert_issue(&issues, "agentLogs: must be a relative path");
        assert_issue(&issues, "private[0]: must be a path inside `root`");
    }

    #[test]
    fn services_are_refused_as_removed() {
        let err = parse(r#"{"id":"d","name":"D","tools":[],"services":[]}"#).unwrap_err();
        assert_eq!(err, REMOVED_SERVICES);
    }

    #[test]
    fn check_files_finds_missing_and_non_executable_programs() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("plain.sh"), "echo hi").unwrap();
        let ok = dir.path().join("ok.sh");
        std::fs::write(&ok, "echo hi").unwrap();
        std::fs::set_permissions(&ok, std::fs::Permissions::from_mode(0o755)).unwrap();

        let m = manifest(json!({
            "id": "demo", "name": "Demo",
            "tools": [
                { "id": "a", "name": "A", "kind": "script", "command": ["./missing.sh"] },
                { "id": "b", "name": "B", "kind": "script", "command": ["./plain.sh"] },
                { "id": "c", "name": "C", "kind": "script", "command": ["./ok.sh"] },
                { "id": "d", "name": "D", "kind": "script", "command": ["node"], "cwd": "nowhere" },
                { "id": "e", "name": "E", "kind": "script", "command": ["node"] }
            ]
        }));
        let issues = check_files(&m, dir.path());
        assert_eq!(
            issues,
            [
                "tools[0].command[0]: `./missing.sh` not found",
                "tools[1].command[0]: `./plain.sh` isn't executable (run `chmod +x ./plain.sh`)",
                "tools[3].cwd: folder `nowhere` not found",
            ]
        );
    }

    #[test]
    fn resolves_clients_from_globs_sorted_and_deduplicated() {
        let dir = tempfile::tempdir().unwrap();
        let clients = dir.path().join("clients");
        let shared = dir.path().join("shared");
        std::fs::create_dir_all(&clients).unwrap();
        std::fs::create_dir_all(&shared).unwrap();
        for f in ["fp.env", "acme.env", "client.env.example"] {
            std::fs::write(clients.join(f), "").unwrap();
        }
        std::fs::write(shared.join("fp.env"), "").unwrap();
        std::fs::write(shared.join("ACME.env"), "").unwrap();
        std::fs::write(shared.join("zed.env"), "").unwrap();

        let mut m = manifest(minimal());
        m.clients = vec!["clients/*.env".into(), "shared/*.env".into()];
        assert_eq!(resolve_clients(&m, dir.path()), ["acme", "fp", "zed"]);
    }

    /// The manifests in `manifests/` must stay valid. Where their tool folders
    /// exist (on the machine they were written for), the files must check out too.
    #[test]
    fn bundled_manifests_are_valid() {
        let files = crate::paths::bundled_manifests();
        assert!(!files.is_empty(), "no manifests found");
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let m = parse(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            assert_eq!(validate(&m), Vec::<String>::new(), "{}", file.display());

            let root = crate::manifest::scan::resolve_root(&file, m.root.as_deref());
            if root.is_dir() {
                assert_eq!(
                    check_files(&m, &root),
                    Vec::<String>::new(),
                    "{}",
                    file.display()
                );
            }
        }
    }
}
