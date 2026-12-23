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
