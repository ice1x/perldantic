"""Dict keys through each serializer: `to_json` writes every key as a string, so each
serializer's `json_key` runs, and so does its fallback for keys of the wrong type."""

import pytest
from pydantic_core import SchemaSerializer

KEY_SCHEMAS = {
    'literal-str': {'type': 'literal', 'expected': ['a', 'b']},
    'literal-int': {'type': 'literal', 'expected': [1, 2]},
    'literal-mixed': {'type': 'literal', 'expected': ['a', 1, None, True]},
    'nullable': {'type': 'nullable', 'schema': {'type': 'int'}},
    'default': {'type': 'default', 'schema': {'type': 'str'}, 'default': 'x'},
    'union': {'type': 'union', 'choices': [{'type': 'int'}, {'type': 'str'}]},
    'tagged-union': {
        'type': 'tagged-union',
        'choices': {'a': {'type': 'str'}, 'b': {'type': 'int'}},
        'discriminator': 'kind',
    },
    'model-fields': {'type': 'model-fields', 'fields': {}},
    'typed-dict': {'type': 'typed-dict', 'fields': {}},
}

KEYS = ['a', 'b', 'zz', 1, 2, 3, None, True, 1.5]


@pytest.mark.parametrize('name', sorted(KEY_SCHEMAS))
@pytest.mark.parametrize('key', KEYS, ids=repr)
def test_dict_keys(name, key):
    s = SchemaSerializer({'type': 'dict', 'keys_schema': KEY_SCHEMAS[name], 'values_schema': {'type': 'int'}})
    try:
        s.to_json({key: 0})
    except Exception:
        pass
    try:
        s.to_python({key: 0}, mode='json')
    except Exception:
        pass
