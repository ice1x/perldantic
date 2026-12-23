"""JSON text options: indentation together with ASCII escaping."""

import pytest
from pydantic_core import SchemaSerializer

VALUES = [{'café': ['ü', 1, None]}, ['日本', {'k': 'v'}], 'ö', {}, []]


@pytest.mark.parametrize('indent', [None, 0, 2, 4])
@pytest.mark.parametrize('ensure_ascii', [False, True])
@pytest.mark.parametrize('value', VALUES, ids=repr)
def test_format(indent, ensure_ascii, value):
    SchemaSerializer({'type': 'any'}).to_json(value, indent=indent, ensure_ascii=ensure_ascii)
