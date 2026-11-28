use super::{CheckpointManager, RollbackOutcome};
use std::fs;
use tempfile::tempdir;

#[test]
fn captures_diff_and_rolls_back_workspace_snapshot_without_git() {
    let cfg_dir = tempdir().unwrap();
    let ws_dir = tempdir().unwrap();

    fs::write(ws_dir.path().join("app.ts"), "export const v = 1;\n").unwrap();
    fs::write(ws_dir.path().join("obsolete.ts"), "old\n").unwrap();

    let mgr = CheckpointManager::new(cfg_dir.path());
    let pre = mgr.capture_pre_turn(ws_dir.path(), "sess_1", "turn_1", "Update constant", 2);

    fs::write(ws_dir.path().join("app.ts"), "export const v = 2;\nexport const w = 3;\n").unwrap();
    fs::write(ws_dir.path().join("new_file.ts"), "hello\n").unwrap();
    fs::remove_file(ws_dir.path().join("obsolete.ts")).unwrap();

    let rec = mgr
        .capture_post_turn(ws_dir.path(), pre)
        .unwrap()
        .expect("checkpoint should be created when files change");

    assert_eq!(rec.files_changed.len(), 3);
    assert!(rec.total_additions >= 3);
    assert!(rec.total_deletions >= 2);

    let detail = mgr.diff_checkpoint(ws_dir.path(), &rec.id).unwrap();
    assert!(detail.unified_diff.contains("+export const v = 2;"));
    assert!(detail.unified_diff.contains("new_file.ts"));

    let outcome: RollbackOutcome = mgr.rollback_checkpoint(ws_dir.path(), &rec.id).unwrap();
    assert_eq!(outcome.trimmed_message_count, 2);
    assert_eq!(outcome.removed_files, 1);
    assert_eq!(outcome.restored_files, 2);
    assert_eq!(fs::read_to_string(ws_dir.path().join("app.ts")).unwrap(), "export const v = 1;\n");
    assert_eq!(fs::read_to_string(ws_dir.path().join("obsolete.ts")).unwrap(), "old\n");
    assert!(!ws_dir.path().join("new_file.ts").exists());
}
