//! Filters whose parts are of the wrong type, schemas of fields that cannot be built, and partial
//! input whose errors stay. Outcomes follow pydantic-core 2.49.

use perldantic_core::{
    Dict, ErrorsOptions, SchemaSerializer, SchemaValidator, SerializeError, SerializeOptions,
    ValidateError, ValidateOptions, Value,
};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

fn filter(pairs: Vec<(&str, Value)>) -> Value {
    Value::Dict(
        pairs
            .into_iter()
            .map(|(k, v)| (Value::from(k), v))
            .collect::<Dict>(),
    )
}

fn type_error<T: std::fmt::Debug>(result: Result<T, SerializeError>) -> String {
    match result {
        Err(SerializeError::Core(e)) => format!("{}: {e}", e.kind().python_name()),
        other => panic!("expected a core error, got {other:?}"),
    }
}

#[test]
fn filter_parts_of_the_wrong_type() {
    let dicts = SchemaSerializer::new(
        &j(r#"{"type": "dict", "keys_schema": {"type": "str"},
               "values_schema": {"type": "dict", "keys_schema": {"type": "str"}, "values_schema": {"type": "int"}}}"#),
        None,
    )
    .unwrap();
    let value = j(r#"{"a": {"x": 1, "y": 2}, "b": {"x": 3}}"#);
    let include = |filter: Value| {
        dicts.to_python(
            &value,
            &SerializeOptions {
                include: Some(filter),
                ..SerializeOptions::default()
            },
        )
    };
    let set_x = || Value::Set(vec!["x".into()]);
    let all_of_the_wrong_type = "TypeError: '__all__' key of `include` and `exclude` must be of type `dict[str | int, <recursive> | ...] | set[str | int | ...]`";
    assert_eq!(
        type_error(include(filter(vec![
            ("__all__", Value::Int(5)),
            ("a", set_x())
        ]))),
        all_of_the_wrong_type
    );
    let excluded = dicts.to_python(
        &value,
        &SerializeOptions {
            exclude: Some(filter(vec![("__all__", Value::Int(5)), ("a", set_x())])),
            ..SerializeOptions::default()
        },
    );
    assert_eq!(type_error(excluded), all_of_the_wrong_type);
    assert_eq!(
        type_error(include(filter(vec![("a", Value::Int(5))]))),
        "TypeError: `include` argument must be a set or dict."
    );
    // merged with `__all__`, an item filter of the wrong type gets the general message
    assert_eq!(
        type_error(include(filter(vec![
            ("__all__", j(r#"{"x": true}"#)),
            ("a", Value::Int(5))
        ]))),
        "TypeError: `include` and `exclude` must be of type `dict[str | int, <recursive> | ...] | set[str | int | ...]`"
    );
    // a set under `__all__` merged with an item's dict: the item's keys come in too
    assert_eq!(
        include(filter(vec![
            ("__all__", set_x()),
            ("a", j(r#"{"y": true}"#))
        ]))
        .unwrap()
        .output,
        value
    );
}

#[test]
fn schemas_of_fields_that_cannot_be_built() {
    for schema in [
        r#"{"type": "model-fields", "fields": {}, "extras_keys_schema": {"type": "int"}}"#,
        r#"{"type": "model-fields", "fields": {}, "extra_behavior": "forbid", "extras_keys_schema": {"type": "int"}}"#,
    ] {
        assert_eq!(
            SchemaValidator::new(&j(schema), None)
                .err()
                .unwrap()
                .to_string(),
            "Error building \"model-fields\" validator:\n  SchemaError: extras_keys_schema can only be used if extra_behavior=allow",
            "{schema}"
        );
    }
    let field = |schema: &str| {
        let fields = format!(
            r#"{{"type": "model-fields", "fields": {{"a": {{"type": "model-field", "schema": {schema}}}}}}}"#
        );
        SchemaSerializer::new(&j(&fields), None)
            .err()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        field(r#"{"type": "list", "items_schema": {"type": "int"}, "serialization": 5}"#),
        "Error building `model-fields` serializer:\n  SchemaError: Field `a`:\n  TypeError: 'int' object is not an instance of 'dict'"
    );
    assert_eq!(
        field(r#"{"type": "nope"}"#),
        "Error building `model-fields` serializer:\n  SchemaError: Field `a`:\n  SchemaError: Unknown serialization schema type: `nope`"
    );
}

/// Partial JSON drops only errors at the very end of the input: those of the last item of the
/// last field.
#[test]
fn partial_errors_that_stay() {
    let typed_dict = SchemaValidator::new(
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
    let errors = |input: &str| match typed_dict.validate_json(input, &partial) {
        Err(ValidateError::Validation(e)) => e
            .errors(&ErrorsOptions::default())
            .into_iter()
            .map(|d| {
                let loc: Vec<String> = d.loc.iter().map(ToString::to_string).collect();
                (d.type_, loc.join("."))
            })
            .collect::<Vec<_>>(),
        other => panic!("expected a validation error, got {other:?}"),
    };
    let error = |kind: &str, loc: &str| vec![(kind.to_owned(), loc.to_owned())];
    assert_eq!(
        errors(r#"{"a": [1], "b": ["x", 1"#),
        error("int_parsing", "b.0")
    );
    assert_eq!(
        errors(r#"{"a": [1], "b": ["x", 1]"#),
        error("int_parsing", "b.0")
    );
    assert_eq!(errors(r#"{"a": [1], "b": "x""#), error("list_type", "b"));
    assert_eq!(
        typed_dict
            .validate_json(r#"{"a": [1], "b": [1, "x""#, &partial)
            .unwrap(),
        j(r#"{"a": [1], "b": [1]}"#)
    );
}
