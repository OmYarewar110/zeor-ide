use std::path::PathBuf;
use zeor_core::ai_providers::config::default_config_dir;
use zeor_core::vision::VisionManager;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg_dir = std::env::var("ZEOR_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_config_dir());
    let mgr = VisionManager::new(&cfg_dir);

    if let Ok(cwd) = std::env::current_dir() {
        mgr.bind_workspace(&cwd);
    }

    let cmd = args.first().map(String::as_str).unwrap_or("hw");
    match cmd {
        "hw" => {
            let snap = mgr.snapshot();
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "hardware": snap.hardware,
                    "effectiveParams": snap.effective_params,
                    "counts": snap.counts,
                }))
                .unwrap_or_default()
            );
        }
        "capture" => {
            let target = args.get(1).map(String::as_str).unwrap_or("harness_window");
            let note = args.get(2).map(String::as_str).unwrap_or("");
            match mgr.take_screen_capture(target, None, None, Some("new"), note) {
                Ok(entry) => println!("{}", serde_json::to_string_pretty(&entry).unwrap_or_default()),
                Err(err) => {
                    eprintln!("ERROR [{}]: {}", err.code, err.message);
                    std::process::exit(1);
                }
            }
        }
        "web-ss" => {
            let Some(url) = args.get(1) else {
                eprintln!("Usage: zeor_vision web-ss <url> [note]");
                std::process::exit(2);
            };
            let note = args.get(2).map(String::as_str).unwrap_or("");
            match mgr.capture_website(url, 1440, 900, 3000, Some("new"), note) {
                Ok(entry) => println!("{}", serde_json::to_string_pretty(&entry).unwrap_or_default()),
                Err(err) => {
                    eprintln!("ERROR [{}]: {}", err.code, err.message);
                    std::process::exit(1);
                }
            }
        }
        "analyze" => {
            let target = args.get(1).map(String::as_str).unwrap_or("latest");
            let mode = args.get(2).map(String::as_str).unwrap_or("markdown");
            let prompt = args.get(3).map(String::as_str);
            match mgr.analyze_image(target, prompt, mode, None) {
                Ok((entry, res)) => println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "entry": entry,
                        "analysis": res,
                    }))
                    .unwrap_or_default()
                ),
                Err(err) => {
                    eprintln!("ERROR [{}]: {}", err.code, err.message);
                    std::process::exit(1);
                }
            }
        }
        "compare" => {
            let old_id = args.get(1).map(String::as_str);
            let new_id = args.get(2).map(String::as_str);
            let note = args.get(3).map(String::as_str).unwrap_or("");
            match mgr.compare_screenshots(old_id, new_id, note, None) {
                Ok(cmp) => println!("{}", serde_json::to_string_pretty(&cmp).unwrap_or_default()),
                Err(err) => {
                    eprintln!("ERROR [{}]: {}", err.code, err.message);
                    std::process::exit(1);
                }
            }
        }
        "rag-search" => {
            let query = args.get(1).map(String::as_str).unwrap_or("");
            let role = args.get(2).map(String::as_str);
            println!("{}", mgr.recall_rag_formatted(query, role, 6));
        }
        "browser" => {
            let action = args.get(1).map(String::as_str).unwrap_or("dom");
            let arg = args.get(2).map(String::as_str);
            let cwd = std::env::current_dir().ok();
            match mgr.browser_control(
                cwd.as_deref(),
                action,
                if matches!(action, "open" | "navigate") { arg } else { None },
                if matches!(action, "click" | "type") { arg } else { None },
                args.get(3).map(String::as_str),
                if matches!(action, "eval" | "evaluate_js") { arg } else { None },
                1440,
                900,
            ) {
                Ok(val) => println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default()),
                Err(err) => {
                    eprintln!("ERROR [{}]: {}", err.code, err.message);
                    std::process::exit(1);
                }
            }
        }
        other => {
            eprintln!("Unknown zeor_vision subcommand '{other}'. Available: hw | capture | web-ss | browser | analyze | compare | rag-search");
            std::process::exit(2);
        }
    }
}
