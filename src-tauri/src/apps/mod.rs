//! Apps: agents with a UI of their own, built into DevSpace. An App is a
//! folder, `apps/<id>/app.json`, found through a manifest's `apps` glob: it
//! names the App, its icon, the runner agents of its project it runs and the
//! tools it uses (`project/tool`). Its pages are React beside it, in
//! `apps/<id>/ui/` (imported as `@apps/<id>/ui`, built into DevSpace like
//! `src/`), registered by id in `src/apps/registry.ts`. An App's runs are
//! ordinary runs, started from the frontend with the Run form's rules and the
//! queue, and only for its own agents and tools.
//!
//! This is the App kit's backend: finding Apps (with what's wrong with each),
//! the App's own data folder (`apps/<id>/out/`, client data like the agents'
//! `out/`, git-ignored), read and written by path inside it only, and its
//! agents' reports and PR files, read-only. Paths are relative, `/`-separated,
//! each part letters, digits, `.`, `_` and `-` without a leading dot, and
//! never through a symbolic link. Writes are versioned: a write names the
//! version it read, and a file changed since is a conflict.

pub mod chat;
pub mod github;

use std::fs;
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::AppError;
use crate::manifest::scan::Project;

/// The largest file in an App's data folder.
const MAX_APP_FILE: u64 = 5 * 1024 * 1024;
/// The largest agent output an App reads (PR diffs can be large).
const MAX_AGENT_OUTPUT: u64 = 10 * 1024 * 1024;
/// The folders of an agent's `out/` an App may read.
const AGENT_OUTPUT_DIRS: [&str; 2] = ["reports", "pulls"];
/// The App's data folder, inside its own.
const DATA_DIR: &str = "out";

/// An App's `app.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// A lucide icon name, e.g. `git-pull-request`.
    #[serde(default)]
    pub icon: Option<String>,
    /// Runner agents of the same project, by id.
    #[serde(default)]
    pub agents: Vec<String>,
    /// Tools it runs, as `project/tool`.
    #[serde(default)]
    pub tools: Vec<String>,
}

/// An App as the Apps page and sidebar list it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppSummary {
    /// The project whose manifest's `apps` found it.
    pub project_id: String,
    /// Its folder's name.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    /// Its runner agents that were found.
    pub agents: Vec<AppAgent>,
    /// Its tools that were found.
    pub tools: Vec<AppTool>,
    /// What's wrong with it: an `app.json` that can't be read, an agent or
    /// tool that isn't there.
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppAgent {
    pub id: String,
    pub name: String,
    /// The tool `start_run` takes for it, in the App's project.
    pub tool_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppTool {
    pub project_id: String,
    pub tool_id: String,
    pub name: String,
}

/// A text file an App read.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppFileText {
    pub text: String,
    /// Changes whenever the file does; a write names the one it saw.
    pub version: String,
}

/// What a write did.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppFileSaved {
    pub version: String,
    /// The file's absolute path, e.g. to give it to a run.
    pub abs_path: String,
}

/// One entry of a listed folder.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppFileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u32,
    /// Seconds since 1970.
    pub modified: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum AppsError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0} changed since it was opened. Reload before saving.")]
    Conflict(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<AppsError> for AppError {
    fn from(err: AppsError) -> Self {
        match err {
            AppsError::Invalid(m) => AppError::Invalid(m),
            AppsError::NotFound(m) => AppError::NotFound(m),
            AppsError::Conflict(_) => AppError::Conflict(err.to_string()),
            AppsError::Io(e) => AppError::Io(e.to_string()),
        }
    }
}

type AppsResult<T> = Result<T, AppsError>;

fn is_slug(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// One `app.json` a project's `apps` glob matched.
struct Found {
    id: String,
    dir: PathBuf,
    def: Result<AppDef, String>,
}

/// Every `app.json` the project's `apps` glob matches, by path, in real
/// folders only.
fn found_in(project: &Project) -> Vec<Found> {
    let Some(pattern) = project.manifest.as_ref().and_then(|m| m.apps.as_deref()) else {
        return Vec::new();
    };
    let root = Path::new(&project.dir);
    let Ok(paths) = glob::glob(&root.join(pattern).to_string_lossy()) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = paths
        .flatten()
        .filter(|p| {
            fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
                && p.parent()
                    .is_some_and(|d| fs::symlink_metadata(d).is_ok_and(|m| m.is_dir()))
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            // Without `..` (the glob may climb out of the root), so the paths
            // it gives runs read plainly. Not a link: checked above.
            let dir = path.parent()?.to_path_buf();
            let dir = fs::canonicalize(&dir).unwrap_or(dir);
            let id = dir.file_name()?.to_string_lossy().into_owned();
            let def = read_limited(&path, 1024 * 1024)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<AppDef>(&t).map_err(|e| e.to_string()))
                .map_err(|e| format!("app.json: {e}"));
            Some(Found { id, dir, def })
        })
        .collect()
}

/// Every App in the projects, with what's wrong with each.
pub fn list(projects: &[Project]) -> Vec<AppSummary> {
    let mut out = Vec::new();
    for project in projects {
        for found in found_in(project) {
            out.push(summary(project, projects, found));
        }
    }
    out.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    out
}

fn summary(project: &Project, projects: &[Project], found: Found) -> AppSummary {
    let mut problems = Vec::new();
    if !is_slug(&found.id) {
        problems.push("Name its folder with lowercase letters, digits and dashes.".to_string());
    }
    if !project.errors.is_empty() {
        problems.push(format!(
            "The {} manifest has problems, so its agents can't run.",
            project.name
        ));
    }
    let def = match found.def {
        Ok(def) => def,
        Err(e) => {
            problems.push(e);
            return AppSummary {
                project_id: project.id.clone(),
                name: found.id.clone(),
                id: found.id,
                description: None,
                icon: None,
                agents: Vec::new(),
                tools: Vec::new(),
                problems,
            };
        }
    };
    if def.name.trim().is_empty() {
        problems.push("app.json: give it a name.".into());
    }
    if let Some(icon) = &def.icon
        && !is_slug(icon)
    {
        problems.push(format!(
            "Icon `{icon}`: use a lucide icon's name, e.g. git-pull-request."
        ));
    }

    let runner_agents = agents_of(project);
    let mut agents = Vec::new();
    for id in &def.agents {
        if let Some(a) = runner_agents.iter().find(|a| a.id == *id) {
            agents.push(AppAgent {
                id: a.id.clone(),
                name: a.def.name.clone(),
                tool_id: a.id.clone(),
            });
        } else if let Some(p) = project.agent_problems.iter().find(|p| p.id == *id) {
            problems.push(format!("Agent `{id}` can't run: {}", p.message));
        } else {
            problems.push(format!(
                "There's no runner agent `{id}` in {}.",
                project.name
            ));
        }
    }
    let mut tools = Vec::new();
    for spec in &def.tools {
        let Some((project_id, tool_id)) = spec.split_once('/') else {
            problems.push(format!("Tool `{spec}`: name it as project/tool."));
            continue;
        };
        let tool = projects
            .iter()
            .find(|p| p.id == project_id)
            .and_then(|p| p.manifest.as_ref())
            .and_then(|m| m.tools.iter().find(|t| t.id == tool_id));
        match tool {
            Some(t) => tools.push(AppTool {
                project_id: project_id.to_string(),
                tool_id: tool_id.to_string(),
                name: t.name.clone(),
            }),
            None => problems.push(format!("There's no tool `{spec}`.")),
        }
    }
    AppSummary {
        project_id: project.id.clone(),
        id: found.id,
        name: def.name,
        description: def.description,
        icon: def.icon,
        agents,
        tools,
        problems,
    }
}

/// The project's runner agents that can run.
fn agents_of(project: &Project) -> Vec<crate::agents::Found> {
    match project.manifest.as_ref().and_then(|m| m.agents.as_deref()) {
        Some(pattern) => crate::agents::find(Path::new(&project.dir), pattern).0,
        None => Vec::new(),
    }
}

/// An App found by its project and id, whose `app.json` reads.
pub struct Located {
    pub dir: PathBuf,
    pub def: AppDef,
    agents: Vec<crate::agents::Found>,
}

pub fn locate(projects: &[Project], project_id: &str, app_id: &str) -> AppsResult<Located> {
    let not_found = || AppsError::NotFound(format!("app {project_id}/{app_id}"));
    if !is_slug(app_id) {
        return Err(not_found());
    }
    let project = projects
        .iter()
        .find(|p| p.id == project_id)
        .ok_or_else(not_found)?;
    let found = found_in(project)
        .into_iter()
        .find(|f| f.id == app_id)
        .ok_or_else(not_found)?;
    let def = found
        .def
        .map_err(|e| AppsError::Invalid(format!("Fix the App's {e}")))?;
    Ok(Located {
        dir: found.dir,
        def,
        agents: agents_of(project),
    })
}

/// A path's parts, checked: relative, `/`-separated, each part letters,
/// digits, `.`, `_` and `-`, never starting with a dot (so never `..`).
fn parts(path: &str, may_be_empty: bool) -> AppsResult<Vec<&str>> {
    if path.is_empty() {
        return if may_be_empty {
            Ok(Vec::new())
        } else {
            Err(AppsError::Invalid("Name a file.".into()))
        };
    }
    let bad = || {
        AppsError::Invalid(format!(
            "`{path}` isn't a path inside the folder: use parts of letters, digits, `.`, `_` and `-` joined by `/`, none starting with a dot."
        ))
    };
    let parts: Vec<&str> = path.split('/').collect();
    for p in &parts {
        let ok = !p.is_empty()
            && !p.starts_with('.')
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        if !ok {
            return Err(bad());
        }
    }
    Ok(parts)
}

/// `base` joined with `parts`, refusing a symbolic link at `base` or at any
/// part that exists.
fn resolve(base: &Path, parts: &[&str]) -> AppsResult<PathBuf> {
    let mut path = base.to_path_buf();
    let check = |p: &Path| -> AppsResult<()> {
        match fs::symlink_metadata(p) {
            Ok(m) if m.file_type().is_symlink() => Err(AppsError::Invalid(format!(
                "{} is a symbolic link, which Apps never follow.",
                crate::paths::tilde(p)
            ))),
            _ => Ok(()),
        }
    };
    check(&path)?;
    for part in parts {
        path.push(part);
        check(&path)?;
    }
    Ok(path)
}

fn read_limited(path: &Path, max: u64) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(max).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// A file's text and version; `None` when there's no file.
fn read_text(path: &Path, max: u64, shown: &str) -> AppsResult<Option<AppFileText>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !meta.is_file() {
        return Err(AppsError::Invalid(format!("{shown} isn't a file.")));
    }
    if meta.len() > max {
        return Err(AppsError::Invalid(format!(
            "{shown} is over {} MB.",
            max / 1024 / 1024
        )));
    }
    Ok(Some(AppFileText {
        text: read_limited(path, max)?,
        version: crate::config::version(path),
    }))
}

/// A folder's files and folders, by name; none when it isn't there. Hidden
/// entries and symbolic links aren't listed.
fn list_dir(dir: &Path) -> AppsResult<Vec<AppFileEntry>> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out: Vec<AppFileEntry> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            let meta = fs::symlink_metadata(e.path()).ok()?;
            let kind = meta.file_type();
            if name.starts_with('.') || !(kind.is_file() || kind.is_dir()) {
                return None;
            }
            Some(AppFileEntry {
                name,
                is_dir: kind.is_dir(),
                size: u32::try_from(meta.len()).unwrap_or(u32::MAX),
                modified: u32::try_from(meta.mtime()).unwrap_or(0),
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

impl Located {
    fn data(&self) -> PathBuf {
        self.dir.join(DATA_DIR)
    }

    /// A file in the App's data folder, by path inside it.
    pub fn data_path(&self, path: &str) -> AppsResult<PathBuf> {
        resolve(&self.data(), &parts(path, false)?)
    }

    pub fn read_file(&self, path: &str) -> AppsResult<Option<AppFileText>> {
        read_text(&self.data_path(path)?, MAX_APP_FILE, path)
    }

    /// Writes a file in the App's data folder (mode 600, folders 700, made
    /// as needed). With a `version`, only over the file as it was then; a
    /// changed file is a conflict. Without one, creates or overwrites.
    pub fn write_file(
        &self,
        path: &str,
        text: &str,
        version: Option<&str>,
    ) -> AppsResult<AppFileSaved> {
        if text.len() as u64 > MAX_APP_FILE {
            return Err(AppsError::Invalid(format!("{path} would be over 5 MB.")));
        }
        let parts = parts(path, false)?;
        let file = resolve(&self.data(), &parts)?;
        self.make_dirs(&parts[..parts.len() - 1])?;
        if let Some(expected) = version
            && crate::config::version(&file) != expected
        {
            return Err(AppsError::Conflict(path.to_string()));
        }
        crate::envfile::write_atomic(&file, text, 0o600)?;
        Ok(AppFileSaved {
            version: crate::config::version(&file),
            abs_path: file.to_string_lossy().into_owned(),
        })
    }

    /// The data folder and the folders `parts` name under it, made as needed:
    /// 700, never a link. Returns the last one.
    fn make_dirs(&self, parts: &[&str]) -> AppsResult<PathBuf> {
        let mut dir = self.data();
        for part in std::iter::once(None).chain(parts.iter().map(Some)) {
            if let Some(p) = part {
                dir.push(p);
            }
            match fs::symlink_metadata(&dir) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => {
                    return Err(AppsError::Invalid(format!(
                        "{} isn't a folder.",
                        crate::paths::tilde(&dir)
                    )));
                }
                Err(_) => {
                    fs::DirBuilder::new().mode(0o700).create(&dir)?;
                    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
                }
            }
        }
        Ok(dir)
    }

    pub fn list_files(&self, dir: &str) -> AppsResult<Vec<AppFileEntry>> {
        list_dir(&resolve(&self.data(), &parts(dir, true)?)?)
    }

    /// The `out/` of one of the App's agents, by id.
    fn agent_out(&self, agent_id: &str) -> AppsResult<PathBuf> {
        if !self.def.agents.iter().any(|a| a == agent_id) {
            return Err(AppsError::Invalid(format!(
                "This App doesn't run an agent called `{agent_id}`."
            )));
        }
        let agent = self
            .agents
            .iter()
            .find(|a| a.id == agent_id)
            .ok_or_else(|| AppsError::NotFound(format!("agent {agent_id}")))?;
        Ok(agent.dir.join("out"))
    }

    /// A path inside the agent's `reports/` or `pulls/`.
    fn agent_output(&self, agent_id: &str, path: &str, may_be_root: bool) -> AppsResult<PathBuf> {
        let out = self.agent_out(agent_id)?;
        let parts = parts(path, false)?;
        if !AGENT_OUTPUT_DIRS.contains(&parts[0]) || (!may_be_root && parts.len() < 2) {
            return Err(AppsError::Invalid(
                "Only an agent's reports/ and pulls/ can be read.".into(),
            ));
        }
        resolve(&out, &parts)
    }

    pub fn list_agent_outputs(&self, agent_id: &str, dir: &str) -> AppsResult<Vec<AppFileEntry>> {
        list_dir(&self.agent_output(agent_id, dir, true)?)
    }

    pub fn read_agent_output(&self, agent_id: &str, path: &str) -> AppsResult<Option<AppFileText>> {
        read_text(
            &self.agent_output(agent_id, path, false)?,
            MAX_AGENT_OUTPUT,
            path,
        )
    }

    /// A file's absolute path under the agent's `reports/` or `pulls/`, to
    /// copy or give to a run.
    pub fn agent_output_path(&self, agent_id: &str, path: &str) -> AppsResult<PathBuf> {
        self.agent_output(agent_id, path, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::scan::load_project;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// An agents project with `review` and a broken `gone` agent, a scripts
    /// project with `post`, and the Apps the agents project's glob finds.
    struct World {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        projects: Vec<Project>,
    }

    fn world(apps: &[(&str, &str)]) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        crate::clients::use_test_store(&root.join("store"));
        write(
            &root.join("agents/review/agent.json"),
            r#"{"name":"Code review"}"#,
        );
        write(&root.join("agents/review/SKILL.md"), "Review.\n");
        write(
            &root.join("agents/gone/agent.json"),
            r#"{"name":"Gone","colour":"red"}"#,
        );
        write(&root.join("agents/gone/SKILL.md"), "x\n");
        for (id, json) in apps {
            write(&root.join(format!("apps/{id}/app.json")), json);
        }
        write(
            &root.join("manifests/agents.devspace.json"),
            r#"{"id":"agents","name":"Agents","root":"../agents","agents":"*/agent.json","apps":"../apps/*/app.json","clients":["../clients/*.env"]}"#,
        );
        write(
            &root.join("manifests/scripts.devspace.json"),
            r#"{"id":"scripts","name":"Scripts","tools":[{"id":"post","name":"Create draft review","kind":"script","command":["echo","hi"]}]}"#,
        );
        let projects = vec![
            load_project(&root.join("manifests/agents.devspace.json"), 1),
            load_project(&root.join("manifests/scripts.devspace.json"), 1),
        ];
        for p in &projects {
            assert!(p.errors.is_empty(), "{:?}", p.errors);
        }
        World {
            _tmp: tmp,
            root,
            projects,
        }
    }

    const GOOD: &str = r#"{"name":"Code review","description":"Reviews PRs.","icon":"git-pull-request","agents":["review"],"tools":["scripts/post"]}"#;

    #[test]
    fn finds_apps_with_their_agents_tools_and_problems() {
        let w = world(&[
            ("code-review", GOOD),
            (
                "broken",
                r#"{"name":"Broken","agents":["review","nobody","gone"],"tools":["scripts/nope","post"],"icon":"Not An Icon"}"#,
            ),
            ("unreadable", r#"{"name":"X","colour":"red"}"#),
            ("Caps", r#"{"name":"Caps"}"#),
        ]);
        let apps = list(&w.projects);
        let by = |id: &str| apps.iter().find(|a| a.id == id).unwrap();

        let review = by("code-review");
        assert_eq!(review.project_id, "agents");
        assert_eq!(review.name, "Code review");
        assert_eq!(review.icon.as_deref(), Some("git-pull-request"));
        assert_eq!(
            review.agents,
            [AppAgent {
                id: "review".into(),
                name: "Code review".into(),
                tool_id: "review".into()
            }]
        );
        assert_eq!(
            review.tools,
            [AppTool {
                project_id: "scripts".into(),
                tool_id: "post".into(),
                name: "Create draft review".into()
            }]
        );
        assert!(review.problems.is_empty(), "{:?}", review.problems);

        let broken = &by("broken").problems;
        assert_eq!(by("broken").agents.len(), 1);
        for want in [
            "There's no runner agent `nobody` in Agents.",
            "There's no tool `scripts/nope`.",
            "Tool `post`: name it as project/tool.",
        ] {
            assert!(broken.iter().any(|p| p == want), "{want} not in {broken:?}");
        }
        assert!(
            broken
                .iter()
                .any(|p| p.starts_with("Agent `gone` can't run:")),
            "{broken:?}"
        );
        assert!(broken.iter().any(|p| p.starts_with("Icon `Not An Icon`")));

        let unreadable = by("unreadable");
        assert_eq!(unreadable.name, "unreadable");
        assert!(unreadable.problems[0].starts_with("app.json: unknown field `colour`"));
        assert!(by("Caps").problems[0].contains("lowercase"));

        // Only a readable App can be opened.
        assert!(locate(&w.projects, "agents", "code-review").is_ok());
        assert!(matches!(
            locate(&w.projects, "agents", "unreadable"),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            locate(&w.projects, "agents", "nobody"),
            Err(AppsError::NotFound(_))
        ));
        assert!(matches!(
            locate(&w.projects, "scripts", "code-review"),
            Err(AppsError::NotFound(_))
        ));
    }

    #[test]
    fn writes_and_reads_its_data_folder_with_versions() {
        let w = world(&[("code-review", GOOD)]);
        let app = locate(&w.projects, "agents", "code-review").unwrap();
        assert_eq!(app.read_file("decisions/a.json").unwrap(), None);
        assert!(app.list_files("").unwrap().is_empty());

        let saved = app.write_file("decisions/a.json", "{}", None).unwrap();
        let file = w.root.join("apps/code-review/out/decisions/a.json");
        assert_eq!(saved.abs_path, file.to_string_lossy());
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&w.root.join("apps/code-review/out")), 0o700);
        assert_eq!(mode(&w.root.join("apps/code-review/out/decisions")), 0o700);
        let read = app.read_file("decisions/a.json").unwrap().unwrap();
        assert_eq!(read.text, "{}");
        assert_eq!(read.version, saved.version);
        assert_eq!(
            app.data_path("decisions/a.json").unwrap().to_string_lossy(),
            saved.abs_path
        );

        // Over the version it saw; a changed file is a conflict.
        let again = app
            .write_file("decisions/a.json", r#"{"a":1}"#, Some(&read.version))
            .unwrap();
        assert!(matches!(
            app.write_file("decisions/a.json", "{}", Some(&read.version)),
            Err(AppsError::Conflict(_))
        ));
        assert_eq!(
            app.read_file("decisions/a.json").unwrap().unwrap().text,
            r#"{"a":1}"#
        );
        // No version: overwrite.
        app.write_file("decisions/a.json", "[]", None).unwrap();
        assert_ne!(
            app.read_file("decisions/a.json").unwrap().unwrap().version,
            again.version
        );

        let listed = app.list_files("decisions").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "a.json");
        assert_eq!(listed[0].size, 2);
        assert!(!listed[0].is_dir);
        assert!(app.list_files("").unwrap()[0].is_dir);
        assert!(matches!(
            app.write_file("big.txt", &"x".repeat(5 * 1024 * 1024 + 1), None),
            Err(AppsError::Invalid(_))
        ));
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        let w = world(&[("code-review", GOOD)]);
        let app = locate(&w.projects, "agents", "code-review").unwrap();
        app.write_file("notes/ok.md", "fine", None).unwrap();
        for bad in [
            "../app.json",
            "notes/../../app.json",
            "/etc/hosts",
            ".hidden",
            "notes/.x",
            "notes//a",
            "notes/",
            "a b.md",
            "notes\\a.md",
            "",
        ] {
            assert!(
                matches!(app.write_file(bad, "x", None), Err(AppsError::Invalid(_))),
                "{bad}"
            );
            assert!(app.read_file(bad).is_err(), "{bad}");
        }
        assert!(app.list_files("..").is_err());

        // Never through a symbolic link, at any part.
        let elsewhere = w.root.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("secret.txt"), "no").unwrap();
        std::os::unix::fs::symlink(&elsewhere, w.root.join("apps/code-review/out/linked")).unwrap();
        assert!(app.read_file("linked/secret.txt").is_err());
        assert!(app.write_file("linked/new.txt", "x", None).is_err());
        assert!(app.list_files("linked").is_err());
        assert!(!elsewhere.join("new.txt").exists());
        std::os::unix::fs::symlink(
            elsewhere.join("secret.txt"),
            w.root.join("apps/code-review/out/notes/link.md"),
        )
        .unwrap();
        assert!(app.read_file("notes/link.md").is_err());
        assert!(app.write_file("notes/link.md", "x", None).is_err());
        assert_eq!(
            fs::read_to_string(elsewhere.join("secret.txt")).unwrap(),
            "no"
        );
        // And not listed.
        let names: Vec<_> = app
            .list_files("notes")
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["ok.md"]);

        // A data folder that's a link is refused too.
        let other = world(&[("code-review", GOOD)]);
        std::os::unix::fs::symlink(&elsewhere, other.root.join("apps/code-review/out")).unwrap();
        let app = locate(&other.projects, "agents", "code-review").unwrap();
        assert!(app.read_file("secret.txt").is_err());
        assert!(app.write_file("x.txt", "x", None).is_err());
    }

    #[test]
    fn reads_only_its_own_agents_reports_and_pulls() {
        let w = world(&[("code-review", GOOD)]);
        let out = w.root.join("agents/review/out");
        write(&out.join("reports/acme-DE-1-pr7.md"), "verdict: Approve\n");
        write(&out.join("pulls/acme-DE-1-pr7.diff"), "+a\n");
        write(&out.join("tickets/DE-1.json"), "{}");
        write(&out.join("logs/x.jsonl"), "{}");
        write(&w.root.join("agents/gone/out/reports/x.md"), "x");
        let app = locate(&w.projects, "agents", "code-review").unwrap();

        let reports = app.list_agent_outputs("review", "reports").unwrap();
        assert_eq!(reports[0].name, "acme-DE-1-pr7.md");
        assert_eq!(
            app.read_agent_output("review", "pulls/acme-DE-1-pr7.diff")
                .unwrap()
                .unwrap()
                .text,
            "+a\n"
        );
        assert_eq!(
            app.read_agent_output("review", "reports/none.md").unwrap(),
            None
        );
        assert_eq!(
            app.agent_output_path("review", "reports/acme-DE-1-pr7.md")
                .unwrap(),
            out.join("reports/acme-DE-1-pr7.md")
        );
        for bad in [
            "tickets/DE-1.json",
            "logs/x.jsonl",
            "reports",
            "../review/out/x",
            "reports/../tickets/DE-1.json",
        ] {
            assert!(app.read_agent_output("review", bad).is_err(), "{bad}");
            assert!(app.agent_output_path("review", bad).is_err(), "{bad}");
        }
        for bad in ["", "tickets", "logs"] {
            assert!(app.list_agent_outputs("review", bad).is_err(), "{bad}");
        }
        // Only agents the App names.
        assert!(app.list_agent_outputs("gone", "reports").is_err());
        assert!(app.read_agent_output("gone", "reports/x.md").is_err());
        // Never through a link.
        std::os::unix::fs::symlink(out.join("tickets"), out.join("reports/linked")).unwrap();
        assert!(
            app.read_agent_output("review", "reports/linked/DE-1.json")
                .is_err()
        );
    }

    /// The committed Apps load from the committed manifests with nothing
    /// wrong: their agents are found, and their tools too where the tools'
    /// folders are on this machine.
    #[test]
    fn the_bundled_apps_have_no_problems() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../manifests");
        let projects: Vec<Project> = glob::glob(&dir.join("*.devspace.json").to_string_lossy())
            .unwrap()
            .flatten()
            .map(|f| crate::manifest::scan::load_project(&f, 1))
            .collect();
        let apps = list(&projects);
        let review = apps
            .iter()
            .find(|a| a.id == "code-review")
            .expect("the code review App");
        assert_eq!(review.agents.len(), 1);
        let tools_here = projects
            .iter()
            .any(|p| p.id == "code-review" && p.manifest.is_some());
        if tools_here {
            assert_eq!(review.problems, Vec::<String>::new());
            assert_eq!(review.tools.len(), 2, "post-review and submit-review");
        }
    }
}
