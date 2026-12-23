"""Model serializers given what they expect and what they do not: instances with and without
extra values, root models, dicts and other models in their place, models inside unions and as
dict keys, and model-fields serialized by something else than the fields serializer."""

import pytest
from pydantic_core import SchemaSerializer, SchemaValidator, core_schema as cs


class Item:
    pass


class Loose:
    pass


class Other:
    pass


class Numbers:
    pass


def fields(**extra):
    return cs.model_fields_schema({
        'sku': cs.model_field(cs.str_schema()),
        'qty': cs.model_field(cs.with_default_schema(cs.int_schema(), default=1)),
    }, **extra)


ITEM = cs.model_schema(Item, fields())
LOOSE = cs.model_schema(Loose, fields(extra_behavior='allow'), config={'extra_fields_behavior': 'allow'})
OTHER = cs.model_schema(Other, cs.model_fields_schema({'x': cs.model_field(cs.int_schema())}))
NUMBERS = cs.model_schema(Numbers, cs.list_schema(cs.int_schema()), root_model=True)
LOOSE_AS_TEXT = cs.model_schema(
    Loose, cs.model_fields_schema(
        {'sku': cs.model_field(cs.str_schema())}, extra_behavior='allow',
        serialization=cs.to_string_ser_schema()),
    config={'extra_fields_behavior': 'allow'})


def instances():
    return {
        'item': SchemaValidator(ITEM).validate_python({'sku': 'A1'}),
        'item-qty': SchemaValidator(ITEM).validate_python({'sku': 'A1', 'qty': 3}),
        'loose': SchemaValidator(LOOSE).validate_python({'sku': 'B', 'colour': 'red'}),
        'other': SchemaValidator(OTHER).validate_python({'x': 1}),
        'numbers': SchemaValidator(NUMBERS).validate_python([1, 2]),
        'dict': {'sku': 'A1', 'qty': 2},
        'none': None,
    }


SCHEMAS = {
    'item': ITEM,
    'loose': LOOSE,
    'numbers': NUMBERS,
    'loose-as-text': LOOSE_AS_TEXT,
    'union': cs.union_schema([ITEM, OTHER]),
    'nullable-item': cs.nullable_schema(ITEM),
    'list-of-items': cs.list_schema(ITEM),
}


@pytest.mark.parametrize('name', sorted(SCHEMAS))
@pytest.mark.parametrize('value', sorted(instances()))
def test_model_values(name, value):
    s = SchemaSerializer(SCHEMAS[name])
    v = instances()[value]
    if name == 'list-of-items':
        v = [v]
    for kwargs in ({}, {'exclude_unset': True}, {'mode': 'json'}, {'warnings': 'error'}):
        try:
            s.to_python(v, **kwargs)
        except Exception:
            pass
    for kwargs in ({}, {'exclude_unset': True}, {'exclude': {'sku'}}):
        try:
            s.to_json(v, **kwargs)
        except Exception:
            pass


@pytest.mark.parametrize('key', ['item', 'other', 'text'])
def test_models_as_keys(key):
    s = SchemaSerializer(cs.dict_schema(ITEM, cs.int_schema()))
    k = 'x' if key == 'text' else instances()[key]
    for call in (s.to_json, lambda v: s.to_python(v, mode='json')):
        try:
            call({k: 1})
        except Exception:
            pass
