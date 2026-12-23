//! `CoreError` replaces `PyErr`: each variant maps to the Python exception class pydantic
//! would raise, so the host layer can raise the matching exception object.

use perldantic_core::{CoreError, CoreErrorKind, ValError};

#[test]
fn display_is_the_bare_message() {
    assert_eq!(CoreError::Type("bad".into()).to_string(), "bad");
    assert_eq!(
        CoreError::Schema("bad schema".into()).to_string(),
        "bad schema"
    );
}

#[test]
fn key_errors_display_the_key_repr_like_python() {
    // str(KeyError('schema')) == "'schema'"
    assert_eq!(CoreError::Key("schema".into()).to_string(), "'schema'");
    assert_eq!(
        CoreError::Key("Invalid error type: 'x'".into()).to_string(),
        "\"Invalid error type: 'x'\""
    );
    assert_eq!(CoreError::Key("schema".into()).message(), "schema");
}

#[test]
fn kind_names_the_equivalent_python_exception() {
    let cases = [
        (
            CoreError::Type(String::new()),
            CoreErrorKind::Type,
            "TypeError",
        ),
        (
            CoreError::Value(String::new()),
            CoreErrorKind::Value,
            "ValueError",
        ),
        (
            CoreError::Key(String::new()),
            CoreErrorKind::Key,
            "KeyError",
        ),
        (
            CoreError::UnicodeDecode(String::new()),
            CoreErrorKind::UnicodeDecode,
            "UnicodeDecodeError",
        ),
        (
            CoreError::Schema(String::new()),
            CoreErrorKind::Schema,
            "SchemaError",
        ),
        (
            CoreError::Internal(String::new()),
            CoreErrorKind::Internal,
            "InternalError",
        ),
        (
            CoreError::Runtime(String::new()),
            CoreErrorKind::Runtime,
            "RuntimeError",
        ),
        (
            CoreError::Overflow(String::new()),
            CoreErrorKind::Overflow,
            "OverflowError",
        ),
    ];
    for (err, kind, name) in cases {
        assert_eq!(err.kind(), kind);
        assert_eq!(kind.python_name(), name);
    }
}

#[test]
fn message_accessor_returns_the_text() {
    assert_eq!(CoreError::Value("v".into()).message(), "v");
    assert_eq!(CoreError::Runtime("r".into()).message(), "r");
    assert_eq!(CoreError::Runtime("r".into()).to_string(), "r");
}

#[test]
fn converts_into_internal_val_error() {
    let val_error: ValError = CoreError::Type("t".into()).into();
    assert!(matches!(val_error, ValError::InternalErr(CoreError::Type(ref m)) if m == "t"));
}
