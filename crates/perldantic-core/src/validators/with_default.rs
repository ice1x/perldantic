//! `default` schema. Port of upstream `validators/with_default.rs`.
//!
//! Defaults are plain values, so they are always copied, which is what upstream does for
//! unhashable (mutable) defaults. A `default_factory` is a host function.

use std::sync::Arc;

use crate::build_tools::{SchemaDict, schema_err, schema_or_config_same};
use crate::core_error::{CoreError, CoreResult};
use crate::definitions::DefinitionsBuilder;
use crate::errors::{ErrorTypeDefaults, LocItem, ValError, ValLineError, ValResult};
use crate::host::{Function, HostCall};
use crate::input::Input;
use crate::value::{Dict, Value};

use super::validation_state::ValidationState;
use super::{BuildValidator, CombinedValidator, Validator, build_validator};

#[derive(Debug, Clone)]
pub enum DefaultType {
    None,
    Default(Value),
    /// A host function making the default; with `true`, it takes the data validated so far.
    DefaultFactory(Function, bool),
}

impl DefaultType {
    pub fn new(schema: &Dict) -> CoreResult<Self> {
        match (
            schema.get_as::<Value>("default")?,
            schema.get_as::<Value>("default_factory")?,
        ) {
            (Some(_), Some(_)) => {
                schema_err!("'default' and 'default_factory' cannot be used together")
            }
            (Some(default), None) => Ok(Self::Default(default)),
            // upstream takes any object and fails when calling it; the port refuses it here
            (None, Some(Value::Function(factory))) => Ok(Self::DefaultFactory(
                factory,
                schema
                    .get_as("default_factory_takes_data")?
                    .unwrap_or(false),
            )),
            (None, Some(other)) => Err(CoreError::Type(format!(
                "'{}' object is not callable",
                other.type_name()
            ))),
            (None, None) => Ok(Self::None),
        }
    }

    /// The default for validation. A factory that takes data gets what `state` has validated
    /// so far (`()` outside typed dicts and models, as upstream), and is not called once a
    /// field has failed. What a factory raises is raised.
    pub fn default_value(&self, state: &ValidationState<'_>) -> ValResult<Option<Value>> {
        match self {
            Self::None => Ok(None),
            Self::Default(default) => Ok(Some(default.clone())),
            Self::DefaultFactory(factory, takes_data) => {
                let args = if *takes_data {
                    if state.has_field_error {
                        // upstream's input is `PydanticUndefined`, which the port lacks
                        return Err(ValError::LineErrors(vec![ValLineError::new(
                            ErrorTypeDefaults::DefaultFactoryNotCalled,
                            &Value::None,
                        )]));
                    }
                    vec![
                        state
                            .data
                            .clone()
                            .map_or(Value::Tuple(Vec::new()), Value::Dict),
                    ]
                } else {
                    Vec::new()
                };
                factory
                    .call(HostCall::Call {
                        args,
                        kwargs: Dict::new(),
                    })
                    .map(Some)
                    .map_err(crate::host::HostError::into_call_error)
            }
        }
    }

    /// The default serializers compare with for `exclude_defaults`: a factory is called, unless
    /// it takes data (upstream has none to give it there).
    pub fn serialization_default(&self) -> CoreResult<Option<Value>> {
        match self {
            Self::None | Self::DefaultFactory(_, true) => Ok(None),
            Self::Default(default) => Ok(Some(default.clone())),
            Self::DefaultFactory(factory, false) => factory
                .call(HostCall::Call {
                    args: Vec::new(),
                    kwargs: Dict::new(),
                })
                .map(Some)
                .map_err(crate::host::HostError::into_core_error),
        }
    }
}

#[derive(Debug, Clone)]
enum OnError {
    Raise,
    Omit,
    Default,
}

/// The inner schema, with a default for missing input and optionally for invalid input.
#[derive(Debug)]
pub struct WithDefaultValidator {
    default: DefaultType,
    on_error: OnError,
    validator: Arc<CombinedValidator>,
    validate_default: bool,
    name: String,
}

impl BuildValidator for WithDefaultValidator {
    const EXPECTED_TYPE: &'static str = "default";

    fn build(
        schema: &Dict,
        config: Option<&Dict>,
        definitions: &mut DefinitionsBuilder<Arc<CombinedValidator>>,
    ) -> CoreResult<Arc<CombinedValidator>> {
        let default = DefaultType::new(schema)?;
        let on_error = match schema.get_as::<String>("on_error")?.as_deref() {
            Some("raise") | None => OnError::Raise,
            Some("omit") => OnError::Omit,
            Some("default") => {
                if matches!(default, DefaultType::None) {
                    return schema_err!(
                        "'on_error = default' requires a `default` or `default_factory`"
                    );
                }
                OnError::Default
            }
            // Upstream relies on its schema validation here and panics otherwise
            // (docs/DIVERGENCES.md #11).
            Some(other) => {
                return schema_err!(
                    "`on_error` should be 'raise', 'omit' or 'default', got '{other}'"
                );
            }
        };

        let sub_schema: Dict = schema.get_as_req("schema")?;
        let validator = build_validator(&sub_schema, config, definitions)?;

        let name = format!("{}[{}]", Self::EXPECTED_TYPE, validator.get_name());

        Ok(Arc::new(CombinedValidator::WithDefault(Self {
            default,
            on_error,
            validator,
            validate_default: schema_or_config_same(schema, config, "validate_default")?
                .unwrap_or(false),
            name,
        })))
    }
}

impl Validator for WithDefaultValidator {
    fn validate(
        &self,
        input: &(impl Input + ?Sized),
        state: &mut ValidationState<'_>,
    ) -> ValResult<Value> {
        match self.validator.validate(input, state) {
            Ok(v) => Ok(v),
            Err(e) => match e {
                ValError::UseDefault => Ok(self.default_value(None::<usize>, state)?.ok_or(e)?),
                e => match self.on_error {
                    OnError::Raise => Err(e),
                    OnError::Default => Ok(self.default_value(None::<usize>, state)?.ok_or(e)?),
                    OnError::Omit => Err(ValError::Omit),
                },
            },
        }
    }

    fn default_value(
        &self,
        outer_loc: Option<impl Into<LocItem>>,
        state: &mut ValidationState<'_>,
    ) -> ValResult<Option<Value>> {
        let outer_loc: Option<LocItem> = outer_loc.map(Into::into);
        let located = |e: ValError| match &outer_loc {
            Some(loc) => e.with_outer_location(loc.clone()),
            None => e,
        };
        match self.default.default_value(state).map_err(located)? {
            Some(dft) if self.validate_default => self
                .validate_default_value(&dft, state)
                .map(Some)
                .map_err(located),
            dft => Ok(dft),
        }
    }

    fn get_name(&self) -> &str {
        &self.name
    }
}

impl WithDefaultValidator {
    pub fn has_default(&self) -> bool {
        !matches!(self.default, DefaultType::None)
    }

    pub fn omit_on_error(&self) -> bool {
        matches!(self.on_error, OnError::Omit)
    }

    /// Validate the default itself. Upstream runs the full `validate`, so an invalid default
    /// with `on_error='default'` recurses until the stack overflows; here the default's own
    /// error is reported instead (docs/DIVERGENCES.md #10).
    fn validate_default_value(
        &self,
        dft: &Value,
        state: &mut ValidationState<'_>,
    ) -> ValResult<Value> {
        self.validator
            .validate(dft, state)
            .map_err(|e| match self.on_error {
                OnError::Omit if !matches!(e, ValError::UseDefault) => ValError::Omit,
                _ => e,
            })
    }
}
