//! `date`, `time`, `datetime` and `timedelta` beyond the recorded cases: the documented
//! divergences for `now_op` and for durations of too many days, and the Python forms of
//! temporal values in errors.

use perldantic_core::{
    ErrorsOptions, SchemaValidator, ValidateError, ValidateOptions, Value, speedate,
};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

fn validate(schema: &str, input: &Value) -> Result<Value, ValidateError> {
    SchemaValidator::new(&j(schema), None)
        .unwrap()
        .validate_value(input, &ValidateOptions::default())
}

#[test]
fn now_op_without_an_offset_compares_in_utc() {
    // docs/DIVERGENCES.md #16: upstream uses the local timezone of the process
    let schema = r#"{"type": "datetime", "now_op": "past"}"#;
    assert!(validate(schema, &j(r#""2000-01-01T00:00:00Z""#)).is_ok());
    let Err(ValidateError::Validation(e)) = validate(schema, &j(r#""2999-01-01T00:00:00Z""#))
    else {
        panic!("expected a validation error");
    };
    assert_eq!(
        e.errors(&ErrorsOptions::default())[0].type_,
        "datetime_past"
    );
}

#[test]
fn outputs_are_temporal_values() {
    assert_eq!(
        validate(r#"{"type": "date"}"#, &j(r#""2022-06-08""#)).unwrap(),
        Value::Date(speedate::Date::parse_str("2022-06-08").unwrap())
    );
    let Value::TimeDelta(d) = validate(r#"{"type": "timedelta"}"#, &j("90")).unwrap() else {
        panic!("expected a timedelta");
    };
    assert_eq!(Value::TimeDelta(d).repr(), "datetime.timedelta(seconds=90)");
}

#[test]
fn errors_show_python_reprs() {
    let time = Value::Time(speedate::Time::parse_str("12:00:00+01:00").unwrap());
    let Err(ValidateError::Validation(e)) = validate(r#"{"type": "date"}"#, &time) else {
        panic!("expected a validation error");
    };
    assert!(
        e.to_string()
            .contains("input_value=datetime.time(12, 0, tzinfo=TzInfo(3600)), input_type=time"),
        "{e}"
    );
}

fn schema_error(schema: &str) -> String {
    match SchemaValidator::new(&j(schema), None) {
        Ok(_) => panic!("expected a schema error"),
        Err(e) => e.to_string(),
    }
}

fn error_type(result: Result<Value, ValidateError>) -> String {
    let Err(ValidateError::Validation(e)) = result else {
        panic!("expected a validation error, got {result:?}");
    };
    e.errors(&ErrorsOptions::default())[0].type_.clone()
}

/// Messages from pydantic-core 2.49.
#[test]
fn datetime_schemas_that_fail_to_build() {
    for (schema, message) in [
        (
            r#"{"type": "datetime", "microseconds_precision": "round"}"#,
            "SchemaError: Invalid `microseconds_precision`, must be one of \"truncate\" or \"error\"",
        ),
        (
            r#"{"type": "datetime", "le": "nope"}"#,
            "ValueError: 'le' must be coercible to a datetime instance",
        ),
        (
            r#"{"type": "datetime", "now_op": "sometime"}"#,
            "SchemaError: Invalid now_op \"sometime\"",
        ),
        (
            r#"{"type": "datetime", "tz_constraint": "local"}"#,
            "SchemaError: Invalid tz_constraint \"local\"",
        ),
    ] {
        assert_eq!(
            schema_error(schema),
            format!("Error building \"datetime\" validator:\n  {message}"),
            "{schema}"
        );
    }
}

#[test]
fn constraints_that_are_no_value_of_the_type() {
    for (kind, key, name) in [
        ("date", "le", "date"),
        ("time", "gt", "time"),
        ("timedelta", "ge", "timedelta"),
        ("decimal", "le", "Decimal"),
    ] {
        assert_eq!(
            schema_error(&format!(r#"{{"type": "{kind}", "{key}": "nope"}}"#)),
            format!(
                "Error building \"{kind}\" validator:\n  ValueError: '{key}' must be coercible to a {name} instance"
            )
        );
    }
}

#[test]
fn datetimes_against_now_and_a_fixed_offset() {
    let future = r#"{"type": "datetime", "now_op": "future"}"#;
    assert_eq!(
        error_type(validate(future, &j(r#""2000-01-01T00:00:00Z""#))),
        "datetime_future"
    );
    assert!(validate(future, &j(r#""2999-01-01T00:00:00Z""#)).is_ok());
    let past_here = r#"{"type": "datetime", "now_op": "past", "now_utc_offset": 3600}"#;
    assert!(validate(past_here, &j(r#""2000-01-01T00:00:00""#)).is_ok());

    let offset = r#"{"type": "datetime", "tz_constraint": 3600}"#;
    assert!(validate(offset, &j(r#""2022-01-01T00:00:00+01:00""#)).is_ok());
    assert_eq!(
        error_type(validate(offset, &j(r#""2022-01-01T00:00:00Z""#))),
        "timezone_offset"
    );
}

#[test]
fn durations_of_too_many_days_are_errors_whatever_the_input_type() {
    // docs/DIVERGENCES.md #25: upstream wraps the day count of an integer around 2^32, so
    // 86400 * 2^32 seconds become timedelta(0); a float of the same value is an error
    let too_long = 86_400_i64 << 32;
    for input in [
        Value::Int(too_long),
        Value::Int(too_long + 5),
        Value::Int(-too_long),
        j(&too_long.to_string()),
        Value::Float(86_400.0 * 2f64.powi(32)),
    ] {
        let Err(ValidateError::Validation(e)) = validate(r#"{"type": "timedelta"}"#, &input) else {
            panic!("expected a validation error for {input:?}");
        };
        let error = &e.errors(&ErrorsOptions::default())[0];
        assert_eq!(error.type_, "time_delta_parsing");
        assert_eq!(
            error.msg,
            "Input should be a valid timedelta, durations may not exceed 999,999,999 days"
        );
    }
    // the largest duration still validates
    let Value::TimeDelta(d) = validate(
        r#"{"type": "timedelta"}"#,
        &Value::Int(999_999_999 * 86_400),
    )
    .unwrap() else {
        panic!("expected a timedelta");
    };
    assert_eq!(
        Value::TimeDelta(d).repr(),
        "datetime.timedelta(days=999999999)"
    );
}
