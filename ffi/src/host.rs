//! Host functions over the C ABI: validator and serializer functions of the host language.
//!
//! The host registers one callback with [`pd_set_host_callback`] and refers to its functions
//! by id: a schema holds `{"$function": {"id": 7, "name": "check"}}`. When the core calls such a
//! function, the callback receives the id, the call as JSON and a reply slot, and answers with
//! [`pd_host_reply`] before returning (callbacks cannot return strings on every host).
//!
//! The call is one of:
//!
//! - `{"call": "validate", "input", "info"}` (before / after / plain validators);
//! - `{"call": "validate_wrap", "input", "handler", "info"}`, where `handler` is passed to
//!   [`pd_validator_handler_call`];
//! - `{"call": "serialize", "value", "model", "info"}`;
//! - `{"call": "property", "model", "name"}` (a computed field of a model);
//! - `{"call": "serialize_wrap", "value", "model", "handler", "info"}`, with
//!   [`pd_serializer_handler_call`];
//! - `{"call": "call", "args", "kwargs"}` (the function of a `call` schema, with its validated
//!   positional arguments as a list and keyword arguments as a dict);
//! - `{"call": "json_schema", "schema", "handler", "mode"}` (a JSON Schema function of a
//!   schema's metadata), with [`pd_json_schema_handler_call`] and
//!   [`pd_json_schema_handler_resolve_ref`];
//! - `{"call": "json_schema_extra", "json_schema", "class"}` (a `json_schema_extra` function;
//!   `class` is the model's, or `null`), which replies with the changed schema or `null`.
//!
//! `info` is `null` for functions that take none. The reply is `{"ok": value}` or
//! `{"error": {"kind", ...}}`, `kind` being what the function raised: `value` or `assertion`
//! (with `message`), `custom` (`error_type`, `message_template`, `context`), `known`
//! (`error_type`, `context`), `validation` (a validation error re-raised: `title` and pydantic's
//! `errors`), `omit`, `use_default`, `serialization` or `unexpected_value` (with `message`), or
//! `other` (`message` and the host's `id` for the exception, which comes back unchanged in the
//! `HostException` error of the outer call).

use std::ffi::{CStr, c_char, c_void};
use std::sync::RwLock;

use perldantic_core::{
    CoreError, Dict, ErrorType, HostCall, HostError, HostException, HostFunction, InputType,
    JsonSchemaError, JsonSchemaHandler, JsonSchemaMode, LocItem, SerializationInfo, SerializeError,
    SerializerHandler, UnexpectedValue, ValLineError, ValidationError, ValidationInfo,
    ValidatorHandler, Value,
};

use crate::wire;

/// The host's callback: `(function id, call JSON, reply slot)`; it must answer through
/// [`pd_host_reply`] before returning, and must not unwind. Null removes the callback.
pub type PdHostCallback = Option<unsafe extern "C" fn(u64, *const c_char, *mut PdReply)>;

/// Where the host puts its answer to one call (opaque to C).
pub struct PdReply(Option<String>);

static CALLBACK: RwLock<PdHostCallback> = RwLock::new(None);

/// Register the host's callback (or remove it with a null pointer). Functions in schemas can
/// only be called while a callback is registered.
#[unsafe(no_mangle)]
pub extern "C" fn pd_set_host_callback(callback: PdHostCallback) {
    *CALLBACK
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = callback;
}

/// Answer a call: `result` is the reply JSON, copied before this returns.
///
/// # Safety
/// `reply` is the slot the callback received, during that callback; `result` is a
/// NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pd_host_reply(reply: *mut PdReply, result: *const c_char) {
    // SAFETY: guaranteed by the caller.
    let (Some(reply), false) = (unsafe { reply.as_mut() }, result.is_null()) else {
        return;
    };
    // SAFETY: guaranteed by the caller.
    let text = unsafe { CStr::from_ptr(result) };
    reply.0 = Some(text.to_string_lossy().into_owned());
}

/// A function of the host, known by id.
#[derive(Debug)]
pub struct FfiFunction {
    pub id: u64,
    pub name: String,
}

impl FfiFunction {
    /// Run one call through the host's callback and read its reply.
    fn invoke(&self, call: &str) -> Result<Value, HostError> {
        let callback = CALLBACK
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ok_or_else(|| {
                HostError::Core(CoreError::Internal(format!(
                    "cannot call host function `{}`: no host callback is registered",
                    self.name
                )))
            })?;
        let call = std::ffi::CString::new(call).expect("JSON text has no NUL bytes");
        let mut reply = PdReply(None);
        // SAFETY: the callback is the host's, called as its registration promises.
        unsafe { callback(self.id, call.as_ptr(), &raw mut reply) };
        let text = reply.0.ok_or_else(|| {
            HostError::Core(CoreError::Internal(format!(
                "host function `{}` did not reply",
                self.name
            )))
        })?;
        parse_reply(&text)
    }
}

impl HostFunction for FfiFunction {
    fn name(&self) -> &str {
        &self.name
    }

    fn host_id(&self) -> Option<u64> {
        Some(self.id)
    }

    fn call(&self, call: HostCall<'_>) -> Result<Value, HostError> {
        let mut out = String::new();
        match call {
            HostCall::Validate { input, info } => {
                out.push_str("{\"call\":\"validate\",\"input\":");
                out.push_str(&wire::encode(&input));
                push_validation_info(info.as_ref(), &mut out);
                out.push('}');
                self.invoke(&out)
            }
            HostCall::ValidateWrap {
                input,
                handler,
                info,
            } => {
                // the host gets the address of this reference, alive until `invoke` returns
                let mut handler: &mut dyn ValidatorHandler = handler;
                out.push_str("{\"call\":\"validate_wrap\",\"input\":");
                out.push_str(&wire::encode(&input));
                push_handler((&raw mut handler).cast(), &mut out);
                push_validation_info(info.as_ref(), &mut out);
                out.push('}');
                self.invoke(&out)
            }
            HostCall::Property { model, name } => {
                out.push_str("{\"call\":\"property\",\"model\":");
                out.push_str(&wire::encode(&model));
                out.push_str(",\"name\":");
                wire::write_str(&name, &mut out);
                out.push('}');
                self.invoke(&out)
            }
            HostCall::Serialize { value, model, info } => {
                out.push_str("{\"call\":\"serialize\",\"value\":");
                out.push_str(&wire::encode(&value));
                push_model(model.as_ref(), &mut out);
                push_serialization_info(info.as_ref(), &mut out);
                out.push('}');
                self.invoke(&out)
            }
            HostCall::SerializeWrap {
                value,
                model,
                handler,
                info,
            } => {
                let mut handler: &mut dyn SerializerHandler = handler;
                out.push_str("{\"call\":\"serialize_wrap\",\"value\":");
                out.push_str(&wire::encode(&value));
                push_model(model.as_ref(), &mut out);
                push_handler((&raw mut handler).cast(), &mut out);
                push_serialization_info(info.as_ref(), &mut out);
                out.push('}');
                self.invoke(&out)
            }
            HostCall::Call { args, kwargs } => {
                out.push_str("{\"call\":\"call\",\"args\":");
                out.push_str(&wire::encode(&Value::List(args)));
                out.push_str(",\"kwargs\":");
                out.push_str(&wire::encode(&Value::Dict(kwargs)));
                out.push('}');
                self.invoke(&out)
            }
            HostCall::JsonSchema {
                schema,
                handler,
                mode,
            } => {
                let mut handler: &mut dyn JsonSchemaHandler = handler;
                out.push_str("{\"call\":\"json_schema\",\"schema\":");
                out.push_str(&wire::encode(&schema));
                push_handler((&raw mut handler).cast(), &mut out);
                out.push_str(",\"mode\":");
                out.push_str(match mode {
                    JsonSchemaMode::Validation => "\"validation\"",
                    JsonSchemaMode::Serialization => "\"serialization\"",
                });
                out.push('}');
                self.invoke(&out)
            }
            HostCall::JsonSchemaExtra { json_schema, class } => {
                out.push_str("{\"call\":\"json_schema_extra\",\"json_schema\":");
                out.push_str(&wire::encode(&Value::Dict(json_schema)));
                push_optional("class", class.map(Value::Str).as_ref(), &mut out);
                out.push('}');
                self.invoke(&out)
            }
        }
    }
}

fn push_handler(handler: *mut c_void, out: &mut String) {
    out.push_str(",\"handler\":");
    out.push_str(&(handler as usize).to_string());
}

fn push_optional(key: &str, value: Option<&Value>, out: &mut String) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    match value {
        Some(value) => out.push_str(&wire::encode(value)),
        None => out.push_str("null"),
    }
}

fn push_model(model: Option<&Value>, out: &mut String) {
    push_optional("model", model, out);
}

fn push_validation_info(info: Option<&ValidationInfo>, out: &mut String) {
    out.push_str(",\"info\":");
    let Some(info) = info else {
        out.push_str("null");
        return;
    };
    out.push_str("{\"mode\":");
    wire::write_str(info.mode.as_str(), out);
    push_optional("config", info.config.clone().map(Value::Dict).as_ref(), out);
    push_optional("context", info.context.as_ref(), out);
    push_optional("data", info.data.clone().map(Value::Dict).as_ref(), out);
    out.push_str(",\"field_name\":");
    match &info.field_name {
        Some(name) => wire::write_str(name, out),
        None => out.push_str("null"),
    }
    out.push('}');
}

fn push_serialization_info(info: Option<&SerializationInfo>, out: &mut String) {
    out.push_str(",\"info\":");
    let Some(info) = info else {
        out.push_str("null");
        return;
    };
    out.push_str("{\"mode\":");
    wire::write_str(&info.mode.to_string(), out);
    push_optional("include", info.include.as_ref(), out);
    push_optional("exclude", info.exclude.as_ref(), out);
    push_optional("context", info.context.as_ref(), out);
    out.push_str(",\"by_alias\":");
    out.push_str(match info.by_alias {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    });
    for (key, flag) in [
        ("exclude_unset", info.exclude_unset),
        ("exclude_defaults", info.exclude_defaults),
        ("exclude_none", info.exclude_none),
        ("exclude_computed_fields", info.exclude_computed_fields),
        ("round_trip", info.round_trip),
        ("serialize_as_any", info.serialize_as_any),
    ] {
        out.push_str(",\"");
        out.push_str(key);
        out.push_str("\":");
        out.push_str(if flag { "true" } else { "false" });
    }
    out.push_str(",\"field_name\":");
    match &info.field_name {
        Some(name) => wire::write_str(name, out),
        None => out.push_str("null"),
    }
    out.push('}');
}

/// An invalid reply is a fault at the host boundary.
fn bad_reply(what: &str) -> HostError {
    HostError::Core(CoreError::Internal(format!(
        "Invalid reply from a host function: {what}"
    )))
}

fn text(dict: &Dict, key: &str) -> Result<String, HostError> {
    match dict.get_str(key) {
        Some(Value::Str(s)) => Ok(s.clone()),
        _ => Err(bad_reply(&format!("`{key}` should be a string"))),
    }
}

fn context(dict: &Dict) -> Result<Option<Dict>, HostError> {
    match dict.get_str("context") {
        None | Some(Value::None) => Ok(None),
        Some(Value::Dict(context)) => Ok(Some(context.clone())),
        Some(_) => Err(bad_reply("`context` should be an object")),
    }
}

/// The reply of the host: the function's result or what it raised.
fn parse_reply(reply: &str) -> Result<Value, HostError> {
    let Value::Dict(mut reply) = wire::decode(reply).map_err(|e| bad_reply(&e.to_string()))? else {
        return Err(bad_reply("the reply should be an object"));
    };
    if let Some(value) = reply.remove_str("ok") {
        return Ok(value);
    }
    let Some(Value::Dict(error)) = reply.remove_str("error") else {
        return Err(bad_reply("the reply needs `ok` or `error`"));
    };
    Err(match text(&error, "kind")?.as_str() {
        "value" => HostError::Value(text(&error, "message")?),
        "assertion" => HostError::Assertion(text(&error, "message")?),
        "custom" => HostError::Custom {
            error_type: text(&error, "error_type")?,
            message_template: text(&error, "message_template")?,
            context: context(&error)?,
        },
        "known" => HostError::Known(
            ErrorType::new(&text(&error, "error_type")?, context(&error)?.as_ref())
                .map_err(HostError::Core)?,
        ),
        "validation" => HostError::Validation(validation_error(&error)?),
        "omit" => HostError::Omit,
        "use_default" => HostError::UseDefault,
        "serialization" => {
            HostError::Serialization(SerializeError::Serialization(text(&error, "message")?))
        }
        "unexpected_value" => HostError::Serialization(SerializeError::UnexpectedValue(
            UnexpectedValue::new_from_msg(Some(text(&error, "message")?)),
        )),
        "other" => {
            let id = match error.get_str("id") {
                Some(Value::Int(id)) => u64::try_from(*id).map_err(|_| bad_reply("bad `id`"))?,
                _ => return Err(bad_reply("`other` errors need the host's `id`")),
            };
            HostError::Other(HostException::new(text(&error, "message")?, id))
        }
        other => return Err(bad_reply(&format!("unknown error kind `{other}`"))),
    })
}

/// A validation error raised in the host (e.g. by a handler, or by validation the function
/// ran itself), rebuilt from pydantic's error details: built-in types by name, others as
/// custom errors with their message.
fn validation_error(error: &Dict) -> Result<ValidationError, HostError> {
    let title = text(error, "title")?;
    let Some(Value::List(details)) = error.get_str("errors") else {
        return Err(bad_reply("`errors` should be a list"));
    };
    let mut line_errors = Vec::with_capacity(details.len());
    for detail in details {
        let Value::Dict(detail) = detail else {
            return Err(bad_reply("each error should be an object"));
        };
        let type_ = text(detail, "type")?;
        let ctx = match detail.get_str("ctx") {
            Some(Value::Dict(ctx)) => Some(ctx.clone()),
            _ => None,
        };
        let error_type = if ErrorType::valid_type(&type_) {
            ErrorType::new(&type_, ctx.as_ref()).map_err(HostError::Core)?
        } else {
            ErrorType::new_custom_error(type_, text(detail, "msg")?, ctx)
        };
        let input = detail.get_str("input").cloned().unwrap_or(Value::None);
        let mut line = ValLineError::new(error_type, input);
        if let Some(Value::List(loc)) = detail.get_str("loc") {
            for item in loc.iter().rev() {
                line = line.with_outer_location(match item {
                    Value::Int(i) => LocItem::I(*i),
                    other => LocItem::S(other.py_str()),
                });
            }
        }
        line_errors.push(line);
    }
    Ok(ValidationError::new(
        title,
        line_errors,
        InputType::Python,
        false,
    ))
}

/// The result of a handler call as an envelope (see the crate documentation); what the
/// handler raised keeps its kind so the host can raise it again.
fn handler_envelope(result: Result<Value, HostError>) -> String {
    match result {
        Ok(value) => crate::ok_envelope(&wire::encode(&value)),
        Err(HostError::Validation(error)) => crate::validation_error(&error),
        Err(HostError::Core(error)) => crate::core_error(&error),
        Err(HostError::Other(exception)) => crate::core_error(&CoreError::Host(exception)),
        Err(HostError::Serialization(error)) => crate::serialize_error(&error),
        Err(HostError::Omit) => crate::error_envelope("PydanticOmit", "PydanticOmit()"),
        Err(HostError::UseDefault) => {
            crate::error_envelope("PydanticUseDefault", "PydanticUseDefault()")
        }
        Err(other) => crate::internal_error(&format!("unexpected handler failure: {other}")),
    }
}

/// Validate `input` with a wrap validator's `handler` (from a `validate_wrap` call), errors
/// located under `outer_location` (JSON: a string, an integer or `null`; may be null).
///
/// # Safety
/// `handler` is the value of a `validate_wrap` call that has not returned yet; the strings
/// are NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pd_validator_handler_call(
    handler: *mut c_void,
    input: *const c_char,
    outer_location: *const c_char,
) -> *mut c_char {
    crate::into_c(crate::guard(|| {
        // SAFETY: guaranteed by the caller.
        let input = unsafe { crate::value_arg(input, "input") }?;
        // SAFETY: guaranteed by the caller.
        let outer_location =
            match unsafe { crate::optional_value_arg(outer_location, "outer_location") }? {
                None => None,
                Some(Value::Int(i)) => Some(LocItem::I(i)),
                Some(Value::Str(s)) => Some(LocItem::S(s)),
                Some(other) => {
                    return Err(crate::core_error(&CoreError::Type(format!(
                        "outer_location should be a string or an integer, got {}",
                        other.type_name()
                    ))));
                }
            };
        let handler = handler.cast::<&mut dyn ValidatorHandler>();
        // SAFETY: guaranteed by the caller: the reference `call` handed out is still alive.
        let handler = unsafe { handler.as_mut() }
            .ok_or_else(|| crate::internal_error("`handler` is a null pointer"))?;
        Ok(handler_envelope(handler.validate(input, outer_location)))
    }))
}

/// Serialize `value` with a wrap serializer's `handler` (from a `serialize_wrap` call);
/// `index_key` (JSON: a list index or a dict key, or `null`; may be null) applies `include` /
/// `exclude` at that position, and a filtered-out value is a `PydanticOmit` error.
///
/// # Safety
/// As for [`pd_validator_handler_call`], with a `serialize_wrap` call's handler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pd_serializer_handler_call(
    handler: *mut c_void,
    value: *const c_char,
    index_key: *const c_char,
) -> *mut c_char {
    crate::into_c(crate::guard(|| {
        // SAFETY: guaranteed by the caller.
        let value = unsafe { crate::value_arg(value, "value") }?;
        // SAFETY: guaranteed by the caller.
        let index_key = unsafe { crate::optional_value_arg(index_key, "index_key") }?;
        let handler = handler.cast::<&mut dyn SerializerHandler>();
        // SAFETY: guaranteed by the caller: the reference `call` handed out is still alive.
        let handler = unsafe { handler.as_mut() }
            .ok_or_else(|| crate::internal_error("`handler` is a null pointer"))?;
        Ok(handler_envelope(handler.serialize(value, index_key)))
    }))
}

/// A JSON Schema generation error as an envelope: core errors keep their kind (and a host
/// exception its id), other errors are named by pydantic's exception class.
pub(crate) fn json_schema_error(error: &JsonSchemaError) -> String {
    match error {
        JsonSchemaError::Core(error) => crate::core_error(error),
        error => crate::error_envelope(error.python_name(), &error.to_string()),
    }
}

/// Run a JSON Schema handler (from a `json_schema` call that has not returned yet).
///
/// # Safety
/// As for [`pd_validator_handler_call`], with a `json_schema` call's handler.
unsafe fn json_schema_handler(
    handler: *mut c_void,
    value: *const c_char,
    name: &str,
    run: impl FnOnce(&mut dyn JsonSchemaHandler, Value) -> Result<Value, JsonSchemaError>,
) -> *mut c_char {
    crate::into_c(crate::guard(|| {
        // SAFETY: guaranteed by the caller.
        let value = unsafe { crate::value_arg(value, name) }?;
        let handler = handler.cast::<&mut dyn JsonSchemaHandler>();
        // SAFETY: guaranteed by the caller: the reference `call` handed out is still alive.
        let handler = unsafe { handler.as_mut() }
            .ok_or_else(|| crate::internal_error("`handler` is a null pointer"))?;
        Ok(match run(&mut **handler, value) {
            Ok(value) => crate::ok_envelope(&wire::encode(&value)),
            Err(error) => json_schema_error(&error),
        })
    }))
}

/// Generate the JSON Schema of the core schema `schema` with a JSON Schema function's
/// `handler` (from a `json_schema` call), with the functions the calling one wraps.
///
/// # Safety
/// As for [`pd_validator_handler_call`], with a `json_schema` call's handler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pd_json_schema_handler_call(
    handler: *mut c_void,
    schema: *const c_char,
) -> *mut c_char {
    // SAFETY: guaranteed by the caller.
    unsafe { json_schema_handler(handler, schema, "schema", |h, schema| h.generate(schema)) }
}

/// The definition the JSON Schema `json_schema` refers to with `$ref` (or `json_schema` itself
/// when it is no reference), with a JSON Schema function's `handler`.
///
/// # Safety
/// As for [`pd_validator_handler_call`], with a `json_schema` call's handler.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pd_json_schema_handler_resolve_ref(
    handler: *mut c_void,
    json_schema: *const c_char,
) -> *mut c_char {
    // SAFETY: guaranteed by the caller.
    unsafe {
        json_schema_handler(handler, json_schema, "json_schema", |h, json_schema| {
            h.resolve_ref_schema(json_schema)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    fn bad(reply: &str) -> String {
        match parse_reply(reply) {
            Err(HostError::Core(CoreError::Internal(message))) => message,
            other => panic!("{reply}: not a bad reply: {other:?}"),
        }
    }

    fn raised(reply: &str) -> HostError {
        parse_reply(reply).expect_err(reply)
    }

    #[test]
    fn replies_carry_the_result() {
        assert_eq!(
            parse_reply(r#"{"ok": [1, "a"]}"#).unwrap(),
            Value::from_json(r#"[1, "a"]"#).unwrap()
        );
    }

    #[test]
    fn replies_carry_what_the_function_raised() {
        assert!(
            matches!(raised(r#"{"error": {"kind": "value", "message": "bad"}}"#), HostError::Value(m) if m == "bad")
        );
        assert!(
            matches!(raised(r#"{"error": {"kind": "assertion", "message": "no"}}"#), HostError::Assertion(m) if m == "no")
        );
        let HostError::Custom {
            error_type,
            message_template,
            context,
        } = raised(
            r#"{"error": {"kind": "custom", "error_type": "too_many", "message_template": "{n} is too many", "context": {"n": 3}}}"#,
        )
        else {
            panic!("not custom")
        };
        assert_eq!(
            (error_type.as_str(), message_template.as_str()),
            ("too_many", "{n} is too many")
        );
        assert_eq!(context.unwrap().get_str("n"), Some(&Value::Int(3)));
        let HostError::Known(known) =
            raised(r#"{"error": {"kind": "known", "error_type": "int_parsing", "context": null}}"#)
        else {
            panic!("not known")
        };
        assert_eq!(known.type_string(), "int_parsing");
        assert!(matches!(
            raised(r#"{"error": {"kind": "known", "error_type": "no_such_error"}}"#),
            HostError::Core(_)
        ));
        assert!(matches!(
            raised(r#"{"error": {"kind": "omit"}}"#),
            HostError::Omit
        ));
        assert!(matches!(
            raised(r#"{"error": {"kind": "use_default"}}"#),
            HostError::UseDefault
        ));
        assert!(matches!(
            raised(r#"{"error": {"kind": "serialization", "message": "cannot"}}"#),
            HostError::Serialization(SerializeError::Serialization(m)) if m == "cannot"
        ));
        let HostError::Serialization(unexpected) =
            raised(r#"{"error": {"kind": "unexpected_value", "message": "odd"}}"#)
        else {
            panic!("not serialization")
        };
        assert_eq!(
            unexpected.python_name(),
            "PydanticSerializationUnexpectedValue"
        );
        let HostError::Other(exception) =
            raised(r#"{"error": {"kind": "other", "id": 7, "message": "died"}}"#)
        else {
            panic!("not other")
        };
        assert_eq!(exception.message(), "died");
        assert_eq!(exception.payload().downcast_ref::<u64>(), Some(&7));
    }

    #[test]
    fn validation_errors_are_rebuilt_from_their_details() {
        let HostError::Validation(error) = raised(
            r#"{"error": {"kind": "validation", "title": "Order", "errors": [
                {"type": "int_parsing", "loc": ["lines", 0, "qty"], "input": "x"},
                {"type": "greater_than", "loc": [], "input": 0, "ctx": {"gt": 0}},
                {"type": "my_rule", "loc": ["a"], "msg": "not my kind", "ctx": {"k": 1}}
            ]}}"#,
        ) else {
            panic!("not a validation error")
        };
        assert_eq!(error.title(), "Order");
        let lines = error.line_errors();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].error_type.type_string(), "int_parsing");
        assert_eq!(
            lines[0].location.items(),
            vec![LocItem::from("lines"), LocItem::I(0), LocItem::from("qty")]
        );
        assert_eq!(lines[1].error_type.type_string(), "greater_than");
        assert_eq!(lines[2].error_type.type_string(), "my_rule");
        assert_eq!(lines[2].input_value, Value::None, "no input given");
    }

    #[test]
    fn malformed_replies_are_internal_errors() {
        let prefix = "Invalid reply from a host function: ";
        assert!(bad("{").starts_with(&format!("{prefix}Invalid JSON")));
        assert_eq!(bad("[1]"), format!("{prefix}the reply should be an object"));
        assert_eq!(
            bad("{}"),
            format!("{prefix}the reply needs `ok` or `error`")
        );
        assert_eq!(
            bad(r#"{"error": 1}"#),
            format!("{prefix}the reply needs `ok` or `error`")
        );
        assert_eq!(
            bad(r#"{"error": {"kind": 1}}"#),
            format!("{prefix}`kind` should be a string")
        );
        assert_eq!(
            bad(r#"{"error": {"kind": "value"}}"#),
            format!("{prefix}`message` should be a string")
        );
        assert_eq!(
            bad(r#"{"error": {"kind": "nope"}}"#),
            format!("{prefix}unknown error kind `nope`")
        );
        assert_eq!(
            bad(
                r#"{"error": {"kind": "custom", "error_type": "t", "message_template": "m", "context": 1}}"#
            ),
            format!("{prefix}`context` should be an object")
        );
        assert_eq!(
            bad(r#"{"error": {"kind": "other", "message": "died"}}"#),
            format!("{prefix}`other` errors need the host's `id`")
        );
        assert_eq!(
            bad(r#"{"error": {"kind": "other", "id": -1, "message": "died"}}"#),
            format!("{prefix}bad `id`")
        );
        assert_eq!(
            bad(r#"{"error": {"kind": "validation", "title": "T", "errors": 1}}"#),
            format!("{prefix}`errors` should be a list")
        );
        assert_eq!(
            bad(r#"{"error": {"kind": "validation", "title": "T", "errors": [1]}}"#),
            format!("{prefix}each error should be an object")
        );
        assert_eq!(
            bad(
                r#"{"error": {"kind": "validation", "title": "T", "errors": [{"type": "mine", "loc": []}]}}"#
            ),
            format!("{prefix}`msg` should be a string"),
            "a custom error type needs its message"
        );
    }

    #[test]
    fn handler_results_keep_their_kind() {
        assert_eq!(handler_envelope(Ok(Value::Int(1))), r#"{"ok":1}"#);
        assert_eq!(
            handler_envelope(Err(HostError::Omit)),
            r#"{"error":{"type":"PydanticOmit","message":"PydanticOmit()"}}"#
        );
        assert_eq!(
            handler_envelope(Err(HostError::UseDefault)),
            r#"{"error":{"type":"PydanticUseDefault","message":"PydanticUseDefault()"}}"#
        );
        assert_eq!(
            handler_envelope(Err(HostError::Core(CoreError::Type("t".into())))),
            r#"{"error":{"type":"TypeError","message":"t"}}"#
        );
        assert!(
            handler_envelope(Err(HostError::Other(HostException::new("died", 3_u64))))
                .contains("died")
        );
        assert_eq!(
            handler_envelope(Err(HostError::Serialization(
                SerializeError::Serialization("cannot".into())
            ))),
            r#"{"error":{"type":"PydanticSerializationError","message":"cannot"}}"#
        );
        assert_eq!(
            handler_envelope(Err(HostError::Value("bad".into()))),
            r#"{"error":{"type":"InternalError","message":"unexpected handler failure: ValueError: bad"}}"#
        );
    }

    /// The envelope a C entry point returned, released.
    fn envelope(text: *mut c_char) -> String {
        // SAFETY: an envelope from this crate, released once.
        let out = unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned();
        unsafe { crate::pd_string_free(text) };
        out
    }

    #[test]
    fn functions_need_a_registered_callback() {
        // this test binary never registers one (ffi/tests/callbacks.rs does, in its own)
        let function = FfiFunction {
            id: 1,
            name: "check".into(),
        };
        let Err(HostError::Core(CoreError::Internal(message))) = function.invoke("{}") else {
            panic!("an internal error");
        };
        assert_eq!(
            message,
            "cannot call host function `check`: no host callback is registered"
        );
    }

    #[test]
    fn replies_to_nothing_are_ignored() {
        let mut reply = PdReply(None);
        // SAFETY: null pointers are what is tested; the reply slot outlives the calls.
        unsafe {
            pd_host_reply(ptr::null_mut(), c"1".as_ptr());
            pd_host_reply(&raw mut reply, ptr::null());
        }
        assert_eq!(reply.0, None);
    }

    #[test]
    fn handler_calls_check_their_arguments() {
        // SAFETY: NUL-terminated strings; a null handler is what is tested.
        unsafe {
            assert_eq!(
                envelope(pd_validator_handler_call(
                    ptr::null_mut(),
                    c"1".as_ptr(),
                    c"1.5".as_ptr()
                )),
                crate::core_error(&CoreError::Type(
                    "outer_location should be a string or an integer, got float".into()
                ))
            );
            for location in [ptr::null(), c"0".as_ptr(), c"\"a\"".as_ptr()] {
                assert_eq!(
                    envelope(pd_validator_handler_call(
                        ptr::null_mut(),
                        c"1".as_ptr(),
                        location
                    )),
                    crate::internal_error("`handler` is a null pointer")
                );
            }
            assert_eq!(
                envelope(pd_serializer_handler_call(
                    ptr::null_mut(),
                    c"1".as_ptr(),
                    ptr::null()
                )),
                crate::internal_error("`handler` is a null pointer")
            );
        }
    }

    #[test]
    fn serialization_info_says_whether_aliases_are_used() {
        let info = |by_alias| SerializationInfo {
            include: None,
            exclude: None,
            context: None,
            mode: perldantic_core::SerMode::Python,
            by_alias,
            exclude_unset: false,
            exclude_defaults: false,
            exclude_none: false,
            exclude_computed_fields: false,
            round_trip: false,
            serialize_as_any: false,
            field_name: None,
        };
        for (by_alias, json) in [(Some(true), "true"), (Some(false), "false"), (None, "null")] {
            let mut out = String::new();
            push_serialization_info(Some(&info(by_alias)), &mut out);
            assert!(out.contains(&format!("\"by_alias\":{json}")), "{out}");
        }
    }
}
