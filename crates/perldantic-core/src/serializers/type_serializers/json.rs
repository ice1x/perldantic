//! `json` serializer. Port of upstream `type_serializers/json.rs`: the parsed data is
//! serialized with the inner schema, or with `round_trip` written back as JSON text.

use std::borrow::Cow;
use std::sync::Arc;

use serde::Serializer;

use crate::core_error::CoreResult;
use crate::definitions::DefinitionsBuilder;
use crate::serializers::errors::{SerResult, SerializeError, py_err_se_err};
use crate::serializers::extra::SerializationState;
use crate::serializers::infer::infer_json_key;
use crate::serializers::shared::{
    BuildSerializer, CombinedSerializer, TypeSerializer, to_json_bytes,
};
use crate::value::{Dict, Value};

use super::any::AnySerializer;

#[derive(Debug)]
pub struct JsonSerializer {
    serializer: Arc<CombinedSerializer>,
}

impl BuildSerializer for JsonSerializer {
    const EXPECTED_TYPE: &'static str = "json";

    fn build(
        schema: &Dict,
        config: Option<&Dict>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedSerializer>>,
    ) -> CoreResult<Arc<CombinedSerializer>> {
        let serializer = match schema.get_str("schema") {
            Some(Value::Dict(inner)) => CombinedSerializer::build(inner, config, definitions)?,
            _ => AnySerializer::build(schema, config, definitions)?,
        };
        Ok(Arc::new(Self { serializer }.into()))
    }
}

impl JsonSerializer {
    /// The data as compact JSON text, for `round_trip`.
    fn json_text(&self, value: &Value, state: &mut SerializationState) -> SerResult<String> {
        let bytes = to_json_bytes(value, &self.serializer, state, None, false)?;
        String::from_utf8(bytes).map_err(|e| SerializeError::Serialization(e.to_string()))
    }
}

impl TypeSerializer for JsonSerializer {
    fn to_python(&self, value: &Value, state: &mut SerializationState) -> SerResult<Value> {
        if state.extra.round_trip {
            return self.json_text(value, state).map(Value::Str);
        }
        self.serializer.to_python(value, state)
    }

    fn json_key<'a>(
        &self,
        key: &'a Value,
        state: &mut SerializationState,
    ) -> SerResult<Cow<'a, str>> {
        if state.extra.round_trip {
            return self.json_text(key, state).map(Cow::Owned);
        }
        infer_json_key(key, state)
    }

    fn serde_serialize<S: Serializer>(
        &self,
        value: &Value,
        serializer: S,
        state: &mut SerializationState,
    ) -> Result<S::Ok, S::Error> {
        if state.extra.round_trip {
            let text = self
                .json_text(value, state)
                .map_err(|e| py_err_se_err(&e))?;
            return serializer.serialize_str(&text);
        }
        self.serializer.serde_serialize(value, serializer, state)
    }

    fn get_name(&self) -> &str {
        Self::EXPECTED_TYPE
    }
}
