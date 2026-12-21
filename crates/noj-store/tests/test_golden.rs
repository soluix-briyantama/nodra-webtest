//! Golden round-trips for test files (ADR-0010). Golden files are frozen: a diff here is a format change.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use noj_core::Test;
use noj_store::yaml::{from_yaml, to_yaml};

const GOLDEN: [&str; 3] = ["test-minimal.yml", "test-full.yml", "test-unknown-keys.yml"];

fn load(name: &str) -> (String, Test) {
    let text = std::fs::read_to_string(format!("tests/golden/{name}")).unwrap();
    let t: Test = from_yaml(name, &text).unwrap();
    (text, t)
}

#[test]
fn test_golden_files_round_trip_byte_identical() {
    for name in GOLDEN {
        let (text, t) = load(name);
        assert_eq!(to_yaml(&t).unwrap(), text, "{name}");
    }
}

#[test]
fn test_golden_output_is_lf_one_trailing_newline_no_bom() {
    for name in GOLDEN {
        let (text, _) = load(name);
        assert!(!text.contains('\r'), "{name}");
        assert!(text.ends_with('\n') && !text.ends_with("\n\n"), "{name}");
        assert!(!text.starts_with('\u{feff}'), "{name}");
    }
}

#[test]
fn test_unknown_keys_survive_at_every_level() {
    let (_, t) = load("test-unknown-keys.yml");
    let keys: Vec<_> = t.extra.keys().map(String::as_str).collect();
    assert_eq!(keys, ["zzz", "aaa"]);
    let s = &t.steps[0];
    assert_eq!(s.extra["stepFuture"]["on"], true);
    assert_eq!(s.value.as_deref(), Some("007"));
    let loc = &s.target.as_ref().unwrap().locators.as_ref().unwrap()[0];
    assert_eq!(loc.extra["futureLocatorKey"], 3);
}

#[test]
fn test_param_unknown_keys_round_trip() {
    let text = "schemaVersion: 1\nid: 01JF3QA1B2C3D4E5F6G7H8J9KM\nname: \"n\"\nparams:\n- name: user\n  default: bob\n  paramFuture: 1\nsteps: []\n";
    let t: Test = from_yaml("t.yml", text).unwrap();
    assert_eq!(t.params[0].extra["paramFuture"], 1);
    assert_eq!(to_yaml(&t).unwrap(), text);
}

#[test]
fn test_unquoted_scalar_value_loads_as_string() {
    let text = "schemaVersion: 1\nid: 01JF3QA1B2C3D4E5F6G7H8J9KM\nname: n\nsteps:\n- id: s1\n  action: type\n  value: 5000\n";
    let t: Test = from_yaml("t.yml", text).unwrap();
    assert_eq!(t.steps[0].value.as_deref(), Some("5000"));
}
