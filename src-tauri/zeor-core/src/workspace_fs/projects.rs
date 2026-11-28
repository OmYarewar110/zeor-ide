use crate::error::{ZeorError, ZeorResult};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectTemplate {
    Empty,
    RustCargo,
    NodeTs,
    WebStatic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentProject {
    pub name: String,
    pub path: String,
    pub last_opened_at: String,
}

#[derive(Debug, Clone)]
pub struct RecentProjectStore {
    path: PathBuf,
}

impl RecentProjectStore {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            path: config_dir.join("recent_projects.json"),
        }
    }

    pub fn load(&self) -> ZeorResult<Vec<RecentProject>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(&self.path).map_err(|e| {
            ZeorError::new("RECENT_READ_ERROR", format!("Failed reading recent projects: {e}"), false)
        })?;
        let parsed: Vec<RecentProject> = serde_json::from_str(&raw).map_err(|e| {
            ZeorError::new("RECENT_PARSE_ERROR", format!("Invalid recent projects JSON: {e}"), false)
        })?;
        let mut deduped: Vec<RecentProject> = Vec::with_capacity(parsed.len());
        for mut item in parsed {
            item.path = strip_windows_verbatim_str(&item.path);
            if !deduped.iter().any(|existing| existing.path.eq_ignore_ascii_case(&item.path)) {
                deduped.push(item);
            }
        }
        Ok(deduped)
    }

    pub fn record(&self, project_path: &Path) -> ZeorResult<Vec<RecentProject>> {
        let mut items = self.load().unwrap_or_default();
        let canonical = fs::canonicalize(project_path)
            .map(strip_windows_verbatim_path)
            .unwrap_or_else(|_| strip_windows_verbatim_path(project_path.to_path_buf()));
        let path_str = strip_windows_verbatim_str(&canonical.to_string_lossy());
        let name = canonical
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Project")
            .to_string();
        items.retain(|p| !p.path.eq_ignore_ascii_case(&path_str));
        items.insert(
            0,
            RecentProject {
                name,
                path: path_str,
                last_opened_at: chrono::Utc::now().to_rfc3339(),
            },
        );
        items.truncate(16);

        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                ZeorError::new("RECENT_WRITE_ERROR", format!("Failed creating config dir: {e}"), false)
            })?;
        }
        let json = serde_json::to_string_pretty(&items).map_err(|e| {
            ZeorError::new("RECENT_WRITE_ERROR", format!("Failed serializing recent projects: {e}"), false)
        })?;
        fs::write(&self.path, json).map_err(|e| {
            ZeorError::new("RECENT_WRITE_ERROR", format!("Failed writing recent projects: {e}"), false)
        })?;
        Ok(items)
    }

    pub fn clear(&self) -> ZeorResult<Vec<RecentProject>> {
        if self.path.exists() {
            let _ = fs::remove_file(&self.path);
        }
        Ok(Vec::new())
    }
}

pub fn strip_windows_verbatim_str(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

pub fn strip_windows_verbatim_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    let cleaned = strip_windows_verbatim_str(&text);
    if cleaned.len() != text.len() {
        PathBuf::from(cleaned)
    } else {
        path
    }
}

pub fn scaffold_project(
    parent_dir: &Path,
    name: &str,
    template: ProjectTemplate,
) -> ZeorResult<PathBuf> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err(ZeorError::new(
            "INVALID_PROJECT_NAME",
            "Project name contains invalid characters or is empty",
            false,
        ));
    }
    if !parent_dir.exists() || !parent_dir.is_dir() {
        return Err(ZeorError::new(
            "INVALID_PARENT_DIR",
            format!("Parent folder does not exist: {}", parent_dir.display()),
            false,
        ));
    }
    let project_dir = parent_dir.join(trimmed);
    if project_dir.exists() {
        return Err(ZeorError::new(
            "PROJECT_EXISTS",
            format!("Folder already exists: {}", project_dir.display()),
            false,
        ));
    }
    fs::create_dir_all(&project_dir).map_err(|e| {
        ZeorError::new("PROJECT_CREATE_ERROR", format!("Failed creating project folder: {e}"), false)
    })?;

    match template {
        ProjectTemplate::Empty => {
            fs::write(
                project_dir.join("README.md"),
                format!("# {trimmed}\n\nCreated with Zeor IDE.\n"),
            )
            .map_err(io_err)?;
        }
        ProjectTemplate::RustCargo => {
            fs::create_dir_all(project_dir.join("src")).map_err(io_err)?;
            let crate_name = trimmed.to_lowercase().replace(' ', "_");
            fs::write(
                project_dir.join("Cargo.toml"),
                format!("[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n"),
            )
            .map_err(io_err)?;
            fs::write(
                project_dir.join("src/main.rs"),
                "fn main() {\n    println!(\"Hello from Zeor IDE\");\n}\n",
            )
            .map_err(io_err)?;
            fs::write(project_dir.join(".gitignore"), "/target\n").map_err(io_err)?;
        }
        ProjectTemplate::NodeTs => {
            fs::create_dir_all(project_dir.join("src")).map_err(io_err)?;
            let pkg_name = trimmed.to_lowercase().replace(' ', "-");
            fs::write(
                project_dir.join("package.json"),
                format!(
                    "{{\n  \"name\": \"{pkg_name}\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\",\n  \"scripts\": {{\n    \"start\": \"node src/index.js\"\n  }}\n}}\n"
                ),
            )
            .map_err(io_err)?;
            fs::write(
                project_dir.join("src/index.ts"),
                "export function greet(name: string): string {\n  return `Hello, ${name}`;\n}\n\nconsole.log(greet('Zeor IDE'));\n",
            )
            .map_err(io_err)?;
            fs::write(project_dir.join(".gitignore"), "node_modules/\ndist/\n").map_err(io_err)?;
        }
        ProjectTemplate::WebStatic => {
            fs::write(
                project_dir.join("index.html"),
                format!(
                    "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"UTF-8\" />\n  <title>{trimmed}</title>\n  <link rel=\"stylesheet\" href=\"styles.css\" />\n</head>\n<body>\n  <main><h1>{trimmed}</h1></main>\n  <script src=\"app.js\"></script>\n</body>\n</html>\n"
                ),
            )
            .map_err(io_err)?;
            fs::write(
                project_dir.join("styles.css"),
                "body {\n  font-family: system-ui, sans-serif;\n  margin: 0;\n  padding: 2rem;\n  background: #141415;\n  color: #ededed;\n}\n",
            )
            .map_err(io_err)?;
            fs::write(
                project_dir.join("app.js"),
                "console.log('Ready');\n",
            )
            .map_err(io_err)?;
        }
    }

    Ok(project_dir)
}

fn io_err(err: std::io::Error) -> ZeorError {
    ZeorError::new("FS_WRITE_ERROR", format!("Failed writing starter file: {err}"), false)
}
