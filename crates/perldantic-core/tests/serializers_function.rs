//! Serializer functions (`serialization` schemas of type `function-plain` / `function-wrap`);
//! expected values come from pydantic-core 2.49.

use std::fmt;

use perldantic_core::{
    Dict, Function, HostCall, HostError, HostFunction, JsonOptions, SchemaSerializer, SerMode,
    SerializeError, SerializeOptions, UnexpectedValue, Value,
};

type Body = dyn Fn(HostCall<'_>) -> Result<Value, HostError> + Send + Sync;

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

/// A plain serializer function of the value alone.
fn plain(
    name: &'static str,
    body: impl Fn(Value) -> Result<Value, HostError> + Send + Sync + 'static,
) -> Value {
    function(name, move |call| match call {
        HostCall::Serialize { value, .. } => body(value),
        _ => panic!("a plain serializer"),
    })
}

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

fn dict(pairs: Vec<(&str, Value)>) -> Dict {
    let mut dict = Dict::new();
    for (k, v) in pairs {
        dict.insert(k.into(), v);
    }
    dict
}

/// `schema` with a `serialization` entry.
fn with_serialization(schema: &str, ser: Vec<(&str, Value)>) -> SchemaSerializer {
    let Value::Dict(mut schema) = j(schema) else {
        unreachable!()
    };
    schema.insert("serialization".into(), Value::Dict(dict(ser)));
    SchemaSerializer::new(&Value::Dict(schema), None).unwrap()
}

fn to_python(s: &SchemaSerializer, value: Value) -> Result<Value, SerializeError> {
    s.to_python(&value, &SerializeOptions::default())
        .map(|r| r.output)
}

fn to_json(s: &SchemaSerializer, value: Value) -> Result<String, SerializeError> {
    s.to_json(
        &value,
        &SerializeOptions::default(),
        &JsonOptions::default(),
    )
    .map(|r| r.output)
}

fn times_ten() -> Value {
    plain("times_ten", |v| match v {
        Value::Int(i) => Ok(Value::Int(i * 10)),
        other => Ok(other),
    })
}

#[test]
fn errors_raised_by_the_function() {
    let boom = plain("boom", |_| Err(HostError::Value("nope".into())));
    let s = with_serialization(
        r#"{"type": "int"}"#,
        vec![("type", "function-plain".into()), ("function", boom)],
    );
    assert_eq!(
        to_python(&s, Value::Int(1)).unwrap_err(),
        SerializeError::Serialization("Error calling function `boom`: ValueError: nope".into())
    );
    assert_eq!(
        to_json(&s, Value::Int(1)).unwrap_err(),
        SerializeError::Serialization(
            "Error serializing to JSON: PydanticSerializationError: Error calling function `boom`: ValueError: nope"
                .into()
        )
    );

    let custom = plain("ser_err", |_| {
        Err(HostError::Serialization(SerializeError::Serialization(
            "custom".into(),
        )))
    });
    let s = with_serialization(
        r#"{"type": "int"}"#,
        vec![("type", "function-plain".into()), ("function", custom)],
    );
    assert_eq!(
        to_python(&s, Value::Int(1)).unwrap_err(),
        SerializeError::Serialization("custom".into())
    );

    // an unexpected value is a warning, and the value is serialized by inference
    let odd = plain("unexp", |_| {
        Err(HostError::Serialization(SerializeError::UnexpectedValue(
            UnexpectedValue::new_from_msg(Some("odd".into())),
        )))
    });
    let s = with_serialization(
        r#"{"type": "int"}"#,
        vec![("type", "function-plain".into()), ("function", odd)],
    );
    let out = s
        .to_python(&Value::Int(1), &SerializeOptions::default())
        .unwrap();
    assert_eq!(out.output, Value::Int(1));
    assert_eq!(
        out.warning.as_deref(),
        Some("Pydantic serializer warnings:\n  PydanticSerializationUnexpectedValue(odd)")
    );
}

#[test]
fn info_describes_the_call() {
    let describe = function("fmt", |call| {
        let HostCall::Serialize {
            value,
            info: Some(info),
            model: None,
        } = call
        else {
            panic!("expected info without a model");
        };
        let context = info.context.map_or("None".to_owned(), |c| c.repr());
        let round_trip = if info.round_trip { ":round_trip" } else { "" };
        Ok(Value::Str(format!(
            "{}:{}:{context}{round_trip}",
            value.repr(),
            info.mode
        )))
    });
    let s = with_serialization(
        r#"{"type": "int"}"#,
        vec![
            ("type", "function-plain".into()),
            ("function", describe),
            ("info_arg", true.into()),
            ("return_schema", j(r#"{"type": "str"}"#)),
        ],
    );
    let options = SerializeOptions {
        context: Some(j(r#"{"a": 1}"#)),
        ..SerializeOptions::default()
    };
    assert_eq!(
        s.to_python(&Value::Int(1), &options).unwrap().output,
        Value::from("1:python:{'a': 1}")
    );
    assert_eq!(to_json(&s, Value::Int(2)).unwrap(), r#""2:json:None""#);
    let json_mode = SerializeOptions {
        mode: SerMode::Json,
        ..SerializeOptions::default()
    };
    assert_eq!(
        s.to_python(&Value::Int(3), &json_mode).unwrap().output,
        Value::from("3:json:None")
    );
    let round_trip = SerializeOptions {
        round_trip: true,
        ..SerializeOptions::default()
    };
    assert_eq!(
        s.to_python(&Value::Int(4), &round_trip).unwrap().output,
        Value::from("4:python:None:round_trip")
    );
}

#[test]
fn when_used_picks_the_calls() {
    let json_only = with_serialization(
        r#"{"type": "int"}"#,
        vec![
            ("type", "function-plain".into()),
            ("function", times_ten()),
            ("when_used", "json".into()),
        ],
    );
    assert_eq!(to_python(&json_only, Value::Int(1)).unwrap(), Value::Int(1));
    assert_eq!(to_json(&json_only, Value::Int(1)).unwrap(), "10");

    let Value::Dict(mut int) = j(r#"{"type": "int"}"#) else {
        unreachable!()
    };
    int.insert(
        "serialization".into(),
        Value::Dict(dict(vec![
            ("type", "function-plain".into()),
            ("function", times_ten()),
            ("when_used", "unless-none".into()),
        ])),
    );
    let nullable = Value::Dict(dict(vec![
        ("type", "nullable".into()),
        ("schema", Value::Dict(int)),
    ]));
    let s = SchemaSerializer::new(&nullable, None).unwrap();
    assert_eq!(to_python(&s, Value::None).unwrap(), Value::None);
    assert_eq!(to_python(&s, Value::Int(2)).unwrap(), Value::Int(20));

    let Value::Dict(mut bad) = j(r#"{"type": "int"}"#) else {
        unreachable!()
    };
    bad.insert(
        "serialization".into(),
        Value::Dict(dict(vec![
            ("type", "function-plain".into()),
            ("function", times_ten()),
            ("when_used", "sometimes".into()),
        ])),
    );
    let err = SchemaSerializer::new(&Value::Dict(bad), None)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains(r#"Invalid value for `when_used`: "sometimes""#),
        "{err}"
    );
}

/// A wrap serializer function that runs `body` with the handler.
fn wrap(
    name: &'static str,
    body: impl Fn(Value, &mut dyn perldantic_core::SerializerHandler) -> Result<Value, HostError>
    + Send
    + Sync
    + 'static,
) -> Value {
    function(name, move |call| match call {
        HostCall::SerializeWrap { value, handler, .. } => body(value, handler),
        _ => panic!("a wrap serializer"),
    })
}

#[test]
fn wrap_serializers_get_a_handler() {
    let plus_one = wrap("wrap", |value, handler| {
        match handler.serialize(value, None)? {
            Value::Int(i) => Ok(Value::Int(i + 1)),
            other => Ok(other),
        }
    });
    let s = with_serialization(
        r#"{"type": "int"}"#,
        vec![("type", "function-wrap".into()), ("function", plus_one)],
    );
    assert_eq!(to_python(&s, Value::Int(1)).unwrap(), Value::Int(2));
    assert_eq!(to_json(&s, Value::Int(1)).unwrap(), "2");

    // items by index: include / exclude apply, and filtered items raise Omit
    let per_item = wrap("wrap_filter", |value, handler| {
        let Value::List(items) = value else {
            panic!("a list")
        };
        let out = items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                match handler.serialize(item, Some(Value::Int(i64::try_from(i).unwrap()))) {
                    Ok(v) => v,
                    Err(HostError::Omit) => Value::from("PydanticOmit"),
                    Err(e) => panic!("{e}"),
                }
            })
            .collect();
        Ok(Value::List(out))
    });
    let s = with_serialization(
        r#"{"type": "list", "items_schema": {"type": "int"}}"#,
        vec![
            ("type", "function-wrap".into()),
            ("function", per_item),
            ("schema", j(r#"{"type": "int"}"#)),
        ],
    );
    let exclude_1 = SerializeOptions {
        exclude: Some(Value::Set(vec![Value::Int(1)])),
        ..SerializeOptions::default()
    };
    assert_eq!(
        s.to_python(&j("[1, 2, 3]"), &exclude_1).unwrap().output,
        j(r#"[1, "PydanticOmit", 3]"#)
    );

    // the handler's warnings reach the caller
    let bad = wrap("wrap_bad", |_, handler| {
        handler.serialize(Value::from("x"), None)
    });
    let s = with_serialization(
        r#"{"type": "int"}"#,
        vec![("type", "function-wrap".into()), ("function", bad)],
    );
    let out = s
        .to_python(&Value::Int(1), &SerializeOptions::default())
        .unwrap();
    assert_eq!(out.output, Value::from("x"));
    assert_eq!(
        out.warning.as_deref(),
        Some(
            "Pydantic serializer warnings:\n  PydanticSerializationUnexpectedValue(Expected `int` - serialized value may not be as expected [input_value='x', input_type=str])"
        )
    );
}

#[test]
fn function_schemas_serialize_as_their_schema() {
    let validator = plain("f", Ok);
    let function_schema = |kind: &str, inner: Option<&str>| {
        let mut schema = vec![
            ("type", Value::from(kind)),
            (
                "function",
                Value::Dict(dict(vec![
                    ("type", "no-info".into()),
                    ("function", validator.clone()),
                ])),
            ),
        ];
        if let Some(inner) = inner {
            schema.push(("schema", j(inner)));
        }
        SchemaSerializer::new(&Value::Dict(dict(schema)), None).unwrap()
    };
    for kind in ["function-before", "function-after", "function-wrap"] {
        let s = function_schema(kind, Some(r#"{"type": "int"}"#));
        assert_eq!(to_json(&s, Value::Int(1)).unwrap(), "1", "{kind}");
    }
    // plain validators say nothing about their output: inference
    let s = function_schema("function-plain", None);
    assert_eq!(to_json(&s, j(r#"[1, "a"]"#)).unwrap(), r#"[1,"a"]"#);
}

/// A dict schema whose keys are ints serialized by `serialization`.
fn int_keys(ser: Vec<(&str, Value)>) -> SchemaSerializer {
    let Value::Dict(mut key) = j(r#"{"type": "int"}"#) else {
        unreachable!()
    };
    key.insert("serialization".into(), Value::Dict(dict(ser)));
    let schema = Value::Dict(dict(vec![
        ("type", "dict".into()),
        ("keys_schema", Value::Dict(key)),
        ("values_schema", j(r#"{"type": "int"}"#)),
    ]));
    SchemaSerializer::new(&schema, None).unwrap()
}

fn one_to_two() -> Value {
    let mut d = Dict::new();
    d.insert(Value::Int(1), Value::Int(2));
    Value::Dict(d)
}

#[test]
fn functions_serialize_dict_keys() {
    let plain_keys = int_keys(vec![
        ("type", "function-plain".into()),
        ("function", times_ten()),
    ]);
    assert_eq!(to_json(&plain_keys, one_to_two()).unwrap(), r#"{"10":2}"#);
    let json_mode = SerializeOptions {
        mode: SerMode::Json,
        ..SerializeOptions::default()
    };
    assert_eq!(
        plain_keys
            .to_python(&one_to_two(), &json_mode)
            .unwrap()
            .output,
        j(r#"{"10": 2}"#)
    );

    let prefixed = int_keys(vec![
        ("type", "function-plain".into()),
        (
            "function",
            plain("tostr", |v| Ok(Value::Str(format!("k{}", v.repr())))),
        ),
        ("return_schema", j(r#"{"type": "str"}"#)),
    ]);
    assert_eq!(to_json(&prefixed, one_to_two()).unwrap(), r#"{"k1":2}"#);

    let wrapped = int_keys(vec![
        ("type", "function-wrap".into()),
        (
            "function",
            wrap("wrapk", |value, handler| {
                match handler.serialize(value, None)? {
                    Value::Int(i) => Ok(Value::Int(i + 1)),
                    other => Ok(other),
                }
            }),
        ),
    ]);
    assert_eq!(to_json(&wrapped, one_to_two()).unwrap(), r#"{"2":2}"#);

    let unless_none = int_keys(vec![
        ("type", "function-plain".into()),
        ("function", times_ten()),
        ("when_used", "unless-none".into()),
    ]);
    assert_eq!(to_json(&unless_none, one_to_two()).unwrap(), r#"{"10":2}"#);

    let boom = int_keys(vec![
        ("type", "function-plain".into()),
        (
            "function",
            plain("boomk", |_| Err(HostError::Value("nope".into()))),
        ),
    ]);
    assert_eq!(
        to_json(&boom, one_to_two()).unwrap_err(),
        SerializeError::Serialization(
            "Error serializing to JSON: PydanticSerializationError: Error calling function `boomk`: ValueError: nope"
                .into()
        )
    );
}

#[test]
fn wrap_handlers_take_int_or_str_index_keys() {
    let float_index = wrap("wrap_idx", |value, handler| {
        let Value::List(items) = value else {
            panic!("a list")
        };
        let out = items
            .into_iter()
            .map(|item| handler.serialize(item, Some(Value::Float(1.5))))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Value::List(out))
    });
    let s = with_serialization(
        r#"{"type": "list", "items_schema": {"type": "int"}}"#,
        vec![
            ("type", "function-wrap".into()),
            ("function", float_index),
            ("schema", j(r#"{"type": "int"}"#)),
        ],
    );
    assert_eq!(
        to_python(&s, j("[1]")).unwrap_err(),
        SerializeError::Serialization(
            "Error calling function `wrap_idx`: TypeError: 'index_key' is expected to be an integer or a string, got '1.5'"
                .into()
        )
    );

    let by_key = wrap("wrap_key", |value, handler| {
        let Value::Dict(items) = value else {
            panic!("a dict")
        };
        let mut out = Dict::new();
        for (k, v) in items.iter() {
            out.insert(k.clone(), handler.serialize(v.clone(), Some(k.clone()))?);
        }
        Ok(Value::Dict(out))
    });
    let s = with_serialization(
        r#"{"type": "dict", "keys_schema": {"type": "str"}, "values_schema": {"type": "int"}}"#,
        vec![
            ("type", "function-wrap".into()),
            ("function", by_key),
            ("schema", j(r#"{"type": "int"}"#)),
        ],
    );
    let omitted = SerializeError::Serialization(
        "Error calling function `wrap_key`: PydanticOmit: PydanticOmit()".into(),
    );
    for filter in [
        SerializeOptions {
            exclude: Some(Value::Set(vec![Value::from("b")])),
            ..SerializeOptions::default()
        },
        SerializeOptions {
            include: Some(Value::Set(vec![Value::from("b")])),
            ..SerializeOptions::default()
        },
    ] {
        assert_eq!(
            s.to_python(&j(r#"{"a": 1, "b": 2}"#), &filter).unwrap_err(),
            omitted,
            "a filtered item is omitted, and the function does not catch it"
        );
    }
}

#[test]
fn field_serializers_need_a_model() {
    for (kind, info_arg) in [
        ("function-plain", true),
        ("function-plain", false),
        ("function-wrap", true),
    ] {
        let s = with_serialization(
            r#"{"type": "int"}"#,
            vec![
                ("type", kind.into()),
                ("function", plain("fser", Ok)),
                ("is_field_serializer", true.into()),
                ("info_arg", info_arg.into()),
            ],
        );
        let what = kind.trim_start_matches("function-");
        assert_eq!(
            to_python(&s, Value::Int(1)).unwrap_err(),
            SerializeError::Serialization(format!(
                "Error calling function `fser`: RuntimeError: Function {what} serializer expected to be run inside the context of a model field but no model was found"
            )),
            "{kind} info_arg={info_arg}"
        );
    }
}

#[test]
fn function_schemas_need_a_function() {
    for (function, message) in [
        (
            Some(Value::from("x")),
            "`function` should be a host function, got str",
        ),
        (None, "KeyError: 'function'"),
    ] {
        let mut ser = vec![("type", Value::from("function-plain"))];
        if let Some(f) = function {
            ser.push(("function", f));
        }
        let Value::Dict(mut schema) = j(r#"{"type": "int"}"#) else {
            unreachable!()
        };
        schema.insert("serialization".into(), Value::Dict(dict(ser)));
        let err = SchemaSerializer::new(&Value::Dict(schema), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains(message), "{err}");
    }
}

/// An `int` schema with the serialization `ser`.
fn int_with(ser: Vec<(&str, Value)>) -> Value {
    Value::Dict(dict(vec![
        ("type", "int".into()),
        ("serialization", Value::Dict(dict(ser))),
    ]))
}

fn build(schema: Value) -> SchemaSerializer {
    SchemaSerializer::new(&schema, None).unwrap()
}

/// A dict schema with `keys` for its keys and ints for values.
fn keyed_by(keys: Value) -> SchemaSerializer {
    build(Value::Dict(dict(vec![
        ("type", "dict".into()),
        ("keys_schema", keys),
        ("values_schema", j(r#"{"type": "int"}"#)),
    ])))
}

fn one_entry(key: Value) -> Value {
    Value::Dict(
        dict(vec![])
            .into_iter()
            .chain([(key, Value::Int(1))])
            .collect(),
    )
}

/// `<value>` around what the handler gives.
fn angled() -> Value {
    function("angled", |call| match call {
        HostCall::SerializeWrap { value, handler, .. } => {
            let inner = handler.serialize(value, None)?;
            Ok(Value::Str(format!("<{}>", inner.py_str())))
        }
        _ => panic!("a wrap serializer"),
    })
}

#[test]
fn wrap_functions_not_used_leave_the_value_to_the_inner_serializer() {
    let wrap_json = || {
        int_with(vec![
            ("type", "function-wrap".into()),
            ("function", angled()),
            ("when_used", "json".into()),
        ])
    };
    let s = build(wrap_json());
    assert_eq!(to_python(&s, Value::Int(3)).unwrap(), Value::Int(3));
    assert_eq!(to_json(&s, Value::Int(3)).unwrap(), r#""<3>""#);
    let keys = keyed_by(wrap_json());
    assert_eq!(
        to_json(&keys, one_entry(Value::Int(3))).unwrap(),
        r#"{"<3>":1}"#
    );
    let json_mode = SerializeOptions {
        mode: SerMode::Json,
        ..SerializeOptions::default()
    };
    assert_eq!(
        keys.to_python(&one_entry(Value::Int(3)), &json_mode)
            .unwrap()
            .output,
        j(r#"{"<3>": 1}"#)
    );
}

#[test]
fn functions_raising_on_dict_keys() {
    let boom = plain("boom", |_| Err(HostError::Value("bad".into())));
    let keys = keyed_by(int_with(vec![
        ("type", "function-plain".into()),
        ("function", boom),
    ]));
    let message = "Error calling function `boom`: ValueError: bad";
    assert_eq!(
        to_python(&keys, one_entry(Value::Int(3))).unwrap_err(),
        SerializeError::Serialization(message.into())
    );
    assert_eq!(
        to_json(&keys, one_entry(Value::Int(3))).unwrap_err(),
        SerializeError::Serialization(format!(
            "Error serializing to JSON: PydanticSerializationError: {message}"
        ))
    );
}

#[test]
fn functions_as_union_choices() {
    let union = |first: Value| {
        build(Value::Dict(dict(vec![
            ("type", "union".into()),
            ("choices", Value::List(vec![first, j(r#"{"type": "str"}"#)])),
        ])))
    };
    // a function raising PydanticSerializationUnexpectedValue: the next choice, then a warning
    let unexpected = plain("unexpected", |_| {
        Err(HostError::Serialization(SerializeError::UnexpectedValue(
            UnexpectedValue::new_from_msg(Some("nope".into())),
        )))
    });
    let s = union(int_with(vec![
        ("type", "function-plain".into()),
        ("function", unexpected),
    ]));
    let out = s
        .to_python(&Value::Int(1), &SerializeOptions::default())
        .unwrap();
    assert_eq!(out.output, Value::Int(1));
    assert_eq!(
        out.warning.as_deref(),
        Some(
            "Pydantic serializer warnings:\n  PydanticSerializationUnexpectedValue(nope)\n  PydanticSerializationUnexpectedValue(Expected `str` - serialized value may not be as expected [input_value=1, input_type=int])"
        )
    );
    assert_eq!(to_python(&s, Value::from("a")).unwrap(), Value::from("a"));

    // a bool is no strict int, but the function's return schema retries laxly
    let times_ten = plain("times_ten", |v| match v {
        Value::Int(i) => Ok(Value::Int(i * 10)),
        Value::Bool(b) => Ok(Value::Int(i64::from(b) * 10)),
        other => panic!("{other:?}"),
    });
    let s = union(int_with(vec![
        ("type", "function-plain".into()),
        ("function", times_ten),
        ("return_schema", j(r#"{"type": "int"}"#)),
    ]));
    assert_eq!(to_python(&s, Value::Int(1)).unwrap(), Value::Int(10));
    assert_eq!(to_json(&s, Value::Bool(true)).unwrap(), "10");
}

#[test]
fn field_serializers_need_a_field() {
    // a field serializer on a model's fields schema: there is a model, but no field
    let named = function("named", |_| panic!("not called"));
    let mut fields = dict(vec![
        ("type", "model-fields".into()),
        (
            "fields",
            j(r#"{"a": {"type": "model-field", "schema": {"type": "int"}}}"#),
        ),
    ]);
    fields.insert(
        "serialization".into(),
        Value::Dict(dict(vec![
            ("type", "function-plain".into()),
            ("function", named),
            ("is_field_serializer", true.into()),
            ("info_arg", true.into()),
        ])),
    );
    let s = build(Value::Dict(dict(vec![
        ("type", "model".into()),
        ("cls", "M".into()),
        ("schema", Value::Dict(fields)),
    ])));
    let model = Value::Model(std::sync::Arc::new(perldantic_core::Model {
        class: "M".into(),
        fields: dict(vec![("a", Value::Int(1))]),
        fields_set: vec!["a".into()],
        extra: None,
    }));
    let message = "Error calling function `named`: RuntimeError: Model field context expected for field serialization info but no model field was found";
    assert_eq!(
        to_python(&s, model.clone()).unwrap_err(),
        SerializeError::Serialization(message.into())
    );
    assert_eq!(
        to_json(&s, model).unwrap_err(),
        SerializeError::Serialization(format!(
            "Error serializing to JSON: PydanticSerializationError: {message}"
        ))
    );
}

/// Errors building a function serializer name it, as pydantic-core's do.
#[test]
fn function_serializer_build_errors_name_the_serializer() {
    let error = |schema: String| {
        SchemaSerializer::new(&j(&schema), None)
            .unwrap_err()
            .to_string()
    };
    for kind in ["function-plain", "function-wrap"] {
        let ser = format!(r#"{{"type": "{kind}"}}"#);
        let wrapped = format!("Error building `{kind}` serializer:\n  KeyError: 'function'");
        assert_eq!(
            error(format!(r#"{{"type": "int", "serialization": {ser}}}"#)),
            wrapped
        );
        assert_eq!(
            error(format!(
                r#"{{"type": "list", "items_schema": {{"type": "int", "serialization": {ser}}}}}"#
            )),
            format!("Error building `list` serializer:\n  SchemaError: {wrapped}")
        );
    }
}
