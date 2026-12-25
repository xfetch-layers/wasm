use super::*;

// Derives raw URLs for canonical GitHub repositories.
#[test]
fn raw_base_handles_github_remotes() {
    assert_eq!(
        raw_base("https://github.com/xfetch-cli/plugins.git", "main").as_deref(),
        Some("https://raw.githubusercontent.com/xfetch-cli/plugins/main")
    );
    assert_eq!(
        raw_base("https://github.com/xfetch-cli/effects/", "dev").as_deref(),
        Some("https://raw.githubusercontent.com/xfetch-cli/effects/dev")
    );
    assert!(raw_base("https://gitlab.com/xfetch-cli/plugins.git", "main").is_none());
    assert!(raw_base("https://github.com/xfetch-cli/plugins.git", "..").is_none());
}

// Rejects catalog paths that could escape the repository.
#[test]
fn safe_paths_reject_traversal() {
    assert_eq!(
        safe_repo_path("/plugins/gauges/").unwrap(),
        "plugins/gauges".to_string()
    );
    assert!(safe_repo_path("../plugins/gauges").is_err());
    assert!(safe_repo_path("plugins/../../etc").is_err());
    assert!(safe_repo_path("").is_err());
    assert_eq!(safe_repo_path(".").unwrap(), "".to_string());
}

// Root-level catalog entries resolve artifact files at the repository root.
#[test]
fn root_path_builds_root_artifact_urls() {
    assert_eq!(
        repo_file_url(
            "https://raw.githubusercontent.com/o/r/main",
            "",
            "xfetch-artifacts.json"
        ),
        "https://raw.githubusercontent.com/o/r/main/xfetch-artifacts.json"
    );
    assert_eq!(
        repo_file_url(
            "https://raw.githubusercontent.com/o/r/main",
            "layers/x",
            "xfetch-layer.json"
        ),
        "https://raw.githubusercontent.com/o/r/main/layers/x/xfetch-layer.json"
    );
}

// Manifest kinds are checked against the command family.
#[test]
fn manifest_kinds_match_the_family() {
    let plugin = Manifest {
        kind: Some("info_provider".to_string()),
        ..Manifest::default()
    };
    assert!(manifest_matches(PrebuiltKind::Plugin, &plugin));
    assert!(!manifest_matches(PrebuiltKind::Effect, &plugin));

    let logo = Manifest {
        kind: Some("logo_animation".to_string()),
        ..Manifest::default()
    };
    assert!(manifest_matches(PrebuiltKind::Plugin, &logo));

    let effect = Manifest {
        kind: Some("effect".to_string()),
        ..Manifest::default()
    };
    assert!(manifest_matches(PrebuiltKind::Effect, &effect));

    let extension = Manifest {
        kind: Some("config_provider".to_string()),
        ..Manifest::default()
    };
    assert!(manifest_matches(PrebuiltKind::Extension, &extension));

    let layer = Manifest {
        kind: Some("layer".to_string()),
        ..Manifest::default()
    };
    assert!(manifest_matches(PrebuiltKind::Layer, &layer));
    assert!(!manifest_matches(PrebuiltKind::Command, &layer));

    let command = Manifest {
        kind: Some("command".to_string()),
        ..Manifest::default()
    };
    assert!(manifest_matches(PrebuiltKind::Command, &command));

    let no_kind = Manifest::default();
    assert!(manifest_matches(PrebuiltKind::Command, &no_kind));
}

// Labels and kind parsing round trip.
#[test]
fn kind_labels_round_trip() {
    for (label, kind) in [
        ("plugin", PrebuiltKind::Plugin),
        ("effect", PrebuiltKind::Effect),
        ("extension", PrebuiltKind::Extension),
        ("command", PrebuiltKind::Command),
        ("layer", PrebuiltKind::Layer),
    ] {
        assert_eq!(PrebuiltKind::parse(label), Some(kind));
        assert_eq!(kind.label(), label);
    }
    assert_eq!(PrebuiltKind::parse("other"), None);
}

// Unsupported repositories and empty paths resolve to no artifact offline.
#[test]
fn resolve_returns_none_without_network_for_unsupported_inputs() {
    assert!(
        resolve(
            PrebuiltKind::Layer,
            "https://gitlab.com/owner/repo",
            "main",
            "."
        )
        .expect("unsupported repo")
        .is_none()
    );
    assert!(
        resolve(
            PrebuiltKind::Layer,
            "https://github.com/owner/repo",
            "main",
            "  "
        )
        .expect("empty path")
        .is_none()
    );
    assert!(
        resolve(
            PrebuiltKind::Layer,
            "https://github.com/owner/repo",
            "../main",
            "."
        )
        .expect("unsafe reference")
        .is_none()
    );
}

// Traversal paths are rejected before any fetch.
#[test]
fn resolve_rejects_traversal_paths() {
    let err = resolve(
        PrebuiltKind::Plugin,
        "https://github.com/owner/repo",
        "main",
        "../plugins/x",
    )
    .expect_err("traversal");
    assert!(err.contains("Invalid catalog path"), "{}", err);
}
