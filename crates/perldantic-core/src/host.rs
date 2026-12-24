//! Functions of the host language, called from inside the core: the Python callables of
//! upstream `function-*` schemas and serializer functions (default factories and hooks come
//! with the tasks that need them).
//!
//! A schema holds a function as a [`Value::Function`]. The core calls it with a [`HostCall`]
//! describing the arguments and gets back a value or a [`HostError`], which stands for what the
//! Python function would have raised.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use crate::core_error::CoreError;
use crate::errors::{ErrorType, LocItem, ValError, ValidationError};
use crate::input::InputType;
use crate::json_schema::{JsonSchemaError, JsonSchemaMode};
use crate::value::{Dict, Value};

/// A function of the host language.
pub trait HostFunction: Send + Sync + fmt::Debug {
    /// The function's name, as upstream's `function_name()` gives it; validator names embed it.
    fn name(&self) -> &str;

    /// Call the function.
    fn call(&self, call: HostCall<'_>) -> Result<Value, HostError>;

    /// The host's own identifier for the function, if it keeps one (an FFI host refers to
    /// its functions by id).
    fn host_id(&self) -> Option<u64> {
        None
    }
}

/// A host function held in a schema. Two handles are equal when they are the same function.
#[derive(Clone)]
pub struct Function(Arc<dyn HostFunction>);

impl Function {
    pub fn new(function: impl HostFunction + 'static) -> Self {
        Self(Arc::new(function))
    }

    pub fn name(&self) -> &str {
        self.0.name()
    }

    pub fn call(&self, call: HostCall<'_>) -> Result<Value, HostError> {
        self.0.call(call)
    }

    pub fn host_id(&self) -> Option<u64> {
        self.0.host_id()
    }
}

impl fmt::Debug for Function {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Function({:?})", self.0)
    }
}

impl PartialEq for Function {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The arguments of a call, by what the function is for.
pub enum HostCall<'a> {
    /// A `function-before`, `-after` or `-plain` validator: `f(input[, info])`.
    Validate {
        input: Value,
        info: Option<ValidationInfo>,
    },
    /// A `function-wrap` validator: `f(input, handler[, info])`; the handler runs the wrapped
    /// schema.
    ValidateWrap {
        input: Value,
        handler: &'a mut dyn ValidatorHandler,
        info: Option<ValidationInfo>,
    },
    /// A plain serializer function: `f([model, ]value[, info])`; `model` is given to field
    /// serializers.
    Serialize {
        value: Value,
        model: Option<Value>,
        info: Option<SerializationInfo>,
    },
    /// A computed field: the value of property `name` of `model` (upstream reads the
    /// property of the Python object; see docs/DIVERGENCES.md #20).
    Property { model: Value, name: String },
    /// A wrap serializer function: `f([model, ]value, handler[, info])`; the handler runs the
    /// wrapped serializer.
    SerializeWrap {
        value: Value,
        model: Option<Value>,
        handler: &'a mut dyn SerializerHandler,
        info: Option<SerializationInfo>,
    },
    /// The function of a `call` schema: `f(*args, **kwargs)` with the validated arguments.
    Call { args: Vec<Value>, kwargs: Dict },
    /// A function of `pydantic_js_functions` or `pydantic_js_annotation_functions` in a
    /// schema's metadata: `f(schema, handler)` returns the JSON Schema of `schema`, usually by
    /// changing what the handler generates. `mode` is the handler's `mode`.
    JsonSchema {
        schema: Value,
        handler: &'a mut dyn JsonSchemaHandler,
        mode: JsonSchemaMode,
    },
    /// A `json_schema_extra` function: a callable `pydantic_js_extra` in a schema's metadata,
    /// or `json_schema_extra` in a model's config (with the model's `class`). Python's
    /// function changes `json_schema` in place; here it returns the changed schema, or `None`
    /// to keep it.
    JsonSchemaExtra {
        json_schema: Dict,
        class: Option<String>,
    },
}

/// The `handler` of a JSON Schema function (upstream `GetJsonSchemaHandler`).
pub trait JsonSchemaHandler {
    /// Generate the JSON Schema of a core schema, with the functions that the calling one
    /// wraps.
    fn generate(&mut self, schema: Value) -> Result<Value, JsonSchemaError>;

    /// The definition a `{"$ref": ...}` JSON Schema refers to (a copy: changing it changes
    /// the definition only when a function returns it); any other schema is returned as it
    /// is.
    fn resolve_ref_schema(&mut self, json_schema: Value) -> Result<Value, JsonSchemaError>;
}

/// What upstream passes to validator functions that take `info` (`ValidationInfo`).
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationInfo {
    /// The schema's config.
    pub config: Option<Dict>,
    /// The `context` given to the validation call.
    pub context: Option<Value>,
    /// The fields validated so far, for field validators of models and typed dicts.
    pub data: Option<Dict>,
    /// The field being validated.
    pub field_name: Option<String>,
    /// `python` or `json`, as the input was given (upstream's `mode`).
    pub mode: InputType,
}

/// What upstream passes to serializer functions that take `info` (`SerializationInfo`).
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the flags mirror pydantic's SerializationInfo attributes"
)]
pub struct SerializationInfo {
    pub include: Option<Value>,
    pub exclude: Option<Value>,
    pub context: Option<Value>,
    /// `python`, `json` or another mode name given to `to_python`.
    pub mode: crate::serializers::SerMode,
    pub by_alias: Option<bool>,
    pub exclude_unset: bool,
    pub exclude_defaults: bool,
    pub exclude_none: bool,
    pub exclude_computed_fields: bool,
    pub round_trip: bool,
    pub serialize_as_any: bool,
    /// The field being serialized, for field serializers.
    pub field_name: Option<String>,
}

/// The `handler` of a wrap serializer: serializes a value with the wrapped schema (always to
/// Python values, as upstream's `SerializationCallable`).
pub trait SerializerHandler {
    /// Serialize `value`. With `index_key` (a list index or dict key), `include` / `exclude`
    /// apply to that position, and a value they filter out raises `HostError::Omit`.
    fn serialize(&mut self, value: Value, index_key: Option<Value>) -> Result<Value, HostError>;
}

/// The `handler` of a wrap validator: validates a value with the wrapped schema.
pub trait ValidatorHandler {
    /// Validate `input`; errors are located under `outer_location` when given.
    fn validate(
        &mut self,
        input: Value,
        outer_location: Option<LocItem>,
    ) -> Result<Value, HostError>;
}

/// What a host function raised.
#[derive(Debug, Clone)]
pub enum HostError {
    /// A `ValueError`: reported as a `value_error` with the message.
    Value(String),
    /// An `AssertionError`: reported as an `assertion_error` with the message.
    Assertion(String),
    /// A `PydanticCustomError`: an error with its own type and message template.
    Custom {
        error_type: String,
        message_template: String,
        context: Option<Dict>,
    },
    /// A `PydanticKnownError`: one of the built-in error types.
    Known(ErrorType),
    /// A `ValidationError`, e.g. from a wrap validator's handler, re-raised.
    Validation(ValidationError),
    /// `PydanticOmit`: leave the item out.
    Omit,
    /// `PydanticUseDefault`: use the field's default.
    UseDefault,
    /// A failure of the core itself inside the call (e.g. a schema error in the handler).
    Core(CoreError),
    /// A serialization error (`PydanticSerializationError`,
    /// `PydanticSerializationUnexpectedValue`), e.g. from a wrap serializer's handler.
    Serialization(crate::serializers::SerializeError),
    /// Any other exception: it aborts validation and reaches the caller unchanged.
    Other(HostException),
    /// A JSON Schema generation error, e.g. from a JSON Schema function's handler, re-raised.
    JsonSchema(JsonSchemaError),
}

impl From<JsonSchemaError> for HostError {
    fn from(error: JsonSchemaError) -> Self {
        Self::JsonSchema(error)
    }
}

/// An exception of the host language that passes through the core unchanged, e.g. a Perl
/// exception object raised by a validator function.
#[derive(Clone)]
pub struct HostException {
    message: String,
    payload: Arc<dyn Any + Send + Sync>,
}

impl HostException {
    /// `message` is what the core reports when it has to show the exception as text.
    pub fn new(message: impl Into<String>, payload: impl Any + Send + Sync) -> Self {
        Self {
            message: message.into(),
            payload: Arc::new(payload),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// The host's own exception, for the host to raise again.
    pub fn payload(&self) -> &(dyn Any + Send + Sync) {
        &*self.payload
    }
}

impl fmt::Debug for HostException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HostException({:?})", self.message)
    }
}

impl fmt::Display for HostException {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl PartialEq for HostException {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.payload, &other.payload)
    }
}

impl Eq for HostException {}

impl HostError {
    /// Port of upstream `convert_err`: what the raised exception means for validation of
    /// `input`.
    pub(crate) fn into_val_error(self, input: &Value) -> ValError {
        use crate::errors::ValLineError;
        let line = |error_type| ValError::LineErrors(vec![ValLineError::new(error_type, input)]);
        match self {
            Self::Value(message) => line(ErrorType::ValueError {
                error: Some(message),
                context: None,
            }),
            Self::Assertion(message) => line(ErrorType::AssertionError {
                error: Some(message),
                context: None,
            }),
            Self::Custom {
                error_type,
                message_template,
                context,
            } => line(ErrorType::new_custom_error(
                error_type,
                message_template,
                context,
            )),
            Self::Known(error_type) => line(error_type),
            Self::Validation(error) => ValError::LineErrors(error.into_line_errors()),
            Self::Omit => ValError::Omit,
            Self::UseDefault => ValError::UseDefault,
            Self::Core(error) => ValError::InternalErr(error),
            Self::Other(exception) => ValError::InternalErr(CoreError::Host(exception)),
            Self::Serialization(error) => ValError::InternalErr(match error {
                crate::serializers::SerializeError::Core(error) => error,
                other => CoreError::Value(other.py_display()),
            }),
            Self::JsonSchema(error) => ValError::InternalErr(match error {
                JsonSchemaError::Core(error) => error,
                other => CoreError::Value(other.to_string()),
            }),
        }
    }
}

impl HostError {
    /// What the function of a `call` schema raised: upstream calls it outside any validation
    /// error handling, so the exception reaches the caller as it is, not as a validation error.
    pub(crate) fn into_call_error(self) -> ValError {
        match self {
            Self::Validation(error) => ValError::LineErrors(error.into_line_errors()),
            Self::Omit => ValError::Omit,
            Self::UseDefault => ValError::UseDefault,
            other => ValError::InternalErr(other.into_core_error()),
        }
    }

    /// What a host function called outside validation raised, as the core raises it: a
    /// `ValueError` or `AssertionError` as a `ValueError`, a core or host exception unchanged,
    /// anything else as a `ValueError` with its text.
    pub(crate) fn into_core_error(self) -> CoreError {
        match self {
            Self::Value(message) | Self::Assertion(message) => CoreError::Value(message),
            Self::Core(error) => error,
            Self::Other(exception) => CoreError::Host(exception),
            other => CoreError::Value(other.to_string()),
        }
    }
}

/// Python's `str()` of the raised exception with its class, as `{err}` shows a `PyErr`.
impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(message) => write!(f, "ValueError: {message}"),
            Self::Assertion(message) => write!(f, "AssertionError: {message}"),
            Self::Custom {
                error_type,
                message_template,
                context,
            } => {
                let error =
                    ErrorType::new_custom_error(error_type, message_template, context.clone());
                write!(
                    f,
                    "PydanticCustomError: {}",
                    error
                        .render_message(InputType::Python)
                        .unwrap_or_else(|_| message_template.clone())
                )
            }
            Self::Known(error_type) => write!(
                f,
                "PydanticKnownError: {}",
                error_type
                    .render_message(InputType::Python)
                    .unwrap_or_default()
            ),
            Self::Validation(error) => write!(f, "ValidationError: {error}"),
            Self::Omit => f.write_str("PydanticOmit: PydanticOmit()"),
            Self::UseDefault => f.write_str("PydanticUseDefault: PydanticUseDefault()"),
            Self::Core(error) => write!(f, "{}: {error}", error.kind().python_name()),
            Self::Serialization(error) => f.write_str(&error.py_display()),
            Self::Other(exception) => f.write_str(exception.message()),
            Self::JsonSchema(error) => write!(f, "{}: {error}", error.python_name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::ValLineError;
    use crate::serializers::{SerializeError, UnexpectedValue};

    #[derive(Debug)]
    struct Shout;

    impl HostFunction for Shout {
        fn name(&self) -> &'static str {
            "shout"
        }

        fn call(&self, _call: HostCall<'_>) -> Result<Value, HostError> {
            Ok(Value::from("HEY"))
        }
    }

    fn exception(message: &str) -> HostException {
        HostException::new(message, message.to_string())
    }

    fn invalid_int() -> ValidationError {
        let line = ValLineError::new(ErrorType::IntParsing { context: None }, Value::from("x"));
        ValidationError::new("int", vec![line], InputType::Python, false)
    }

    fn types(error: ValError) -> Vec<String> {
        match error {
            ValError::LineErrors(lines) => {
                lines.iter().map(|l| l.error_type.type_string()).collect()
            }
            other => panic!("not line errors: {other:?}"),
        }
    }

    fn internal(error: ValError) -> CoreError {
        match error {
            ValError::InternalErr(error) => error,
            other => panic!("not an internal error: {other:?}"),
        }
    }

    #[test]
    fn functions_are_equal_when_they_are_the_same_function() {
        let shout = Function::new(Shout);
        assert_eq!(shout.clone(), shout);
        assert_ne!(Function::new(Shout), shout);
        assert_eq!(format!("{shout:?}"), "Function(Shout)");
        assert_eq!(shout.name(), "shout");
        assert_eq!(shout.host_id(), None);
        let call = HostCall::Call {
            args: vec![],
            kwargs: Dict::new(),
        };
        assert_eq!(shout.call(call).unwrap(), Value::from("HEY"));
    }

    #[test]
    fn host_exceptions_keep_their_payload() {
        let died = exception("died at line 3");
        assert_eq!(died.message(), "died at line 3");
        assert_eq!(died.to_string(), "died at line 3");
        assert_eq!(format!("{died:?}"), r#"HostException("died at line 3")"#);
        assert_eq!(
            died.payload().downcast_ref::<String>().unwrap(),
            "died at line 3"
        );
        assert_eq!(died.clone(), died, "the same payload");
        assert_ne!(exception("died at line 3"), died, "another payload");
    }

    #[test]
    fn raised_exceptions_show_as_python_prints_them() {
        let shown = |error: HostError| error.to_string();
        assert_eq!(shown(HostError::Value("bad".into())), "ValueError: bad");
        assert_eq!(
            shown(HostError::Assertion("no".into())),
            "AssertionError: no"
        );
        let mut context = Dict::new();
        context.insert(Value::from("n"), Value::from(3_i64));
        assert_eq!(
            shown(HostError::Custom {
                error_type: "too_many".into(),
                message_template: "{n} is too many".into(),
                context: Some(context),
            }),
            "PydanticCustomError: 3 is too many"
        );
        assert_eq!(
            shown(HostError::Custom {
                error_type: "too_many".into(),
                message_template: "{n} is too many".into(),
                context: None,
            }),
            "PydanticCustomError: {n} is too many",
            "a template its context cannot fill is shown as it is"
        );
        assert_eq!(
            shown(HostError::Known(ErrorType::IntParsing { context: None })),
            "PydanticKnownError: Input should be a valid integer, unable to parse string as an integer"
        );
        assert!(
            shown(HostError::Validation(invalid_int()))
                .starts_with("ValidationError: 1 validation error for int")
        );
        assert_eq!(shown(HostError::Omit), "PydanticOmit: PydanticOmit()");
        assert_eq!(
            shown(HostError::UseDefault),
            "PydanticUseDefault: PydanticUseDefault()"
        );
        assert_eq!(
            shown(HostError::Core(CoreError::Type("not a dict".into()))),
            "TypeError: not a dict"
        );
        assert_eq!(
            shown(HostError::Serialization(SerializeError::Serialization(
                "cannot".into()
            ))),
            "PydanticSerializationError: cannot"
        );
        assert_eq!(shown(HostError::Other(exception("died"))), "died");
    }

    #[test]
    fn what_validator_functions_raise_becomes_validation_errors() {
        let input = Value::from("x");
        let convert = |error: HostError| error.into_val_error(&input);
        assert_eq!(
            types(convert(HostError::Value("bad".into()))),
            ["value_error"]
        );
        assert_eq!(
            types(convert(HostError::Assertion("no".into()))),
            ["assertion_error"]
        );
        let custom = HostError::Custom {
            error_type: "too_many".into(),
            message_template: "too many".into(),
            context: None,
        };
        assert_eq!(types(convert(custom)), ["too_many"]);
        assert_eq!(
            types(convert(HostError::Known(ErrorType::IntParsing {
                context: None
            }))),
            ["int_parsing"]
        );
        assert_eq!(
            types(convert(HostError::Validation(invalid_int()))),
            ["int_parsing"]
        );
        assert!(matches!(convert(HostError::Omit), ValError::Omit));
        assert!(matches!(
            convert(HostError::UseDefault),
            ValError::UseDefault
        ));
        let core = internal(convert(HostError::Core(CoreError::Type("t".into()))));
        assert!(matches!(core, CoreError::Type(message) if message == "t"));
        let host = internal(convert(HostError::Other(exception("died"))));
        assert!(matches!(host, CoreError::Host(e) if e.message() == "died"));
    }

    #[test]
    fn serialization_errors_in_validator_functions_abort_validation() {
        let input = Value::from("x");
        let core = HostError::Serialization(SerializeError::Core(CoreError::Key("k".into())));
        assert!(matches!(
            internal(core.into_val_error(&input)),
            CoreError::Key(_)
        ));
        let unexpected = HostError::Serialization(SerializeError::UnexpectedValue(
            UnexpectedValue::new_from_msg(Some("odd".into())),
        ));
        let error = internal(unexpected.into_val_error(&input));
        assert!(
            matches!(&error, CoreError::Value(message) if message == "PydanticSerializationUnexpectedValue: odd"),
            "{error:?}"
        );
    }

    #[test]
    fn what_called_functions_raise_reaches_the_caller() {
        let message = |error: HostError| match internal(error.into_call_error()) {
            CoreError::Value(message) => message,
            other => panic!("not a ValueError: {other:?}"),
        };
        assert_eq!(message(HostError::Value("bad".into())), "bad");
        assert_eq!(message(HostError::Assertion("no".into())), "no");
        assert_eq!(
            message(HostError::Known(ErrorType::IntParsing { context: None })),
            "PydanticKnownError: Input should be a valid integer, unable to parse string as an integer"
        );
        let custom = HostError::Custom {
            error_type: "too_many".into(),
            message_template: "too many".into(),
            context: None,
        };
        assert_eq!(message(custom), "PydanticCustomError: too many");
        assert_eq!(
            message(HostError::Serialization(SerializeError::Serialization(
                "cannot".into()
            ))),
            "PydanticSerializationError: cannot"
        );
        assert_eq!(
            types(HostError::Validation(invalid_int()).into_call_error()),
            ["int_parsing"]
        );
        assert!(matches!(HostError::Omit.into_call_error(), ValError::Omit));
        assert!(matches!(
            HostError::UseDefault.into_call_error(),
            ValError::UseDefault
        ));
        let core = internal(HostError::Core(CoreError::Type("t".into())).into_call_error());
        assert!(matches!(core, CoreError::Type(_)));
        let host = internal(HostError::Other(exception("died")).into_call_error());
        assert!(matches!(host, CoreError::Host(e) if e.message() == "died"));
    }

    #[test]
    fn json_schema_errors_keep_their_kind() {
        let invalid = HostError::from(JsonSchemaError::InvalidForJsonSchema("no".into()));
        assert_eq!(invalid.to_string(), "PydanticInvalidForJsonSchema: no");
        let core = HostError::from(JsonSchemaError::Core(CoreError::Key("k".into())));
        assert_eq!(core.to_string(), "KeyError: 'k'");
        // they abort validation, should a validator function raise one
        let input = Value::from("x");
        assert!(matches!(
            internal(core.into_val_error(&input)),
            CoreError::Key(_)
        ));
        assert!(matches!(
            internal(invalid.into_val_error(&input)),
            CoreError::Value(message) if message == "no"
        ));
    }
}
