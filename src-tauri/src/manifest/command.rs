//! Turning a tool and the user's inputs into the argv and environment to run.
//! The Run form's preview and the real run both go through `build`, so what the
//! user sees is exactly what runs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::types::{ClientScope, CommandPart, Param, ParamType, Tool, ToolKind};
use super::validate::placeholders;
use crate::clients::ClientOption;

/// One input value from the Run form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum InputValue {
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<String>),
}

/// Everything the user filled in: `params` by placeholder name, `env` by variable name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct RunInputs {
    #[serde(default)]
    pub params: BTreeMap<String, InputValue>,
    #[serde(default)]
    pub env: BTreeMap<String, InputValue>,
}

/// The expanded command, ready to run.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct BuiltCommand {
    pub argv: Vec<String>,
    /// Env inputs that are set, plus the tool's `setEnv`.
    pub env: BTreeMap<String, String>,
}

/// Checks the inputs against the tool and expands the command. Errors are
/// keyed by input name so the form can show them next to the field.
/// `clients` are the project's (`Project::client_options`), each repo with
/// its client, so a tool marked `for` some clients refuses the rest.
pub fn build(
    tool: &Tool,
    clients: &[ClientOption],
    inputs: &RunInputs,
) -> Result<BuiltCommand, BTreeMap<String, String>> {
    let clients = Clients {
        options: clients,
        only: tool.only.as_ref(),
        what: match tool.kind {
            ToolKind::Agent => "This agent",
            ToolKind::Script => "This script",
        },
    };
    let clients = &clients;
    let mut errors = BTreeMap::new();
    let mut values: BTreeMap<&str, Vec<String>> = BTreeMap::new();

    for param in &tool.params {
        match check(param, clients, inputs.params.get(&param.name)) {
            Ok(v) => {
                values.insert(&param.name, v);
            }
            Err(e) => {
                errors.insert(param.name.clone(), e);
            }
        }
    }

    let mut env = tool.set_env.clone();
    for param in &tool.env {
        match check(param, clients, inputs.env.get(&param.name)) {
            Ok(v) if v.is_empty() => {}
            Ok(v) => {
                env.insert(param.name.clone(), v.join(","));
            }
            Err(e) => {
                errors.insert(param.name.clone(), e);
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    let mut argv = Vec::new();
    for part in &tool.command {
        match part {
            CommandPart::Arg(arg) => argv.extend(expand(std::slice::from_ref(arg), &values)),
            CommandPart::Group(group) => argv.extend(expand(group, &values)),
        }
    }
    Ok(BuiltCommand { argv, env })
}

/// Expands one argument or group. Dropped when a placeholder in it has no
/// value; repeated per value of a `multiple` param.
fn expand(args: &[String], values: &BTreeMap<&str, Vec<String>>) -> Vec<String> {
    let names: Vec<&str> = args.iter().flat_map(|a| placeholders(a)).collect();
    if names
        .iter()
        .any(|n| values.get(n).is_none_or(|v| v.is_empty()))
    {
        return Vec::new();
    }

    // A group repeats once per value of its `multiple` param (validation allows
    // at most one); a plain `{name}` argument with several values becomes several arguments.
    let repeat = names
        .iter()
        .map(|n| values[n].len())
        .find(|&len| len > 1)
        .unwrap_or(1);
    let multi = names.iter().copied().find(|n| values[n].len() > 1);

    let mut out = Vec::new();
    for i in 0..repeat {
        for arg in args {
            let mut expanded = arg.clone();
            for name in placeholders(arg) {
                let vals = &values[name];
                let value = if Some(name) == multi {
                    &vals[i]
                } else {
                    &vals[0]
                };
                expanded = expanded.replace(&format!("{{{name}}}"), value);
            }
            out.push(expanded);
        }
    }
    out
}

/// The argument strings an input contributes: none when empty or off, one per
/// value otherwise. A boolean contributes its flag (or `1` for env inputs).
/// The clients a client param may name, and the tool's mark.
struct Clients<'a> {
    options: &'a [ClientOption],
    only: Option<&'a ClientScope>,
    what: &'a str,
}

fn check(
    param: &Param,
    clients: &Clients,
    value: Option<&InputValue>,
) -> Result<Vec<String>, String> {
    let values: Vec<String> = match (param.kind, value) {
        (_, None) => Vec::new(),
        (ParamType::Boolean, Some(InputValue::Bool(on))) => match (on, &param.flag) {
            (false, _) => Vec::new(),
            (true, Some(flag)) => vec![flag.clone()],
            (true, None) => vec!["1".into()],
        },
        (ParamType::Boolean, Some(_)) => return Err("Must be on or off".into()),
        (ParamType::Number, Some(InputValue::Number(n))) => vec![format_number(*n)],
        (ParamType::Number, Some(InputValue::Text(t))) if t.trim().is_empty() => Vec::new(),
        (ParamType::Number, Some(InputValue::Text(t))) => match t.trim().parse::<f64>() {
            Ok(n) if n.is_finite() => vec![format_number(n)],
            _ => return Err("Must be a number".into()),
        },
        (ParamType::Number, Some(_)) => return Err("Must be a number".into()),
        (_, Some(InputValue::Text(t))) => vec![t.trim().to_string()],
        (_, Some(InputValue::List(items))) if param.multiple => {
            items.iter().map(|s| s.trim().to_string()).collect()
        }
        (_, Some(InputValue::List(_))) => return Err("Takes a single value".into()),
        (_, Some(_)) => return Err("Must be text".into()),
    };
    let values: Vec<String> = values.into_iter().filter(|v| !v.is_empty()).collect();

    if param.required && values.is_empty() {
        return Err("Required".into());
    }
    for v in &values {
        match param.kind {
            ParamType::Enum if !param.options.iter().any(|o| o.value() == v) => {
                return Err(format!("`{v}` isn't one of the options"));
            }
            ParamType::Client => {
                let Some(option) = clients.options.iter().find(|c| c.name == *v) else {
                    return Err(format!("No client called `{v}`"));
                };
                if let Some(why) = clients
                    .only
                    .and_then(|s| s.refusal(clients.what, v, option.group.as_deref()))
                {
                    return Err(why);
                }
            }
            _ => {}
        }
    }
    Ok(values)
}

fn format_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(value: serde_json::Value) -> Tool {
        serde_json::from_value(value).unwrap()
    }

    fn inputs(params: serde_json::Value, env: serde_json::Value) -> RunInputs {
        serde_json::from_value(json!({ "params": params, "env": env })).unwrap()
    }

    fn pickup() -> Tool {
        tool(json!({
            "id": "pickup", "name": "Pickup", "kind": "agent",
            "command": ["./agent-pickup.sh", "{client}", "{tickets}"],
            "params": [
                { "name": "client", "type": "client", "required": true },
                { "name": "tickets", "type": "string", "multiple": true }
            ],
            "env": [
                { "name": "DRY_RUN", "type": "boolean" },
                { "name": "MAX", "type": "number" }
            ],
            "setEnv": { "FORCE_COLOR": "1" }
        }))
    }

    fn clients() -> Vec<ClientOption> {
        vec![
            ClientOption {
                name: "FP_BAU".into(),
                group: Some("Fortnum".into()),
            },
            ClientOption {
                name: "CHILL_FE_CMS".into(),
                group: Some("Chill".into()),
            },
            ClientOption {
                name: "OWN_FILE".into(),
                group: None,
            },
        ]
    }

    #[test]
    fn expands_params_and_env() {
        let built = build(
            &pickup(),
            &clients(),
            &inputs(
                json!({ "client": "FP_BAU", "tickets": ["PXM-1", " PXM-2 ", ""] }),
                json!({ "DRY_RUN": true, "MAX": 3 }),
            ),
        )
        .unwrap();
        assert_eq!(
            built.argv,
            ["./agent-pickup.sh", "FP_BAU", "PXM-1", "PXM-2"]
        );
        assert_eq!(
            built.env,
            BTreeMap::from([
                ("DRY_RUN".into(), "1".into()),
                ("FORCE_COLOR".into(), "1".into()),
                ("MAX".into(), "3".into()),
            ])
        );
    }

    #[test]
    fn drops_empty_arguments_and_unset_env() {
        let built = build(
            &pickup(),
            &clients(),
            &inputs(
                json!({ "client": "FP_BAU" }),
                json!({ "DRY_RUN": false, "MAX": "" }),
            ),
        )
        .unwrap();
        assert_eq!(built.argv, ["./agent-pickup.sh", "FP_BAU"]);
        assert_eq!(built.env.keys().collect::<Vec<_>>(), ["FORCE_COLOR"]);
    }

    #[test]
    fn reports_errors_by_input_name() {
        let errors = build(
            &pickup(),
            &clients(),
            &inputs(json!({ "tickets": "PXM-1" }), json!({ "MAX": "lots" })),
        )
        .unwrap_err();
        assert_eq!(
            errors,
            BTreeMap::from([
                ("client".into(), "Required".into()),
                ("MAX".into(), "Must be a number".into()),
            ])
        );
    }

    #[test]
    fn rejects_unknown_clients_and_enum_values() {
        let t = tool(json!({
            "id": "t", "name": "T", "kind": "script",
            "command": ["node", "{mode}", "{client}"],
            "params": [
                { "name": "mode", "type": "enum", "options": ["--print", "--jira"] },
                { "name": "client", "type": "client" }
            ]
        }));
        let errors = build(
            &t,
            &clients(),
            &inputs(json!({ "mode": "--rm", "client": "ACME" }), json!({})),
        )
        .unwrap_err();
        assert_eq!(errors["mode"], "`--rm` isn't one of the options");
        assert_eq!(errors["client"], "No client called `ACME`");
    }

    #[test]
    fn refuses_a_repo_the_tool_isnt_for() {
        let marked = |only: serde_json::Value| {
            tool(json!({
                "id": "t", "name": "T", "kind": "agent",
                "command": ["run", "{client}"],
                "params": [{ "name": "client", "type": "client", "required": true }],
                "for": only
            }))
        };
        let on = |t: &Tool, repo: &str| {
            build(t, &clients(), &inputs(json!({ "client": repo }), json!({})))
        };

        // A client means every repo in it, matched ignoring case.
        let chill = marked(json!({ "clients": ["chill"] }));
        assert!(on(&chill, "CHILL_FE_CMS").is_ok());
        assert_eq!(
            on(&chill, "FP_BAU").unwrap_err()["client"],
            "This agent is for chill: FP_BAU isn't one of its repos."
        );
        // A repo outside DevSpace's clients only when named itself.
        assert!(on(&chill, "OWN_FILE").is_err());

        let repos = marked(json!({ "clients": ["Chill"], "repos": ["own_file"] }));
        assert!(on(&repos, "OWN_FILE").is_ok());
        assert_eq!(
            on(&repos, "FP_BAU").unwrap_err()["client"],
            "This agent is for Chill and own_file: FP_BAU isn't one of its repos."
        );

        assert_eq!(
            ClientScope::default().problem(""),
            Some("for: name a client or a repo, or leave it out for every client.".into())
        );
        let bad: ClientScope = serde_json::from_value(json!({ "repos": ["a b"] })).unwrap();
        assert_eq!(
            bad.problem("tools[0]."),
            Some(
                "tools[0].for.repos: `a b` isn't a client or repo name (letters, digits, _ and -)."
                    .into()
            )
        );
        assert_eq!(repos.only.as_ref().unwrap().problem(""), None);

        // Unmarked: every client.
        let mut every = chill.clone();
        every.only = None;
        assert!(on(&every, "FP_BAU").is_ok());
    }

    #[test]
    fn groups_are_dropped_when_empty_and_repeated_per_value() {
        let t = tool(json!({
            "id": "t", "name": "T", "kind": "script",
            "command": ["node", "run.js", "{dryRun}", ["--only", "{only}"], ["--key={keys}"]],
            "params": [
                { "name": "dryRun", "type": "boolean", "flag": "--dry-run" },
                { "name": "only", "type": "string" },
                { "name": "keys", "type": "string", "multiple": true }
            ]
        }));

        let empty = build(&t, &[], &RunInputs::default()).unwrap();
        assert_eq!(empty.argv, ["node", "run.js"]);

        let full = build(
            &t,
            &[],
            &inputs(
                json!({ "dryRun": true, "only": "CDC-38", "keys": ["a", "b"] }),
                json!({}),
            ),
        )
        .unwrap();
        assert_eq!(
            full.argv,
            [
                "node",
                "run.js",
                "--dry-run",
                "--only",
                "CDC-38",
                "--key=a",
                "--key=b"
            ]
        );
    }

    #[test]
    fn values_with_spaces_stay_one_argument() {
        let t = tool(json!({
            "id": "t", "name": "T", "kind": "agent",
            "command": ["./agent-ticket.sh", "{idea}"],
            "params": [{ "name": "idea", "type": "string" }]
        }));
        let built = build(
            &t,
            &[],
            &inputs(json!({ "idea": "basket totals; rm -rf /" }), json!({})),
        )
        .unwrap();
        assert_eq!(built.argv, ["./agent-ticket.sh", "basket totals; rm -rf /"]);
    }

    #[test]
    fn numbers_are_written_without_a_trailing_zero() {
        assert_eq!(format_number(3.0), "3");
        assert_eq!(format_number(2.5), "2.5");
        assert_eq!(format_number(-4.0), "-4");
    }
}
