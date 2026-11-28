use super::*;

fn temp_vision_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "zeor-vision-{tag}-{}",
        Utc::now().timestamp_nanos_opt().unwrap_or(1)
    ));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn synthetic_rgba_png(path: &Path, w: u32, h: u32, fill: [u8; 4]) {
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    for px in buf.chunks_exact_mut(4) {
        px.copy_from_slice(&fill);
    }
    let encoded = encode_rgba_png(w, h, &buf).expect("png encode succeeds");
    fs::write(path, encoded).expect("png write succeeds");
}

#[test]
fn adaptive_params_adjust_for_gpu_and_cpu() {
    let cfg = VisionConfig::default();
    let gpu_hw = VisionHardwareProfile {
        os: "windows".to_string(),
        cpu_cores: 16,
        total_ram_mb: 32_768,
        available_ram_mb: 24_000,
        has_cuda: true,
        gpu_name: "RTX 4070".to_string(),
        gpu_vram_mb: 8192,
        python_path: None,
        torch_installed: true,
        transformers_installed: true,
        model_cached: true,
        recommended_tier: "gpu_high".to_string(),
    };
    let cpu_hw = VisionHardwareProfile {
        has_cuda: false,
        gpu_name: "AMD Radeon 780M Graphics".to_string(),
        gpu_vram_mb: 0,
        total_ram_mb: 16_384,
        recommended_tier: "cpu_standard".to_string(),
        ..gpu_hw.clone()
    };

    let gpu_p = resolve_effective_params(&cfg, &gpu_hw);
    assert_eq!(gpu_p.device, "cuda");
    assert_eq!(gpu_p.dtype, "bfloat16");
    assert_eq!(gpu_p.max_image_dim, 1536);

    let cpu_p = resolve_effective_params(&cfg, &cpu_hw);
    assert_eq!(cpu_p.device, "cpu");
    assert_eq!(cpu_p.dtype, "float32");
    assert_eq!(cpu_p.max_image_dim, 1024);
    assert_eq!(cpu_p.cpu_threads, 14);
}

#[test]
fn screenshot_rag_separates_old_new_combined_and_user_entries() {
    let cfg_dir = temp_vision_dir("rag-roles");
    let mgr = VisionManager::new(&cfg_dir);

    let p_old = cfg_dir.join("old.png");
    let p_new = cfg_dir.join("new.png");
    synthetic_rgba_png(&p_old, 32, 32, [20, 20, 20, 255]);
    synthetic_rgba_png(&p_new, 32, 32, [220, 220, 220, 255]);

    let old_bytes = fs::read(&p_old).unwrap();
    let new_bytes = fs::read(&p_new).unwrap();

    let e1 = mgr
        .register_captured_image(
            "website",
            "http://localhost:5173",
            "new",
            &p_old,
            32,
            32,
            &compute_dhash(&vec![20u8; 32 * 32 * 4], 32, 32),
            "Before fixing navbar",
        )
        .unwrap();
    assert_eq!(e1.timeline_role, "new");

    // Capturing the same target again rotates e1 -> "old" and registers e2 -> "new"
    let e2 = mgr
        .register_captured_image(
            "website",
            "http://localhost:5173",
            "new",
            &p_new,
            32,
            32,
            &compute_dhash(&vec![220u8; 32 * 32 * 4], 32, 32),
            "After fixing navbar",
        )
        .unwrap();
    assert_eq!(e2.timeline_role, "new");
    assert_eq!(e2.paired_with_id.as_deref(), Some(e1.id.as_str()));
    assert!((e2.diff_percent.unwrap_or(0.0) - 100.0).abs() < 1.0);

    let cmp = mgr
        .compare_screenshots(Some(&e1.id), Some(&e2.id), "Navbar contrast verified", None)
        .unwrap();
    assert_eq!(cmp.combined_entry.timeline_role, "combined");
    assert!((cmp.pixel_diff_percent - 100.0).abs() < 1.0);

    let user_ss = mgr
        .ingest_user_screenshot("bug_report.png", &old_bytes, "Button clipped here", None)
        .unwrap();
    assert_eq!(user_ss.timeline_role, "user_ss");
    let _ = new_bytes;

    let snap = mgr.snapshot();
    assert_eq!(snap.counts.old_count, 1);
    assert_eq!(snap.counts.new_count, 1);
    assert_eq!(snap.counts.combined_count, 1);
    assert_eq!(snap.counts.user_count, 1);

    let old_hits = mgr.search_rag("navbar", Some("old"), 5);
    assert_eq!(old_hits.len(), 1);
    assert_eq!(old_hits[0].id, e1.id);

    let combined_hits = mgr.search_rag("Navbar contrast", Some("combined"), 5);
    assert_eq!(combined_hits.len(), 1);
    assert_eq!(combined_hits[0].timeline_role, "combined");

    let _ = fs::remove_dir_all(&cfg_dir);
}

#[cfg(windows)]
#[test]
fn captures_live_primary_screen_and_decodes_png() {
    let dir = temp_vision_dir("live-gdi");
    let out = dir.join("screen.png");
    match capture_screen_to_png("primary", None, None, &out) {
        Ok((w, h, _rgba)) => {
            assert!(w >= 320 && h >= 200);
            assert!(out.is_file());
            let (dw, dh, dhash) = inspect_png_file(&out).expect("PNG decode succeeds");
            assert_eq!((dw, dh), (w, h));
            assert_eq!(dhash.len(), 16);
        }
        Err(err) if err.code == "GDI_BLT_FAILED" => {
            // Non-interactive/locked Windows session has no active desktop DC; verify PNG + headless browser capture
            let web_png = dir.join("web.png");
            if find_headless_browser().is_some() {
                capture_browser_screenshot("data:text/html,<h1>ZeorVision</h1>", &web_png, 800, 500, 1500)
                    .expect("headless browser website screenshot succeeds");
                let (bw, bh, bdhash) = inspect_png_file(&web_png).expect("browser PNG decodes cleanly");
                assert_eq!((bw, bh), (800, 500));
                assert_eq!(bdhash.len(), 16);
            }
        }
        Err(err) => panic!("Unexpected capture error: {err:?}"),
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clean_room_vision_never_leaks_external_names() {
    let dir = temp_vision_dir("clean-room");
    let mgr = VisionManager::new(&dir);
    let prompt_ctx = mgr.format_prompt_context("check dashboard button");
    assert!(!prompt_ctx.to_ascii_lowercase().contains("xiaomi"));
    assert!(prompt_ctx.contains("zeor-local-vision"));

    let defs_json = serde_json::to_string(&crate::agent_runtime::tools::agent_tool_definitions()).unwrap();
    assert!(!defs_json.to_ascii_lowercase().contains("xiaomi"));
    assert!(defs_json.contains("browser_control"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_confined_harness_browser_and_captures() {
    let cfg = temp_vision_dir("ws-cfg");
    let ws = temp_vision_dir("ws-root");
    let mgr = VisionManager::new(&cfg);
    mgr.bind_workspace(&ws);

    if find_headless_browser().is_some() {
        let nav = mgr
            .browser_control(
                Some(&ws),
                "navigate",
                Some("data:text/html,<title>ZeorHarness</title><h1>HarnessOK</h1><button id='b' onclick=\"document.querySelector('h1').textContent='Clicked'\">Go</button>"),
                None,
                None,
                None,
                1024,
                720,
            )
            .expect("browser navigate works");
        assert!(nav.to_string().contains("ZeorHarness"));

        let _ = mgr
            .browser_control(Some(&ws), "click", None, Some("#b"), None, None, 1024, 720)
            .expect("browser click works");
        let h1 = mgr
            .browser_control(Some(&ws), "eval", None, None, None, Some("document.querySelector('h1').textContent"), 1024, 720)
            .expect("browser eval works");
        assert_eq!(h1.get("value").and_then(|v| v.as_str()), Some("Clicked"));

        let ss_res = mgr
            .browser_control(Some(&ws), "screenshot", None, None, Some("Verify click"), None, 1024, 720)
            .expect("browser screenshot works");
        let ss_path = ss_res["screenshot"]["imagePath"].as_str().unwrap_or("");
        assert!(ss_path.contains(".zeor/harness/screenshots"));
        assert!(ws.join(".zeor/harness/browser-profile").exists());
        mgr.close_browser();
    }

    let _ = fs::remove_dir_all(&cfg);
    let _ = fs::remove_dir_all(&ws);
}
