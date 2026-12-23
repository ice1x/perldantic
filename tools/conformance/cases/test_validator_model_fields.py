"""model-fields and typed-dict validators over Python and JSON input: extra behaviours with
and without an extras schema, extras key schemas, defaults that omit invalid values, aliases,
fields that fail, and inputs that are no mapping."""

import json

import pytest
from pydantic_core import SchemaValidator, core_schema as cs


def fields(make_field):
    return {
        'id': make_field(cs.int_schema()),
        'name': make_field(cs.str_schema(), validation_alias='Name'),
        'tags': make_field(cs.with_default_schema(cs.list_schema(cs.int_schema()), default=[], on_error='omit')),
        'note': make_field(cs.with_default_schema(cs.str_schema(), default='-')),
    }


def model_fields(**kwargs):
    return cs.model_fields_schema(fields(cs.model_field), **kwargs)


def typed_dict(**kwargs):
    return cs.typed_dict_schema(
        fields(lambda schema, **kw: cs.typed_dict_field(schema, **kw)), **kwargs)


SCHEMAS = {
    'model-ignore': model_fields(),
    'model-forbid': model_fields(extra_behavior='forbid'),
    'model-allow': model_fields(extra_behavior='allow'),
    'model-allow-int': model_fields(extra_behavior='allow', extras_schema=cs.int_schema()),
    'model-allow-keys': model_fields(extra_behavior='allow', extras_keys_schema=cs.str_schema(max_length=2)),
    'model-keys-ignore': {**model_fields(), 'extras_keys_schema': cs.str_schema()},
    'td-forbid': typed_dict(extra_behavior='forbid'),
    'td-allow-int': typed_dict(extra_behavior='allow', extras_schema=cs.int_schema()),
}

INPUTS = [
    {'id': 1, 'Name': 'a'},
    {'id': '2', 'Name': 'b', 'tags': [1, 'x'], 'note': 'n'},
    {'id': 'x', 'Name': 'c'},
    {'Name': 'd'},
    {'id': 1, 'Name': 'a', 'zz': 5},
    {'id': 1, 'Name': 'a', 'zz': 'q', 'long_key': 1},
    {'id': 1, 'Name': 'a', 'tags': 'nope'},
    {'id': 1, 'name': 'by-name'},
    [1, 2],
    'text',
    None,
]


@pytest.mark.parametrize('name', sorted(SCHEMAS))
@pytest.mark.parametrize('value', INPUTS, ids=repr)
def test_fields(name, value):
    try:
        v = SchemaValidator(SCHEMAS[name])
    except Exception:
        return
    for call in (v.validate_python, lambda x: v.validate_json(json.dumps(x)),
                 lambda x: v.validate_python(x, strict=True)):
        try:
            call(value)
        except Exception:
            pass
