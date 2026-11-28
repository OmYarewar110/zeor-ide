use super::UsageManager;
use tempfile::tempdir;

#[test]
fn records_aggregates_and_persists_turn_usage_metrics() {
    let dir = tempdir().unwrap();
    let mgr = UsageManager::new(dir.path());
    mgr.record_turn("sess_a", "OpenAI", "gpt-5", "super", 1200, 400, 800, 3, 2);
    mgr.record_turn("sess_a", "OpenAI", "gpt-5", "plan", 800, 200, 400, 1, 0);

    let reloaded = UsageManager::new(dir.path());
    let snap = reloaded.snapshot();
    assert_eq!(snap.total_turns, 2);
    assert_eq!(snap.total_input_tokens, 150);
    assert_eq!(snap.total_output_tokens, 300);
    assert_eq!(snap.total_tool_calls, 4);
    assert_eq!(snap.total_files_changed, 2);
    assert_eq!(snap.by_model.len(), 1);
    assert_eq!(snap.by_model[0].avg_duration_ms, 1000);
}
