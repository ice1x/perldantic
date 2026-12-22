//! A host function that raises something other than a validation error (a Perl `die` with an
//! object, say) aborts validation, and the exception reaches the caller unchanged, from
//! whichever container validator the function sits in: upstream's `Err(err) => return Err(err)`
//! paths, which pydantic's own tests only reach through Python exceptions.

use std::fmt;

use perldantic_core::{
    ArgsKwargs, CoreError, Dict, Function, HostCall, HostError, HostException, HostFunction,
    SchemaValidator, ValidateError, ValidateOptions, Value,
};

/// A validator function that dies with an exception object.
#[derive(Debug)]
struct Dies;

impl HostFunction for Dies {
    fn name(&self) -> &'static str {
        "dies"
    }

    fn call(&self, _call: HostCall<'_>) -> Result<Value, HostError> {
        Err(HostError::Other(HostException::new(
            "database is down",
            "the host's own exception",
        )))
    }
}

/// The schema with every `"INNER"` string replaced by a plain validator calling `Dies`.
fn with_dying_validator(template: &str) -> Value {
    fn replace(value: Value) -> Value {
        match value {
            Value::Str(s) if s == "INNER" => {
                let mut function = Dict::new();
                function.insert("type".into(), "no-info".into());
                function.insert("function".into(), Value::Function(Function::new(Dies)));
                let mut schema = Dict::new();
                schema.insert("type".into(), "function-plain".into());
                schema.insert("function".into(), Value::Dict(function));
                Value::Dict(schema)
            }
            Value::List(items) => Value::List(items.into_iter().map(replace).collect()),
            Value::Dict(dict) => {
                Value::Dict(dict.into_iter().map(|(k, v)| (k, replace(v))).collect())
            }
            other => other,
        }
    }
    replace(Value::from_json(template).unwrap())
}

/// Arguments of a call: positional values and keyword values.
fn args(positional: &[i64], keywords: &[(&str, i64)]) -> Value {
    let kwargs: Dict = keywords
        .iter()
        .map(|(k, v)| (Value::from(*k), Value::Int(*v)))
        .collect();
    Value::ArgsKwargs(Box::new(ArgsKwargs::new(
        positional.iter().map(|v| Value::Int(*v)).collect(),
        kwargs,
    )))
}

#[track_caller]
fn dies_through(template: &str, input: &str) {
    dies_through_with(template, &Value::from_json(input).unwrap());
}

#[track_caller]
fn dies_through_with(template: &str, input: &Value) {
    let validator = SchemaValidator::new(&with_dying_validator(template), None)
        .unwrap_or_else(|e| panic!("{template}: {e}"));
    for strict in [None, Some(true)] {
        let options = ValidateOptions {
            strict,
            ..ValidateOptions::default()
        };
        match validator.validate_value(input, &options) {
            Err(ValidateError::Core(CoreError::Host(exception))) => {
                assert_eq!(exception.message(), "database is down", "{template}");
                assert_eq!(
                    exception.payload().downcast_ref::<&str>(),
                    Some(&"the host's own exception"),
                    "{template}: the host's own exception, unchanged"
                );
            }
            other => panic!("{template} with {input:?} (strict {strict:?}): {other:?}"),
        }
    }
}

#[test]
fn from_fields_of_models_and_typed_dicts() {
    dies_through(
        r#"{"type": "model-fields", "fields": {"a": {"type": "model-field", "schema": "INNER"}}}"#,
        r#"{"a": 1}"#,
    );
    dies_through(
        r#"{"type": "model-fields", "fields": {"a": {"type": "model-field", "schema": {"type": "int"}},
            "b": {"type": "model-field", "schema": "INNER"}}}"#,
        r#"{"a": "x", "b": 1}"#,
    );
    dies_through(
        r#"{"type": "model-fields", "fields": {}, "extra_behavior": "allow", "extras_schema": "INNER"}"#,
        r#"{"z": 1}"#,
    );
    dies_through(
        r#"{"type": "model-fields", "fields": {}, "extra_behavior": "allow", "extras_keys_schema": "INNER"}"#,
        r#"{"z": 1}"#,
    );
    dies_through(
        r#"{"type": "typed-dict", "fields": {"a": {"type": "typed-dict-field", "schema": "INNER"}}}"#,
        r#"{"a": 1}"#,
    );
    dies_through(
        r#"{"type": "typed-dict", "fields": {}, "extra_behavior": "allow", "extras_schema": "INNER"}"#,
        r#"{"z": 1}"#,
    );
    dies_through(
        r#"{"type": "model", "cls": "M", "schema": {"type": "model-fields",
            "fields": {"a": {"type": "model-field", "schema": "INNER"}}}}"#,
        r#"{"a": 1}"#,
    );
}

#[test]
fn from_items_of_sequences_and_mappings() {
    dies_through(r#"{"type": "list", "items_schema": "INNER"}"#, "[1, 2]");
    dies_through_with(
        r#"{"type": "set", "items_schema": "INNER"}"#,
        &Value::Set(vec![Value::Int(1)]),
    );
    dies_through_with(
        r#"{"type": "frozenset", "items_schema": "INNER"}"#,
        &Value::FrozenSet(vec![Value::Int(1)]),
    );
    let tuple = |items: &[i64]| Value::Tuple(items.iter().map(|i| Value::Int(*i)).collect());
    dies_through_with(
        r#"{"type": "tuple", "items_schema": ["INNER"]}"#,
        &tuple(&[1]),
    );
    dies_through_with(
        r#"{"type": "tuple", "items_schema": ["INNER"], "variadic_item_index": 0}"#,
        &tuple(&[1, 2]),
    );
    dies_through_with(
        r#"{"type": "tuple", "items_schema": [{"type": "int"}, {"type": "int"}, "INNER"],
            "variadic_item_index": 1}"#,
        &tuple(&[1, 2, 3, 4]),
    );
    dies_through(
        r#"{"type": "dict", "keys_schema": "INNER", "values_schema": {"type": "int"}}"#,
        r#"{"a": 1}"#,
    );
    dies_through(
        r#"{"type": "dict", "keys_schema": {"type": "str"}, "values_schema": "INNER"}"#,
        r#"{"a": 1}"#,
    );
}

#[test]
fn from_wrappers_and_choices() {
    dies_through(r#"{"type": "nullable", "schema": "INNER"}"#, "1");
    dies_through(
        r#"{"type": "default", "schema": "INNER", "default": 0}"#,
        "1",
    );
    dies_through(
        r#"{"type": "chain", "steps": [{"type": "int"}, "INNER"]}"#,
        "1",
    );
    dies_through(
        r#"{"type": "union", "choices": [{"type": "str"}, "INNER"]}"#,
        "1",
    );
    dies_through(
        r#"{"type": "union", "choices": [{"type": "str"}, "INNER"], "mode": "left_to_right"}"#,
        "1",
    );
    dies_through(
        r#"{"type": "tagged-union", "choices": {"a": {"type": "typed-dict", "fields": {
            "kind": {"type": "typed-dict-field", "schema": {"type": "str"}},
            "x": {"type": "typed-dict-field", "schema": "INNER"}}}}, "discriminator": "kind"}"#,
        r#"{"kind": "a", "x": 1}"#,
    );
    dies_through(
        r#"{"type": "lax-or-strict", "lax_schema": "INNER", "strict_schema": "INNER"}"#,
        "1",
    );
    dies_through(
        r#"{"type": "definitions", "schema": {"type": "definition-ref", "schema_ref": "d"},
            "definitions": [{"type": "list", "items_schema": "INNER", "ref": "d"}]}"#,
        "[1]",
    );
}

#[test]
fn from_arguments() {
    dies_through_with(
        r#"{"type": "arguments", "arguments_schema": [
            {"name": "a", "mode": "positional_only", "schema": "INNER"}]}"#,
        &args(&[1], &[]),
    );
    dies_through_with(
        r#"{"type": "arguments", "arguments_schema": [
            {"name": "a", "mode": "keyword_only", "schema": "INNER"}]}"#,
        &args(&[], &[("a", 1)]),
    );
    dies_through_with(
        r#"{"type": "arguments", "arguments_schema": [], "var_args_schema": "INNER"}"#,
        &args(&[1, 2], &[]),
    );
    dies_through_with(
        r#"{"type": "arguments", "arguments_schema": [], "var_kwargs_schema": "INNER"}"#,
        &args(&[], &[("z", 1)]),
    );
}
