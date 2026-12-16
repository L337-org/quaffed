// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas

//! The release workflow starts the APT aggregator once the packages are attached.
//!
//! Without the dispatch, a release waits for the aggregator's schedule.  The inputs are needed
//! together, and a misspelt secret reads as empty, which the shared action fails on only once a
//! release is published, so they are held here.

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    // CARGO_MANIFEST_DIR is crates/quaffed; the workspace root is two levels up.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/quaffed has a grandparent")
        .to_path_buf()
}

/// The lines of the step that uses `action`, from its `uses:` line to the next step.
fn step_using<'a>(workflow: &'a str, action: &str) -> Vec<&'a str> {
    let lines: Vec<&str> = workflow.lines().collect();
    let starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim_start().starts_with("uses: ") && line.contains(action))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(
        starts.len(),
        1,
        "expected one step using {action} in release.yaml, found {}",
        starts.len()
    );
    lines[starts[0]..]
        .iter()
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with("- ") && !line.trim().is_empty())
        .copied()
        .collect()
}

#[test]
fn the_attach_step_starts_the_apt_aggregator_with_the_app_secrets() {
    let path = workspace_root().join(".github/workflows/release.yaml");
    let workflow =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("reading {}: {err}", path.display()));
    let step = step_using(
        &workflow,
        "L337-org/github-workflows/actions/release-attach@",
    );
    let dispatch: Vec<&str> = step
        .iter()
        .map(|line| line.trim())
        .filter(|line| line.starts_with("dispatch-"))
        .collect();
    assert_eq!(
        dispatch,
        [
            "dispatch-repository: L337-org/apt",
            "dispatch-workflow: aggregate.yaml",
            "dispatch-app-id: ${{ secrets.PUBLISH_ARTEFACT_APP_ID }}",
            "dispatch-private-key: ${{ secrets.PUBLISH_ARTEFACT_PRIVATE_KEY }}",
        ],
        "release.yaml's attach step must pass all four dispatch inputs"
    );
}
