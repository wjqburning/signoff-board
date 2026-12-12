//! Desktop-only registration. MCP callers cannot configure other MCP clients.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use signoff_board::agents::Client;
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

enum Target {
    Cli(&'static str),
    Json(PathBuf),
    Manual,
}

#[derive(Serialize)]
pub(super) struct Setup {
    config: String,
    target: Option<String>,
}

const EXISTS: &str = "Signoff Board is already registered. Check the existing configuration.";

#[tauri::command(async)]
pub(super) fn ui_agent_setup(client: Client, install: bool) -> Result<Setup, String> {
    let home = dirs::home_dir().ok_or("Home directory unavailable.")?;
    let helper = env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(format!("signoff-mcp{}", env::consts::EXE_SUFFIX));
    if !helper.is_file() || env::var_os("APPIMAGE").is_some() {
        return Err(
            "Install the desktop app with a permanent signoff-mcp executable first.".into(),
        );
    }
    let command = helper.to_str().ok_or("Invalid MCP helper path.")?;
    let mut server = json!({"command": command});
    let database = env::var_os("SIGNOFF_BOARD_DB")
        .map(|p| p.into_string().map_err(|_| "Invalid database path."))
        .transpose()?;
    if let Some(db) = &database {
        server["env"] = json!({"SIGNOFF_BOARD_DB": db});
    }
    let config = serde_json::to_string_pretty(&json!({"mcpServers":{"signoff-board":server}}))
        .map_err(|e| e.to_string())?;
    let target = match client {
        Client::Codex => Target::Cli("codex"),
        Client::ClaudeCode => Target::Cli("claude"),
        Client::Cursor => Target::Json(home.join(".cursor/mcp.json")),
        Client::GeminiCli => Target::Json(home.join(".gemini/settings.json")),
        Client::Antigravity => Target::Json(home.join(".gemini/config/mcp_config.json")),
        Client::Other => Target::Manual,
    };
    let target = match target {
        Target::Cli(name) => {
            if install {
                register_cli(name, &home, command, database.as_deref())?;
            }
            Some(format!("{name} mcp add (user)"))
        }
        Target::Json(file) => {
            if install {
                register_json(&file, server)?;
            }
            Some(file.display().to_string())
        }
        Target::Manual => None,
    };
    Ok(Setup { config, target })
}

fn register_cli(name: &str, home: &Path, command: &str, db: Option<&str>) -> Result<(), String> {
    if name == "codex" {
        let codex_home = env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".codex"));
        if codex_home
            .join("local-plugins/signoff-board/.mcp.json")
            .is_file()
        {
            return Err(EXISTS.into());
        }
    }
    let binary = format!("{name}{}", env::consts::EXE_SUFFIX);
    let path = env::var_os("PATH").unwrap_or_default();
    let program = env::split_paths(&path)
        .chain([
            home.join(".local/bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ])
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&binary))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("Install {name} CLI or add it to PATH."))?;
    let mut add = Command::new(&program);
    add.current_dir(home)
        .stdin(Stdio::null())
        .args(["mcp", "add"]);
    if name == "codex" {
        // codex mcp add can replace a server, so fail closed if the list cannot be verified.
        let existing = Command::new(program)
            .current_dir(home)
            .args(["mcp", "list", "--json"])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        #[derive(Deserialize)]
        struct Registration {
            name: String,
        }
        if !existing.status.success() {
            return Err("Could not check existing MCP servers.".into());
        }
        let list: Vec<Registration> =
            serde_json::from_slice(&existing.stdout).map_err(|e| e.to_string())?;
        if list
            .iter()
            .any(|item| item.name == "signoff-board" || item.name == "signoff_board")
        {
            return Err(EXISTS.into());
        }
    } else {
        add.args(["--transport", "stdio", "--scope", "user"]);
    }
    add.arg("signoff-board");
    if let Some(db) = db {
        add.arg("--env").arg(format!("SIGNOFF_BOARD_DB={db}"));
    }
    let result = add
        .args(["--", command])
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "{name} mcp add failed ({}). Check existing MCP settings.",
            result.status
        ));
    }
    Ok(())
}

fn register_json(path: &Path, server: Value) -> Result<(), String> {
    let dir = path.parent().ok_or("Invalid configuration directory.")?;
    let read = || match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => fs::read(path).map(Some).map_err(|e| e.to_string()),
        Ok(_) => Err("Expected a regular configuration file.".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    };
    let original = read()?;
    let mut config: serde_json::Map<String, Value> =
        serde_json::from_slice(original.as_deref().unwrap_or(b"{}")).map_err(|e| e.to_string())?;
    let servers = config
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("Expected an mcpServers object.")?;
    if let Some(existing) = servers.get("signoff-board") {
        return if existing == &server {
            Ok(())
        } else {
            Err(EXISTS.into())
        };
    }
    if servers.contains_key("signoff_board") {
        return Err(EXISTS.into());
    }
    servers.insert("signoff-board".into(), server);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut temp, &config).map_err(|e| e.to_string())?;
    temp.write_all(b"\n")
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    if original != read()? {
        return Err("Settings changed. Try again.".into());
    }
    if original.is_some() {
        temp.persist(path)
    } else {
        temp.persist_noclobber(path)
    }
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_preserves_settings_and_refuses_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client/mcp.json");
        let entry = json!({"command":"/Applications/Signoff Board/signoff-mcp"});
        register_json(&path, entry.clone()).unwrap();
        fs::write(
            &path,
            r#"{"theme":"dark","mcpServers":{"other":{"command":"test"}}}"#,
        )
        .unwrap();
        register_json(&path, entry.clone()).unwrap();
        let before = fs::read(&path).unwrap();
        let result: Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(result["theme"], "dark");
        assert_eq!(result["mcpServers"]["other"]["command"], "test");
        assert_eq!(result["mcpServers"]["signoff-board"], entry);
        register_json(&path, entry).unwrap();
        assert!(register_json(&path, json!({"command":"different"})).is_err());
        assert_eq!(before, fs::read(&path).unwrap());
        for invalid in ["{", "[]", r#"{"mcpServers":null}"#] {
            fs::write(&path, invalid).unwrap();
            assert!(register_json(&path, json!({})).is_err());
            assert_eq!(invalid, fs::read_to_string(&path).unwrap());
        }
    }
}
