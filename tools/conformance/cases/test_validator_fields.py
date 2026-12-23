"""Fields of model-fields and typed-dict schemas in Python and JSON: extra keys with key and
value schemas, keys that are not strings, aliases, defaults that are validated, fields left
out by `on_error='omit'`."""

import pytest
from pydantic_core import SchemaValidator

KINDS = {
    'model-fields': ('model-field', {}),
    'typed-dict': ('typed-dict-field', {'required': True}),
}


def fields(kind, specs):
    field_type, extra = KINDS[kind]
    return {name: {'type': field_type, 'schema': schema, **extra, **more} for name, (schema, more) in specs.items()}


SPECS = {
    'plain': {'a': ({'type': 'int'}, {})},
    'alias': {'a': ({'type': 'int'}, {'validation_alias': [['A'], ['x', 'y']]})},
    'omit': {'a': ({'type': 'default', 'schema': {'type': 'int'}, 'on_error': 'omit'}, {})},
    'bad-default': {'a': ({'type': 'default', 'schema': {'type': 'int'}, 'default': 'x', 'validate_default': True}, {})},
    'good-default': {'a': ({'type': 'default', 'schema': {'type': 'int'}, 'default': '7', 'validate_default': True}, {})},
}

EXTRAS = {
    'forbid': {'extra_behavior': 'forbid'},
    'ignore': {'extra_behavior': 'ignore'},
    'allow': {'extra_behavior': 'allow'},
    'allow-int': {'extra_behavior': 'allow', 'extras_schema': {'type': 'int'}},
    'allow-int-keys': {'extra_behavior': 'allow', 'extras_keys_schema': {'type': 'int'}},
    'allow-short-keys': {
        'extra_behavior': 'allow', 'extras_keys_schema': {'type': 'str', 'max_length': 1},
        'extras_schema': {'type': 'int'},
    },
}

PY_INPUTS = [{'a': 1}, {'a': 'x'}, {}, {'a': 1, 'z': 2}, {'a': 1, 'z': 'x'}, {'a': 1, 'zz': 2},
             {'a': 1, 1: 2}, {'A': 3}, {'x': {'y': 4}}, {'a': 1, '5': 6}]
JSON_INPUTS = ['{"a": 1}', '{"a": "x"}', '{}', '{"a": 1, "z": 2}', '{"a": 1, "z": "x"}', '{"a": 1, "zz": 2}',
               '{"A": 3}', '{"x": {"y": 4}}', '{"a": 1, "5": 6}', '{"a": 1, "a": 2}', '[1]']


@pytest.mark.parametrize('kind', sorted(KINDS))
@pytest.mark.parametrize('spec', sorted(SPECS))
@pytest.mark.parametrize('extra', sorted(EXTRAS))
def test_fields(kind, spec, extra):
    schema = {'type': kind, 'fields': fields(kind, SPECS[spec]), **EXTRAS[extra]}
    try:
        v = SchemaValidator(schema)
    except Exception:
        return
    for value in PY_INPUTS:
        for strict in (None, True):
            try:
                v.validate_python(value, strict=strict)
            except Exception:
                pass
    for text in JSON_INPUTS:
        try:
            v.validate_json(text)
        except Exception:
            pass


@pytest.mark.parametrize('kind', sorted(KINDS))
@pytest.mark.parametrize('loc_by_alias', [True, False])
def test_alias_locations(kind, loc_by_alias):
    v = SchemaValidator({'type': kind, 'fields': fields(kind, SPECS['alias'])}, {'loc_by_alias': loc_by_alias})
    for value in [{'A': 'x'}, {'x': {'y': 'z'}}, {}]:
        try:
            v.validate_python(value)
        except Exception:
            pass
    for text in ['{"A": "x"}', '{"x": {"y": "z"}}', '{}']:
        try:
            v.validate_json(text)
        except Exception:
            pass
