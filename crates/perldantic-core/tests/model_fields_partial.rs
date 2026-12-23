//! Partial JSON for model fields. pydantic-core 2.49 keeps every error there, also those at the
//! very end of the input that typed dicts drop.

use perldantic_core::{ErrorsOptions, SchemaValidator, ValidateError, ValidateOptions, Value};

#[test]
fn partial_model_fields_keep_their_errors() {
    let model_fields = SchemaValidator::new(
        &Value::from_json(
            r#"{"type": "model-fields", "fields": {
                "a": {"type": "model-field", "schema": {"type": "list", "items_schema": {"type": "int"}}},
                "b": {"type": "model-field", "schema": {"type": "list", "items_schema": {"type": "int"}}}}}"#,
        )
        .unwrap(),
        None,
    )
    .unwrap();
    let partial = ValidateOptions {
        allow_partial: perldantic_core::PartialMode::On,
        ..ValidateOptions::default()
    };
    for (input, kind, loc) in [
        (r#"{"a": [1], "b": ["x", 1"#, "int_parsing", "b.0"),
        (r#"{"a": [1], "b": [1, "x""#, "int_parsing", "b.1"),
        (r#"{"a": [1, "x"], "b": [1"#, "int_parsing", "a.1"),
        (r#"{"a": [1], "b": "x""#, "list_type", "b"),
    ] {
        let Err(ValidateError::Validation(e)) = model_fields.validate_json(input, &partial) else {
            panic!("{input}: expected a validation error");
        };
        let errors: Vec<(String, String)> = e
            .errors(&ErrorsOptions::default())
            .into_iter()
            .map(|d| {
                let loc: Vec<String> = d.loc.iter().map(ToString::to_string).collect();
                (d.type_, loc.join("."))
            })
            .collect();
        assert_eq!(errors, [(kind.to_owned(), loc.to_owned())], "{input}");
    }
}

/// A call's `extra` overrides the schema's, for model fields and typed dicts, from Python input
/// and from JSON (outcomes from pydantic-core 2.49).
#[test]
fn extra_of_the_call_overrides_the_schema() {
    use perldantic_core::ExtraBehavior;
    let model_fields = SchemaValidator::new(
        &Value::from_json(
            r#"{"type": "model-fields", "extra_behavior": "forbid",
                "fields": {"a": {"type": "model-field", "schema": {"type": "int"}}}}"#,
        )
        .unwrap(),
        None,
    )
    .unwrap();
    let typed_dict = SchemaValidator::new(
        &Value::from_json(
            r#"{"type": "typed-dict", "extra_behavior": "forbid",
                "fields": {"a": {"type": "typed-dict-field", "schema": {"type": "int"}}}}"#,
        )
        .unwrap(),
        None,
    )
    .unwrap();
    let input = r#"{"a": 1, "z": 2}"#;
    let j = |s: &str| Value::from_json(s).unwrap();
    let fields_set = |keys: &[&str]| Value::Set(keys.iter().map(|&k| Value::from(k)).collect());
    for (extra, model_expected, dict_expected) in [
        (
            ExtraBehavior::Ignore,
            Value::Tuple(vec![j(r#"{"a": 1}"#), Value::None, fields_set(&["a"])]),
            j(r#"{"a": 1}"#),
        ),
        (
            ExtraBehavior::Allow,
            Value::Tuple(vec![
                j(r#"{"a": 1}"#),
                j(r#"{"z": 2}"#),
                fields_set(&["a", "z"]),
            ]),
            j(input),
        ),
    ] {
        let options = ValidateOptions {
            extra_behavior: Some(extra),
            ..ValidateOptions::default()
        };
        for (validator, expected) in [
            (&model_fields, &model_expected),
            (&typed_dict, &dict_expected),
        ] {
            assert_eq!(
                &validator.validate_value(&j(input), &options).unwrap(),
                expected,
                "{extra:?}"
            );
            assert_eq!(
                &validator.validate_json(input, &options).unwrap(),
                expected,
                "{extra:?}"
            );
        }
    }
}
