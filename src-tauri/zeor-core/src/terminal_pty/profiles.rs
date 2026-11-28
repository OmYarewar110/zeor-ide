use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellProfile {
    pub id: String,
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
    pub kind: String,
}

pub fn detect_shell_profiles() -> Vec<ShellProfile> {
    let mut profiles = Vec::new();

    if cfg!(windows) {
        if command_exists("pwsh.exe") {
            profiles.push(ShellProfile {
                id: "pwsh".to_string(),
                label: "PowerShell 7".to_string(),
                program: "pwsh.exe".to_string(),
                args: vec!["-NoLogo".to_string()],
                kind: "powershell".to_string(),
            });
        }

        profiles.push(ShellProfile {
            id: "powershell".to_string(),
            label: "Windows PowerShell".to_string(),
            program: "powershell.exe".to_string(),
            args: vec!["-NoLogo".to_string()],
            kind: "powershell".to_string(),
        });

        profiles.push(ShellProfile {
            id: "cmd".to_string(),
            label: "Command Prompt".to_string(),
            program: "cmd.exe".to_string(),
            args: vec![],
            kind: "cmd".to_string(),
        });
    } else {
        profiles.push(ShellProfile {
            id: "sh".to_string(),
            label: "Shell".to_string(),
            program: "sh".to_string(),
            args: vec!["-i".to_string()],
            kind: "sh".to_string(),
        });
    }

    profiles
}

pub fn find_profile(profile_id: &str) -> Option<ShellProfile> {
    detect_shell_profiles()
        .into_iter()
        .find(|p| p.id == profile_id)
}

fn command_exists(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(name).is_file())
}
