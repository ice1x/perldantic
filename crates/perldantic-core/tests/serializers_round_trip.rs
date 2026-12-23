//! `round_trip`: output that validates back to the same data: `json` schemas write their data
//! as JSON text, computed fields are left out, and serializer functions see the flag. Outcomes
//! follow pydantic-core 2.49.

use perldantic_core::{JsonOptions, SchemaSerializer, SerMode, SerializeOptions, Value};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

fn serializer(schema: &str) -> SchemaSerializer {
    SchemaSerializer::new(&j(schema), None).unwrap()
}

fn round_trip() -> SerializeOptions {
    SerializeOptions {
        round_trip: true,
        ..SerializeOptions::default()
    }
}

#[test]
fn json_schemas_write_json_text() {
    let s = serializer(
        r#"{"type": "json", "schema": {"type": "list", "items_schema": {"type": "int"}}}"#,
    );
    let list = j("[1, 2]");
    assert_eq!(
        s.to_python(&list, &SerializeOptions::default())
            .unwrap()
            .output,
        list
    );
    assert_eq!(
        s.to_python(&list, &round_trip()).unwrap().output,
        Value::from("[1,2]")
    );
    let json_mode = SerializeOptions {
        mode: SerMode::Json,
        ..round_trip()
    };
    assert_eq!(
        s.to_python(&list, &json_mode).unwrap().output,
        Value::from("[1,2]")
    );
    assert_eq!(
        s.to_json(&list, &round_trip(), &JsonOptions::default())
            .unwrap()
            .output,
        r#""[1,2]""#
    );

    let nested = serializer(
        r#"{"type": "typed-dict", "fields": {"a": {"type": "typed-dict-field",
            "schema": {"type": "json", "schema": {"type": "dict", "keys_schema": {"type": "str"},
                "values_schema": {"type": "int"}}}}}}"#,
    );
    let value = j(r#"{"a": {"x": 1}}"#);
    assert_eq!(
        nested.to_python(&value, &round_trip()).unwrap().output,
        j(r#"{"a": "{\"x\":1}"}"#)
    );
    assert_eq!(
        nested
            .to_json(&value, &round_trip(), &JsonOptions::default())
            .unwrap()
            .output,
        r#"{"a":"{\"x\":1}"}"#
    );
}

#[test]
fn json_schemas_without_an_inner_schema_infer() {
    let s = serializer(r#"{"type": "json"}"#);
    assert_eq!(
        s.to_python(&j(r#"{"b": [true, null]}"#), &round_trip())
            .unwrap()
            .output,
        Value::from(r#"{"b":[true,null]}"#)
    );
}

#[test]
fn json_keys_are_json_text() {
    // pydantic-core 2.49: {"[1,2]":3} with round_trip, {"1,2":3} without
    let s = serializer(
        r#"{"type": "dict", "keys_schema": {"type": "json"}, "values_schema": {"type": "int"}}"#,
    );
    let mut dict = perldantic_core::Dict::new();
    dict.insert(
        Value::Tuple(vec![Value::Int(1), Value::Int(2)]),
        Value::Int(3),
    );
    let value = Value::Dict(dict);
    let json = |options: &SerializeOptions| {
        s.to_json(&value, options, &JsonOptions::default())
            .unwrap()
            .output
    };
    assert_eq!(json(&round_trip()), r#"{"[1,2]":3}"#);
    assert_eq!(json(&SerializeOptions::default()), r#"{"1,2":3}"#);
}
