"""Containers with items that ask to be left out (`default` with `on_error='omit'`), with
extra keys of every behaviour, and partial JSON: paths of the model-fields, typed-dict, tuple,
list and dict validators that upstream's tests leave out."""

import pytest
from pydantic_core import SchemaValidator

OMIT_INT = {'type': 'default', 'schema': {'type': 'int'}, 'on_error': 'omit'}

SCHEMAS = {
    'list': {'type': 'list', 'items_schema': OMIT_INT},
    'set': {'type': 'set', 'items_schema': OMIT_INT},
    'tuple-variadic': {'type': 'tuple', 'items_schema': [OMIT_INT], 'variadic_item_index': 0},
    'tuple-positional': {'type': 'tuple', 'items_schema': [OMIT_INT, {'type': 'str'}]},
    'tuple-after-variadic': {
        'type': 'tuple', 'items_schema': [{'type': 'str'}, OMIT_INT, OMIT_INT], 'variadic_item_index': 1,
    },
    'dict-values': {'type': 'dict', 'keys_schema': {'type': 'str'}, 'values_schema': OMIT_INT},
    'model-fields-extras': {
        'type': 'model-fields', 'fields': {'a': {'type': 'model-field', 'schema': {'type': 'int'}}},
        'extra_behavior': 'allow', 'extras_schema': OMIT_INT,
    },
    'typed-dict-extras': {
        'type': 'typed-dict', 'fields': {'a': {'type': 'typed-dict-field', 'schema': {'type': 'int'}}},
        'extra_behavior': 'allow', 'extras_schema': OMIT_INT,
    },
    'model-fields-omit-field': {
        'type': 'model-fields', 'fields': {'a': {'type': 'model-field', 'schema': OMIT_INT}},
    },
    'typed-dict-omit-field': {
        'type': 'typed-dict', 'fields': {'a': {'type': 'typed-dict-field', 'schema': OMIT_INT, 'required': False}},
    },
}

INPUTS = [[1, 'x', 2], (1, 'x', 2), ['a', 1, 'x', 3], {'a': 1, 'b': 'x', 'c': 2}, {'a': 'x'}, {'a': 1}, [], {}]


@pytest.mark.parametrize('name', sorted(SCHEMAS))
@pytest.mark.parametrize('value', INPUTS, ids=repr)
def test_omitted_items(name, value):
    v = SchemaValidator(SCHEMAS[name])
    for strict in (None, True):
        try:
            v.validate_python(value, strict=strict)
        except Exception:
            pass


FIELDS = {
    'a': {'type': 'model-field', 'schema': {'type': 'int'}},
    'b': {'type': 'model-field', 'schema': {'type': 'default', 'schema': {'type': 'str'}, 'default': 'd'}},
}
TD_FIELDS = {
    'a': {'type': 'typed-dict-field', 'schema': {'type': 'int'}},
    'b': {'type': 'typed-dict-field', 'schema': {'type': 'str'}, 'required': False},
}


@pytest.mark.parametrize('kind', ['model-fields', 'typed-dict'])
@pytest.mark.parametrize('extra', ['allow', 'ignore', 'forbid'])
@pytest.mark.parametrize('extras', [None, 'int', 'keys'])
@pytest.mark.parametrize('value', [{'a': 1}, {'a': 1, 'z': 2}, {'a': 1, 'z': 'x'}, {'a': 'x', 'z': 1},
                                   {'a': 1, 'b': 'y', 'z': 2, 'y': 'q'}, {1: 2, 'a': 1}], ids=repr)
def test_extra_keys(kind, extra, extras, value):
    schema = {'type': kind, 'fields': FIELDS if kind == 'model-fields' else TD_FIELDS, 'extra_behavior': extra}
    if extras and extra == 'allow':
        schema['extras_schema'] = {'type': 'int'}
        if extras == 'keys':
            schema['extras_keys_schema'] = {'type': 'str', 'max_length': 1}
    v = SchemaValidator(schema)
    for strict in (None, True):
        try:
            v.validate_python(value, strict=strict)
        except Exception:
            pass
    try:
        v.validate_python(value, extra='forbid' if extra != 'forbid' else 'allow')
    except Exception:
        pass


@pytest.mark.parametrize('kind', ['model-fields', 'typed-dict'])
@pytest.mark.parametrize('text', ['{"a": 1, "b": "x', '{"a": 1, "b": "xy"', '{"a": 1, "z": 3', '{"a": "1', '{"b": "q", "a": 2'])
@pytest.mark.parametrize('partial', [True, 'trailing-strings'])
def test_partial_json(kind, text, partial):
    v = SchemaValidator({'type': kind, 'fields': FIELDS if kind == 'model-fields' else TD_FIELDS, 'extra_behavior': 'allow',
                         'extras_schema': {'type': 'int'}})
    try:
        v.validate_json(text, allow_partial=partial)
    except Exception:
        pass


VARIADIC = {
    'head': {'type': 'tuple', 'items_schema': [{'type': 'int'}, {'type': 'int'}], 'variadic_item_index': 1},
    'tail': {
        'type': 'tuple', 'items_schema': [{'type': 'int'}, {'type': 'int'}, {'type': 'str'}], 'variadic_item_index': 1,
    },
}


@pytest.mark.parametrize('name', sorted(VARIADIC))
@pytest.mark.parametrize('fail_fast', [False, True])
@pytest.mark.parametrize('value', [('x', 'y', 'z'), (1, 'y', 'z'), (1, 'y', 'z', 'w'), (1, 2, 'q', 3, 'w'),
                                   (1, 2, 3, 4, 5), (1, 'w')], ids=repr)
def test_variadic_tuple_errors(name, fail_fast, value):
    v = SchemaValidator({**VARIADIC[name], 'fail_fast': fail_fast})
    try:
        v.validate_python(value)
    except Exception:
        pass
