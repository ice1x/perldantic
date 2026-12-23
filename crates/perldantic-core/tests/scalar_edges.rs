//! Edges of decimal, literal, datetime and inferred keys the recorded cases do not reach.
//! Outcomes follow pydantic-core 2.49.

use perldantic_core::{
    Decimal, Dict, JsonOptions, SchemaSerializer, SchemaValidator, SerializeOptions,
    ValidateOptions, Value, speedate,
};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

#[test]
fn decimals_that_cannot_be_inf_or_nan_with_digit_limits() {
    for limit in [r#""max_digits": 3"#, r#""decimal_places": 3"#] {
        let schema = format!(r#"{{"type": "decimal", "allow_inf_nan": true, {limit}}}"#);
        assert_eq!(
            SchemaValidator::new(&j(&schema), None)
                .err()
                .unwrap()
                .to_string(),
            "Error building \"decimal\" validator:\n  ValueError: allow_inf_nan=True cannot be used with max_digits or decimal_places",
            "{limit}"
        );
    }
}

#[test]
fn false_as_a_literal() {
    let lax = ValidateOptions::default();
    // False is told apart from 0, which equals it in Python
    let with_zero = SchemaValidator::new(
        &j(r#"{"type": "literal", "expected": [true, false, 0]}"#),
        None,
    )
    .unwrap();
    assert_eq!(
        with_zero.validate_value(&Value::Bool(false), &lax).unwrap(),
        Value::Bool(false)
    );
    let only_false =
        SchemaValidator::new(&j(r#"{"type": "literal", "expected": [false]}"#), None).unwrap();
    assert_eq!(
        only_false.validate_json("false", &lax).unwrap(),
        Value::Bool(false)
    );
}

#[test]
fn literal_serializers() {
    assert_eq!(
        SchemaSerializer::new(&j(r#"{"type": "literal", "expected": []}"#), None)
            .err()
            .unwrap()
            .to_string(),
        "Error building `literal` serializer:\n  SchemaError: `expected` should have length > 0"
    );
    let literal =
        SchemaSerializer::new(&j(r#"{"type": "literal", "expected": [1, "a"]}"#), None).unwrap();
    // values outside the literal are inferred, and pydantic-core does not warn
    for (value, json) in [
        (Value::Int(1), "1"),
        ("a".into(), r#""a""#),
        (Value::Float(2.5), "2.5"),
    ] {
        let out = literal
            .to_json(
                &value,
                &SerializeOptions::default(),
                &JsonOptions::default(),
            )
            .unwrap();
        assert_eq!(out.output, json);
        assert_eq!(out.warning, None);
    }
}

#[test]
fn inferred_json_keys() {
    let any = SchemaSerializer::new(&j(r#"{"type": "any"}"#), None).unwrap();
    let mut keys = Dict::new();
    keys.insert(Value::None, Value::Int(1));
    keys.insert(
        Value::Date(speedate::Date {
            year: 2020,
            month: 1,
            day: 2,
        }),
        Value::Int(2),
    );
    keys.insert(
        Value::Decimal(Box::new(Decimal::parse("1.5").unwrap())),
        Value::Int(3),
    );
    let out = any
        .to_json(
            &Value::Dict(keys),
            &SerializeOptions::default(),
            &JsonOptions::default(),
        )
        .unwrap();
    assert_eq!(out.output, r#"{"None":1,"2020-01-02":2,"1.5":3}"#);
}

fn first_error(result: Result<Value, perldantic_core::ValidateError>) -> (String, String) {
    match result {
        Err(perldantic_core::ValidateError::Validation(e)) => {
            let d = e
                .errors(&perldantic_core::ErrorsOptions::default())
                .remove(0);
            (d.type_, d.msg)
        }
        Err(perldantic_core::ValidateError::Core(e)) => {
            (e.kind().python_name().to_owned(), e.to_string())
        }
        other => panic!("expected an error, got {other:?}"),
    }
}

#[test]
fn json_input_edges() {
    let lax = ValidateOptions::default();
    let validator = |schema: &str, config: Option<&str>| {
        SchemaValidator::new(&j(schema), config.map(j).as_ref()).unwrap()
    };
    let big = "123456789012345678901234567890";
    for strict in ["false", "true"] {
        let decimal = validator(
            &format!(r#"{{"type": "decimal", "strict": {strict}}}"#),
            None,
        );
        assert_eq!(
            decimal.validate_json(big, &lax).unwrap(),
            Value::Decimal(Box::new(Decimal::parse(big).unwrap()))
        );
    }
    // a decimal as a (sign, digits, exponent) tuple, and Python's ValueError for a bad one
    let decimal = validator(r#"{"type": "decimal"}"#, None);
    assert_eq!(
        decimal.validate_json("[0, [1, 2], -1]", &lax).unwrap(),
        Value::Decimal(Box::new(Decimal::parse("1.2").unwrap()))
    );
    for (tuple, message) in [
        (
            r#"[0, [1, 2], "x"]"#,
            "string argument in the third position must be 'F', 'n' or 'N'",
        ),
        (
            r#"[0, [1, 2], "nan"]"#,
            "string argument in the third position must be 'F', 'n' or 'N'",
        ),
        ("[0, [1, 2], 1.5]", "exponent must be an integer"),
        ("[0, [1, 2], null]", "exponent must be an integer"),
        (
            "[2, [1], 0]",
            "sign must be an integer with the value 0 or 1",
        ),
        (
            r#"["0", [1], 0]"#,
            "sign must be an integer with the value 0 or 1",
        ),
        ("[0, [10], 0]", "coefficient must be a tuple of digits"),
        ("[0, [-1], 0]", "coefficient must be a tuple of digits"),
        (r#"[0, "12", 0]"#, "coefficient must be a tuple of digits"),
    ] {
        assert_eq!(
            first_error(decimal.validate_json(tuple, &lax)),
            ("ValueError".to_owned(), message.to_owned()),
            "{tuple}"
        );
    }
    assert_eq!(
        decimal.validate_json("[true, [1], 0]", &lax).unwrap(),
        Value::Decimal(Box::new(Decimal::parse("-1").unwrap()))
    );
    let infinity = r#"[1, [], "F"]"#;
    assert_eq!(
        first_error(decimal.validate_json(infinity, &lax)),
        (
            "finite_number".to_owned(),
            "Input should be a finite number".to_owned()
        )
    );
    let inf_nan = validator(r#"{"type": "decimal", "allow_inf_nan": true}"#, None);
    assert_eq!(
        inf_nan.validate_json(infinity, &lax).unwrap(),
        Value::Decimal(Box::new(Decimal::parse("-Infinity").unwrap()))
    );

    let arguments = validator(
        r#"{"type": "arguments", "arguments_schema": [{"name": "a", "schema": {"type": "int"}}]}"#,
        None,
    );
    assert_eq!(
        first_error(arguments.validate_json("5", &lax)),
        (
            "arguments_type".to_owned(),
            "Arguments must be an array or an object".to_owned()
        )
    );

    let strict_dict = validator(
        r#"{"type": "dict", "keys_schema": {"type": "str"}, "values_schema": {"type": "int"}, "strict": true}"#,
        None,
    );
    assert_eq!(
        strict_dict.validate_json(r#"{"a": 1}"#, &lax).unwrap(),
        j(r#"{"a": 1}"#)
    );
    assert_eq!(
        first_error(strict_dict.validate_json("[1]", &lax)),
        (
            "dict_type".to_owned(),
            "Input should be an object".to_owned()
        )
    );

    for (mode, input, message) in [
        (
            "base64",
            r#""!!""#,
            "Data should be valid base64: Invalid symbol 33, offset 0.",
        ),
        (
            "hex",
            r#""zz""#,
            "Data should be valid hex: Invalid character 'z' at position 0",
        ),
    ] {
        let bytes = validator(
            r#"{"type": "bytes"}"#,
            Some(&format!(r#"{{"val_json_bytes": "{mode}"}}"#)),
        );
        assert_eq!(
            first_error(bytes.validate_json(input, &lax)),
            ("bytes_invalid_encoding".to_owned(), message.to_owned()),
            "{mode}"
        );
    }
}
