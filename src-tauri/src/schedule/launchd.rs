//! A schedule as a LaunchAgent: `~/Library/LaunchAgents/com.oxara.devspace.schedule.<id>.plist`,
//! loaded with `launchctl bootstrap gui/<uid>` and removed with `bootout`.
//!
//! The plist runs `<DevSpace binary> __schedule <id> --db <path>` and carries
//! only `PATH`, `SHELL` and `HOME`: the schedule reads the rest of the login
//! shell's environment when it fires, so no secret is ever written here.
//! Its output goes to `schedules/<id>.log` in the data folder.
//!
//! [`Agents`] writes, loads, removes and repairs agents only through the
//! [`Launchctl`] trait; tests use `FakeLaunchctl`, so they never touch the
//! real LaunchAgents. On start-up DevSpace repairs every agent (missing, not
//! loaded, or naming another binary or `PATH`) and removes agents for
//! deleted schedules; plists that aren't DevSpace's are left alone.
//!
//! Which binary an agent runs: the DevSpace that started last, the dev build
//! or an installed DevSpace.app alike (see [`Agents::plist`]). So
//! `pnpm tauri dev` runs schedules (and Run now) with the dev code, and
//! opening the installed app takes them back. While the dev build owns them
//! their notifications come through `osascript`, and a `cargo clean` leaves
//! them naming a missing binary until DevSpace next starts. Updating the app
//! keeps its path, so updates need no extra step.
//!
//! Plists carry `AssociatedBundleIdentifiers: com.oxara.devspace`. macOS
//! ignores it while DevSpace is ad-hoc signed (no Team ID), so System
//! Settings shows each schedule as a plain "DevSpace" background item from
//! an unidentified developer; with Developer ID signing it shows DevSpace's
//! name and icon.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use specta::Type;

use super::{Schedule, Shape};

pub const LABEL_PREFIX: &str = "com.oxara.devspace.schedule.";
pub const SCHEDULE_ARG: &str = "__schedule";

/// What DevSpace asks of launchd. Tests use a fake so they never touch the
/// real LaunchAgents.
pub trait Launchctl: Send + Sync {
    fn bootstrap(&self, plist: &Path) -> Result<(), String>;
    fn bootout(&self, label: &str) -> Result<(), String>;
    fn is_loaded(&self, label: &str) -> bool;
    /// Starts the job now, whatever its timetable.
    fn kickstart(&self, label: &str) -> Result<(), String>;
}

/// The real `launchctl`, in the user's GUI domain.
pub struct System;

impl System {
    fn domain() -> String {
        // SAFETY: getuid can't fail.
        format!("gui/{}", unsafe { libc::getuid() })
    }

    fn run(args: &[&str]) -> Result<(), String> {
        let out = Command::new("/bin/launchctl")
            .args(args)
            .output()
            .map_err(|e| format!("Couldn't run launchctl: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            let text = String::from_utf8_lossy(&out.stderr);
            let text = if text.trim().is_empty() {
                String::from_utf8_lossy(&out.stdout)
            } else {
                text
            };
            Err(format!("launchctl {}: {}", args[0], text.trim()))
        }
    }
}

impl Launchctl for System {
    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        Self::run(&["bootstrap", &Self::domain(), &plist.to_string_lossy()])
    }

    fn bootout(&self, label: &str) -> Result<(), String> {
        Self::run(&["bootout", &format!("{}/{label}", Self::domain())])
    }

    fn is_loaded(&self, label: &str) -> bool {
        Command::new("/bin/launchctl")
            .args(["print", &format!("{}/{label}", Self::domain())])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    fn kickstart(&self, label: &str) -> Result<(), String> {
        Self::run(&["kickstart", &format!("{}/{label}", Self::domain())])
    }
}

/// The environment a plist carries: just enough to find the login shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlistEnv {
    pub path: String,
    pub shell: String,
    pub home: String,
}

/// Where schedules' LaunchAgents and logs go, and what they run.
pub struct Agents {
    /// `~/Library/LaunchAgents`.
    pub dir: PathBuf,
    /// One log per schedule: what `__schedule` printed when it fired.
    pub logs_dir: PathBuf,
    /// The DevSpace binary.
    pub exe: PathBuf,
    pub db_path: PathBuf,
    pub launchctl: Box<dyn Launchctl>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AgentState {
    /// Loaded, and its plist is what DevSpace would write now.
    Loaded,
    /// Disabled, and no agent: as it should be.
    Off,
    /// Its plist is missing, out of date or not loaded.
    NeedsRepair,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RepairReport {
    pub installed: Vec<String>,
    pub removed: Vec<String>,
    pub errors: Vec<String>,
}

/// `/Applications/DevSpace.app/Contents/MacOS/DevSpace` (or in `~/Applications`).
/// Updating the app replaces the bundle in place, so this path stays the same.
pub fn is_installed_app(exe: &Path) -> bool {
    let path = exe.to_string_lossy();
    let in_applications = path.starts_with("/Applications/")
        || crate::paths::home_dir()
            .join("Applications")
            .to_str()
            .is_some_and(|dir| path.starts_with(&format!("{dir}/")));
    in_applications && path.contains(".app/Contents/MacOS/")
}

pub fn label(id: &str) -> String {
    format!("{LABEL_PREFIX}{id}")
}

impl Agents {
    pub fn plist_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{}.plist", label(id)))
    }

    pub fn log_path(&self, id: &str) -> PathBuf {
        self.logs_dir.join(format!("{id}.log"))
    }

    /// A schedule's agent runs the binary that wrote it, so whichever DevSpace
    /// started last (the dev build or the installed app) owns every schedule:
    /// start-up repair rewrites any plist that names another binary.
    pub fn plist(&self, schedule: &Schedule, env: &PlistEnv) -> String {
        self.plist_for(schedule, env, &self.exe)
    }

    fn plist_for(&self, schedule: &Schedule, env: &PlistEnv, exe: &Path) -> String {
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n",
        );
        let key = |out: &mut String, k: &str| out.push_str(&format!("  <key>{k}</key>\n"));
        let string = |out: &mut String, v: &str| {
            out.push_str(&format!("  <string>{}</string>\n", escape(v)))
        };

        key(&mut out, "Label");
        string(&mut out, &label(&schedule.id));
        key(&mut out, "ProgramArguments");
        out.push_str("  <array>\n");
        for arg in [
            exe.to_string_lossy().as_ref(),
            SCHEDULE_ARG,
            &schedule.id,
            "--db",
            self.db_path.to_string_lossy().as_ref(),
        ] {
            out.push_str(&format!("    <string>{}</string>\n", escape(arg)));
        }
        out.push_str("  </array>\n");

        match &schedule.shape {
            Shape::EveryMinutes { minutes } => {
                key(&mut out, "StartInterval");
                out.push_str(&format!("  <integer>{}</integer>\n", minutes * 60));
            }
            shape => {
                key(&mut out, "StartCalendarInterval");
                out.push_str("  <array>\n");
                for entry in calendar(shape) {
                    out.push_str("    <dict>\n");
                    for (k, v) in entry {
                        out.push_str(&format!(
                            "      <key>{k}</key>\n      <integer>{v}</integer>\n"
                        ));
                    }
                    out.push_str("    </dict>\n");
                }
                out.push_str("  </array>\n");
            }
        }

        key(&mut out, "EnvironmentVariables");
        out.push_str("  <dict>\n");
        for (k, v) in [
            ("HOME", &env.home),
            ("PATH", &env.path),
            ("SHELL", &env.shell),
        ] {
            out.push_str(&format!(
                "    <key>{k}</key>\n    <string>{}</string>\n",
                escape(v)
            ));
        }
        out.push_str("  </dict>\n");
        let log = self.log_path(&schedule.id);
        for k in ["StandardOutPath", "StandardErrorPath"] {
            key(&mut out, k);
            string(&mut out, &log.to_string_lossy());
        }
        key(&mut out, "RunAtLoad");
        out.push_str("  <false/>\n");
        key(&mut out, "ProcessType");
        string(&mut out, "Background");
        // Shown as DevSpace, with its icon, in System Settings → Login Items.
        key(&mut out, "AssociatedBundleIdentifiers");
        out.push_str("  <array>\n");
        out.push_str(&format!(
            "    <string>{}</string>\n",
            crate::paths::BUNDLE_ID
        ));
        out.push_str("  </array>\n");
        out.push_str("</dict>\n</plist>\n");
        out
    }

    pub fn state(&self, schedule: &Schedule, env: &PlistEnv) -> AgentState {
        let path = self.plist_path(&schedule.id);
        let current = fs::read_to_string(&path).ok();
        let loaded = self.launchctl.is_loaded(&label(&schedule.id));
        match (schedule.enabled, current, loaded) {
            (true, Some(text), true) if text == self.plist(schedule, env) => AgentState::Loaded,
            (false, None, false) => AgentState::Off,
            _ => AgentState::NeedsRepair,
        }
    }

    /// Writes the plist and (re)loads it, or removes it for a disabled schedule.
    pub fn apply(&self, schedule: &Schedule, env: &PlistEnv) -> Result<(), String> {
        if !schedule.enabled {
            return self.remove(&schedule.id);
        }
        let label = label(&schedule.id);
        if self.launchctl.is_loaded(&label) {
            self.launchctl.bootout(&label)?;
        }
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        fs::create_dir_all(&self.logs_dir).map_err(|e| e.to_string())?;
        let path = self.plist_path(&schedule.id);
        crate::envfile::write_atomic(&path, &self.plist(schedule, env), 0o644)
            .map_err(|e| format!("Couldn't write {}: {e}", path.display()))?;
        self.launchctl.bootstrap(&path)
    }

    /// Unloads and deletes a schedule's agent; nothing to do if there isn't one.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let label = label(id);
        if self.launchctl.is_loaded(&label) {
            self.launchctl.bootout(&label)?;
        }
        match fs::remove_file(self.plist_path(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("Couldn't delete the schedule's agent: {e}"))
            }
            _ => Ok(()),
        }
    }

    pub fn run_now(&self, id: &str) -> Result<(), String> {
        self.launchctl.kickstart(&label(id))
    }

    /// Makes the LaunchAgents match the schedules: enabled ones written and
    /// loaded (moving to this binary if they name another), disabled ones and
    /// agents for deleted schedules removed.
    pub fn repair(&self, schedules: &[Schedule], env: &PlistEnv) -> RepairReport {
        let mut report = RepairReport::default();
        for s in schedules {
            if self.state(s, env) != AgentState::NeedsRepair {
                continue;
            }
            match self.apply(s, env) {
                Ok(()) if s.enabled => report.installed.push(s.id.clone()),
                Ok(()) => report.removed.push(s.id.clone()),
                Err(e) => report.errors.push(format!("{}: {e}", s.id)),
            }
        }
        let known: Vec<&str> = schedules.iter().map(|s| s.id.as_str()).collect();
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = name
                .strip_prefix(LABEL_PREFIX)
                .and_then(|n| n.strip_suffix(".plist"))
                && !known.contains(&id)
            {
                match self.remove(id) {
                    Ok(()) => report.removed.push(id.to_string()),
                    Err(e) => report.errors.push(format!("{id}: {e}")),
                }
            }
        }
        report
    }
}

/// launchd's `StartCalendarInterval` entries for a shape (Weekday 0 is Sunday).
fn calendar(shape: &Shape) -> Vec<Vec<(&'static str, u32)>> {
    let at = |hour: u8, minute: u8| vec![("Hour", u32::from(hour)), ("Minute", u32::from(minute))];
    let on = |day: u8, hour: u8, minute: u8| {
        let mut e = vec![("Weekday", u32::from(day))];
        e.extend(at(hour, minute));
        e
    };
    match shape {
        Shape::EveryMinutes { .. } => Vec::new(),
        Shape::Hourly { minute } => vec![vec![("Minute", u32::from(*minute))]],
        Shape::Daily { hour, minute } => vec![at(*hour, *minute)],
        Shape::Weekdays { hour, minute } => (1..=5).map(|d| on(d, *hour, *minute)).collect(),
        Shape::Days { days, hour, minute } => {
            let mut days = days.clone();
            days.sort_unstable();
            days.dedup();
            days.into_iter().map(|d| on(d, *hour, *minute)).collect()
        }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Records calls and keeps a set of "loaded" labels.
    #[derive(Default, Clone)]
    pub struct FakeLaunchctl {
        pub loaded: Arc<Mutex<HashSet<String>>>,
        pub calls: Arc<Mutex<Vec<String>>>,
    }

    impl Launchctl for FakeLaunchctl {
        fn bootstrap(&self, plist: &Path) -> Result<(), String> {
            let name = plist.file_stem().unwrap().to_string_lossy().into_owned();
            self.calls.lock().unwrap().push(format!("bootstrap {name}"));
            self.loaded.lock().unwrap().insert(name);
            Ok(())
        }
        fn bootout(&self, label: &str) -> Result<(), String> {
            self.calls.lock().unwrap().push(format!("bootout {label}"));
            self.loaded.lock().unwrap().remove(label);
            Ok(())
        }
        fn is_loaded(&self, label: &str) -> bool {
            self.loaded.lock().unwrap().contains(label)
        }
        fn kickstart(&self, label: &str) -> Result<(), String> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("kickstart {label}"));
            Ok(())
        }
    }

    pub fn schedule(id: &str, shape: Shape, enabled: bool) -> Schedule {
        Schedule {
            id: id.into(),
            project_id: "jira-pickup".into(),
            tool_id: "pickup".into(),
            name: None,
            shape,
            inputs: Default::default(),
            enabled,
            skip_if_running: true,
            confirmed: false,
            created_at: String::new(),
            updated_at: String::new(),
            last_skipped_at: None,
            pipeline: None,
        }
    }

    fn env() -> PlistEnv {
        PlistEnv {
            path: "/opt/homebrew/bin:/usr/bin:/bin".into(),
            shell: "/bin/zsh".into(),
            home: "/Users/me".into(),
        }
    }

    fn agents(dir: &Path, fake: &FakeLaunchctl) -> Agents {
        Agents {
            dir: dir.join("LaunchAgents"),
            logs_dir: dir.join("schedules"),
            exe: PathBuf::from("/Volumes/No Such Disk/DevSpace.app/Contents/MacOS/DevSpace"),
            db_path: dir.join("Application Support/DevSpace/devspace.db"),
            launchctl: Box::new(fake.clone()),
        }
    }

    #[test]
    fn writes_a_weekday_plist() {
        let dir = tempfile::tempdir().unwrap();
        let a = agents(dir.path(), &FakeLaunchctl::default());
        let plist = a.plist(
            &schedule(
                "s1",
                Shape::Weekdays {
                    hour: 8,
                    minute: 30,
                },
                true,
            ),
            &env(),
        );

        assert!(plist.contains("<string>com.oxara.devspace.schedule.s1</string>"));
        assert!(plist.contains("<string>/Volumes/No Such Disk/DevSpace.app/Contents/MacOS/DevSpace</string>\n    <string>__schedule</string>\n    <string>s1</string>\n    <string>--db</string>"));
        for day in 1..=5 {
            assert!(plist.contains(&format!("<key>Weekday</key>\n      <integer>{day}</integer>\n      <key>Hour</key>\n      <integer>8</integer>\n      <key>Minute</key>\n      <integer>30</integer>")));
        }
        assert!(
            !plist.contains("<integer>0</integer>\n      <key>Hour"),
            "no Sunday"
        );
        assert!(
            plist.contains("<key>PATH</key>\n    <string>/opt/homebrew/bin:/usr/bin:/bin</string>")
        );
        assert!(plist.contains("<key>RunAtLoad</key>\n  <false/>"));
        assert!(plist.contains(
            "<key>AssociatedBundleIdentifiers</key>\n  <array>\n    <string>com.oxara.devspace</string>"
        ));
        // Only these three variables.
        assert_eq!(plist.matches("    <key>").count(), 3 + 5 * 3);
        // It's a valid plist.
        let path = dir.path().join("x.plist");
        fs::write(&path, &plist).unwrap();
        let lint = Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            lint.status.success(),
            "{}",
            String::from_utf8_lossy(&lint.stdout)
        );
    }

    #[test]
    fn writes_other_shapes() {
        let dir = tempfile::tempdir().unwrap();
        let a = agents(dir.path(), &FakeLaunchctl::default());
        let every = a.plist(
            &schedule("s", Shape::EveryMinutes { minutes: 15 }, true),
            &env(),
        );
        assert!(every.contains("<key>StartInterval</key>\n  <integer>900</integer>"));
        assert!(!every.contains("StartCalendarInterval"));
        let hourly = a.plist(&schedule("s", Shape::Hourly { minute: 5 }, true), &env());
        assert!(
            hourly.contains(
                "<dict>\n      <key>Minute</key>\n      <integer>5</integer>\n    </dict>"
            )
        );
        let days = a.plist(
            &schedule(
                "s",
                Shape::Days {
                    days: vec![5, 1, 1],
                    hour: 18,
                    minute: 0,
                },
                true,
            ),
            &env(),
        );
        assert_eq!(days.matches("<key>Weekday</key>").count(), 2);
        let daily = a.plist(
            &schedule("s", Shape::Daily { hour: 7, minute: 0 }, true),
            &env(),
        );
        assert!(!daily.contains("Weekday"));
        assert!(escape("a&<\"'>").eq("a&amp;&lt;&quot;&apos;&gt;"));
    }

    #[test]
    fn installs_removes_and_repairs() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakeLaunchctl::default();
        let a = agents(dir.path(), &fake);
        let on = schedule("on", Shape::Daily { hour: 9, minute: 0 }, true);
        let off = schedule("off", Shape::Daily { hour: 9, minute: 0 }, false);

        assert_eq!(a.state(&on, &env()), AgentState::NeedsRepair);
        assert_eq!(a.state(&off, &env()), AgentState::Off);
        a.apply(&on, &env()).unwrap();
        assert_eq!(a.state(&on, &env()), AgentState::Loaded);
        assert!(a.plist_path("on").exists());

        // Applying again reloads it.
        a.apply(&on, &env()).unwrap();
        assert_eq!(
            fake.calls.lock().unwrap().as_slice(),
            [
                "bootstrap com.oxara.devspace.schedule.on",
                "bootout com.oxara.devspace.schedule.on",
                "bootstrap com.oxara.devspace.schedule.on"
            ]
        );

        // DevSpace moved: the plist names another binary, so repair rewrites it.
        let moved = Agents {
            exe: PathBuf::from("/elsewhere/DevSpace"),
            ..agents(dir.path(), &fake)
        };
        assert_eq!(moved.state(&on, &env()), AgentState::NeedsRepair);
        // A stray agent for a deleted schedule, and one that isn't ours.
        fs::write(a.plist_path("gone"), "x").unwrap();
        fake.loaded.lock().unwrap().insert(label("gone"));
        fs::write(a.dir.join("com.example.other.plist"), "x").unwrap();

        let report = moved.repair(&[on.clone(), off.clone()], &env());
        assert_eq!(report.installed, ["on"]);
        assert_eq!(report.removed, ["gone"]);
        assert!(report.errors.is_empty());
        assert!(
            fs::read_to_string(a.plist_path("on"))
                .unwrap()
                .contains("/elsewhere/DevSpace")
        );
        assert!(!a.plist_path("gone").exists());
        assert!(!fake.is_loaded(&label("gone")));
        assert!(a.dir.join("com.example.other.plist").exists());

        // Nothing left to repair.
        assert_eq!(
            moved.repair(&[on.clone(), off], &env()),
            RepairReport::default()
        );

        // Whichever DevSpace started last owns the schedules: the installed
        // app takes them from a dev build that still exists...
        let dev = dir.path().join("DevSpace-dev");
        fs::write(&dev, "").unwrap();
        let dev_build = Agents {
            exe: dev.clone(),
            ..agents(dir.path(), &fake)
        };
        dev_build.apply(&on, &env()).unwrap();
        let installed = Agents {
            exe: PathBuf::from("/Applications/DevSpace.app/Contents/MacOS/DevSpace"),
            ..agents(dir.path(), &fake)
        };
        assert_eq!(installed.state(&on, &env()), AgentState::NeedsRepair);
        assert_eq!(
            installed
                .repair(std::slice::from_ref(&on), &env())
                .installed,
            ["on"]
        );
        assert!(
            fs::read_to_string(a.plist_path("on"))
                .unwrap()
                .contains("/Applications/DevSpace.app/")
        );

        // ...and the dev build takes them back, though the installed app's
        // binary is still there.
        assert_eq!(dev_build.state(&on, &env()), AgentState::NeedsRepair);
        assert_eq!(
            dev_build
                .repair(std::slice::from_ref(&on), &env())
                .installed,
            ["on"]
        );
        assert!(
            fs::read_to_string(a.plist_path("on"))
                .unwrap()
                .contains(&*dev.to_string_lossy())
        );
        assert!(is_installed_app(&installed.exe));
        assert!(!is_installed_app(&dev));
        assert!(!is_installed_app(Path::new("/Applications/devspace")));

        a.remove("on").unwrap();
        assert!(!a.plist_path("on").exists() && !fake.is_loaded(&label("on")));
        a.remove("on").unwrap();
    }
}
