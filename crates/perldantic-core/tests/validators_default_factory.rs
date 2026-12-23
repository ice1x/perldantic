//! `default_factory`: a host function that makes the default, called with nothing or, with
//! `default_factory_takes_data`, with the data validated so far. Outcomes follow
//! pydantic-core 2.49.

use std::fmt;
use std::sync::{Arc, Mutex};

use perldantic_core::{
    CoreError, Dict, ErrorsOptions, Function, HostCall, HostError, HostFunction, JsonOptions,
    SchemaSerializer, SchemaValidator, SerializeOptions, ValidateError, ValidateOptions, Value,
};

type Body = dyn Fn(Vec<Value>) -> Result<Value, HostError> + Send + Sync;

/// A factory of the host, backed by a Rust closure; it records what it was called with.
struct Factory {
    body: Box<Body>,
    calls: Arc<Mutex<Vec<Vec<Value>>>>,
}

impl fmt::Debug for Factory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Factory")
    }
}

impl HostFunction for Factory {
    fn name(&self) -> &'static str {
        "factory"
    }

    fn call(&self, call: HostCall<'_>) -> Result<Value, HostError> {
        let HostCall::Call { args, kwargs } = call else {
            panic!("a called function");
        };
        assert!(kwargs.is_empty());
        self.calls.lock().unwrap().push(args.clone());
        (self.body)(args)
    }
}

/// A factory and the record of its calls.
fn factory(
    body: impl Fn(Vec<Value>) -> Result<Value, HostError> + Send + Sync + 'static,
) -> (Value, Arc<Mutex<Vec<Vec<Value>>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let function = Function::new(Factory {
        body: Box::new(body),
        calls: Arc::clone(&calls),
    });
    (Value::Function(function), calls)
}

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

/// A `default` schema over `inner` with `factory` and the given options.
fn with_factory(inner: &str, factory: Value, options: &[(&str, Value)]) -> Value {
    let Value::Dict(mut schema) = j(&format!(r#"{{"type": "default", "schema": {inner}}}"#)) else {
        unreachable!()
    };
    schema.insert("default_factory".into(), factory);
    for (k, v) in options {
        schema.insert((*k).into(), v.clone());
    }
    Value::Dict(schema)
}

/// A typed dict of the given fields.
fn typed_dict(fields: Vec<(&str, Value)>) -> Value {
    let mut out = Dict::new();
    for (name, schema) in fields {
        let mut field = Dict::new();
        field.insert("type".into(), "typed-dict-field".into());
        field.insert("schema".into(), schema);
        out.insert(name.into(), Value::Dict(field));
    }
    let mut schema = Dict::new();
    schema.insert("type".into(), "typed-dict".into());
    schema.insert("fields".into(), Value::Dict(out));
    Value::Dict(schema)
}

fn validate(schema: &Value, input: &str) -> Result<Value, ValidateError> {
    SchemaValidator::new(schema, None)
        .unwrap()
        .validate_value(&j(input), &ValidateOptions::default())
}

/// `(type, loc)` of each error.
fn errors(result: Result<Value, ValidateError>) -> Vec<(String, String)> {
    let Err(ValidateError::Validation(e)) = result else {
        panic!("expected a validation error, got {result:?}");
    };
    e.errors(&ErrorsOptions::default())
        .into_iter()
        .map(|d| {
            let loc: Vec<String> = d.loc.iter().map(ToString::to_string).collect();
            (d.type_, loc.join("."))
        })
        .collect()
}

fn doubled_a(args: Vec<Value>) -> Result<Value, HostError> {
    let [Value::Dict(data)] = args.as_slice() else {
        panic!("the validated data: {args:?}");
    };
    match data.get_str("a") {
        Some(Value::Int(a)) => Ok(Value::Int(a * 2)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn factories_make_missing_values() {
    let (list, list_calls) = factory(|args| {
        assert!(args.is_empty(), "called with nothing");
        Ok(j("[1]"))
    });
    let (doubled, _) = factory(doubled_a);
    let schema = typed_dict(vec![
        ("a", j(r#"{"type": "int"}"#)),
        (
            "b",
            with_factory(
                r#"{"type": "int"}"#,
                doubled,
                &[("default_factory_takes_data", Value::Bool(true))],
            ),
        ),
        (
            "c",
            with_factory(
                r#"{"type": "list", "items_schema": {"type": "int"}}"#,
                list,
                &[],
            ),
        ),
    ]);
    assert_eq!(
        validate(&schema, r#"{"a": 2}"#).unwrap(),
        j(r#"{"a": 2, "b": 4, "c": [1]}"#)
    );
    assert_eq!(list_calls.lock().unwrap().len(), 1);
    assert_eq!(
        validate(&schema, r#"{"a": 2, "b": 5, "c": [3]}"#).unwrap(),
        j(r#"{"a": 2, "b": 5, "c": [3]}"#)
    );
    assert_eq!(
        list_calls.lock().unwrap().len(),
        1,
        "not called for given values"
    );
}

#[test]
fn factories_taking_data_are_not_called_after_an_error() {
    let (doubled, calls) = factory(doubled_a);
    let schema = typed_dict(vec![
        ("a", j(r#"{"type": "int"}"#)),
        (
            "b",
            with_factory(
                r#"{"type": "int"}"#,
                doubled,
                &[("default_factory_takes_data", Value::Bool(true))],
            ),
        ),
    ]);
    assert_eq!(
        errors(validate(&schema, r#"{"a": "x"}"#)),
        [
            ("int_parsing".to_owned(), "a".to_owned()),
            ("default_factory_not_called".to_owned(), "b".to_owned())
        ]
    );
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn without_validated_data_the_factory_gets_an_empty_tuple() {
    // pydantic-core calls it with `()` outside typed dicts, models and dataclasses
    let (count, calls) = factory(|_| Ok(Value::Int(3)));
    let schema = j(
        r#"{"type": "arguments", "arguments_schema": [{"name": "a", "schema": {"type": "int"}}]}"#,
    );
    let Value::Dict(mut schema) = schema else {
        unreachable!()
    };
    let Some(Value::List(parameters)) = schema.get_str("arguments_schema").cloned() else {
        unreachable!()
    };
    let mut parameters = parameters;
    let mut b = Dict::new();
    b.insert("name".into(), "b".into());
    b.insert(
        "schema".into(),
        with_factory(
            r#"{"type": "int"}"#,
            count,
            &[("default_factory_takes_data", Value::Bool(true))],
        ),
    );
    parameters.push(Value::Dict(b));
    schema.insert("arguments_schema".into(), Value::List(parameters));
    let out = SchemaValidator::new(&Value::Dict(schema), None)
        .unwrap()
        .validate_value(
            &Value::ArgsKwargs(Box::new(perldantic_core::ArgsKwargs::new(
                vec![Value::Int(1)],
                Dict::new(),
            ))),
            &ValidateOptions::default(),
        )
        .unwrap();
    assert_eq!(
        out,
        Value::Tuple(vec![Value::Tuple(vec![Value::Int(1)]), j(r#"{"b": 3}"#)])
    );
    assert_eq!(*calls.lock().unwrap(), [vec![Value::Tuple(vec![])]]);
}

#[test]
fn what_factories_give_is_validated_only_with_validate_default() {
    let (text, _) = factory(|_| Ok(Value::from("nope")));
    let field = |validate_default| {
        typed_dict(vec![(
            "x",
            with_factory(
                r#"{"type": "int"}"#,
                text.clone(),
                &[("validate_default", Value::Bool(validate_default))],
            ),
        )])
    };
    assert_eq!(
        validate(&field(false), "{}").unwrap(),
        j(r#"{"x": "nope"}"#)
    );
    assert_eq!(
        errors(validate(&field(true), "{}")),
        [("int_parsing".to_owned(), "x".to_owned())]
    );
    let (seven, _) = factory(|_| Ok(Value::Int(7)));
    let on_error = typed_dict(vec![(
        "x",
        with_factory(
            r#"{"type": "int"}"#,
            seven,
            &[("on_error", "default".into())],
        ),
    )]);
    assert_eq!(
        validate(&on_error, r#"{"x": "q"}"#).unwrap(),
        j(r#"{"x": 7}"#)
    );
}

#[test]
fn what_factories_raise_is_raised() {
    let (broken, _) = factory(|_| Err(HostError::Value("no default".into())));
    let schema = typed_dict(vec![("x", with_factory(r#"{"type": "int"}"#, broken, &[]))]);
    let Err(ValidateError::Core(error)) = validate(&schema, "{}") else {
        panic!("expected the factory's error");
    };
    assert_eq!(error, CoreError::Value("no default".into()));
}

#[test]
fn serializers_compare_with_what_factories_make() {
    let (zero, calls) = factory(|_| Ok(Value::Int(0)));
    let schema = typed_dict(vec![
        ("x", with_factory(r#"{"type": "int"}"#, zero, &[])),
        ("y", j(r#"{"type": "int"}"#)),
    ]);
    let s = SchemaSerializer::new(&schema, None).unwrap();
    let defaults = SerializeOptions {
        exclude_defaults: true,
        ..SerializeOptions::default()
    };
    assert_eq!(
        s.to_python(&j(r#"{"x": 0, "y": 0}"#), &defaults)
            .unwrap()
            .output,
        j(r#"{"y": 0}"#)
    );
    assert_eq!(
        s.to_json(
            &j(r#"{"x": 1, "y": 0}"#),
            &defaults,
            &JsonOptions::default()
        )
        .unwrap()
        .output,
        r#"{"x":1,"y":0}"#
    );
    assert_eq!(calls.lock().unwrap().len(), 2);

    // a factory that takes data cannot be called there, so nothing counts as its default
    let (data, data_calls) = factory(|_| Ok(Value::Int(0)));
    let schema = typed_dict(vec![(
        "x",
        with_factory(
            r#"{"type": "int"}"#,
            data,
            &[("default_factory_takes_data", Value::Bool(true))],
        ),
    )]);
    let s = SchemaSerializer::new(&schema, None).unwrap();
    assert_eq!(
        s.to_python(&j(r#"{"x": 0}"#), &defaults).unwrap().output,
        j(r#"{"x": 0}"#)
    );
    assert!(data_calls.lock().unwrap().is_empty());
}
