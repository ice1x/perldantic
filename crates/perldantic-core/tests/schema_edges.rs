//! Edges of schemas and calls that the recorded cases do not reach: keys that are no strings,
//! invalid filters, values nested too deep, keys of the wrong kind, schemas missing parts and
//! partial input. Outcomes follow pydantic-core 2.49.

use perldantic_core::{
    Dict, ErrorsOptions, JsonOptions, SchemaSerializer, SchemaValidator, SerMode, SerializeError,
    SerializeOptions, ValidateError, ValidateOptions, Value,
};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

/// A dict of `pairs`, keys given as values.
fn dict(pairs: Vec<(Value, Value)>) -> Value {
    let mut dict = Dict::new();
    for (k, v) in pairs {
        dict.insert(k, v);
    }
    Value::Dict(dict)
}

fn opts() -> SerializeOptions {
    SerializeOptions::default()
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

fn int_fields(field_type: &str) -> Value {
    let field = j(&format!(
        r#"{{"type": "{field_type}", "schema": {{"type": "int"}}}}"#
    ));
    dict(vec![(Value::Int(1), field)])
}

#[test]
fn field_names_must_be_strings() {
    for (schema_type, field_type) in [
        ("model-fields", "model-field"),
        ("typed-dict", "typed-dict-field"),
    ] {
        let schema = dict(vec![
            ("type".into(), schema_type.into()),
            ("fields".into(), int_fields(field_type)),
        ]);
        let Err(validator) = SchemaValidator::new(&schema, None) else {
            panic!("a validator of int field names");
        };
        assert_eq!(
            validator.to_string(),
            format!(
                "Error building \"{schema_type}\" validator:\n  TypeError: 'int' object is not an instance of 'str'"
            )
        );
        let Err(serializer) = SchemaSerializer::new(&schema, None) else {
            panic!("a serializer of int field names");
        };
        assert_eq!(
            serializer.to_string(),
            format!(
                "Error building `{schema_type}` serializer:\n  TypeError: 'int' object is not an instance of 'str'"
            )
        );
    }
}

#[test]
fn keys_of_typed_dicts_and_extra_values_must_be_strings() {
    let td = SchemaSerializer::new(
        &j(r#"{"type": "typed-dict", "extra_behavior": "allow",
               "fields": {"a": {"type": "typed-dict-field", "schema": {"type": "int"}}}}"#),
        None,
    )
    .unwrap();
    let value = dict(vec![
        ("a".into(), Value::Int(1)),
        (Value::Int(2), Value::Int(3)),
    ]);
    let message = "'int' object is not an instance of 'str'";
    assert_eq!(
        failure(td.to_python(&value, &opts())),
        format!("TypeError: {message}")
    );
    assert_eq!(
        failure(td.to_json(&value, &opts(), &JsonOptions::default())),
        format!("Error serializing to JSON: TypeError: {message}")
    );

    // extra keys validated by an int schema: Python input fails; JSON keys stay text
    let model_fields = SchemaValidator::new(
        &j(r#"{"type": "model-fields", "extra_behavior": "allow", "extras_keys_schema": {"type": "int"},
               "fields": {"a": {"type": "model-field", "schema": {"type": "int"}}}}"#),
        None,
    )
    .unwrap();
    let lax = ValidateOptions::default();
    let Err(ValidateError::Core(error)) =
        model_fields.validate_value(&j(r#"{"a": 1, "5": 2}"#), &lax)
    else {
        panic!("expected a TypeError");
    };
    assert_eq!(error.to_string(), message);
    let Value::Tuple(parts) = model_fields
        .validate_json(r#"{"a": 1, "5": 2}"#, &lax)
        .unwrap()
    else {
        panic!("model fields give a tuple");
    };
    assert_eq!(parts[1], j(r#"{"5": 2}"#));
}

#[test]
fn filters_of_the_wrong_type() {
    let lists = SchemaSerializer::new(
        &j(r#"{"type": "list", "items_schema": {"type": "list", "items_schema": {"type": "int"}}}"#),
        None,
    )
    .unwrap();
    let value = j("[[1, 2], [3]]");
    let include = |filter: Value| {
        lists.to_python(
            &value,
            &SerializeOptions {
                include: Some(filter),
                ..opts()
            },
        )
    };
    for filter in [
        Value::Int(5),
        dict(vec![("__all__".into(), Value::Int(5))]),
        dict(vec![(Value::Int(0), Value::Int(5))]),
    ] {
        assert_eq!(
            failure(include(filter)),
            "TypeError: `include` argument must be a set or dict."
        );
    }
    // lists stand for sets, and None for "all of it"
    assert_eq!(
        include(dict(vec![("__all__".into(), j("[0]"))]))
            .unwrap()
            .output,
        j("[[1], [3]]")
    );
    assert_eq!(
        include(dict(vec![(Value::Int(0), j("[1]"))]))
            .unwrap()
            .output,
        j("[[2]]")
    );
    assert_eq!(
        include(dict(vec![(Value::Int(0), Value::None)]))
            .unwrap()
            .output,
        j("[[1, 2]]")
    );
    let excluded = lists.to_python(
        &value,
        &SerializeOptions {
            exclude: Some(dict(vec![(Value::Int(0), Value::Bool(false))])),
            ..opts()
        },
    );
    assert_eq!(
        failure(excluded),
        "TypeError: `exclude` argument must be a set or dict."
    );
}

fn nested(depth: usize) -> Value {
    let mut deep = Value::List(vec![]);
    for _ in 0..depth {
        deep = Value::List(vec![deep]);
    }
    deep
}

#[test]
fn values_nested_too_deep() {
    let any = SchemaSerializer::new(&j(r#"{"type": "any"}"#), None).unwrap();
    let deep = nested(300);
    assert_eq!(
        failure(any.to_json(&deep, &opts(), &JsonOptions::default())),
        "Error serializing to JSON: ValueError: Circular reference detected (depth exceeded)"
    );
    let json_mode = SerializeOptions {
        mode: SerMode::Json,
        ..opts()
    };
    assert_eq!(
        failure(any.to_python(&deep, &json_mode)),
        "ValueError: Circular reference detected (depth exceeded)"
    );
    // python mode gives the rest back as it is; a debug build needs more than the 2 MiB of a
    // test thread for that (a release build less than 256 KiB)
    let kept = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(move || {
            let any = SchemaSerializer::new(&j(r#"{"type": "any"}"#), None).unwrap();
            any.to_python(&nested(300), &opts()).unwrap().output == nested(300)
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(kept);
}

#[test]
fn keys_of_the_wrong_kind() {
    let frozen = SchemaSerializer::new(
        &j(r#"{"type": "dict", "keys_schema": {"type": "frozenset", "items_schema": {"type": "int"}},
               "values_schema": {"type": "int"}}"#),
        None,
    )
    .unwrap();
    let value = dict(vec![(Value::FrozenSet(vec![Value::Int(1)]), Value::Int(1))]);
    assert_eq!(
        failure(frozen.to_json(&value, &opts(), &JsonOptions::default())),
        "Error serializing to JSON: TypeError: `frozenset` not valid as object key"
    );

    let tuples = SchemaSerializer::new(
        &j(r#"{"type": "dict", "keys_schema": {"type": "tuple", "items_schema": [{"type": "int"}, {"type": "int"}]},
               "values_schema": {"type": "int"}}"#),
        None,
    )
    .unwrap();
    let out = tuples
        .to_json(
            &dict(vec![("a".into(), Value::Int(3))]),
            &opts(),
            &JsonOptions::default(),
        )
        .unwrap();
    assert_eq!(out.output, r#"{"a":3}"#);
    assert_eq!(
        out.warning.as_deref(),
        Some(
            "Pydantic serializer warnings:\n  PydanticSerializationUnexpectedValue(Expected `tuple[int, int]` - serialized value may not be as expected [input_value='a', input_type=str])"
        )
    );
}

#[test]
fn schemas_missing_what_they_need() {
    // pydantic-core panics on this tuple (docs/DIVERGENCES.md #11)
    let Err(tuple) = SchemaSerializer::new(
        &j(r#"{"type": "tuple", "items_schema": [{"type": "int"}], "variadic_item_index": 3}"#),
        None,
    ) else {
        panic!("an index out of range");
    };
    assert_eq!(
        tuple.to_string(),
        "Error building `tuple` serializer:\n  SchemaError: `variadic_item_index` 3 is out of range for 1 items"
    );
    let Err(model) = SchemaValidator::new(&j(r#"{"type": "model", "cls": "M"}"#), None) else {
        panic!("a model without its schema");
    };
    assert_eq!(
        model.to_string(),
        "Error building \"model\" validator:\n  KeyError: 'schema'"
    );
}

#[test]
fn partial_typed_dicts() {
    let v = SchemaValidator::new(
        &j(r#"{"type": "typed-dict", "fields": {
            "a": {"type": "typed-dict-field", "schema": {"type": "list", "items_schema": {"type": "int"}}},
            "b": {"type": "typed-dict-field", "schema": {"type": "list", "items_schema": {"type": "int"}}}}}"#),
        None,
    )
    .unwrap();
    let partial = ValidateOptions {
        allow_partial: perldantic_core::PartialMode::On,
        ..ValidateOptions::default()
    };
    // errors in the last item of the last field are dropped
    let expected = j(r#"{"a": [1], "b": [1]}"#);
    assert_eq!(
        v.validate_value(&j(r#"{"a": [1], "b": [1, "x"]}"#), &partial)
            .unwrap(),
        expected
    );
    assert_eq!(
        v.validate_json(r#"{"a": [1], "b": [1, "x""#, &partial)
            .unwrap(),
        expected
    );
    // but not elsewhere
    let Err(ValidateError::Validation(e)) = v.validate_json(r#"{"a": [1, "x"], "b": [1"#, &partial)
    else {
        panic!("expected a validation error");
    };
    let errors: Vec<(String, String)> = e
        .errors(&ErrorsOptions::default())
        .into_iter()
        .map(|d| {
            let loc: Vec<String> = d.loc.iter().map(ToString::to_string).collect();
            (d.type_, loc.join("."))
        })
        .collect();
    assert_eq!(errors, [("int_parsing".to_owned(), "a.1".to_owned())]);
}
