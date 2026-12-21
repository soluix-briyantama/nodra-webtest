//! Golden round-trips for the YAML codec (ADR-0010). Golden files are frozen: a diff here is a format change.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use noj_core::Workspace;
use noj_store::yaml::{from_yaml, to_yaml};
use noj_store::StoreError;

fn roundtrip(name: &str) -> (String, Workspace) {
    let text = std::fs::read_to_string(format!("tests/golden/{name}")).unwrap();
    let ws: Workspace = from_yaml(name, &text).unwrap();
    (text, ws)
}

#[test]
fn yaml_golden_files_round_trip_byte_identical() {
    for name in [
        "workspace-minimal.yml",
        "workspace-full.yml",
        "workspace-unknown-keys.yml",
    ] {
        let (text, ws) = roundtrip(name);
        assert_eq!(to_yaml(&ws).unwrap(), text, "{name}");
    }
}

#[test]
fn yaml_minimal_has_id_and_name() {
    let (_, ws) = roundtrip("workspace-minimal.yml");
    assert_eq!(ws.id.as_str(), "01JF3Q8Y2K7M5N9R4T6V8W0XZB");
    assert_eq!(ws.name, "Demo");
}

#[test]
fn yaml_unknown_keys_keep_types_and_follow_known_keys() {
    let (_, ws) = roundtrip("workspace-unknown-keys.yml");
    let keys: Vec<_> = ws.extra.keys().map(String::as_str).collect();
    assert_eq!(keys, ["zzz", "aaa"]);
    let nested = &ws.settings.as_ref().unwrap().extra["futureSetting"];
    assert!(nested["nested"]["on"].is_boolean());
    assert!(nested["nested"]["ratio"].is_f64());
    assert_eq!(nested["code"], "007");
    assert!(ws.extra["zzz"].is_u64());
}

#[test]
fn yaml_user_map_keys_are_sorted_on_save() {
    let text = "schemaVersion: 1\nid: 01JF3Q8Y2K7M5N9R4T6V8W0XZB\nname: D\nvariables:\n  b: '1'\n  a: '2'\n";
    let ws: Workspace = from_yaml("m", text).unwrap();
    let out = to_yaml(&ws).unwrap();
    assert!(
        out.find("  a:").unwrap() < out.find("  b:").unwrap(),
        "{out}"
    );
}

#[test]
fn yaml_flow_style_is_read_and_normalized_to_block() {
    let text = "{schemaVersion: 1, id: 01JF3Q8Y2K7M5N9R4T6V8W0XZB, name: D, settings: {locatorOrder: [a, b]}}\n";
    let ws: Workspace = from_yaml("m", text).unwrap();
    assert_eq!(
        to_yaml(&ws).unwrap(),
        "schemaVersion: 1\nid: 01JF3Q8Y2K7M5N9R4T6V8W0XZB\nname: D\nsettings:\n  locatorOrder:\n  - a\n  - b\n"
    );
}

#[test]
fn yaml_broken_file_names_line_and_column() {
    let err = from_yaml::<Workspace>(
        "noj-test.workspace.yml",
        "schemaVersion: 1\nname: [unclosed\n",
    )
    .unwrap_err();
    assert!(
        matches!(
            err,
            StoreError::Parse {
                line: Some(_),
                column: Some(_),
                ..
            }
        ),
        "{err:?}"
    );
}

#[test]
fn yaml_output_is_lf_one_trailing_newline_no_bom() {
    for name in [
        "workspace-minimal.yml",
        "workspace-full.yml",
        "workspace-unknown-keys.yml",
    ] {
        let out = to_yaml(&roundtrip(name).1).unwrap();
        assert!(
            !out.contains('\r') && !out.starts_with('\u{feff}'),
            "{name}"
        );
        assert!(out.ends_with('\n') && !out.ends_with("\n\n"), "{name}");
        assert!(!out.contains('\t'));
    }
}
