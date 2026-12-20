//! Pins the serde default of `BackendConfig::emit_contracts` (the private
//! `default_emit_contracts`, PMAT-956): a config document that omits the field
//! deserializes with citations ON, and an explicit value is honoured.

use xpile_backend::{BackendConfig, HwProfile, Profile, Target};

fn config_json(target: Target, hardware: Option<HwProfile>, emit: bool) -> serde_json::Value {
    let cfg = BackendConfig {
        emit_contracts: emit,
        target,
        profile: Profile::RustOut,
        hardware,
    };
    serde_json::to_value(&cfg).expect("BackendConfig serializes")
}

fn without_field(mut v: serde_json::Value) -> serde_json::Value {
    v.as_object_mut()
        .expect("BackendConfig serializes to a JSON object")
        .remove("emit_contracts")
        .expect("the serialized config carries emit_contracts");
    v
}

#[test]
fn omitted_field_defaults_to_citations_on_for_a_plain_target() {
    let v = without_field(config_json(Target::Rust, None, false));
    let back: BackendConfig = serde_json::from_value(v).expect("config without the field parses");
    assert!(
        back.emit_contracts,
        "an omitted emit_contracts must default to true"
    );
}

#[test]
fn omitted_field_defaults_to_citations_on_for_a_hardware_target() {
    let hw = Some(HwProfile::Ptx {
        compute_capability: "sm_80".to_string(),
    });
    let v = without_field(config_json(Target::Ptx, hw.clone(), false));
    let back: BackendConfig = serde_json::from_value(v).expect("config without the field parses");
    assert!(
        back.emit_contracts,
        "the default must not depend on the target"
    );
    assert_eq!(back.hardware, hw, "the other fields still round-trip");
}

#[test]
fn explicit_false_is_honoured_and_not_replaced_by_the_default() {
    let v = config_json(Target::Rust, None, false);
    assert_eq!(v["emit_contracts"], serde_json::Value::Bool(false));
    let back: BackendConfig = serde_json::from_value(v).expect("explicit false parses");
    assert!(!back.emit_contracts);
}

#[test]
fn explicit_true_round_trips_as_true() {
    let v = config_json(Target::Rust, None, true);
    assert_eq!(v["emit_contracts"], serde_json::Value::Bool(true));
    let back: BackendConfig = serde_json::from_value(v).expect("explicit true parses");
    assert!(back.emit_contracts);
}
