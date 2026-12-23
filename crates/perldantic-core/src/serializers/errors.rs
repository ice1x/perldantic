//! Serialization errors. Port of upstream `serializers/errors.rs`.
//!
//! Upstream raises Python exceptions (`PydanticSerializationError`,
//! `PydanticSerializationUnexpectedValue`, `TypeError`, ...); here they are [`SerializeError`]
//! variants, which a host maps onto its own exception classes. Errors raised while writing JSON
//! travel through serde as strings with the same markers upstream uses.

use std::fmt::{self, Write as _};

use serde::ser;

use crate::core_error::CoreError;
use crate::tools::write_truncated_to_limited_bytes;
use crate::value::Value;

pub(super) static UNEXPECTED_TYPE_SER_MARKER: &str = "__PydanticSerializationUnexpectedValue__";
pub(super) static SERIALIZATION_ERR_MARKER: &str = "__PydanticSerializationError__";

/// Why serialization failed.
#[derive(Debug, Clone, PartialEq)]
pub enum SerializeError {
    /// Upstream `PydanticSerializationError`.
    Serialization(String),
    /// Upstream `PydanticSerializationUnexpectedValue`.
    UnexpectedValue(UnexpectedValue),
    /// Another upstream exception, e.g. `TypeError` for an invalid dict key.
    Core(CoreError),
}

pub type SerResult<T> = Result<T, SerializeError>;

impl SerializeError {
    /// Name of the exception class pydantic-core raises.
    pub fn python_name(&self) -> &'static str {
        match self {
            Self::Serialization(_) => "PydanticSerializationError",
            Self::UnexpectedValue(_) => "PydanticSerializationUnexpectedValue",
            Self::Core(e) => e.kind().python_name(),
        }
    }
}

impl SerializeError {
    /// The error as Python prints an exception: `Kind: message`. A host's own exception is
    /// shown as the host describes it.
    pub fn py_display(&self) -> String {
        match self {
            Self::Core(CoreError::Host(exception)) => exception.message().to_owned(),
            _ => format!("{}: {self}", self.python_name()),
        }
    }
}

impl fmt::Display for SerializeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Serialization(msg) => f.write_str(msg),
            Self::UnexpectedValue(value) => f.write_str(&value.to_string()),
            Self::Core(e) => fmt::Display::fmt(e, f),
        }
    }
}

impl std::error::Error for SerializeError {}

impl From<CoreError> for SerializeError {
    fn from(err: CoreError) -> Self {
        Self::Core(err)
    }
}

/// An error raised inside serde, as Python shows it: `Kind: message`.
pub(super) fn py_err_se_err<T: ser::Error>(error: &SerializeError) -> T {
    T::custom(error.py_display())
}

/// The error type of the JSON writer.
#[derive(Debug, Clone)]
pub struct PythonSerializerError {
    pub message: String,
}

impl fmt::Display for PythonSerializerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for PythonSerializerError {}

impl ser::Error for PythonSerializerError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        PythonSerializerError {
            message: format!("{msg}"),
        }
    }
}

/// Turn a JSON writer error back into the error upstream raises.
pub(super) fn se_err_py_err(error: &PythonSerializerError) -> SerializeError {
    let s = error.to_string();
    if let Some(msg) = s.strip_prefix(UNEXPECTED_TYPE_SER_MARKER) {
        SerializeError::UnexpectedValue(UnexpectedValue::new_from_msg(
            (!msg.is_empty()).then(|| msg.to_string()),
        ))
    } else if let Some(msg) = s.strip_prefix(SERIALIZATION_ERR_MARKER) {
        SerializeError::Serialization(msg.to_string())
    } else {
        SerializeError::Serialization(format!("Error serializing to JSON: {s}"))
    }
}

/// A value that does not match the serializer's type (upstream
/// `PydanticSerializationUnexpectedValue`), reported as a warning or, while checking union
/// members, as an error.
#[derive(Debug, Clone, PartialEq)]
pub struct UnexpectedValue {
    message: Option<String>,
    field_name: Option<String>,
    field_type: Option<String>,
    input_value: Option<Value>,
}

impl UnexpectedValue {
    pub fn new_from_msg(message: Option<String>) -> Self {
        Self {
            message,
            field_name: None,
            field_type: None,
            input_value: None,
        }
    }

    pub fn new_from_parts(
        field_name: Option<String>,
        field_type: Option<String>,
        input_value: Option<Value>,
    ) -> Self {
        Self {
            message: None,
            field_name,
            field_type,
            input_value,
        }
    }

    pub fn new(
        message: Option<String>,
        field_name: Option<String>,
        field_type: Option<String>,
        input_value: Option<Value>,
    ) -> Self {
        Self {
            message,
            field_name,
            field_type,
            input_value,
        }
    }

    /// The message, as `repr()` of the exception shows it.
    pub fn repr(&self) -> String {
        format!("PydanticSerializationUnexpectedValue({self})")
    }

    /// The message for Perl data (docs/DIVERGENCES.md #8): Perl's names of the expected type
    /// and of the value, the value written as Perl data.
    pub fn perl_text(&self) -> String {
        let mut message = self.message.clone().unwrap_or_default();
        if let Some(field_type) = &self.field_type {
            if !message.is_empty() {
                message.push_str(": ");
            }
            write!(message, "Expected `{}`", perl_type_expr(field_type)).unwrap();
            if self.input_value.is_some() {
                message.push_str(" - serialized value may not be as expected");
            }
        }
        if let Some(input_value) = &self.input_value {
            let mut value_str = String::new();
            write_truncated_to_limited_bytes(&mut value_str, &input_value.perl_repr(), 50).unwrap();
            let input_type = input_value.perl_type_name();
            if let Some(field_name) = &self.field_name {
                write!(
                    message,
                    " [field_name='{field_name}', input_value={value_str}, input_type={input_type}]"
                )
                .unwrap();
            } else {
                write!(
                    message,
                    " [input_value={value_str}, input_type={input_type}]"
                )
                .unwrap();
            }
        }
        if message.is_empty() {
            message = "Unexpected Value".to_string();
        }
        message
    }
}

/// A serializer's name (`list[int]`, `Union[str, none]`, ...) in Perl's type names
/// (`ArrayRef[Int]`, `AnyOf[Str, Undef]`, ...), as Perldantic::Types spells them.
fn perl_type_expr(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            out.push_str(perl_type_word(word));
            word.clear();
        }
    };
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.') {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn perl_type_word(word: &str) -> &str {
    match word {
        "int" => "Int",
        "str" => "Str",
        "float" => "Num",
        "bool" => "Bool",
        "bytes" => "Bytes",
        "none" => "Undef",
        "any" => "Any",
        "list" | "set" | "frozenset" => "ArrayRef",
        "tuple" => "Tuple",
        "dict" => "Map",
        "typed-dict" => "Dict",
        "Union" | "TaggedUnion" => "AnyOf",
        "nullable" => "Maybe",
        "literal" => "Literal",
        "enum" => "Enum",
        "decimal" => "Decimal",
        "uuid" => "Uuid",
        "url" => "Url",
        "multi-host-url" => "MultiHostUrl",
        "date" => "Date",
        "time" => "Time",
        "datetime" => "DateTime",
        "timedelta" => "Duration",
        "json" => "Json",
        "chain" => "Chain",
        other => other,
    }
}

impl fmt::Display for UnexpectedValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut message = self.message.clone().unwrap_or_default();

        if let Some(field_type) = &self.field_type {
            if !message.is_empty() {
                message.push_str(": ");
            }
            write!(message, "Expected `{field_type}`")?;
            if self.input_value.is_some() {
                message.push_str(" - serialized value may not be as expected");
            }
        }

        if let Some(input_value) = &self.input_value {
            let input_type = input_value.type_name();
            let mut value_str = String::new();
            write_truncated_to_limited_bytes(&mut value_str, &input_value.repr(), 50)?;
            if let Some(field_name) = &self.field_name {
                write!(
                    message,
                    " [field_name='{field_name}', input_value={value_str}, input_type={input_type}]"
                )?;
            } else {
                write!(
                    message,
                    " [input_value={value_str}, input_type={input_type}]"
                )?;
            }
        }

        if message.is_empty() {
            message = "Unexpected Value".to_string();
        }
        f.write_str(&message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostException;

    fn unexpected(
        message: Option<&str>,
        field_name: Option<&str>,
        field_type: Option<&str>,
        input_value: Option<Value>,
    ) -> UnexpectedValue {
        UnexpectedValue::new(
            message.map(str::to_owned),
            field_name.map(str::to_owned),
            field_type.map(str::to_owned),
            input_value,
        )
    }

    #[test]
    fn errors_are_named_as_pydantic_core_raises_them() {
        let serialization = SerializeError::Serialization("boom".to_owned());
        assert_eq!(serialization.python_name(), "PydanticSerializationError");
        assert_eq!(
            serialization.py_display(),
            "PydanticSerializationError: boom"
        );
        let value = SerializeError::UnexpectedValue(UnexpectedValue::new_from_msg(None));
        assert_eq!(value.python_name(), "PydanticSerializationUnexpectedValue");
        assert_eq!(
            value.py_display(),
            "PydanticSerializationUnexpectedValue: Unexpected Value"
        );
        let type_error: SerializeError = CoreError::Type("bad key".to_owned()).into();
        assert_eq!(type_error.python_name(), "TypeError");
        assert_eq!(type_error.py_display(), "TypeError: bad key");
        let host = SerializeError::Core(CoreError::Host(HostException::new("died in Perl", ())));
        assert_eq!(
            host.py_display(),
            "died in Perl",
            "a host's own exception as it is"
        );
    }

    #[test]
    fn errors_written_inside_serde_come_back() {
        let back = |message: String| se_err_py_err(&PythonSerializerError { message });
        assert_eq!(
            back(format!("{UNEXPECTED_TYPE_SER_MARKER}odd")),
            SerializeError::UnexpectedValue(UnexpectedValue::new_from_msg(Some("odd".to_owned())))
        );
        assert_eq!(
            back(UNEXPECTED_TYPE_SER_MARKER.to_owned()),
            SerializeError::UnexpectedValue(UnexpectedValue::new_from_msg(None)),
            "no message is no message"
        );
        assert_eq!(
            back(format!("{SERIALIZATION_ERR_MARKER}bad")),
            SerializeError::Serialization("bad".to_owned())
        );
        assert_eq!(
            back("disk full".to_owned()),
            SerializeError::Serialization("Error serializing to JSON: disk full".to_owned())
        );
        let custom: PythonSerializerError = ser::Error::custom("x");
        assert_eq!(custom.to_string(), "x");
        let through: PythonSerializerError =
            py_err_se_err(&SerializeError::Serialization("y".to_owned()));
        assert_eq!(through.to_string(), "PydanticSerializationError: y");
    }

    #[test]
    fn unexpected_values_describe_the_value() {
        let all = unexpected(
            Some("Bad"),
            Some("qty"),
            Some("int"),
            Some(Value::from("x")),
        );
        assert_eq!(
            all.to_string(),
            "Bad: Expected `int` - serialized value may not be as expected \
             [field_name='qty', input_value='x', input_type=str]"
        );
        assert_eq!(
            all.repr(),
            format!("PydanticSerializationUnexpectedValue({all})")
        );
        assert_eq!(
            all.perl_text(),
            "Bad: Expected `Int` - serialized value may not be as expected \
             [field_name='qty', input_value='x', input_type=Str]"
        );
        let no_field = unexpected(None, None, Some("int"), Some(Value::Int(3)));
        assert_eq!(
            no_field.to_string(),
            "Expected `int` - serialized value may not be as expected [input_value=3, input_type=int]"
        );
        let type_only = unexpected(None, None, Some("list[int]"), None);
        assert_eq!(type_only.to_string(), "Expected `list[int]`");
        assert_eq!(type_only.perl_text(), "Expected `ArrayRef[Int]`");
        let empty = unexpected(None, Some("unused"), None, None);
        assert_eq!(empty.to_string(), "Unexpected Value");
        assert_eq!(empty.perl_text(), "Unexpected Value");
        let long = UnexpectedValue::new_from_parts(None, None, Some(Value::from("y".repeat(80))));
        let text = long.to_string();
        assert!(
            text.contains("y...y") && text.len() < 100,
            "long values are cut in the middle: {text}"
        );
    }

    #[test]
    fn type_names_are_perl_types() {
        let names = [
            ("int", "Int"),
            ("str", "Str"),
            ("float", "Num"),
            ("bool", "Bool"),
            ("bytes", "Bytes"),
            ("none", "Undef"),
            ("any", "Any"),
            ("set[frozenset[int]]", "ArrayRef[ArrayRef[Int]]"),
            ("tuple[int, ...]", "Tuple[Int, ...]"),
            ("dict[str, typed-dict]", "Map[Str, Dict]"),
            ("Union[int, none]", "AnyOf[Int, Undef]"),
            ("TaggedUnion[model, dataclass]", "AnyOf[model, dataclass]"),
            ("nullable[literal[1, 2]]", "Maybe[Literal[1, 2]]"),
            ("enum", "Enum"),
            ("decimal", "Decimal"),
            ("uuid", "Uuid"),
            ("url", "Url"),
            ("multi-host-url", "MultiHostUrl"),
            ("date", "Date"),
            ("time", "Time"),
            ("datetime", "DateTime"),
            ("timedelta", "Duration"),
            ("json[any]", "Json[Any]"),
            ("chain", "Chain"),
            ("My::Class", "My::Class"),
        ];
        for (python, perl) in names {
            assert_eq!(perl_type_expr(python), perl, "{python}");
        }
    }
}
