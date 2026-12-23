//! `SchemaSerializer`: `to_python` / `to_json`, warnings, errors, filters and JSON formatting.
//! Expectations come from pydantic-core 2.49.0.

use perldantic_core::{
    Dict, JsonOptions, SchemaSerializer, SerMode, SerializeError, SerializeOptions, Serialized,
    Value, WarningsMode,
};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

fn serializer(schema: &str) -> SchemaSerializer {
    SchemaSerializer::new(&j(schema), None).unwrap()
}

fn with_config(schema: &str, config: &str) -> SchemaSerializer {
    SchemaSerializer::new(&j(schema), Some(&j(config))).unwrap()
}

fn opts() -> SerializeOptions {
    SerializeOptions::default()
}

fn json_mode() -> SerializeOptions {
    SerializeOptions {
        mode: SerMode::Json,
        ..opts()
    }
}

fn to_json(s: &SchemaSerializer, value: &Value) -> String {
    s.to_json(value, &opts(), &JsonOptions::default())
        .unwrap()
        .output
}

fn unexpected(expected: &str, repr: &str, type_: &str) -> String {
    format!(
        "PydanticSerializationUnexpectedValue(Expected `{expected}` - serialized value may not be as expected [input_value={repr}, input_type={type_}])"
    )
}

#[test]
fn values_of_the_wrong_type_are_serialized_with_a_warning() {
    let s = serializer(r#"{"type": "int"}"#);
    assert_eq!(
        s.to_python(&Value::from("x"), &opts()).unwrap(),
        Serialized {
            output: Value::from("x"),
            warning: Some(format!(
                "Pydantic serializer warnings:\n  {}",
                unexpected("int", "'x'", "str")
            )),
        }
    );

    let list = serializer(r#"{"type": "list", "items_schema": {"type": "int"}}"#);
    let out = list
        .to_json(&j(r#"[1, "a", 3]"#), &opts(), &JsonOptions::default())
        .unwrap();
    assert_eq!(out.output, r#"[1,"a",3]"#);
    assert_eq!(
        out.warning.unwrap(),
        format!(
            "Pydantic serializer warnings:\n  {}",
            unexpected("int", "'a'", "str")
        )
    );
}

#[test]
fn warnings_can_be_errors_or_silenced() {
    let s = serializer(r#"{"type": "int"}"#);
    let error = SerializeOptions {
        warnings: WarningsMode::Error,
        ..opts()
    };
    assert_eq!(
        s.to_python(&Value::from("x"), &error).unwrap_err(),
        SerializeError::Serialization(format!(
            "Pydantic serializer warnings:\n  {}",
            unexpected("int", "'x'", "str")
        ))
    );
    let none = SerializeOptions {
        warnings: WarningsMode::None,
        ..opts()
    };
    assert_eq!(s.to_python(&Value::from("x"), &none).unwrap().warning, None);
}

#[test]
fn json_mode_converts_to_json_types() {
    let tuple =
        serializer(r#"{"type": "tuple", "items_schema": [{"type": "int"}, {"type": "str"}]}"#);
    assert_eq!(
        tuple
            .to_python(
                &Value::Tuple(vec![Value::Int(1), Value::from("a")]),
                &json_mode()
            )
            .unwrap()
            .output,
        j(r#"[1, "a"]"#)
    );
    let set = serializer(r#"{"type": "set", "items_schema": {"type": "int"}}"#);
    assert_eq!(
        set.to_python(&Value::Set(vec![Value::Int(1)]), &json_mode())
            .unwrap()
            .output,
        j("[1]")
    );
    let keys = serializer(r#"{"type": "dict", "keys_schema": {"type": "int"}}"#);
    let mut input = perldantic_core::Dict::new();
    input.insert(Value::Int(1), Value::Int(2));
    assert_eq!(to_json(&keys, &Value::Dict(input)), r#"{"1":2}"#);
}

#[test]
fn inf_nan_and_bytes_modes_come_from_config() {
    let inf = Value::Float(f64::INFINITY);
    assert_eq!(to_json(&serializer(r#"{"type": "float"}"#), &inf), "null");
    assert_eq!(
        to_json(
            &with_config(r#"{"type": "float"}"#, r#"{"ser_json_inf_nan": "strings"}"#),
            &Value::Float(f64::NEG_INFINITY)
        ),
        r#""-Infinity""#
    );
    assert_eq!(
        to_json(
            &with_config(
                r#"{"type": "float"}"#,
                r#"{"ser_json_inf_nan": "constants"}"#
            ),
            &inf
        ),
        "Infinity"
    );
    assert_eq!(
        to_json(
            &with_config(r#"{"type": "bytes"}"#, r#"{"ser_json_bytes": "base64"}"#),
            &Value::Bytes(vec![0xfb, 0xff])
        ),
        r#""-_8=""#
    );
    assert_eq!(
        with_config(r#"{"type": "bytes"}"#, r#"{"ser_json_bytes": "hex"}"#)
            .to_python(&Value::Bytes(vec![1]), &json_mode())
            .unwrap()
            .output,
        Value::from("01")
    );
}

#[test]
fn json_formatting() {
    let any = serializer(r#"{"type": "any"}"#);
    let indented = JsonOptions {
        indent: Some(2),
        ..JsonOptions::default()
    };
    assert_eq!(
        any.to_json(&j(r#"{"a": [1, 2]}"#), &opts(), &indented)
            .unwrap()
            .output,
        "{\n  \"a\": [\n    1,\n    2\n  ]\n}"
    );
    let ascii = JsonOptions {
        ensure_ascii: true,
        ..JsonOptions::default()
    };
    assert_eq!(
        serializer(r#"{"type": "str"}"#)
            .to_json(&Value::from("é💩"), &opts(), &ascii)
            .unwrap()
            .output,
        r#""\u00e9\ud83d\udca9""#
    );
    // tuple keys join their items
    let mut input = perldantic_core::Dict::new();
    input.insert(
        Value::Tuple(vec![Value::Int(1), Value::from("a")]),
        Value::Int(2),
    );
    assert_eq!(to_json(&any, &Value::Dict(input)), r#"{"1,a":2}"#);
}

#[test]
fn include_and_exclude_filter_items() {
    let list = serializer(r#"{"type": "list"}"#);
    let include = SerializeOptions {
        include: Some(Value::Set(vec![Value::Int(0), Value::Int(-1)])),
        ..opts()
    };
    assert_eq!(
        list.to_python(&j("[1, 2, 3, 4]"), &include).unwrap().output,
        j("[1, 4]")
    );
    let exclude = SerializeOptions {
        exclude: Some(Value::Set(vec![Value::Int(1)])),
        ..opts()
    };
    assert_eq!(
        list.to_python(&j("[1, 2, 3]"), &exclude).unwrap().output,
        j("[1, 3]")
    );
    let dict = serializer(r#"{"type": "dict"}"#);
    let nested = SerializeOptions {
        exclude: Some(j(r#"{"b": {"d": true}}"#)),
        ..opts()
    };
    assert_eq!(
        dict.to_python(&j(r#"{"a": 1, "b": {"c": 2, "d": 3}}"#), &nested)
            .unwrap()
            .output,
        j(r#"{"a": 1, "b": {"c": 2}}"#)
    );
}

#[test]
fn unions_pick_the_matching_member() {
    let s = serializer(r#"{"type": "union", "choices": [{"type": "int"}, {"type": "str"}]}"#);
    assert_eq!(
        s.to_python(&Value::from("x"), &opts()).unwrap(),
        Serialized {
            output: Value::from("x"),
            warning: None
        }
    );
    // No member matches: every member's complaint is reported.
    let out = s.to_python(&Value::Float(1.5), &opts()).unwrap();
    assert_eq!(out.output, Value::Float(1.5));
    assert_eq!(
        out.warning.unwrap(),
        format!(
            "Pydantic serializer warnings:\n  {}\n  {}",
            unexpected("int", "1.5", "float"),
            unexpected("str", "1.5", "float")
        )
    );
}

#[test]
fn schema_errors() {
    assert_eq!(
        SchemaSerializer::new(&j(r#"{"type": "bogus"}"#), None)
            .unwrap_err()
            .to_string(),
        "Unknown serialization schema type: `bogus`"
    );
    let err = serializer(r#"{"type": "bytes"}"#)
        .to_python(&Value::Bytes(vec![0xff]), &json_mode())
        .unwrap_err();
    assert_eq!(err.python_name(), "UnicodeDecodeError");
    assert_eq!(
        err.to_string(),
        "'utf-8' codec can't decode byte 0xff in position 0: invalid utf-8"
    );
}

/// A `kind` schema whose serialization filters by `key` = `filter`.
fn filtered(kind: &str, key: &str, filter: Value) -> Value {
    let base = if kind == "list" {
        r#"{"type": "list", "items_schema": {"type": "int"}}"#
    } else {
        r#"{"type": "dict", "keys_schema": {"type": "str"}, "values_schema": {"type": "int"}}"#
    };
    let Value::Dict(mut schema) = j(base) else {
        unreachable!()
    };
    let mut ser = Dict::new();
    ser.insert(
        Value::from("type"),
        Value::from(if kind == "list" {
            "include-exclude-sequence"
        } else {
            "include-exclude-dict"
        }),
    );
    ser.insert(Value::from(key), filter);
    schema.insert(Value::from("serialization"), Value::Dict(ser));
    Value::Dict(schema)
}

/// `include-exclude-sequence` / `-dict` serialization schemas; messages from pydantic-core 2.49.
#[test]
fn filters_in_the_schema() {
    let excluded = SchemaSerializer::new(
        &filtered("list", "exclude", Value::Set(vec![Value::Int(1)])),
        None,
    )
    .unwrap();
    assert_eq!(
        excluded.to_python(&j("[1, 2, 3]"), &opts()).unwrap().output,
        j("[1, 3]")
    );
    for (kind, key, filter, message) in [
        (
            "list",
            "include",
            Value::Set(vec![Value::Int(-1)]),
            "Error building `list` serializer:\n  OverflowError: can't convert negative int to unsigned",
        ),
        (
            "list",
            "include",
            Value::Set(vec![Value::from("a")]),
            "Error building `list` serializer:\n  TypeError: 'str' object cannot be interpreted as an integer",
        ),
        (
            "list",
            "exclude",
            Value::List(vec![Value::Int(1)]),
            "Error building `list` serializer:\n  TypeError: 'list' object is not an instance of 'set'",
        ),
        (
            "dict",
            "exclude",
            Value::List(vec![Value::from("a")]),
            "Error building `dict` serializer:\n  TypeError: 'list' object is not an instance of 'set'",
        ),
    ] {
        let Err(e) = SchemaSerializer::new(&filtered(kind, key, filter), None) else {
            panic!("expected a schema error")
        };
        assert_eq!(e.to_string(), message);
    }
}

/// A union choice that refers to a definition is retried with a lax check, as pydantic-core
/// 2.49 does it.
#[test]
fn union_choices_through_definitions() {
    let s = serializer(
        r#"{"type": "definitions",
            "schema": {"type": "union", "choices": [
                {"type": "definition-ref", "schema_ref": "i"}, {"type": "str"}]},
            "definitions": [{"type": "int", "ref": "i"}]}"#,
    );
    assert_eq!(
        s.to_python(&Value::Bool(true), &opts()).unwrap().output,
        Value::Bool(true),
        "a bool passes the int choice's lax check"
    );
    let out = s.to_python(&Value::Float(1.5), &opts()).unwrap();
    assert_eq!(out.output, Value::Float(1.5));
    assert_eq!(
        out.warning.as_deref(),
        Some(
            "Pydantic serializer warnings:\n  PydanticSerializationUnexpectedValue(Expected `int` - serialized value may not be as expected [input_value=1.5, input_type=float])\n  PydanticSerializationUnexpectedValue(Expected `str` - serialized value may not be as expected [input_value=1.5, input_type=float])"
        )
    );
    assert!(format!("{s:?}").contains("DefinitionRefSerializer"));
}

/// The message of a failed serialization, with the kind of a core error.
fn failure<T>(result: Result<T, SerializeError>) -> String {
    match result {
        Err(SerializeError::Serialization(message)) => message,
        Err(SerializeError::Core(e)) => format!("{}: {e}", e.kind().python_name()),
        Err(other) => panic!("unexpected {other:?}"),
        Ok(_) => panic!("expected an error"),
    }
}

/// Values inference does not know, and keys JSON cannot have; outcomes from pydantic-core 2.49
/// (whose class names carry their module).
#[test]
fn inference_of_unknown_values_and_keys() {
    let any = serializer(r#"{"type": "any"}"#);
    let unknown = Value::ArgsKwargs(Box::new(perldantic_core::ArgsKwargs::new(
        vec![Value::Int(1)],
        perldantic_core::Dict::new(),
    )));
    let keyed = |key: Value| {
        let mut dict = perldantic_core::Dict::new();
        dict.insert(key, Value::Int(1));
        Value::Dict(dict)
    };
    assert_eq!(
        any.to_python(&unknown, &opts()).unwrap().output,
        unknown,
        "python mode keeps it"
    );
    let message = "Unable to serialize unknown type: <class 'ArgsKwargs'>";
    for value in [
        unknown.clone(),
        Value::List(vec![unknown.clone()]),
        keyed(unknown.clone()),
    ] {
        assert_eq!(failure(any.to_python(&value, &json_mode())), message);
    }
    assert_eq!(
        failure(any.to_json(&unknown, &opts(), &JsonOptions::default())),
        message
    );
    assert_eq!(
        failure(any.to_json(&keyed(unknown.clone()), &opts(), &JsonOptions::default())),
        format!("Error serializing to JSON: PydanticSerializationError: {message}")
    );

    assert_eq!(to_json(&any, &keyed(Value::None)), r#"{"None":1}"#);
    // a model that is not frozen is unhashable in Python, so it cannot be a key there
    let model = Value::Model(std::sync::Arc::new(perldantic_core::Model {
        class: "Ticket".into(),
        fields: perldantic_core::Dict::new(),
        fields_set: Vec::new(),
        extra: None,
    }));
    assert_eq!(
        failure(any.to_python(&keyed(model), &json_mode())),
        "TypeError: unhashable type: 'Ticket'"
    );
    let set_key = keyed(Value::FrozenSet(vec![Value::Int(1)]));
    assert_eq!(
        failure(any.to_python(&set_key, &json_mode())),
        "TypeError: `frozenset` not valid as object key"
    );
    assert_eq!(
        failure(any.to_json(&set_key, &opts(), &JsonOptions::default())),
        "Error serializing to JSON: TypeError: `frozenset` not valid as object key"
    );
}
