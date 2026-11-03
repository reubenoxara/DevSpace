use std::path::{Path, PathBuf};

/// The user's home folder, from `HOME`.
pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// `path` for display, with the home folder shown as `~`.
pub fn tilde(path: &Path) -> String {
    let home = home_dir();
    match path.strip_prefix(&home) {
        Ok(rest) if home != Path::new("/") => {
            if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~/{}", rest.display())
            }
        }
        _ => path.display().to_string(),
    }
}

/// Where DevSpace keeps its own data: `~/Library/Application Support/DevSpace`.
pub struct AppPaths {
    pub data_dir: PathBuf,
}

impl AppPaths {
    pub fn new(app_support: PathBuf) -> Self {
        Self {
            data_dir: app_support.join("DevSpace"),
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("devspace.db")
    }

    pub fn runs_dir(&self) -> PathBuf {
        self.data_dir.join("runs")
    }

    /// Creates the data folders, readable only by the user since run logs hold client data.
    pub fn ensure(&self) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;

        for dir in [&self.data_dir, &self.runs_dir()] {
            std::fs::create_dir_all(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
}
