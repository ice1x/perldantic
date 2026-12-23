//! `serialization_exclude_if`: a host function that leaves a field out of the output when it
//! returns true for the field's value. Outcomes follow pydantic-core 2.49.

use std::fmt;
use std::sync::Arc;

use perldantic_core::{
    CoreError, Dict, Function, HostCall, HostError, HostFunction, JsonOptions, Model,
    SchemaSerializer, SerializeError, SerializeOptions, Value,
};

type Body = dyn Fn(&Value) -> Result<Value, HostError> + Send + Sync;

/// A predicate of the host, called with the field's value.
struct Predicate(Box<Body>);

impl fmt::Debug for Predicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Predicate")
    }
}

impl HostFunction for Predicate {
    fn name(&self) -> &'static str {
        "predicate"
    }

    fn call(&self, call: HostCall<'_>) -> Result<Value, HostError> {
        match call {
            HostCall::Call { args, kwargs } => {
                assert!(kwargs.is_empty(), "called with the value alone");
                let [value] = args.as_slice() else {
                    panic!("one argument: {args:?}");
                };
                (self.0)(value)
            }
            HostCall::Property { model, name } => {
                // the getter of the computed field `area`: width * height
                assert_eq!(name, "area");
                let Value::Model(model) = model else {
                    panic!("a model");
                };
                let get = |key: &str| model.fields.get_str(key).cloned();
                match (get("width"), get("height")) {
                    (Some(Value::Int(w)), Some(Value::Int(h))) => Ok(Value::Int(w * h)),
                    other => panic!("{other:?}"),
                }
            }
            _ => panic!("a predicate"),
        }
    }
}

fn predicate(body: impl Fn(&Value) -> Result<Value, HostError> + Send + Sync + 'static) -> Value {
    Value::Function(Function::new(Predicate(Box::new(body))))
}

/// True for integers above `limit`.
fn above(limit: i64) -> Value {
    predicate(move |value| match value {
        Value::Int(i) => Ok(Value::Bool(*i > limit)),
        other => panic!("{other:?}"),
    })
}

/// A predicate that must not be called.
fn never() -> Value {
    predicate(|value| panic!("called with {value:?}"))
}

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

fn dict(pairs: &[(&str, Value)]) -> Dict {
    let mut dict = Dict::new();
    for (k, v) in pairs {
        dict.insert((*k).into(), v.clone());
    }
    dict
}

/// A typed dict with the int fields `a` (excluded if `exclude_if` says so) and `b`.
fn typed_dict(exclude_if: Value, a_schema: &str) -> SchemaSerializer {
    let a = dict(&[
        ("type", "typed-dict-field".into()),
        ("schema", j(a_schema)),
        ("serialization_exclude_if", exclude_if),
    ]);
    let b = j(r#"{"type": "typed-dict-field", "schema": {"type": "int"}}"#);
    let schema = dict(&[
        ("type", "typed-dict".into()),
        (
            "fields",
            Value::Dict(dict(&[("a", Value::Dict(a)), ("b", b)])),
        ),
    ]);
    SchemaSerializer::new(&Value::Dict(schema), None).unwrap()
}

fn opts() -> SerializeOptions {
    SerializeOptions::default()
}

fn python(s: &SchemaSerializer, value: &Value, options: &SerializeOptions) -> Value {
    s.to_python(value, options).unwrap().output
}

fn json(s: &SchemaSerializer, value: &Value) -> String {
    let out = s.to_json(value, &opts(), &JsonOptions::default()).unwrap();
    out.output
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

#[test]
fn typed_dict_fields_are_left_out_when_the_function_says_so() {
    let s = typed_dict(above(1), r#"{"type": "int"}"#);
    assert_eq!(
        python(&s, &j(r#"{"a": 1, "b": 2}"#), &opts()),
        j(r#"{"a": 1, "b": 2}"#)
    );
    assert_eq!(
        python(&s, &j(r#"{"a": 2, "b": 2}"#), &opts()),
        j(r#"{"b": 2}"#)
    );
    assert_eq!(json(&s, &j(r#"{"a": 1, "b": 2}"#)), r#"{"a":1,"b":2}"#);
    assert_eq!(json(&s, &j(r#"{"a": 2, "b": 2}"#)), r#"{"b":2}"#);
}

#[test]
fn the_function_must_return_a_bool() {
    for (returned, message) in [
        (
            Value::Int(1),
            "TypeError: 'int' object is not an instance of 'bool'",
        ),
        (
            Value::List(vec![]),
            "TypeError: 'list' object is not an instance of 'bool'",
        ),
        (
            Value::None,
            "TypeError: 'None' is not an instance of 'bool'",
        ),
    ] {
        let s = typed_dict(
            predicate(move |_| Ok(returned.clone())),
            r#"{"type": "int"}"#,
        );
        let value = j(r#"{"a": 1, "b": 2}"#);
        assert_eq!(failure(s.to_python(&value, &opts())), message);
        assert_eq!(
            failure(s.to_json(&value, &opts(), &JsonOptions::default())),
            format!("Error serializing to JSON: {message}")
        );
    }
}

#[test]
fn what_the_function_raises_is_raised() {
    let s = typed_dict(
        predicate(|_| Err(HostError::Value("nope".into()))),
        r#"{"type": "int"}"#,
    );
    let value = j(r#"{"a": 1, "b": 2}"#);
    assert_eq!(failure(s.to_python(&value, &opts())), "ValueError: nope");
    assert_eq!(
        failure(s.to_json(&value, &opts(), &JsonOptions::default())),
        "Error serializing to JSON: ValueError: nope"
    );
}

#[test]
fn other_exclusions_come_first_except_defaults() {
    let nullable = r#"{"type": "nullable", "schema": {"type": "int"}}"#;
    let s = typed_dict(never(), nullable);
    let none = SerializeOptions {
        exclude_none: true,
        ..opts()
    };
    assert_eq!(
        python(&s, &j(r#"{"a": null, "b": 2}"#), &none),
        j(r#"{"b": 2}"#)
    );
    let only_b = SerializeOptions {
        include: Some(Value::Set(vec!["b".into()])),
        ..opts()
    };
    assert_eq!(
        python(&s, &j(r#"{"a": 1, "b": 2}"#), &only_b),
        j(r#"{"b": 2}"#)
    );

    // pydantic-core asks the function before it compares with the default
    let s = typed_dict(
        predicate(|_| Err(HostError::Value("asked".into()))),
        r#"{"type": "default", "schema": {"type": "int"}, "default": 1}"#,
    );
    let defaults = SerializeOptions {
        exclude_defaults: true,
        ..opts()
    };
    assert_eq!(
        failure(s.to_python(&j(r#"{"a": 1, "b": 2}"#), &defaults)),
        "ValueError: asked"
    );
}

#[test]
fn only_functions_and_none_are_accepted() {
    let s = typed_dict(Value::None, r#"{"type": "int"}"#);
    assert_eq!(
        python(&s, &j(r#"{"a": 5, "b": 2}"#), &opts()),
        j(r#"{"a": 5, "b": 2}"#)
    );
    // pydantic-core fails when it calls it; the port refuses it when building
    let a = dict(&[
        ("type", "typed-dict-field".into()),
        ("schema", j(r#"{"type": "int"}"#)),
        ("serialization_exclude_if", Value::Int(1)),
    ]);
    let schema = dict(&[
        ("type", "typed-dict".into()),
        ("fields", Value::Dict(dict(&[("a", Value::Dict(a))]))),
    ]);
    let Err(e) = SchemaSerializer::new(&Value::Dict(schema), None) else {
        panic!("expected a schema error");
    };
    assert_eq!(
        e,
        CoreError::Schema(
            "Error building `typed-dict` serializer:\n  TypeError: 'int' object is not callable"
                .into()
        )
    );
}

/// A model with `width` (left out when 0), `height` and the computed `area` (left out above
/// 10).
fn model_serializer() -> SchemaSerializer {
    let width = dict(&[
        ("type", "model-field".into()),
        ("schema", j(r#"{"type": "int"}"#)),
        (
            "serialization_exclude_if",
            predicate(|v| Ok(Value::Bool(*v == Value::Int(0)))),
        ),
    ]);
    let height = j(r#"{"type": "model-field", "schema": {"type": "int"}}"#);
    let area = dict(&[
        ("type", "computed-field".into()),
        ("property_name", "area".into()),
        ("return_schema", j(r#"{"type": "int"}"#)),
        ("function", above(10)),
        ("serialization_exclude_if", above(10)),
    ]);
    let fields = dict(&[
        ("type", "model-fields".into()),
        (
            "fields",
            Value::Dict(dict(&[("width", Value::Dict(width)), ("height", height)])),
        ),
        ("computed_fields", Value::List(vec![Value::Dict(area)])),
    ]);
    let schema = dict(&[
        ("type", "model".into()),
        ("cls", "Rect".into()),
        ("schema", Value::Dict(fields)),
    ]);
    SchemaSerializer::new(&Value::Dict(schema), None).unwrap()
}

fn rect(width: i64, height: i64) -> Value {
    Value::Model(Arc::new(Model {
        class: "Rect".into(),
        fields: dict(&[("width", Value::Int(width)), ("height", Value::Int(height))]),
        fields_set: vec!["width".into(), "height".into()],
        extra: None,
    }))
}

#[test]
fn model_fields_and_computed_fields() {
    let s = model_serializer();
    assert_eq!(
        python(&s, &rect(2, 3), &opts()),
        j(r#"{"width": 2, "height": 3, "area": 6}"#)
    );
    assert_eq!(
        python(&s, &rect(4, 3), &opts()),
        j(r#"{"width": 4, "height": 3}"#)
    );
    assert_eq!(json(&s, &rect(0, 3)), r#"{"height":3,"area":0}"#);
}
