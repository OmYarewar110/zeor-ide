use super::{ArtifactKind, ArtifactManager, SaveArtifactInput};
use tempfile::tempdir;

#[test]
fn saves_lists_exports_and_deletes_markdown_and_image_artifacts() {
    let cfg = tempdir().unwrap();
    let ws = tempdir().unwrap();
    let mgr = ArtifactManager::new(cfg.path());

    let md = mgr
        .save(
            ws.path(),
            SaveArtifactInput {
                id: String::new(),
                title: "Research Brief".to_string(),
                filename: "research-brief.md".to_string(),
                kind: None,
                mime_type: None,
                content: "# Research\n\nLive findings.".to_string(),
                created_by: Some("agent".to_string()),
            },
        )
        .unwrap();
    assert_eq!(md.kind, ArtifactKind::Markdown);

    let img = mgr
        .save(
            ws.path(),
            SaveArtifactInput {
                id: String::new(),
                title: "Preview Icon".to_string(),
                filename: "preview.png".to_string(),
                kind: Some(ArtifactKind::Image),
                mime_type: Some("image/png".to_string()),
                content: "data:image/png;base64,SGVsbG8=".to_string(),
                created_by: Some("user".to_string()),
            },
        )
        .unwrap();
    assert_eq!(img.kind, ArtifactKind::Image);

    let list = mgr.list(ws.path());
    assert_eq!(list.len(), 2);

    let rel_md = mgr
        .export_to_workspace(ws.path(), &md.id, Some("docs/research-brief.md"))
        .unwrap();
    assert_eq!(rel_md, "docs/research-brief.md");
    assert_eq!(
        std::fs::read_to_string(ws.path().join("docs/research-brief.md")).unwrap(),
        "# Research\n\nLive findings."
    );

    let rel_img = mgr
        .export_to_workspace(ws.path(), &img.id, Some("assets/preview.png"))
        .unwrap();
    assert_eq!(rel_img, "assets/preview.png");
    assert_eq!(
        std::fs::read(ws.path().join("assets/preview.png")).unwrap(),
        b"Hello"
    );

    let remaining = mgr.delete(ws.path(), &md.id).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, img.id);
}
