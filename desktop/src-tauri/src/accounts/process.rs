//! 官方 CLI 仅能看到独立 HOME 与一次性工作目录。禁止继承用户的 API Key、插件或指令。

use super::{native, rpc::Rpc, Provider};
use crate::response::{AppError, AppResult};
use serde_json::json;
use std::{env, fs, io::Write, path::Path, process::Stdio};
use tokio::process::{Child, Command};

pub(super) const OFF: &[&str] = &[
    "shell_tool",
    "shell_snapshot",
    "apps",
    "plugins",
    "remote_plugin",
    "hooks",
    "multi_agent_v2",
    "memories",
    "goals",
    "view_image",
    "image_generation",
    "browser_use",
    "computer_use",
    "in_app_browser",
    "code_mode",
    "code_mode_only",
    "code_mode_host",
    "workspace_dependencies",
    "deferred_executor",
    "request_permissions_tool",
    "skill_mcp_dependency_install",
    "skill_env_var_dependency_prompt",
    "skill_search",
    "standalone_web_search",
    "api_key_model_discovery",
];

fn codex_config() -> String {
    let mut text = r#"model_provider = "openai"
cli_auth_credentials_store = "file"
forced_login_method = "chatgpt"
sandbox_mode = "read-only"
approval_policy = "never"
allow_login_shell = false
web_search = "disabled"
notify = []
project_root_markers = []
project_doc_max_bytes = 0
check_for_update_on_startup = false
[mcp_servers]
[history]
persistence = "none"
[skills]
include_instructions = false
config = []
[skills.bundled]
enabled = false
[agents]
enabled = false
[features]
skip_host_skill_discovery = true
"#
    .to_string();
    for name in OFF {
        text.push_str(&format!("{name} = false\n"));
    }
    text
}

fn agy_config() -> String {
    json!({
        "agentMode":"", "toolPermission":"strict", "allowNonWorkspaceAccess":false,
        "enableTerminalSandbox":true, "disableSlashCommands":true, "notifications":false,
        "sharedServer":"off", "modelProvider":"",
        "permissions":{"allow":[],"ask":[], "deny":[
            "command(*)","unsandboxed(*)","read_file(*)","write_file(*)",
            "read_url(*)","execute_url(*)","mcp(*)"
        ]}
    })
    .to_string()
}

pub(super) fn storage_error() -> AppError {
    AppError::io("账号专用目录不可用，请检查本机存储和目录权限。")
}

pub(super) fn private_dir(path: &Path) -> AppResult<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path).map_err(|_| storage_error())?;
    let meta = fs::symlink_metadata(path).map_err(|_| storage_error())?;
    if !meta.is_dir() || meta.is_symlink() {
        return Err(storage_error());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(storage_error());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(storage_error());
        }
    }
    Ok(())
}

pub(super) fn replace(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or_else(storage_error)?).map_err(|_| storage_error())?;
    temp.write_all(bytes).map_err(|_| storage_error())?;
    temp.as_file().sync_all().map_err(|_| storage_error())?;
    temp.persist(path).map_err(|_| storage_error())?;
    Ok(())
}

pub(super) struct Running {
    _tree: native::ProcessTree,
    _child: Child,
    _scratch: tempfile::TempDir,
}

fn environment(cmd: &mut Command, provider: Provider, login: bool, home: &Path, cwd: &Path) {
    cmd.env_clear().current_dir(cwd);
    for key in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME", "XDG_DATA_HOME"] {
        cmd.env(key, home);
    }
    for key in ["TEMP", "TMP", "TMPDIR"] {
        cmd.env(key, cwd);
    }
    let inherit = |cmd: &mut Command, keys: &[&str]| {
        for key in keys {
            if let Some(value) = env::var_os(key) {
                cmd.env(key, value);
            }
        }
    };
    inherit(cmd, &["SystemRoot", "SystemDrive", "WINDIR", "LANG", "LC_ALL"]);
    if provider == Provider::Google {
        cmd.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
        inherit(cmd, &["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "USER", "LOGNAME"]);
        if login {
            inherit(
                cmd,
                &[
                    "ComSpec",
                    "PATHEXT",
                    "PATH",
                    "ProgramFiles",
                    "ProgramFiles(x86)",
                    "DISPLAY",
                    "WAYLAND_DISPLAY",
                    "XDG_CURRENT_DESKTOP",
                ],
            );
        }
    } else {
        cmd.env("CODEX_HOME", home).env("CODEX_SQLITE_HOME", home);
    }
}

pub(super) fn open(root: &Path, provider: Provider, login: bool) -> AppResult<Rpc> {
    let binary = native::executable(provider)?;
    private_dir(root)?;
    let scratch = tempfile::Builder::new().prefix("run-").tempdir_in(root).map_err(|_| storage_error())?;
    let cwd = scratch.path().join("empty");
    private_dir(&cwd)?;
    let mut command = Command::new(binary);
    let home = match provider {
        Provider::Chatgpt => {
            let home = root.join("codex");
            private_dir(&home)?;
            replace(&home.join("config.toml"), codex_config().as_bytes())?;
            command.arg("app-server");
            home
        }
        Provider::Google => {
            let home = scratch.path().join("profile");
            let dir = home.join(".gemini/antigravity-cli");
            private_dir(&dir)?;
            replace(&dir.join("settings.json"), agy_config().as_bytes())?;
            command.args(["acp", "--disable-telemetry"]);
            home
        }
    };
    environment(&mut command, provider, login, &home, &cwd);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| AppError::io(format!("无法启动 {}，请检查官方程序安装。", provider.title())))?;
    let tree = native::ProcessTree::attach(&child)?;
    let output = child.stdout.take().ok_or_else(storage_error)?;
    let input = child.stdin.take().ok_or_else(storage_error)?;
    let guard = Running { _tree: tree, _child: child, _scratch: scratch };
    Ok(Rpc::new(cwd, output, input, Some(guard), native::open_login))
}
