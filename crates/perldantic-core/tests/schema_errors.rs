//! Errors of schemas that cannot be built, beyond the recorded cases (which record only
//! validation and serialization). Messages from pydantic-core 2.49.

use perldantic_core::{SchemaSerializer, SchemaValidator, Value};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

fn validator_error(schema: &str) -> String {
    match SchemaValidator::new(&j(schema), None) {
        Ok(_) => "OK".to_owned(),
        Err(e) => e.to_string(),
    }
}

fn serializer_error(schema: &str) -> String {
    match SchemaSerializer::new(&j(schema), None) {
        Ok(_) => "OK".to_owned(),
        Err(e) => e.to_string(),
    }
}

/// Validators whose schemas cannot be built, and what pydantic-core 2.49 says.
#[test]
fn validator_schemas() {
    for (schema, message) in [
        // pyo3's errors for values of the wrong type
        (
            r#"{"type": "list", "items_schema": 5}"#,
            "Error building \"list\" validator:\n  TypeError: 'int' object is not an instance of 'dict'",
        ),
        (
            r#"{"type": "list", "items_schema": null}"#,
            "Error building \"list\" validator:\n  TypeError: 'None' is not an instance of 'dict'",
        ),
        (
            r#"{"type": "int", "strict": "yes"}"#,
            "Error building \"int\" validator:\n  TypeError: 'str' object is not an instance of 'bool'",
        ),
        (
            r#"{"type": "str", "strip_whitespace": null}"#,
            "Error building \"str\" validator:\n  TypeError: 'None' is not an instance of 'bool'",
        ),
        (
            r#"{"type": "str", "min_length": "x"}"#,
            "Error building \"str\" validator:\n  TypeError: 'str' object cannot be interpreted as an integer",
        ),
        (
            r#"{"type": "str", "min_length": null}"#,
            "Error building \"str\" validator:\n  TypeError: 'NoneType' object cannot be interpreted as an integer",
        ),
        (
            r#"{"type": "list", "items_schema": {"type": "int"}, "max_length": 1.5}"#,
            "Error building \"list\" validator:\n  TypeError: 'float' object cannot be interpreted as an integer",
        ),
        (
            r#"{"type": "str", "max_length": -1}"#,
            "Error building \"str\" validator:\n  OverflowError: can't convert negative int to unsigned",
        ),
        (
            r#"{"type": "str", "max_length": 1000000000000000000000000000000}"#,
            "Error building \"str\" validator:\n  OverflowError: int too big to convert",
        ),
        (
            r#"{"type": "datetime", "now_op": "past", "now_utc_offset": 1000000000000000000000000000000}"#,
            "Error building \"datetime\" validator:\n  OverflowError: Python int too large to convert to C long",
        ),
        (
            r#"{"type": "datetime", "now_op": "past", "now_utc_offset": "x"}"#,
            "Error building \"datetime\" validator:\n  TypeError: 'str' object cannot be interpreted as an integer",
        ),
        (
            r#"{"type": "float", "gt": null}"#,
            "Error building \"float\" validator:\n  TypeError: must be real number, not NoneType",
        ),
        (
            r#"{"type": "float", "allow_inf_nan": 1}"#,
            "Error building \"float\" validator:\n  TypeError: 'int' object is not an instance of 'bool'",
        ),
        (
            r#"{"type": "literal", "expected": 5}"#,
            "Error building \"literal\" validator:\n  TypeError: 'int' object is not an instance of 'list'",
        ),
        (
            r#"{"type": "union", "choices": 5}"#,
            "Error building \"union\" validator:\n  TypeError: 'int' object is not an instance of 'list'",
        ),
        (
            r#"{"type": "model-fields", "fields": []}"#,
            "Error building \"model-fields\" validator:\n  TypeError: 'list' object is not an instance of 'dict'",
        ),
        // parts of particular schemas
        (
            r#"{"type": "arguments", "arguments_schema": [1]}"#,
            "Error building \"arguments\" validator:\n  TypeError: 'int' object is not an instance of 'dict'",
        ),
        (
            r#"{"type": "arguments", "arguments_schema": [null]}"#,
            "Error building \"arguments\" validator:\n  TypeError: 'None' is not an instance of 'dict'",
        ),
        (
            r#"{"type": "function-plain", "function": null}"#,
            "Error building \"function-plain\" validator:\n  TypeError: 'None' is not an instance of 'dict'",
        ),
        (
            r#"{"type": "function-before", "schema": {"type": "int"}}"#,
            "Error building \"function-before\" validator:\n  KeyError: 'function'",
        ),
        (
            r#"{"type": "url", "default_port": 70000}"#,
            "Error building \"url\" validator:\n  OverflowError: out of range integral type conversion attempted",
        ),
        (
            r#"{"type": "multi-host-url", "default_host": "a,b"}"#,
            "Error building \"multi-host-url\" validator:\n  SchemaError: default_host cannot contain a comma, see pydantic-core#326",
        ),
        (
            r#"{"type": "url", "allowed_schemes": []}"#,
            "Error building \"url\" validator:\n  SchemaError: `allowed_schemes` should have length > 0",
        ),
        (
            r#"{"type": "url", "allowed_schemes": [1]}"#,
            "Error building \"url\" validator:\n  TypeError: 'int' object is not an instance of 'str'",
        ),
        (
            r#"{"type": "multi-host-url", "allowed_schemes": []}"#,
            "Error building \"multi-host-url\" validator:\n  SchemaError: `allowed_schemes` should have length > 0",
        ),
    ] {
        assert_eq!(validator_error(schema), message, "{schema}");
    }
    // Python's bool is an int, and a comma is fine in a single host
    for schema in [
        r#"{"type": "str", "max_length": true}"#,
        r#"{"type": "float", "gt": true}"#,
        r#"{"type": "url", "default_host": "a,b"}"#,
    ] {
        assert_eq!(validator_error(schema), "OK", "{schema}");
    }
}

#[test]
fn serializer_schemas() {
    for (schema, message) in [
        (
            r#"{"type": "union", "choices": []}"#,
            "Error building `union` serializer:\n  SchemaError: One or more union choices required",
        ),
        (
            r#"{"type": "enum", "cls": "E", "members": [], "sub_type": "list"}"#,
            "Error building `enum` serializer:\n  SchemaError: `sub_type` must be one of: 'int', 'str', 'float' or None",
        ),
    ] {
        assert_eq!(serializer_error(schema), message, "{schema}");
    }
    assert_eq!(
        serializer_error(r#"{"type": "enum", "cls": "E", "members": [], "sub_type": "float"}"#),
        "OK"
    );
}

/// Values the schema or config holds of the wrong type, read through `Option` or as text.
#[test]
fn optional_values_and_text() {
    let config_error =
        |schema: &str, config: &str| match SchemaValidator::new(&j(schema), Some(&j(config))) {
            Ok(_) => "OK".to_owned(),
            Err(e) => e.to_string(),
        };
    for (schema, message) in [
        (
            r#"{"type": "int", "strict": null}"#,
            "Error building \"int\" validator:\n  TypeError: 'None' is not an instance of 'bool'",
        ),
        (
            r#"{"type": "str", "pattern": "a", "regex_engine": 5}"#,
            "Error building \"str\" validator:\n  TypeError: 'int' object is not an instance of 'str'",
        ),
        // Python's bool is an int
        (
            r#"{"type": "datetime", "now_op": "past", "now_utc_offset": true}"#,
            "OK",
        ),
    ] {
        assert_eq!(validator_error(schema), message, "{schema}");
    }
    for (config, message) in [
        (
            r#"{"strict": null}"#,
            "Error building \"int\" validator:\n  TypeError: 'None' is not an instance of 'bool'",
        ),
        // pydantic-core takes it and panics when it formats an error (docs/DIVERGENCES.md #11)
        (
            r#"{"title": 5}"#,
            "'int' object is not an instance of 'str'",
        ),
    ] {
        assert_eq!(
            config_error(r#"{"type": "int"}"#, config),
            message,
            "{config}"
        );
    }
    assert_eq!(
        config_error(r#"{"type": "str"}"#, r#"{"str_max_length": null}"#),
        "Error building \"str\" validator:\n  TypeError: 'NoneType' object cannot be interpreted as an integer"
    );
}
