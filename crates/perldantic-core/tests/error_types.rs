//! `ErrorType` must reproduce pydantic's error codes, message templates and contexts.
//!
//! The oracle is upstream's own `all_errors` table (tests/test_errors.py), extracted into
//! `fixtures/upstream_error_messages.json` by `tools/extract_upstream_errors.py`.

use std::collections::BTreeSet;

use perldantic_core::{CoreError, Dict, ErrorType, InputType, Value};

#[derive(serde::Deserialize)]
struct Case {
    #[serde(rename = "type")]
    type_: String,
    message: String,
    context: Option<serde_json::Value>,
}

fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("fixtures/upstream_error_messages.json")).unwrap()
}

fn to_value(json: &serde_json::Value) -> Value {
    match json {
        serde_json::Value::Null => Value::None,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => n
            .as_i64()
            .map_or_else(|| Value::Float(n.as_f64().unwrap()), Value::Int),
        serde_json::Value::String(s) => Value::Str(s.clone()),
        serde_json::Value::Array(items) => Value::List(items.iter().map(to_value).collect()),
        serde_json::Value::Object(map) => Value::Dict(
            map.iter()
                .map(|(k, v)| (Value::Str(k.clone()), to_value(v)))
                .collect(),
        ),
    }
}

fn to_dict(json: Option<&serde_json::Value>) -> Option<Dict> {
    json.map(|j| match to_value(j) {
        Value::Dict(d) => d,
        other => panic!("context must be an object, got {other:?}"),
    })
}

#[test]
fn every_upstream_message_renders_identically() {
    for case in cases() {
        let context = to_dict(case.context.as_ref());
        let error = ErrorType::new(&case.type_, context.as_ref())
            .unwrap_or_else(|e| panic!("{}: {e}", case.type_));
        assert_eq!(error.type_string(), case.type_);
        assert_eq!(
            error.render_message(InputType::Python).unwrap(),
            case.message,
            "message for {}",
            case.type_
        );
    }
}

#[test]
fn context_round_trips() {
    for case in cases() {
        let context = to_dict(case.context.as_ref());
        let error = ErrorType::new(&case.type_, context.as_ref()).unwrap();
        assert_eq!(error.context(), context, "context for {}", case.type_);
    }
}

#[test]
fn all_error_types_are_covered_by_the_upstream_table() {
    let listed: BTreeSet<String> = cases().into_iter().map(|c| c.type_).collect();
    let actual: BTreeSet<String> = ErrorType::all_type_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(listed, actual);
}

#[test]
fn unknown_error_type_is_a_key_error() {
    let err = ErrorType::new("not_a_real_error", None).unwrap_err();
    assert_eq!(
        err,
        CoreError::Key("Invalid error type: 'not_a_real_error'".into())
    );
}

#[test]
fn missing_context_field_is_a_type_error() {
    let err = ErrorType::new("greater_than", None).unwrap_err();
    assert_eq!(
        err,
        CoreError::Type("GreaterThan: 'gt' required in context".into())
    );
}

#[test]
fn wrong_context_type_is_a_type_error() {
    let mut ctx = Dict::new();
    ctx.insert(Value::from("min_length"), Value::from("three"));
    let err = ErrorType::new("string_too_short", Some(&ctx)).unwrap_err();
    assert_eq!(
        err,
        CoreError::Type("StringTooShort: 'min_length' context value must be a usize".into())
    );
}

#[test]
fn json_input_uses_json_vocabulary() {
    let cases = [
        ("none_required", "Input should be null"),
        ("list_type", "Input should be a valid array"),
        ("tuple_type", "Input should be a valid array"),
        ("dict_type", "Input should be an object"),
        ("time_delta_type", "Input should be a valid duration"),
        ("int_type", "Input should be a valid integer"),
    ];
    for (type_, message) in cases {
        let error = ErrorType::new(type_, None).unwrap();
        assert_eq!(error.render_message(InputType::Json).unwrap(), message);
    }
}

#[test]
fn too_long_without_actual_length_says_more() {
    let mut ctx = Dict::new();
    ctx.insert(Value::from("field_type"), Value::from("List"));
    ctx.insert(Value::from("max_length"), Value::from(1_i64));
    ctx.insert(Value::from("actual_length"), Value::None);
    let error = ErrorType::new("too_long", Some(&ctx)).unwrap();
    assert_eq!(
        error.render_message(InputType::Python).unwrap(),
        "List should have at most 1 item after validation, not more"
    );
}

#[test]
fn custom_error_formats_template_from_context() {
    let mut ctx = Dict::new();
    ctx.insert(Value::from("foo"), Value::from("FOOBAR"));
    ctx.insert(Value::from("bar"), Value::from(42_i64));
    let error = ErrorType::new_custom_error(
        "my_error",
        "this is a custom error {foo} {bar}",
        Some(ctx.clone()),
    );
    assert_eq!(error.type_string(), "my_error");
    assert_eq!(
        error.render_message(InputType::Python).unwrap(),
        "this is a custom error FOOBAR 42"
    );
    assert_eq!(error.context(), Some(ctx));
}

#[test]
fn custom_error_without_context_keeps_placeholders() {
    let error = ErrorType::new_custom_error("my_error", "this is a custom error {missed}", None);
    assert_eq!(
        error.render_message(InputType::Python).unwrap(),
        "this is a custom error {missed}"
    );
    assert_eq!(error.context(), None);
}

fn ctx(pairs: &[(&str, Value)]) -> Dict {
    pairs
        .iter()
        .map(|(k, v)| (Value::from(*k), v.clone()))
        .collect()
}

#[test]
fn perl_input_uses_perl_vocabulary() {
    let cases = [
        (
            "model_attributes_type",
            "Input should be a hash reference or an object to extract fields from",
        ),
        ("callable_type", "Input should be a code reference"),
        ("none_required", "Input should be undef"),
    ];
    for (type_, message) in cases {
        let error = ErrorType::new(type_, None).unwrap();
        assert_eq!(
            error.render_message(InputType::Perl).unwrap(),
            message,
            "{type_}"
        );
    }
    let named_tuple = ErrorType::new(
        "named_tuple_type",
        Some(&ctx(&[("class_name", Value::from("Point"))])),
    )
    .unwrap();
    assert_eq!(
        named_tuple.render_message(InputType::Json).unwrap(),
        "Input should be an array or an object",
        "JSON's words"
    );
    let mapping = ErrorType::new(
        "mapping_type",
        Some(&ctx(&[("error", Value::from("not a mapping"))])),
    )
    .unwrap();
    assert_eq!(
        mapping.render_message(InputType::Perl).unwrap(),
        "Input should be a hash reference, error: not a mapping"
    );
    let class = ErrorType::new(
        "is_instance_of",
        Some(&ctx(&[("class", Value::from("Decimal"))])),
    )
    .unwrap();
    assert_eq!(
        class.context_for(InputType::Perl).unwrap().get_str("class"),
        Some(&Value::from("Math::BigFloat"))
    );
    let other = ErrorType::new(
        "is_instance_of",
        Some(&ctx(&[("class", Value::from("My::Class"))])),
    )
    .unwrap();
    assert_eq!(
        other.context_for(InputType::Perl).unwrap().get_str("class"),
        Some(&Value::from("My::Class"))
    );
}

#[test]
fn context_values_of_the_wrong_kind_are_refused() {
    let wrong = [
        ("string_too_short", "min_length", Value::Float(1.0)),
        ("greater_than", "gt", Value::List(vec![])),
        ("string_pattern_mismatch", "pattern", Value::Int(1)),
        ("datetime_object_invalid", "error", Value::Int(1)),
        ("timezone_offset", "tz_expected", Value::Float(1.5)),
        ("decimal_max_digits", "max_digits", Value::Int(-1)),
    ];
    for (type_, key, value) in wrong {
        let result = ErrorType::new(type_, Some(&ctx(&[(key, value.clone())])));
        assert!(
            matches!(result, Err(CoreError::Type(_))),
            "{type_} with {key}={}: {result:?}",
            value.repr()
        );
    }
}

#[test]
fn numbers_in_contexts_keep_their_kind() {
    let big = num_bigint::BigInt::from(2).pow(70);
    let error = ErrorType::new(
        "greater_than",
        Some(&ctx(&[("gt", Value::from(big.clone()))])),
    )
    .unwrap();
    assert_eq!(
        error.render_message(InputType::Python).unwrap(),
        format!("Input should be greater than {big}")
    );
    let error = ErrorType::new("greater_than", Some(&ctx(&[("gt", Value::from("1.5"))]))).unwrap();
    assert_eq!(
        error.render_message(InputType::Python).unwrap(),
        "Input should be greater than 1.5"
    );
    let too_long = ErrorType::new(
        "too_long",
        Some(&ctx(&[
            ("field_type", Value::from("List")),
            ("max_length", Value::Int(1)),
            ("actual_length", Value::None),
        ])),
    )
    .unwrap();
    assert_eq!(
        too_long.context().unwrap().get_str("actual_length"),
        Some(&Value::None),
        "an optional length is kept as None"
    );
}

#[test]
fn custom_errors_need_string_keys_and_show_any_value() {
    let mut bad = Dict::new();
    bad.insert(Value::Int(1), Value::from("x"));
    let error = ErrorType::new_custom_error("my_error", "{1}", Some(bad));
    assert_eq!(
        error.render_message(InputType::Python).unwrap_err(),
        CoreError::Type("'int' object is not an instance of 'str'".into())
    );
    let error = ErrorType::new_custom_error(
        "my_error",
        "got {value}",
        Some(ctx(&[("value", Value::List(vec![Value::Int(1)]))])),
    );
    assert_eq!(error.render_message(InputType::Python).unwrap(), "got [1]");
}
