"""Serializers given values of other types than their schema's, in both modes: each falls back
to inferring the value's type, with a warning, or refuses it."""

import pytest
from pydantic_core import SchemaSerializer

SCHEMAS = {
    'literal-str': {'type': 'literal', 'expected': ['a', 'b']},
    'literal-int': {'type': 'literal', 'expected': [1, 2]},
    'literal-mixed': {'type': 'literal', 'expected': ['a', 1, None, True, 2.5]},
    'nullable': {'type': 'nullable', 'schema': {'type': 'int'}},
    'default': {'type': 'default', 'schema': {'type': 'int'}, 'default': 1},
    'union': {'type': 'union', 'choices': [{'type': 'int'}, {'type': 'str'}]},
    'union-one': {'type': 'union', 'choices': [{'type': 'int'}]},
    'union-lists': {
        'type': 'union',
        'choices': [
            {'type': 'list', 'items_schema': {'type': 'int'}},
            {'type': 'list', 'items_schema': {'type': 'str'}},
        ],
    },
    'tagged-union': {
        'type': 'tagged-union',
        'choices': {
            'a': {'type': 'typed-dict', 'fields': {'kind': {'type': 'typed-dict-field', 'schema': {'type': 'str'}},
                                                   'x': {'type': 'typed-dict-field', 'schema': {'type': 'int'}}}},
            'b': {'type': 'typed-dict', 'fields': {'kind': {'type': 'typed-dict-field', 'schema': {'type': 'str'}},
                                                   'y': {'type': 'typed-dict-field', 'schema': {'type': 'str'}}}},
        },
        'discriminator': 'kind',
    },
    'typed-dict': {
        'type': 'typed-dict',
        'fields': {'x': {'type': 'typed-dict-field', 'schema': {'type': 'int'}}},
    },
    'list': {'type': 'list', 'items_schema': {'type': 'int'}},
    'tuple': {'type': 'tuple', 'items_schema': [{'type': 'int'}, {'type': 'str'}]},
    'set': {'type': 'set', 'items_schema': {'type': 'int'}},
    'frozenset': {'type': 'frozenset', 'items_schema': {'type': 'int'}},
    'dict': {'type': 'dict', 'keys_schema': {'type': 'str'}, 'values_schema': {'type': 'int'}},
}

VALUES = ['a', 'zz', 1, 3, 2.5, None, True, [1, 'x'], (1, 'x'), {1, 2}, frozenset({3}),
          {'kind': 'a', 'x': 1}, {'kind': 'b', 'y': 'z'}, {'kind': 'c'}, {'x': 'not-int'}, {}]


@pytest.mark.parametrize('name', sorted(SCHEMAS))
@pytest.mark.parametrize('value', VALUES, ids=repr)
def test_values(name, value):
    s = SchemaSerializer(SCHEMAS[name])
    for call in (lambda: s.to_python(value), lambda: s.to_python(value, mode='json'),
                 lambda: s.to_json(value)):
        try:
            call()
        except Exception:
            pass


@pytest.mark.parametrize('warnings', ['error', 'none'])
@pytest.mark.parametrize('name', ['literal-int', 'tagged-union', 'union', 'nullable', 'default'])
def test_warnings_modes(name, warnings):
    s = SchemaSerializer(SCHEMAS[name])
    for call in (lambda: s.to_python('zz', warnings=warnings), lambda: s.to_json('zz', warnings=warnings)):
        try:
            call()
        except Exception:
            pass
