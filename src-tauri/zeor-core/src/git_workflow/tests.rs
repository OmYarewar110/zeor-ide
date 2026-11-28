use super::{parse_porcelain_status, parse_worktree_list};

#[test]
fn parses_porcelain_branch_counts_and_worktree_entries() {
    let porcelain = "## feat/t3-engine...origin/feat/t3-engine [ahead 2, behind 1]\n M src/App.tsx\n?? new_mod.rs\n";
    let (branch, ahead, behind, files) = parse_porcelain_status(porcelain);
    assert_eq!(branch, "feat/t3-engine");
    assert_eq!(ahead, 2);
    assert_eq!(behind, 1);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].status, "M");
    assert_eq!(files[1].path, "new_mod.rs");

    let wt_raw = "worktree /repo\nHEAD abcdef123456\nbranch refs/heads/main\n\nworktree /repo-worktrees/feat\nHEAD 9876543210\nbranch refs/heads/feat\n";
    let wts = parse_worktree_list(wt_raw);
    assert_eq!(wts.len(), 2);
    assert!(wts[0].is_main);
    assert!(!wts[1].is_main);
    assert_eq!(wts[1].branch, "feat");
}
