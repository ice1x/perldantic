//! Tagged union serializers whose matched variant fails, at the top and inside another union,
//! and with a single variant. Outcomes follow pydantic-core 2.49.

use perldantic_core::{JsonOptions, SchemaSerializer, SerializeOptions, Value};

fn j(json: &str) -> Value {
    Value::from_json(json).unwrap()
}

/// A typed dict tagged `tag` in `k`, with `v` of type `v_type`.
fn variant(tag: &str, v_type: &str) -> String {
    format!(
        r#"{{"type": "typed-dict", "fields": {{
            "k": {{"type": "typed-dict-field", "schema": {{"type": "literal", "expected": ["{tag}"]}}}},
            "v": {{"type": "typed-dict-field", "schema": {{"type": "{v_type}"}}}}}}}}"#
    )
}

fn tagged() -> String {
    format!(
        r#"{{"type": "tagged-union", "discriminator": "k", "choices": {{"a": {}, "b": {}}}}}"#,
        variant("a", "int"),
        variant("b", "str")
    )
}

fn serializer(schema: &str) -> SchemaSerializer {
    SchemaSerializer::new(&j(schema), None).unwrap()
}

const FIELD_WARNING: &str = "PydanticSerializationUnexpectedValue(Expected `int` - serialized value may not be as expected [field_name='v', input_value='x', input_type=str])";

#[test]
fn a_matched_variant_that_fails() {
    let value = j(r#"{"k": "a", "v": "x"}"#);
    let options = SerializeOptions::default();

    // at the top: a warning for the matched variant only, and the value inferred
    let out = serializer(&tagged()).to_python(&value, &options).unwrap();
    assert_eq!(out.output, value);
    assert_eq!(
        out.warning.unwrap(),
        format!("Pydantic serializer warnings:\n  {FIELD_WARNING}")
    );

    // in a union: the error goes up and the union tries its next choice, which fits
    let fits = serializer(&format!(
        r#"{{"type": "union", "choices": [{}, {{"type": "dict", "keys_schema": {{"type": "str"}}, "values_schema": {{"type": "str"}}}}]}}"#,
        tagged()
    ));
    let out = fits.to_python(&value, &options).unwrap();
    assert_eq!((out.output, out.warning), (value.clone(), None));
    let out = fits
        .to_json(&value, &options, &JsonOptions::default())
        .unwrap();
    assert_eq!(
        (out.output.as_str(), out.warning),
        (r#"{"k":"a","v":"x"}"#, None)
    );

    // no choice fits: the union warns for each
    let out = serializer(&format!(
        r#"{{"type": "union", "choices": [{}, {{"type": "int"}}]}}"#,
        tagged()
    ))
    .to_python(&value, &options)
    .unwrap();
    assert_eq!(out.output, value);
    assert_eq!(
        out.warning.unwrap(),
        format!(
            "Pydantic serializer warnings:\n  {FIELD_WARNING}\n  PydanticSerializationUnexpectedValue(Expected `int` - serialized value may not be as expected [input_value={{'k': 'a', 'v': 'x'}}, input_type=dict])"
        )
    );
}

#[test]
fn a_single_variant_is_that_variant() {
    let single = serializer(
        r#"{"type": "tagged-union", "discriminator": "k", "choices": {"a": {"type": "int"}}}"#,
    );
    let out = single
        .to_python(&Value::Int(5), &SerializeOptions::default())
        .unwrap();
    assert_eq!((out.output, out.warning), (Value::Int(5), None));
    // built as the variant itself, as pydantic-core does
    assert!(!format!("{single:?}").contains("TaggedUnion"));
}
