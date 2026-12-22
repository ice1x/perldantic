"""`include` and `exclude` with indices and keys of every kind, valid and not."""

import pytest
from pydantic_core import SchemaSerializer

LIST = {'type': 'list', 'items_schema': {'type': 'int'}}
TUPLE = {'type': 'tuple', 'items_schema': [{'type': 'int'}], 'variadic_item_index': 0}
DICT = {'type': 'dict', 'keys_schema': {'type': 'str'}, 'values_schema': {'type': 'int'}}
SET = {'type': 'set', 'items_schema': {'type': 'int'}}

FILTERS = [
    {0}, {-1}, {1, -2}, {10**20}, {-(10**20)}, {True}, {'a'}, {0: True}, {-1: True},
    {0: ..., 2: ...}, {'__all__': ...}, {'__all__': {'x'}}, {'__all__': 5}, {0: {'__all__': ...}},
    ['a'], 'a', 5, {1.5}, {0: 'x'}, {0: None}, {0: False}, {'a': ...}, {'a': {'b'}}, set(),
]


@pytest.mark.parametrize('schema,value', [
    (LIST, [1, 2, 3]),
    (TUPLE, (1, 2, 3)),
    (DICT, {'a': 1, 'b': 2}),
    (SET, {1, 2}),
], ids=['list', 'tuple', 'dict', 'set'])
@pytest.mark.parametrize('kind', ['include', 'exclude'])
@pytest.mark.parametrize('filter_', FILTERS, ids=repr)
def test_filters(schema, value, kind, filter_):
    s = SchemaSerializer(schema)
    for call in (lambda: s.to_python(value, **{kind: filter_}), lambda: s.to_json(value, **{kind: filter_})):
        try:
            call()
        except Exception:
            pass


def test_generator_negative_index():
    s = SchemaSerializer({'type': 'generator', 'items_schema': {'type': 'int'}})
    for kind in ('include', 'exclude'):
        try:
            s.to_python(iter([1, 2, 3]), **{kind: {-1}})
        except Exception:
            pass
