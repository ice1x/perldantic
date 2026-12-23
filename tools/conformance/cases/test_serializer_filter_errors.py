"""include / exclude that pydantic-core refuses or reads in unusual ways: negative indices,
values of the wrong type, `__all__` keys, filters on items of sets, generators and dicts with
non-string keys, and objects without a known type as keys and values."""

import pytest
from pydantic_core import SchemaSerializer, core_schema as cs

SCHEMAS = {
    'list': cs.list_schema(cs.int_schema()),
    'set': cs.set_schema(cs.int_schema()),
    'tuple': cs.tuple_variable_schema(cs.int_schema()),
    'dict': cs.dict_schema(cs.str_schema(), cs.int_schema()),
    'int-dict': cs.dict_schema(cs.int_schema(), cs.list_schema(cs.int_schema())),
    'any': cs.any_schema(),
    'generator': cs.generator_schema(cs.int_schema()),
}

VALUES = {
    'list': [1, 2, 3],
    'set': {1, 2, 3},
    'tuple': (1, 2, 3),
    'dict': {'a': 1, 'b': 2},
    'int-dict': {1: [1, 2], 2: [3]},
    'any': {'a': [1, 2], 1: (3, 4)},
}

FILTERS = [
    {-1}, {1: -1}, {-1: True}, {1: {-1}}, {'a': 'x'}, {1.5}, {'__all__': 1}, {'__all__': {0}},
    {'__all__': True, 1: {0}}, {0: None}, {0: False}, {1: ..., 2: True}, {True}, {10**20}, [0], 'a', 3,
]


@pytest.mark.parametrize('name', sorted(SCHEMAS))
@pytest.mark.parametrize('flt', FILTERS, ids=repr)
@pytest.mark.parametrize('which', ['include', 'exclude'])
def test_filters(name, flt, which):
    s = SchemaSerializer(SCHEMAS[name])
    value = VALUES.get(name, [1, 2, 3])
    for call in (s.to_python, s.to_json):
        try:
            call(value, **{which: flt})
        except Exception:
            pass
    try:
        s.to_python(value, mode='json', **{which: flt})
    except Exception:
        pass
