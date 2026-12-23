//! Host functions that take part in JSON Schema generation: `pydantic_js_functions`,
//! `pydantic_js_annotation_functions` and a callable `pydantic_js_extra` in a schema's metadata,
//! and a callable `json_schema_extra` in a model's config. The expected schemas are what
//! pydantic 2.14 generates for the same core schemas with Python functions doing the same.

use std::fmt;
use std::sync::{Arc, Mutex};

use perldantic_core::{
    Dict, Function, HostCall, HostError, HostException, HostFunction, JsonSchemaError,
    JsonSchemaMode, JsonSchemaOptions, Value, generate_json_schema,
};

type Body = dyn Fn(HostCall<'_>) -> Result<Value, HostError> + Send + Sync;

/// A host function backed by a Rust closure.
struct Closure {
    name: &'static str,
    body: Box<Body>,
}

impl fmt::Debug for Closure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Closure({})", self.name)
    }
}

impl HostFunction for Closure {
    fn name(&self) -> &str {
        self.name
    }

    fn call(&self, call: HostCall<'_>) -> Result<Value, HostError> {
        (self.body)(call)
    }
}

fn function(
    name: &'static str,
    body: impl Fn(HostCall<'_>) -> Result<Value, HostError> + Send + Sync + 'static,
) -> Value {
    Value::Function(Function::new(Closure {
        name,
        body: Box::new(body),
    }))
}

fn json(text: &str) -> Value {
    Value::from_json(text).unwrap()
}

fn dict(value: Value) -> Dict {
    match value {
        Value::Dict(dict) => dict,
        other => panic!("not a dict: {other:?}"),
    }
}

fn get_mut<'a>(d: &'a mut Dict, key: &str) -> &'a mut Value {
    let key = Value::from(key);
    d.iter_mut()
        .find(|(k, _)| **k == key)
        .map(|(_, v)| v)
        .unwrap()
}

fn set(target: &mut Dict, key: &str, value: Value) {
    target.insert(Value::from(key), value);
}

/// A JSON Schema function (`f(schema, handler)`) that lets the handler generate the schema
/// it was given, then sets `key` to `value` in the result.
fn adding(key: &'static str, value: Value) -> Value {
    function("adding", move |call| match call {
        HostCall::JsonSchema {
            schema, handler, ..
        } => {
            let mut json_schema = dict(handler.generate(schema)?);
            set(&mut json_schema, key, value.clone());
            Ok(Value::Dict(json_schema))
        }
        _ => panic!("a JSON Schema function"),
    })
}

/// A function that returns `value` without calling its handler.
fn returning(value: Value) -> Value {
    function("returning", move |_| Ok(value.clone()))
}

/// Put `entries` into the metadata of the schema at `path` (keys of nested dicts).
fn with_metadata(mut schema: Value, path: &[&str], entries: Vec<(&str, Value)>) -> Value {
    let mut target = &mut schema;
    for key in path {
        let Value::Dict(d) = target else {
            panic!("not a dict at {key}")
        };
        target = get_mut(d, key);
    }
    let Value::Dict(target) = target else {
        panic!("not a dict")
    };
    let mut metadata = Dict::new();
    for (key, value) in entries {
        set(&mut metadata, key, value);
    }
    set(target, "metadata", Value::Dict(metadata));
    schema
}

fn int_with(entries: Vec<(&str, Value)>) -> Value {
    with_metadata(json(r#"{"type": "int"}"#), &[], entries)
}

fn generate_in(schema: &Value, mode: JsonSchemaMode) -> Result<Value, JsonSchemaError> {
    let options = JsonSchemaOptions {
        mode,
        ..JsonSchemaOptions::default()
    };
    generate_json_schema(schema, None, &options).map(|g| g.schema)
}

fn generate(schema: &Value) -> Result<Value, JsonSchemaError> {
    generate_in(schema, JsonSchemaMode::Validation)
}

fn error(schema: &Value) -> (String, String) {
    let e = generate(schema).unwrap_err();
    (e.python_name().to_owned(), e.to_string())
}

fn list(items: Vec<Value>) -> Value {
    Value::List(items)
}

#[test]
fn a_function_changes_the_schema_its_handler_generates() {
    let schema = int_with(vec![(
        "pydantic_js_functions",
        list(vec![adding("examples", json("[1]"))]),
    )]);
    assert_eq!(
        generate(&schema).unwrap(),
        json(r#"{"examples": [1], "type": "integer"}"#)
    );
}

#[test]
fn later_functions_wrap_earlier_ones() {
    let schema = int_with(vec![(
        "pydantic_js_functions",
        list(vec![
            adding("a", Value::from("first")),
            adding("a", Value::from("second")),
        ]),
    )]);
    assert_eq!(
        generate(&schema).unwrap(),
        json(r#"{"a": "second", "type": "integer"}"#)
    );
}

/// A function that appends `tag` to the `trace` list of the schema its handler generates.
fn tracing(tag: &'static str) -> Value {
    function("tracing", move |call| match call {
        HostCall::JsonSchema {
            schema, handler, ..
        } => {
            let mut json_schema = dict(handler.generate(schema)?);
            let mut trace = match json_schema.get_str("trace") {
                Some(Value::List(items)) => items.clone(),
                _ => Vec::new(),
            };
            trace.push(Value::from(tag));
            set(&mut json_schema, "trace", Value::List(trace));
            Ok(Value::Dict(json_schema))
        }
        HostCall::JsonSchemaExtra { json_schema, class } => {
            assert_eq!(class, None);
            let mut json_schema = json_schema;
            set(&mut json_schema, "trace", list(vec![Value::from(tag)]));
            Ok(Value::Dict(json_schema))
        }
        _ => panic!("a JSON Schema function"),
    })
}

#[test]
fn updates_extra_functions_and_annotation_functions_nest_as_in_pydantic() {
    let schema = int_with(vec![
        ("pydantic_js_updates", json(r#"{"u": 1}"#)),
        ("pydantic_js_extra", tracing("extra")),
        (
            "pydantic_js_functions",
            list(vec![tracing("f1"), tracing("f2")]),
        ),
        (
            "pydantic_js_annotation_functions",
            list(vec![tracing("a1"), tracing("a2")]),
        ),
    ]);
    assert_eq!(
        generate(&schema).unwrap(),
        json(r#"{"trace": ["extra", "f1", "f2", "a1", "a2"], "type": "integer", "u": 1}"#)
    );
}

#[test]
fn a_function_need_not_call_its_handler() {
    let schema = int_with(vec![(
        "pydantic_js_functions",
        list(vec![returning(json(r#"{"type": "string"}"#))]),
    )]);
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "string"}"#));
    // nor do the layers inside it run then
    let schema = int_with(vec![
        ("pydantic_js_extra", tracing("extra")),
        (
            "pydantic_js_functions",
            list(vec![returning(json(r#"{"type": "string"}"#))]),
        ),
    ]);
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "string"}"#));
}

#[test]
fn the_handler_generates_whatever_schema_it_is_given() {
    let other = function("other", |call| match call {
        HostCall::JsonSchema { handler, .. } => Ok(handler.generate(json(r#"{"type": "str"}"#))?),
        _ => panic!("a JSON Schema function"),
    });
    let schema = int_with(vec![("pydantic_js_functions", list(vec![other]))]);
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "string"}"#));
}

#[test]
fn functions_learn_the_mode() {
    let mode = function("mode", |call| match call {
        HostCall::JsonSchema {
            schema,
            handler,
            mode,
        } => {
            let mut json_schema = dict(handler.generate(schema)?);
            let mode = match mode {
                JsonSchemaMode::Validation => "validation",
                JsonSchemaMode::Serialization => "serialization",
            };
            set(&mut json_schema, "mode", Value::from(mode));
            Ok(Value::Dict(json_schema))
        }
        _ => panic!("a JSON Schema function"),
    });
    let schema = int_with(vec![("pydantic_js_functions", list(vec![mode]))]);
    assert_eq!(
        generate_in(&schema, JsonSchemaMode::Serialization).unwrap(),
        json(r#"{"mode": "serialization", "type": "integer"}"#)
    );
}

#[test]
fn schemas_with_a_ref_keep_their_definition() {
    let thing = || {
        with_metadata(
            json(r#"{"type": "int", "ref": "Thing"}"#),
            &[],
            vec![(
                "pydantic_js_functions",
                list(vec![adding("description", Value::from("d"))]),
            )],
        )
    };
    assert_eq!(
        generate(&thing()).unwrap(),
        json(r#"{"description": "d", "type": "integer"}"#)
    );
    let mut in_list = dict(json(r#"{"type": "list"}"#));
    set(&mut in_list, "items_schema", thing());
    assert_eq!(
        generate(&Value::Dict(in_list)).unwrap(),
        json(
            r##"{"$defs": {"Thing": {"description": "d", "type": "integer"}},
                "items": {"$ref": "#/$defs/Thing"}, "type": "array"}"##
        )
    );
    // a function that returns another schema for it changes the definition
    let mut in_list = dict(json(r#"{"type": "list"}"#));
    set(
        &mut in_list,
        "items_schema",
        with_metadata(
            json(r#"{"type": "int", "ref": "Thing"}"#),
            &[],
            vec![(
                "pydantic_js_functions",
                list(vec![returning(json(r#"{"type": "string"}"#))]),
            )],
        ),
    );
    assert_eq!(
        generate(&Value::Dict(in_list)).unwrap(),
        json(
            r##"{"$defs": {"Thing": {"type": "string"}},
                "items": {"$ref": "#/$defs/Thing"}, "type": "array"}"##
        )
    );
    // one that returns what its handler made, unchanged
    let unchanged = function("unchanged", |call| match call {
        HostCall::JsonSchema {
            schema, handler, ..
        } => Ok(handler.generate(schema)?),
        _ => panic!("a JSON Schema function"),
    });
    let schema = with_metadata(
        json(r#"{"type": "int", "ref": "Thing"}"#),
        &[],
        vec![("pydantic_js_functions", list(vec![unchanged]))],
    );
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "integer"}"#));
}

/// A list of `Thing`s, defined in a `definitions` schema, the reference carrying `entries`.
fn list_of_things(entries: Vec<(&str, Value)>) -> Value {
    with_metadata(
        json(
            r#"{"type": "definitions",
                "schema": {"type": "list", "items_schema":
                    {"type": "definition-ref", "schema_ref": "Thing"}},
                "definitions": [{"type": "int", "ref": "Thing"}]}"#,
        ),
        &["schema", "items_schema"],
        entries,
    )
}

#[test]
fn keys_next_to_a_reference_go_into_the_definition() {
    // the definition, now used once, is inlined
    let schema = list_of_things(vec![(
        "pydantic_js_functions",
        list(vec![adding("title", Value::from("T"))]),
    )]);
    assert_eq!(
        generate(&schema).unwrap(),
        json(r#"{"items": {"title": "T", "type": "integer"}, "type": "array"}"#)
    );
    // used twice, the definition stays, with the key, and the changed use is inlined
    let schema = with_metadata(
        json(
            r#"{"type": "definitions",
                "schema": {"type": "tuple", "items_schema": [
                    {"type": "definition-ref", "schema_ref": "Thing"},
                    {"type": "definition-ref", "schema_ref": "Thing"}]},
                "definitions": [{"type": "int", "ref": "Thing"}]}"#,
        ),
        &["schema"],
        vec![],
    );
    let Value::Dict(mut outer) = schema else {
        unreachable!()
    };
    let Value::Dict(tuple) = get_mut(&mut outer, "schema") else {
        unreachable!()
    };
    let Value::List(items) = get_mut(tuple, "items_schema") else {
        unreachable!()
    };
    items[0] = with_metadata(
        items[0].clone(),
        &[],
        vec![(
            "pydantic_js_functions",
            list(vec![adding("title", Value::from("T"))]),
        )],
    );
    assert_eq!(
        generate(&Value::Dict(outer)).unwrap(),
        json(
            r##"{"$defs": {"Thing": {"title": "T", "type": "integer"}},
                "maxItems": 2, "minItems": 2,
                "prefixItems": [{"title": "T", "type": "integer"}, {"$ref": "#/$defs/Thing"}],
                "type": "array"}"##
        )
    );
    // an annotation function's keys stay next to the reference
    let schema = list_of_things(vec![(
        "pydantic_js_annotation_functions",
        list(vec![adding("examples", json("[3]"))]),
    )]);
    assert_eq!(
        generate(&schema).unwrap(),
        json(
            r##"{"$defs": {"Thing": {"type": "integer"}},
                "items": {"$ref": "#/$defs/Thing", "examples": [3]}, "type": "array"}"##
        )
    );
}

/// A function that resolves the reference its handler returns, sets `examples` and returns
/// the definition.
fn resolving() -> Value {
    function("resolving", |call| match call {
        HostCall::JsonSchema {
            schema, handler, ..
        } => {
            let generated = handler.generate(schema)?;
            let mut definition = dict(handler.resolve_ref_schema(generated)?);
            set(&mut definition, "examples", json("[2]"));
            Ok(Value::Dict(definition))
        }
        _ => panic!("a JSON Schema function"),
    })
}

#[test]
fn the_handler_resolves_references() {
    for key in ["pydantic_js_functions", "pydantic_js_annotation_functions"] {
        let schema = list_of_things(vec![(key, list(vec![resolving()]))]);
        assert_eq!(
            generate(&schema).unwrap(),
            json(r#"{"items": {"examples": [2], "type": "integer"}, "type": "array"}"#),
            "{key}"
        );
    }
    // a schema that is no reference resolves to itself
    let schema = int_with(vec![("pydantic_js_functions", list(vec![resolving()]))]);
    assert_eq!(
        generate(&schema).unwrap(),
        json(r#"{"examples": [2], "type": "integer"}"#)
    );
}

#[test]
fn references_that_lead_nowhere_cannot_be_resolved() {
    let resolve = |target: &'static str| {
        function("resolve", move |call| match call {
            HostCall::JsonSchema { handler, .. } => {
                let mut reference = Dict::new();
                set(&mut reference, "$ref", Value::from(target));
                Ok(handler.resolve_ref_schema(Value::Dict(reference))?)
            }
            _ => panic!("a JSON Schema function"),
        })
    };
    let schema = int_with(vec![(
        "pydantic_js_functions",
        list(vec![resolve("#/$defs/Nope")]),
    )]);
    assert_eq!(
        error(&schema),
        ("KeyError".to_owned(), "'#/$defs/Nope'".to_owned())
    );
    let schema = int_with(vec![(
        "pydantic_js_functions",
        list(vec![resolve("http://x/y")]),
    )]);
    // pydantic raises a `LookupError` with its own message for an unknown http reference
    assert_eq!(
        error(&schema),
        ("KeyError".to_owned(), "'http://x/y'".to_owned())
    );
}

#[test]
fn errors_of_the_handler_reach_the_caller_unchanged() {
    let invalid = function("invalid", |call| match call {
        HostCall::JsonSchema { handler, .. } => {
            Ok(handler.generate(json(r#"{"type": "is-instance", "cls": "Path"}"#))?)
        }
        _ => panic!("a JSON Schema function"),
    });
    let schema = int_with(vec![("pydantic_js_functions", list(vec![invalid]))]);
    assert_eq!(
        generate(&schema).unwrap_err(),
        JsonSchemaError::InvalidForJsonSchema(
            "Cannot generate a JsonSchema for core_schema.IsInstanceSchema (<class 'Path'>)"
                .to_owned()
        )
    );
    // a function may also handle them
    let recovering = function("recovering", |call| match call {
        HostCall::JsonSchema {
            schema, handler, ..
        } => match handler.generate(json(r#"{"type": "is-instance", "cls": "Path"}"#)) {
            Err(JsonSchemaError::InvalidForJsonSchema(_)) => Ok(handler.generate(schema)?),
            other => panic!("unexpected: {other:?}"),
        },
        _ => panic!("a JSON Schema function"),
    });
    let schema = int_with(vec![("pydantic_js_functions", list(vec![recovering]))]);
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "integer"}"#));
}

#[test]
fn what_a_function_raises_reaches_the_caller() {
    let raising = |error: HostError| {
        function("raising", move |call| match call {
            HostCall::JsonSchema { .. } => Err(error.clone()),
            _ => panic!("a JSON Schema function"),
        })
    };
    let schema = |error| int_with(vec![("pydantic_js_functions", list(vec![raising(error)]))]);
    assert_eq!(
        error(&schema(HostError::Value("nope".into()))),
        ("ValueError".to_owned(), "nope".to_owned())
    );
    let died = HostException::new("died", 7_u64);
    assert_eq!(
        generate(&schema(HostError::Other(died.clone()))).unwrap_err(),
        JsonSchemaError::Core(perldantic_core::CoreError::Host(died))
    );
    assert_eq!(
        generate(&schema(HostError::Serialization(
            perldantic_core::SerializeError::Serialization("cannot".into())
        )))
        .unwrap_err(),
        JsonSchemaError::Serialization("cannot".into())
    );
}

#[test]
fn functions_must_be_callable_and_return_dicts() {
    let schema = int_with(vec![(
        "pydantic_js_functions",
        list(vec![Value::from("f")]),
    )]);
    assert_eq!(
        error(&schema),
        (
            "TypeError".to_owned(),
            "'str' object is not callable".to_owned()
        )
    );
    let schema = int_with(vec![("pydantic_js_functions", Value::Int(5))]);
    assert_eq!(
        error(&schema),
        (
            "TypeError".to_owned(),
            "'int' object is not iterable".to_owned()
        )
    );
    for key in ["pydantic_js_functions", "pydantic_js_annotation_functions"] {
        let schema = int_with(vec![(key, list(vec![returning(Value::Int(5))]))]);
        assert_eq!(
            error(&schema),
            (
                "TypeError".to_owned(),
                "argument of type 'int' is not iterable".to_owned()
            ),
            "{key}"
        );
    }
    // empty lists, as no list
    let schema = int_with(vec![("pydantic_js_functions", list(vec![]))]);
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "integer"}"#));
}

#[test]
fn a_callable_extra_changes_the_schema() {
    let extra = function("extra", |call| match call {
        HostCall::JsonSchemaExtra { json_schema, .. } => {
            let mut json_schema = json_schema;
            set(&mut json_schema, "x", Value::Int(1));
            Ok(Value::Dict(json_schema))
        }
        _ => panic!("a json_schema_extra function"),
    });
    let schema = int_with(vec![("pydantic_js_extra", extra)]);
    assert_eq!(
        generate(&schema).unwrap(),
        json(r#"{"type": "integer", "x": 1}"#)
    );
    // returning nothing keeps the schema, as Python's functions change it in place
    let schema = int_with(vec![("pydantic_js_extra", returning_none())]);
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "integer"}"#));
    // what is neither a dict nor a function is ignored, as in pydantic
    let schema = int_with(vec![("pydantic_js_extra", Value::from("f"))]);
    assert_eq!(generate(&schema).unwrap(), json(r#"{"type": "integer"}"#));
    // a function that returns something else is an error
    let schema = int_with(vec![("pydantic_js_extra", returning(Value::Int(5)))]);
    assert_eq!(
        error(&schema),
        (
            "TypeError".to_owned(),
            "a `json_schema_extra` function must return a dict or None, not 'int'".to_owned()
        )
    );
}

fn returning_none() -> Value {
    function("none", |_| Ok(Value::None))
}

#[test]
fn a_model_config_extra_function_gets_the_class() {
    let seen = Arc::new(Mutex::new(None));
    let seen_by_function = Arc::clone(&seen);
    let extra = function("extra", move |call| match call {
        HostCall::JsonSchemaExtra { json_schema, class } => {
            *seen_by_function.lock().unwrap() = class.clone();
            let mut json_schema = json_schema;
            set(&mut json_schema, "x", Value::from(class.unwrap()));
            Ok(Value::Dict(json_schema))
        }
        _ => panic!("a json_schema_extra function"),
    });
    let model = |extra: Value| {
        let mut schema = dict(json(
            r#"{"type": "model", "cls": "Ticket",
                "schema": {"type": "model-fields", "fields":
                    {"a": {"type": "model-field", "schema": {"type": "int"}}}},
                "config": {}}"#,
        ));
        let Value::Dict(config) = get_mut(&mut schema, "config") else {
            unreachable!()
        };
        set(config, "json_schema_extra", extra);
        Value::Dict(schema)
    };
    assert_eq!(
        generate(&model(extra)).unwrap(),
        json(
            r#"{"properties": {"a": {"title": "A", "type": "integer"}}, "required": ["a"],
                "title": "Ticket", "type": "object", "x": "Ticket"}"#
        )
    );
    assert_eq!(seen.lock().unwrap().as_deref(), Some("Ticket"));
    assert_eq!(
        generate(&model(returning_none())).unwrap(),
        json(
            r#"{"properties": {"a": {"title": "A", "type": "integer"}}, "required": ["a"],
                "title": "Ticket", "type": "object"}"#
        )
    );
}

#[test]
fn field_schemas_take_functions_too() {
    let schema = with_metadata(
        json(
            r#"{"type": "typed-dict", "fields":
                {"a": {"type": "typed-dict-field", "schema": {"type": "int"}}}}"#,
        ),
        &["fields", "a"],
        vec![(
            "pydantic_js_functions",
            list(vec![adding("title", Value::from("A!"))]),
        )],
    );
    assert_eq!(
        generate(&schema).unwrap(),
        json(
            r#"{"properties": {"a": {"title": "A!", "type": "integer"}}, "required": ["a"],
                "type": "object"}"#
        )
    );
}
