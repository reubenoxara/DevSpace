// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The same binary runs tools: `DevSpace __run <id> --db <path>` runs one
    // without opening a window, so runs outlive the app.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(devspace_lib::RUNNER_ARG) {
        std::process::exit(devspace_lib::run_runner(&args[2..]));
    }
    // `DevSpace __notify <run id> --db <path>`: send a run's notification, to try them out.
    if args.get(1).map(String::as_str) == Some(devspace_lib::NOTIFY_ARG) {
        std::process::exit(devspace_lib::run_notify(&args[2..]));
    }
    // `DevSpace __agent <id> --manifest <path> --client <name> [--target <KEY>]`:
    // a runner agent, started as an ordinary run.
    if args.get(1).map(String::as_str) == Some(devspace_lib::AGENT_ARG) {
        std::process::exit(devspace_lib::run_agent(&args[2..]));
    }
    // `DevSpace __connector …`: a runner agent's read-only connectors, started
    // by Claude Code as an MCP server during the agent's run.
    if args.get(1).map(String::as_str) == Some(devspace_lib::CONNECTOR_ARG) {
        std::process::exit(devspace_lib::run_connector(&args[2..]));
    }
    // `DevSpace __evaluate <id> --db <path>`: a comparison of agents, started
    // from Evaluate, running its pairs a few at a time.
    if args.get(1).map(String::as_str) == Some(devspace_lib::EVALUATE_ARG) {
        std::process::exit(devspace_lib::run_evaluate(&args[2..]));
    }
    // `DevSpace __pipeline <id> --db <path>`: a pipeline run, started from the
    // app, starting each step's run when it's ready.
    if args.get(1).map(String::as_str) == Some(devspace_lib::PIPELINE_ARG) {
        std::process::exit(devspace_lib::run_pipeline(&args[2..]));
    }
    // `DevSpace __orchestrate <id> --db <path>`: an orchestration, running what
    // its orchestrator asks for and resuming it with the results.
    if args.get(1).map(String::as_str) == Some(devspace_lib::ORCHESTRATE_ARG) {
        std::process::exit(devspace_lib::run_orchestrate(&args[2..]));
    }
    // `DevSpace __schedule <id> --db <path>`: a schedule's LaunchAgent firing.
    if args.get(1).map(String::as_str) == Some(devspace_lib::SCHEDULE_ARG) {
        std::process::exit(devspace_lib::run_schedule(&args[2..]));
    }
    devspace_lib::run()
}
