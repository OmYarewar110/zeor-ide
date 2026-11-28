use super::{
    build_web_client, decode_bing_tracker_url, fetch_webpage_markdown, fuse_rrf,
    fuse_rrf_with_freshness, html_to_clean_markdown, normalize_current_search_query,
    parse_bing_html, parse_ddg_lite_html, unwrap_ddg_redirect, SearchTimeRange, WebSearchResult,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[test]
fn parses_ddg_bing_and_fuses_results_via_rrf() {
    let ddg_html = r#"
        <table>
          <tr><td><a class="result-link" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Frust-lang.org%2Fdocs">Rust Docs</a></td></tr>
          <tr><td class="result-snippet">Official Rust documentation and guides.</td></tr>
          <tr><td><a class="result-link" href="https://tokio.rs">Tokio Runtime</a></td></tr>
          <tr><td class="result-snippet">Async runtime for Rust.</td></tr>
        </table>
    "#;
    let ddg = parse_ddg_lite_html(ddg_html, 5);
    assert_eq!(ddg.len(), 2);
    assert_eq!(ddg[0].url, "https://rust-lang.org/docs");
    assert_eq!(ddg[0].title, "Rust Docs");
    assert!(ddg[0].snippet.contains("Official Rust"));

    let bing_html = r#"
        <ol id="b_results">
          <li class="b_algo">
            <h2><a href="https://www.bing.com/ck/a?u=a1aHR0cHM6Ly90b2tpby5ycw">Tokio Home</a></h2>
            <div class="b_caption"><p>Reliable asynchronous Rust runtime &amp; ecosystem.</p></div>
          </li>
        </ol>
    "#;
    let bing = parse_bing_html(bing_html, 5);
    assert_eq!(bing.len(), 1);
    assert_eq!(bing[0].url, "https://tokio.rs");
    assert!(bing[0].snippet.contains("Reliable asynchronous Rust"));

    let fused = fuse_rrf(vec![ddg, bing], 5);
    assert_eq!(fused.len(), 2);
    // https://tokio.rs appeared in BOTH engines, so RRF boosts it to #1
    assert_eq!(fused[0].url, "https://tokio.rs");
    assert!(fused[0].engine.contains("duckduckgo"));
    assert!(fused[0].engine.contains("bing"));
}

#[test]
fn decodes_redirect_urls_and_converts_html_to_markdown() {
    assert_eq!(
        unwrap_ddg_redirect("//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa%3Fb%3D1"),
        "https://example.com/a?b=1"
    );
    assert_eq!(
        decode_bing_tracker_url("https://www.bing.com/ck/a?u=a1aHR0cHM6Ly90b2tpby5ycw"),
        "https://tokio.rs"
    );

    let html = r#"
        <html>
          <head><title>Test Page</title><style>.hidden{display:none}</style><script>alert(1)</script></head>
          <body>
            <nav>Home | Docs</nav>
            <h1>Zeor Web Research</h1>
            <p>Fast &amp; real-time extraction.</p>
            <ul><li>Search</li><li>Extract</li></ul>
          </body>
        </html>
    "#;
    let md = html_to_clean_markdown(html, 1000);
    assert!(md.contains("Zeor Web Research"));
    assert!(md.contains("Fast & real-time extraction."));
    assert!(!md.contains("alert(1)"));
    assert!(!md.contains("Home | Docs"));
}

#[tokio::test]
async fn fetches_live_http_page_and_extracts_clean_markdown() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut s, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let body = "<html><head><title>Wigolo Test</title></head><body><h2>Live Update</h2><p>Content ready.</p><a href=\"/docs\">Docs</a></body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
        }
    });

    let client = build_web_client().unwrap();
    let page = fetch_webpage_markdown(&client, &format!("http://{addr}/news"), 4000)
        .await
        .unwrap();
    assert_eq!(page.title, "Wigolo Test");
    assert!(page.markdown.contains("Live Update"));
    assert!(page.markdown.contains("Content ready."));
    assert!(page.links.iter().any(|l| l.ends_with("/docs")));

    let _unused: Vec<WebSearchResult> = Vec::new();
}

#[tokio::test]
async fn scrapling_runner_compiles_and_extracts_local_page_if_installed() {
    let Some(py) = super::find_scrapling_python() else {
        return;
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut s, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let body = "<html><head><title>Scrapling Verify</title></head><body><main><h1>Scrapling Powered</h1><p>Bypassed cleanly &amp; converted.</p><a href=\"https://github.com/d4vinci/Scrapling\">Repo</a></main></body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
        }
    });

    let page = super::fetch_via_scrapling(&py, &format!("http://{addr}/article"), 4000)
        .await
        .unwrap();
    assert_eq!(page.title, "Scrapling Verify");
    assert!(page.markdown.contains("Scrapling Powered"));
    assert!(page.markdown.contains("Bypassed cleanly"));
    assert!(page.links.iter().any(|l| l.contains("Scrapling")));
}

#[test]
fn normalizes_stale_years_to_current_year_unless_user_explicitly_demands_them() {
    // Model hallucinated "2024 2025" for a current request -> rewritten cleanly to 2026 + Month filter
    let (q1, r1) = normalize_current_search_query(
        "recent cyber attacks 2024 2025",
        Some("show me recent hacking incidents"),
        None,
        2026,
    );
    assert_eq!(q1, "recent cyber attacks 2026");
    assert_eq!(r1, SearchTimeRange::Month);

    // User explicitly asked for 2024 -> preserved cleanly without forcing Month filter
    let (q2, r2) = normalize_current_search_query(
        "major cyber attacks 2024",
        Some("list cyber attacks in 2024"),
        None,
        2026,
    );
    assert_eq!(q2, "major cyber attacks 2024");
    assert_eq!(r2, SearchTimeRange::All);

    // Freshness RRF boosts current-year articles over stale-year articles
    let stale = WebSearchResult {
        title: "Top Incidents 2024".to_string(),
        url: "https://example.com/2024-report".to_string(),
        snippet: "Summary from 2024.".to_string(),
        engine: "bing".to_string(),
        score: 0.0,
    };
    let fresh = WebSearchResult {
        title: "Latest Incidents 2026".to_string(),
        url: "https://example.com/2026-report".to_string(),
        snippet: "Breaking incidents in 2026.".to_string(),
        engine: "bing".to_string(),
        score: 0.0,
    };
    let ranked = fuse_rrf_with_freshness(vec![vec![stale, fresh]], 5, Some(2026));
    assert_eq!(ranked[0].title, "Latest Incidents 2026");
}
