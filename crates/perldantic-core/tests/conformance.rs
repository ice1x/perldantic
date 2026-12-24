//! Replays the conformance cases recorded from pydantic-core (see tests/conformance/README.md).
//!
//! A case is active when every schema type it uses is registered, all its options are
//! supported and all its values can be represented; active cases must reproduce pydantic's
//! outcome exactly. Everything else is skipped and counted, so cases activate automatically as
//! validators are ported. Run with `--nocapture` to see the summary.

// The summary on stdout is the point of this runner.
#![expect(
    clippy::print_stdout,
    reason = "the conformance run reports what it checked"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use perldantic_core::{
    ArgsKwargs, Decimal, Dict, EnumMember, EnumMixin, ErrorDetails, ErrorsOptions, ExtraBehavior,
    HostData, HostInput, HostKind, InputType, JsonOptions, LocItem, Model, MultiHostUrl,
    PartialMode, SchemaSerializer, SchemaValidator, SerMode, SerializeOptions, Url, ValidateError,
    ValidateOptions, Value, WarningsMode, speedate, temporal, uuid,
};
use serde_json::Value as Json;

/// Why a case cannot run yet.
#[derive(Debug, PartialEq)]
struct Skip(String);

/// The recorded cases: upstream's tests, and Perldantic's own cases (tests/conformance/README.md).
fn cases_roots() -> [PathBuf; 2] {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance");
    [root.join("upstream"), root.join("perldantic")]
}

fn case_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            case_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "json") {
            out.push(path);
        }
    }
}

/// Decode a tagged conformance value (see the README's "Value encoding").
fn decode(json: &Json) -> Result<Value, Skip> {
    decode_in(json, false)
}

/// Decode a schema or config: there a class (`$class`, e.g. a model's `cls`) is its name, as
/// the core identifies model classes by name.
fn decode_schema(json: &Json) -> Result<Value, Skip> {
    decode_in(json, true)
}

fn decode_in(json: &Json, in_schema: bool) -> Result<Value, Skip> {
    let decode = |j: &Json| decode_in(j, in_schema);
    Ok(match json {
        Json::Null => Value::None,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else if n.is_f64() {
                Value::Float(n.as_f64().unwrap())
            } else {
                Value::BigInt(n.to_string().parse().unwrap())
            }
        }
        Json::String(s) => Value::Str(s.clone()),
        Json::Array(items) => Value::List(items.iter().map(decode).collect::<Result<_, _>>()?),
        Json::Object(map) => {
            if map.len() == 1 {
                let (tag, payload) = map.iter().next().unwrap();
                if let Some(tag) = tag.strip_prefix('$') {
                    return decode_tag(tag, payload, in_schema);
                }
            }
            Value::Dict(
                map.iter()
                    .map(|(k, v)| Ok((Value::Str(k.clone()), decode(v)?)))
                    .collect::<Result<_, Skip>>()?,
            )
        }
    })
}

fn decode_tag(tag: &str, payload: &Json, in_schema: bool) -> Result<Value, Skip> {
    let decode = |j: &Json| decode_in(j, in_schema);
    let items = |p: &Json| -> Result<Vec<Value>, Skip> {
        p.as_array().unwrap().iter().map(decode).collect()
    };
    let dict = |p: &Json| -> Result<Dict, Skip> {
        match decode(p)? {
            Value::Dict(d) => Ok(d),
            other => panic!("expected a dict, got {other:?}"),
        }
    };
    Ok(match tag {
        "tuple" => Value::Tuple(items(payload)?),
        "set" => Value::Set(items(payload)?),
        "frozenset" => Value::FrozenSet(items(payload)?),
        "bytes" => Value::Bytes(STANDARD.decode(payload.as_str().unwrap()).unwrap()),
        "float" => Value::Float(match payload.as_str().unwrap() {
            "inf" => f64::INFINITY,
            "-inf" => f64::NEG_INFINITY,
            _ => f64::NAN,
        }),
        "dict" => Value::Dict(
            payload
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| Ok((decode(&pair[0])?, decode(&pair[1])?)))
                .collect::<Result<_, Skip>>()?,
        ),
        "class" if in_schema => Value::Str(payload.as_str().unwrap().to_owned()),
        "model" => Value::Model(std::sync::Arc::new(Model {
            class: payload["class"].as_str().unwrap().to_owned(),
            fields: dict(&payload["fields"])?,
            fields_set: items(&payload["fields_set"])?,
            extra: match &payload["extra"] {
                Json::Null => None,
                extra => Some(dict(extra)?),
            },
        })),
        "date" => Value::Date(speedate::Date::parse_str(payload.as_str().unwrap()).unwrap()),
        "time" => Value::Time(speedate::Time::parse_str(payload.as_str().unwrap()).unwrap()),
        "datetime" => {
            Value::DateTime(speedate::DateTime::parse_str(payload.as_str().unwrap()).unwrap())
        }
        "timedelta" => {
            let part = |i: usize| payload[i].as_i64().unwrap();
            Value::TimeDelta(temporal::duration_from_parts(part(0), part(1), part(2)).unwrap())
        }
        "decimal" => Value::Decimal(Box::new(Decimal::parse(payload.as_str().unwrap()).unwrap())),
        "uuid" => Value::Uuid(uuid::Uuid::parse_str(payload.as_str().unwrap()).unwrap()),
        "enum" => Value::Enum(Box::new(EnumMember {
            class: payload[0].as_str().unwrap().to_owned(),
            name: payload[1].as_str().unwrap().to_owned(),
            value: decode(&payload[2])?,
            mixin: payload[3].as_str().and_then(EnumMixin::from_name),
            str_is_value: payload[4].as_bool().unwrap(),
        })),
        // `str(url)`: an empty path is kept empty so the text round-trips
        "url" => Value::Url(Box::new(
            Url::parse(payload.as_str().unwrap(), true).unwrap(),
        )),
        "multi_host_url" => Value::MultiHostUrl(Box::new(
            MultiHostUrl::parse(payload.as_str().unwrap(), true).unwrap(),
        )),
        "args_kwargs" => Value::ArgsKwargs(Box::new(ArgsKwargs::new(
            items(&payload[0])?,
            match &payload[1] {
                Json::Null => Dict::new(),
                kwargs => dict(kwargs)?,
            },
        ))),
        other => return Err(Skip(format!("value ${other}"))),
    })
}

/// Every `type` string in a schema tree; nested non-schema dicts are included, which only
/// makes the support check more conservative.
fn schema_types(json: &Json, out: &mut Vec<String>) {
    match json {
        Json::Object(map) => {
            if let Some(Json::String(t)) = map.get("type") {
                out.push(t.clone());
            }
            map.values().for_each(|v| schema_types(v, out));
        }
        Json::Array(items) => items.iter().for_each(|v| schema_types(v, out)),
        _ => {}
    }
}

fn options(json: &Json) -> Result<ValidateOptions, Skip> {
    let bool_opt = |key: &str, value: &Json| -> Result<Option<bool>, Skip> {
        match value {
            Json::Null => Ok(None),
            Json::Bool(b) => Ok(Some(*b)),
            _ => Err(Skip(format!("option {key}={value}"))),
        }
    };
    let mut opts = ValidateOptions::default();
    for (key, value) in json.as_object().unwrap() {
        match key.as_str() {
            "strict" => opts.strict = bool_opt(key, value)?,
            "from_attributes" => opts.from_attributes = bool_opt(key, value)?,
            "by_alias" => opts.by_alias = bool_opt(key, value)?,
            "by_name" => opts.by_name = bool_opt(key, value)?,
            "context" => opts.context = (!value.is_null()).then(|| decode(value)).transpose()?,
            "extra" => {
                opts.extra_behavior = match value {
                    Json::Null => None,
                    Json::String(s) => {
                        Some(s.parse().map_err(|_| Skip(format!("option extra={s}")))?)
                    }
                    _ => return Err(Skip(format!("option extra={value}"))),
                }
            }
            "allow_partial" => {
                opts.allow_partial = match value {
                    Json::Bool(b) => (*b).into(),
                    Json::String(s) if s == "trailing-strings" => PartialMode::TrailingStrings,
                    _ => return Err(Skip(format!("option allow_partial={value}"))),
                }
            }
            _ => return Err(Skip(format!("option {key}"))),
        }
    }
    Ok(opts)
}

fn loc_json(loc: &[LocItem]) -> Json {
    Json::Array(
        loc.iter()
            .map(|item| match item {
                LocItem::S(s) => Json::from(s.as_str()),
                LocItem::I(i) => Json::from(*i),
            })
            .collect(),
    )
}

/// Values compare like Python `==`, except that NaN equals NaN (a repeat of the same input).
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
        (Value::List(x), Value::List(y)) | (Value::Tuple(x), Value::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same_value(a, b))
        }
        (Value::Dict(x), Value::Dict(y)) => same_dict(x, y),
        (Value::Model(x), Value::Model(y)) => {
            x.class == y.class
                && same_dict(&x.fields, &y.fields)
                && Value::Set(x.fields_set.clone()) == Value::Set(y.fields_set.clone())
                && match (&x.extra, &y.extra) {
                    (Some(a), Some(b)) => same_dict(a, b),
                    (None, None) => true,
                    _ => false,
                }
        }
        _ => a == b,
    }
}

fn same_dict(x: &Dict, y: &Dict) -> bool {
    x.len() == y.len()
        && x.iter()
            .all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w)))
}

fn compare_errors(expected: &[Json], actual: &[ErrorDetails]) -> Result<(), String> {
    if expected.len() != actual.len() {
        return Err(format!(
            "{} errors expected, got {actual:#?}",
            expected.len()
        ));
    }
    for (exp, act) in expected.iter().zip(actual) {
        let exp_input = exp.get("input").map(decode);
        let exp_ctx = exp.get("ctx").map(decode);
        let matches = exp["type"] == act.type_.as_str()
            && exp["loc"] == loc_json(&act.loc)
            && exp["msg"] == act.msg.as_str()
            && match (exp_input, &act.input) {
                (Some(Ok(e)), Some(a)) => same_value(&e, a),
                // An unrepresentable input cannot be compared.
                (Some(Err(_)), _) | (None, None) => true,
                _ => false,
            }
            && match (exp_ctx, &act.ctx) {
                (Some(Ok(e)), Some(a)) => same_value(&e, a),
                (Some(Err(_)), Some(_)) | (None, None) => true,
                _ => false,
            };
        if !matches {
            return Err(format!("expected error {exp}, got {act:#?}"));
        }
    }
    Ok(())
}

/// Cases that depend on a documented divergence (docs/DIVERGENCES.md) are skipped.
/// The recorder wraps `SchemaSerializer`, which some pydantic checks reject; that outcome says
/// nothing about pydantic itself (the Perl runner skips these too).
fn is_recorder_artifact(case: &Json) -> bool {
    case["expected"]["exception"]["message"]
        .as_str()
        .is_some_and(|m| m.contains("'Recording"))
}

fn divergence(case: &Json) -> Option<Skip> {
    let uses_python_re = |j: &Json| j.to_string().contains(r#""regex_engine":"python-re""#);
    if uses_python_re(&case["schema"]) || uses_python_re(&case["config"]) {
        return Some(Skip("divergence #7: python-re regex engine".into()));
    }
    // Model classes are identified by name: no subclasses, proxies or builtin classes.
    let mut classes = Vec::new();
    json_classes(&case["schema"], &mut classes);
    let builtin = [
        "int", "str", "float", "bool", "bytes", "list", "tuple", "dict", "set",
    ];
    if classes.iter().any(|c| builtin.contains(&c.as_str()))
        || has_foreign_model(&case["input"], &classes)
    {
        return Some(Skip("divergence #13: model classes by name".into()));
    }
    // A set turned into a sequence comes out in Python's hash order.
    let output = &case["expected"]["output"];
    let ordered_output = case["expected"].get("json").is_some()
        || (!output.is_null()
            && output.get("$set").is_none()
            && output.get("$frozenset").is_none());
    (has_multi_item_set(&case["input"]) && ordered_output)
        .then(|| Skip("divergence #12: set iteration order".into()))
}

/// Every class (`$class`) named in a schema.
fn json_classes(json: &Json, out: &mut Vec<String>) {
    match json {
        Json::Object(map) => match map.get("$class") {
            Some(Json::String(name)) if map.len() == 1 => out.push(name.clone()),
            _ => map.values().for_each(|v| json_classes(v, out)),
        },
        Json::Array(items) => items.iter().for_each(|v| json_classes(v, out)),
        _ => {}
    }
}

/// Whether the value holds a model instance of a class the schema does not name, e.g. a
/// subclass instance.
fn has_foreign_model(json: &Json, classes: &[String]) -> bool {
    match json {
        Json::Object(map) => match map.get("$model") {
            Some(model) if map.len() == 1 => {
                let class = model["class"].as_str().unwrap_or_default();
                !classes.iter().any(|c| c == class)
                    || has_foreign_model(&model["fields"], classes)
                    || has_foreign_model(&model["extra"], classes)
            }
            _ => map.values().any(|v| has_foreign_model(v, classes)),
        },
        Json::Array(items) => items.iter().any(|v| has_foreign_model(v, classes)),
        _ => false,
    }
}

/// Schema features that call back into the host, which the core cannot do yet.
fn needs_host_callbacks(schema: &Json) -> Option<&'static str> {
    match schema {
        Json::Object(map) => {
            if map.get("post_init").is_some_and(|v| !v.is_null()) {
                return Some("post_init");
            }
            if map.get("custom_init") == Some(&Json::Bool(true)) {
                return Some("custom_init");
            }
            // a class used as a validator function is called like one
            if map
                .get("function")
                .is_some_and(|f| f.get("$class").is_some())
            {
                return Some("class as function");
            }
            map.values().find_map(needs_host_callbacks)
        }
        Json::Array(items) => items.iter().find_map(needs_host_callbacks),
        _ => None,
    }
}

fn has_multi_item_set(json: &Json) -> bool {
    match json {
        Json::Object(map) => match map.get("$set").or_else(|| map.get("$frozenset")) {
            Some(Json::Array(items)) if map.len() == 1 => items.len() > 1,
            _ => map.values().any(has_multi_item_set),
        },
        Json::Array(items) => items.iter().any(has_multi_item_set),
        _ => false,
    }
}

/// Field entries of container schemas carry a `type` too, but are not validators: they are
/// supported when their container is.
const FIELD_TYPES: &[(&str, &str)] = &[
    ("model-fields", "model-field"),
    ("typed-dict", "typed-dict-field"),
];

fn supported_types() -> Vec<&'static str> {
    with_field_types(SchemaValidator::supported_schema_types())
}

fn supported_serializer_types() -> Vec<&'static str> {
    with_field_types(SchemaSerializer::supported_schema_types())
}

fn with_field_types(containers: &[&'static str]) -> Vec<&'static str> {
    let mut types = containers.to_vec();
    for (container, field) in FIELD_TYPES {
        if types.contains(container) {
            types.push(field);
        }
    }
    types
}

/// Serializer options; `...` in `include` / `exclude` reads as `true`, which pydantic treats
/// the same way.
fn serializer_options(json: &Json) -> Result<(SerializeOptions, JsonOptions), Skip> {
    let bool_opt = |key: &str, value: &Json| -> Result<bool, Skip> {
        value
            .as_bool()
            .ok_or_else(|| Skip(format!("option {key}={value}")))
    };
    let filter = |value: &Json| -> Result<Option<Value>, Skip> {
        if value.is_null() {
            return Ok(None);
        }
        let text = value
            .to_string()
            .replace(r#"{"$object":"ellipsis"}"#, "true");
        decode(&serde_json::from_str(&text).unwrap()).map(Some)
    };
    let mut opts = SerializeOptions::default();
    let mut json_opts = JsonOptions::default();
    for (key, value) in json.as_object().unwrap() {
        match key.as_str() {
            "mode" => opts.mode = SerMode::from(value.as_str()),
            "include" => opts.include = filter(value)?,
            "exclude" => opts.exclude = filter(value)?,
            "by_alias" => opts.by_alias = value.as_bool(),
            "exclude_unset" => opts.exclude_unset = bool_opt(key, value)?,
            "exclude_defaults" => opts.exclude_defaults = bool_opt(key, value)?,
            "exclude_none" => opts.exclude_none = bool_opt(key, value)?,
            "serialize_as_any" => opts.serialize_as_any = bool_opt(key, value)?,
            "round_trip" => opts.round_trip = bool_opt(key, value)?,
            "warnings" => {
                opts.warnings = match value {
                    Json::Bool(b) => WarningsMode::from(*b),
                    Json::String(s) if s == "none" => WarningsMode::None,
                    Json::String(s) if s == "warn" => WarningsMode::Warn,
                    Json::String(s) if s == "error" => WarningsMode::Error,
                    _ => return Err(Skip(format!("option warnings={value}"))),
                }
            }
            // Only their defaults are supported (see `SerializeOptions`).
            "exclude_computed_fields" if value == &Json::Bool(false) => {}
            "polymorphic_serialization" | "context" if value.is_null() => {}
            "indent" => json_opts.indent = value.as_u64().map(|i| i as usize),
            "ensure_ascii" => json_opts.ensure_ascii = bool_opt(key, value)?,
            _ => return Err(Skip(format!("option {key}"))),
        }
    }
    Ok((opts, json_opts))
}

/// Run a `to_python` / `to_json` case against `SchemaSerializer`.
fn run_serializer_case(case: &Json) -> Result<Result<(), String>, Skip> {
    let supported = supported_serializer_types();
    let mut types = Vec::new();
    schema_types(&case["schema"], &mut types);
    if let Some(t) = types.iter().find(|t| !supported.contains(&t.as_str())) {
        return Err(Skip(format!("serializer type {t}")));
    }
    let schema = decode_schema(&case["schema"])?;
    let config = match &case["config"] {
        Json::Null => None,
        c => Some(decode_schema(c)?),
    };
    let (opts, json_opts) = serializer_options(&case["options"])?;
    let input = decode(&case["input"])?;
    let expected = &case["expected"];

    let serializer = match SchemaSerializer::new(&schema, config.as_ref()) {
        Ok(s) => s,
        Err(err) => {
            return Ok(Err(format!("building the serializer failed: {err:?}")));
        }
    };
    let want_warnings: Vec<String> = expected["warnings"]
        .as_array()
        .map(|w| w.iter().map(|m| m.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default();
    let check_warnings = |warning: Option<String>| -> Result<(), String> {
        let got: Vec<String> = warning.into_iter().collect();
        if got == want_warnings {
            Ok(())
        } else {
            Err(format!("expected warnings {want_warnings:?}, got {got:?}"))
        }
    };

    let outcome = if case["mode"] == "to_json" {
        serializer
            .to_json(&input, &opts, &json_opts)
            .map(|s| (None, Some(s.output), s.warning))
    } else {
        serializer
            .to_python(&input, &opts)
            .map(|s| (Some(s.output), None, s.warning))
    };
    Ok(match outcome {
        Ok((Some(output), _, warning)) if expected.get("output").is_some() => {
            let want = decode(&expected["output"])?;
            if same_value(&want, &output) {
                check_warnings(warning)
            } else {
                Err(format!("expected output {want:?}, got {output:?}"))
            }
        }
        Ok((_, Some(text), warning)) if expected.get("json").is_some() => {
            if expected["json"] == text.as_str() {
                check_warnings(warning)
            } else {
                Err(format!("expected JSON {}, got {text:?}", expected["json"]))
            }
        }
        Err(err) if expected.get("exception").is_some() => {
            let want_type = expected["exception"]["type"].as_str().unwrap();
            let want_message = expected["exception"]["message"].as_str().unwrap();
            if err.python_name() == want_type && err.to_string() == want_message {
                Ok(())
            } else {
                Err(format!(
                    "expected {want_type}({want_message:?}), got {}({:?})",
                    err.python_name(),
                    err.to_string()
                ))
            }
        }
        actual => Err(format!("expected {expected}, got {actual:?}")),
    })
}

/// Run one case: `Ok(Ok(()))` passed, `Ok(Err(msg))` failed, `Err(skip)` skipped.
fn run_case(case: &Json, supported: &[&str]) -> Result<Result<(), String>, Skip> {
    if let Some(skip) = divergence(case) {
        return Err(skip);
    }
    if is_recorder_artifact(case) {
        return Err(Skip("recorder artifact".into()));
    }
    if matches!(case["mode"].as_str(), Some("to_python" | "to_json")) {
        return run_serializer_case(case);
    }
    let mut types = Vec::new();
    schema_types(&case["schema"], &mut types);
    if let Some(t) = types.iter().find(|t| !supported.contains(&t.as_str())) {
        return Err(Skip(format!("schema type {t}")));
    }
    if let Some(feature) = needs_host_callbacks(&case["schema"]) {
        return Err(Skip(format!("host callbacks: {feature}")));
    }
    let schema = decode_schema(&case["schema"])?;
    let config = match &case["config"] {
        Json::Null => None,
        c => Some(decode_schema(c)?),
    };
    let opts = options(&case["options"])?;
    let expected = &case["expected"];

    let validator = match SchemaValidator::new(&schema, config.as_ref()) {
        Ok(v) => v,
        Err(err) => {
            return Ok(Err(format!("building the validator failed: {err:?}")));
        }
    };
    let result = match case["mode"].as_str().unwrap() {
        "python" => {
            let input = decode(&case["input"])?;
            let result = validator.validate_value(&input, &opts);
            // the same data read in place by a host must validate the same way
            let host = ValueHost;
            let through_host = validator.validate_host_as(
                &HostInput::new(&host, &raw const input),
                InputType::Python,
                &opts,
            );
            if let Some(difference) = differ(&result, &through_host) {
                return Ok(Err(format!("host input: {difference}")));
            }
            result
        }
        "json" => match &case["input"] {
            Json::String(text) => validator.validate_json(text, &opts),
            _ => return Err(Skip("non-string JSON input".into())),
        },
        other => panic!("unknown mode {other}"),
    };

    Ok(match (result, expected) {
        (Ok(output), _) if expected.get("output").is_some() => {
            let want = decode(&expected["output"])?;
            if same_value(&want, &output) {
                Ok(())
            } else {
                Err(format!("expected output {want:?}, got {output:?}"))
            }
        }
        (Err(ValidateError::Validation(error)), _) if expected.get("errors").is_some() => {
            let details = error.errors(&ErrorsOptions {
                include_url: false,
                ..ErrorsOptions::default()
            });
            compare_errors(expected["errors"].as_array().unwrap(), &details).and_then(|()| {
                if expected["title"] == error.title() {
                    Ok(())
                } else {
                    Err(format!(
                        "expected title {}, got {}",
                        expected["title"],
                        error.title()
                    ))
                }
            })
        }
        (Err(ValidateError::Core(err)), _) if expected.get("exception").is_some() => {
            let want = expected["exception"]["type"].as_str().unwrap();
            if err.kind().python_name() == want {
                Ok(())
            } else {
                Err(format!("expected exception {want}, got {err:?}"))
            }
        }
        (actual, _) => Err(format!("expected {expected}, got {actual:?}")),
    })
}

#[test]
fn replay_upstream_cases() {
    let mut files = Vec::new();
    for root in cases_roots() {
        case_files(&root, &mut files);
    }
    files.sort();
    let supported = supported_types();

    let (mut total, mut passed) = (0, 0);
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for file in &files {
        let cases: Vec<Json> = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        for case in &cases {
            total += 1;
            match run_case(case, &supported) {
                Ok(Ok(())) => passed += 1,
                Ok(Err(msg)) => failures.push(format!("{}: {msg}", case["id"])),
                Err(Skip(reason)) => *skipped.entry(reason).or_default() += 1,
            }
        }
    }

    let skipped_total: usize = skipped.values().sum();
    println!(
        "conformance: {total} cases, {} active, {passed} passed, {} failed, {skipped_total} skipped",
        total - skipped_total,
        failures.len()
    );
    let mut reasons: Vec<_> = skipped.iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(a.1));
    for (reason, count) in reasons.iter().take(15) {
        println!("  skipped {count:>5}: {reason}");
    }
    // Guard against silently losing the case files.
    assert!(total > 5000, "only {total} conformance cases found");
    assert!(
        failures.is_empty(),
        "{} conformance failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn decoder_handles_every_representable_tag() {
    let json: Json = serde_json::from_str(
        r#"[{"$tuple": [1]}, {"$bytes": "YQ=="}, {"$float": "-inf"}, {"$dict": [[1, "x"]]}, 18446744073709551616, 1.0, {"$set": ["a"]}]"#,
    )
    .unwrap();
    let Value::List(items) = decode(&json).unwrap() else {
        panic!("expected list")
    };
    assert_eq!(items[0], Value::Tuple(vec![Value::Int(1)]));
    assert_eq!(items[1], Value::Bytes(b"a".to_vec()));
    assert_eq!(items[2], Value::Float(f64::NEG_INFINITY));
    assert_eq!(
        items[3],
        Value::Dict([(Value::Int(1), Value::from("x"))].into_iter().collect())
    );
    assert_eq!(
        items[4],
        Value::BigInt("18446744073709551616".parse().unwrap())
    );
    assert_eq!(items[5], Value::Float(1.0));
    assert_eq!(items[6], Value::Set(vec![Value::from("a")]));
    assert_eq!(
        decode(&serde_json::from_str::<Json>(r#"{"$function": "f"}"#).unwrap()),
        Err(Skip("value $function".into()))
    );
    let class: Json = serde_json::from_str(r#"{"$class": "M"}"#).unwrap();
    assert_eq!(decode_schema(&class), Ok(Value::from("M")));
    assert_eq!(decode(&class), Err(Skip("value $class".into())));
    let model: Json = serde_json::from_str(
        r#"{"$model": {"class": "M", "fields": {"a": 1}, "fields_set": ["a"], "extra": null}}"#,
    )
    .unwrap();
    let Value::Model(model) = decode(&model).unwrap() else {
        panic!("expected a model")
    };
    assert_eq!(model.class, "M");
    assert_eq!(model.fields_set, vec![Value::from("a")]);
    assert_eq!(model.extra, None);
    let arguments: Json = serde_json::from_str(r#"{"$args_kwargs": [[1], {"a": 2}]}"#).unwrap();
    assert_eq!(
        decode(&arguments).unwrap().repr(),
        "ArgsKwargs((1,), {'a': 2})"
    );
}

#[test]
fn model_class_divergences_are_skipped() {
    let case = |schema: &str, input: &str| -> Json {
        serde_json::from_str(&format!(
            r#"{{"schema": {schema}, "config": null, "mode": "python", "input": {input}, "options": {{}}, "expected": {{"output": 1}}}}"#
        ))
        .unwrap()
    };
    let model = r#"{"type": "model", "cls": {"$class": "M"}, "schema": {"type": "any"}}"#;
    let sub = r#"{"$model": {"class": "Sub", "fields": {}, "fields_set": [], "extra": null}}"#;
    let skip = Err(Skip("divergence #13: model classes by name".into()));
    assert_eq!(run_case(&case(model, sub), &["model", "any"]), skip);
    let builtin = r#"{"type": "model", "cls": {"$class": "int"}, "schema": {"type": "any"}}"#;
    assert_eq!(run_case(&case(builtin, "1"), &["model", "any"]), skip);
    let hook =
        r#"{"type": "model", "cls": {"$class": "M"}, "post_init": "f", "schema": {"type": "any"}}"#;
    assert_eq!(
        run_case(&case(hook, "1"), &["model", "any"]),
        Err(Skip("host callbacks: post_init".into()))
    );
}

#[test]
fn serializer_cases_replay_against_schema_serializer() {
    let case = |expected: &str| -> Json {
        serde_json::from_str(&format!(
            r#"{{"schema": {{"type": "int"}}, "config": null, "mode": "to_json", "input": 1, "options": {{}}, "expected": {expected}}}"#
        ))
        .unwrap()
    };
    assert_eq!(run_case(&case(r#"{"json": "1"}"#), &[]), Ok(Ok(())));
    assert!(run_case(&case(r#"{"json": "2"}"#), &[]).unwrap().is_err());
    let unsupported: Json = serde_json::from_str(
        r#"{"schema": {"type": "complex"}, "config": null, "mode": "to_python", "input": 1, "options": {}, "expected": {"output": 1}}"#,
    )
    .unwrap();
    assert_eq!(
        run_case(&unsupported, &[]),
        Err(Skip("serializer type complex".into()))
    );
    let (opts, _) = serializer_options(
        &serde_json::from_str(
            r#"{"include": {"a": {"$object": "ellipsis"}}, "warnings": "error"}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        opts.include,
        Some(Value::from_json(r#"{"a": true}"#).unwrap())
    );
    assert_eq!(opts.warnings, WarningsMode::Error);
}

#[test]
fn recorder_artifacts_are_recognised() {
    let artifact: Json = serde_json::from_str(
        r#"{"expected": {"exception": {"type": "TypeError", "message": "'RecordingSerializer' object is not an instance of 'SchemaSerializer'"}}}"#,
    )
    .unwrap();
    assert!(is_recorder_artifact(&artifact));
    let genuine: Json = serde_json::from_str(
        r#"{"expected": {"exception": {"type": "TypeError", "message": "unhashable type: 'list'"}}}"#,
    )
    .unwrap();
    assert!(!is_recorder_artifact(&genuine));
}

#[test]
fn field_entries_are_supported_with_their_container() {
    let types = supported_types();
    assert!(types.contains(&"model-fields"));
    assert!(types.contains(&"model-field"));
    let types = supported_serializer_types();
    assert!(types.contains(&"typed-dict"));
    assert!(types.contains(&"typed-dict-field"));
}

#[test]
fn unsupported_cases_are_skipped_with_a_reason() {
    let case: Json = serde_json::from_str(
        r#"{"schema": {"type": "int"}, "config": null, "mode": "python", "input": 1, "options": {}, "expected": {"output": 1}}"#,
    )
    .unwrap();
    assert_eq!(run_case(&case, &[]), Err(Skip("schema type int".into())));
    let case: Json = serde_json::from_str(
        r#"{"schema": {"type": "any"}, "config": null, "mode": "python", "input": 1, "options": {"self_instance": 1}, "expected": {"output": 1}}"#,
    )
    .unwrap();
    assert_eq!(
        run_case(&case, &["any"]),
        Err(Skip("option self_instance".into()))
    );
}

#[test]
fn options_map_onto_validate_options() {
    let json: Json = serde_json::from_str(
        r#"{"strict": null, "extra": "forbid", "context": {"a": 1}, "allow_partial": "trailing-strings", "by_alias": false}"#,
    )
    .unwrap();
    let opts = options(&json).unwrap();
    assert_eq!(opts.strict, None);
    assert_eq!(opts.extra_behavior, Some(ExtraBehavior::Forbid));
    assert_eq!(opts.context, Some(decode(&json["context"]).unwrap()));
    assert!(matches!(opts.allow_partial, PartialMode::TrailingStrings));
    assert_eq!(opts.by_alias, Some(false));
    assert_eq!(
        options(&serde_json::from_str::<Json>(r#"{"strict": 1}"#).unwrap()).unwrap_err(),
        Skip("option strict=1".into())
    );
}

#[test]
fn mismatches_are_reported_as_failures() {
    let case: Json = serde_json::from_str(
        r#"{"schema": {"type": "any"}, "config": null, "mode": "python", "input": 1, "options": {}, "expected": {"output": 2}}"#,
    )
    .unwrap();
    assert!(run_case(&case, &["any"]).unwrap().is_err());
}

#[test]
fn documented_divergences_are_skipped() {
    let case: Json = serde_json::from_str(
        r#"{"schema": {"type": "str", "pattern": "a"}, "config": {"regex_engine": "python-re"}, "mode": "python", "input": "a", "options": {}, "expected": {"output": "a"}}"#,
    )
    .unwrap();
    assert_eq!(
        run_case(&case, &["str"]),
        Err(Skip("divergence #7: python-re regex engine".into()))
    );
    let case: Json = serde_json::from_str(
        r#"{"schema": {"type": "list"}, "config": null, "mode": "python", "input": {"$set": [1, 2]}, "options": {}, "expected": {"output": [2, 1]}}"#,
    )
    .unwrap();
    assert_eq!(
        run_case(&case, &["list"]),
        Err(Skip("divergence #12: set iteration order".into()))
    );
}

/// A host whose data is `Value`s, read in place through `HostInput`: lists are its arrays and
/// dicts with string keys its hashes, visited in their own order.
struct ValueHost;

impl HostData for ValueHost {
    type Node = *const Value;

    fn kind(&self, node: Self::Node) -> HostKind {
        // SAFETY: nodes point into the input, which outlives the validation call.
        match unsafe { &*node } {
            Value::List(_) => HostKind::Array,
            Value::Dict(dict) if dict.iter().all(|(k, _)| matches!(k, Value::Str(_))) => {
                HostKind::Hash
            }
            _ => HostKind::Value,
        }
    }

    fn to_value(&self, node: Self::Node) -> Value {
        // SAFETY: as above.
        unsafe { &*node }.clone()
    }

    fn array_len(&self, node: Self::Node) -> usize {
        // SAFETY: as above.
        match unsafe { &*node } {
            Value::List(items) => items.len(),
            _ => 0,
        }
    }

    fn array_item(&self, node: Self::Node, index: usize) -> Self::Node {
        // SAFETY: as above.
        match unsafe { &*node } {
            Value::List(items) => &raw const items[index],
            _ => unreachable!("only arrays have items"),
        }
    }

    fn hash_get(&self, node: Self::Node, key: &str) -> Option<Self::Node> {
        // SAFETY: as above.
        match unsafe { &*node } {
            Value::Dict(dict) => dict.get_str(key).map(std::ptr::from_ref),
            _ => None,
        }
    }

    fn hash_entries(&self, node: Self::Node) -> Vec<(String, Self::Node)> {
        // SAFETY: as above.
        match unsafe { &*node } {
            Value::Dict(dict) => dict
                .iter()
                .map(|(k, v)| {
                    let Value::Str(k) = k else {
                        unreachable!("hashes have string keys")
                    };
                    (k.clone(), std::ptr::from_ref(v))
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn identity(&self, node: Self::Node) -> usize {
        node as usize
    }
}

/// How two validation results differ, if they do.
fn differ(a: &Result<Value, ValidateError>, b: &Result<Value, ValidateError>) -> Option<String> {
    let errors = |e: &perldantic_core::ValidationError| {
        format!("{} {:?}", e.title(), e.errors(&ErrorsOptions::default()))
    };
    let same = match (a, b) {
        (Ok(x), Ok(y)) => same_value(x, y),
        (Err(ValidateError::Validation(x)), Err(ValidateError::Validation(y))) => {
            errors(x) == errors(y)
        }
        (Err(ValidateError::Core(x)), Err(ValidateError::Core(y))) => x == y,
        _ => false,
    };
    (!same).then(|| format!("{a:?} as a Value, {b:?} read in place"))
}
