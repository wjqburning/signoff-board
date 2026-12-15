use crate::{Error, Project, Result, project_by_id};
use rusqlite::Connection;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum RepositoryApp {
    Finder,
    Terminal,
    Editor,
    #[serde(rename = "openidea")]
    OpenIdea,
    Codex,
    Cursor,
    Antigravity,
}

impl Project {
    pub(crate) fn repository_shortcut_path(&self) -> Result<&Path> {
        if !cfg!(target_os = "macos") {
            return Err(Error::Conflict("Repository shortcuts require macOS."));
        }
        let path = self
            .repository
            .as_deref()
            .ok_or(Error::Conflict("Set a local repository first."))?;
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err(Error::Conflict(
                "Set an existing absolute repository directory.",
            ));
        }
        Ok(path)
    }
}

pub(super) fn open_repository(db: &Connection, project_id: i64, app: RepositoryApp) -> Result<()> {
    let project = project_by_id(db, project_id)?;
    open_workspace(&project, app)
}

pub(crate) fn open_workspace(project: &Project, app: RepositoryApp) -> Result<()> {
    open_directory(project.repository_shortcut_path()?, app)
}

pub(crate) fn open_directory(path: &Path, app: RepositoryApp) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err(Error::Conflict("Repository shortcuts require macOS."));
    }
    if !path.is_absolute() || !path.is_dir() {
        return Err(Error::Conflict(
            "Set an existing absolute repository directory.",
        ));
    }
    let name = match app {
        RepositoryApp::Finder => "Finder",
        RepositoryApp::Terminal => "Terminal",
        RepositoryApp::Editor => "Visual Studio Code",
        RepositoryApp::OpenIdea => {
            let installed = |name: &str| {
                let bundle = format!("Applications/{name}.app");
                Path::new("/").join(&bundle).is_dir()
                    || std::env::var_os("HOME")
                        .is_some_and(|home| Path::new(&home).join(&bundle).is_dir())
            };
            if !installed("OpenIDEA") && installed("OpenIDEA Local") {
                "OpenIDEA Local"
            } else {
                "OpenIDEA"
            }
        }
        RepositoryApp::Codex => "Codex",
        RepositoryApp::Cursor => "Cursor",
        RepositoryApp::Antigravity => "Antigravity",
    };
    if !std::process::Command::new("/usr/bin/open")
        .args(["-a", name])
        .arg(path.canonicalize()?)
        .status()?
        .success()
    {
        return Err(Error::Conflict(
            "Could not open this directory. Check the application is installed.",
        ));
    }
    Ok(())
}
