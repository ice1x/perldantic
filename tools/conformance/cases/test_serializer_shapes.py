"""Literal, union, tagged-union and typed-dict serializers: values they expect, values of
another type in their place, values as dict keys, and schemas they refuse."""

import enum

import pytest
from pydantic_core import SchemaSerializer, core_schema as cs


class Colour(enum.Enum):
    RED = 'red'
    BLUE = 2


LITERALS = {
    'ints': cs.literal_schema([1, 2]),
    'strs': cs.literal_schema(['a', 'b']),
    'mixed': cs.literal_schema([1, 'a', True, None]),
    'enum': cs.literal_schema([Colour.RED, Colour.BLUE]),
    'float': cs.literal_schema([1.5]),
    'empty': {'type': 'literal', 'expected': []},
}

LITERAL_VALUES = [1, 2, 3, True, False, 'a', 'z', None, 1.5, Colour.RED, Colour.BLUE, [1]]


@pytest.mark.parametrize('name', sorted(LITERALS))
@pytest.mark.parametrize('value', LITERAL_VALUES, ids=repr)
def test_literals(name, value):
    try:
        s = SchemaSerializer(LITERALS[name])
    except Exception:
        return
    for call in (s.to_python, s.to_json, lambda v: s.to_python(v, mode='json')):
        try:
            call(value)
        except Exception:
            pass
    keys = SchemaSerializer(cs.dict_schema(LITERALS[name], cs.int_schema()))
    try:
        keys.to_json({value: 1})
    except Exception:
        pass


UNIONS = {
    'int-str': cs.union_schema([cs.int_schema(), cs.str_schema()]),
    'list-dict': cs.union_schema([cs.list_schema(cs.int_schema()), cs.dict_schema(cs.str_schema(), cs.int_schema())]),
    'nested': cs.union_schema([cs.union_schema([cs.int_schema(), cs.bool_schema()]), cs.str_schema()]),
    'bytes-hex': cs.union_schema([cs.bytes_schema(), cs.int_schema()]),
    'empty': {'type': 'union', 'choices': []},
    'literals': cs.union_schema([cs.literal_schema([1, 2]), cs.literal_schema(['a']),
                                 cs.literal_schema([True, None, 2.5])]),
    'literal-or-int': cs.union_schema([cs.literal_schema(['a']), cs.int_schema()]),
    'tagged': cs.tagged_union_schema(
        {'a': cs.typed_dict_schema({'kind': cs.typed_dict_field(cs.literal_schema(['a'])),
                                    'n': cs.typed_dict_field(cs.int_schema())}),
         'b': cs.typed_dict_schema({'kind': cs.typed_dict_field(cs.literal_schema(['b'])),
                                    's': cs.typed_dict_field(cs.str_schema())})},
        discriminator='kind'),
    'tagged-path': cs.tagged_union_schema(
        {'x': cs.list_schema(cs.int_schema()), 'y': cs.list_schema(cs.str_schema())}, discriminator=['k', 0]),
}

UNION_VALUES = [1, 'a', True, b'\xff', [1, 2], ['a'], {'a': 1}, {'kind': 'a', 'n': 1}, {'kind': 'b', 's': 'x'},
                {'kind': 'c'}, {'kind': 'a', 'n': 'x'}, None, 1.5, 2, 2.5, 3]


@pytest.mark.parametrize('name', sorted(UNIONS))
@pytest.mark.parametrize('value', UNION_VALUES, ids=repr)
def test_unions(name, value):
    try:
        s = SchemaSerializer(UNIONS[name], {'ser_json_bytes': 'utf8'})
    except Exception:
        return
    for call in (s.to_python, s.to_json, lambda v: s.to_python(v, mode='json'),
                 lambda v: s.to_python(v, warnings='error')):
        try:
            call(value)
        except Exception:
            pass
    keys = SchemaSerializer(cs.dict_schema(UNIONS[name], cs.int_schema()))
    try:
        keys.to_json({value: 1} if not isinstance(value, (list, dict)) else {})
    except Exception:
        pass


TYPED_DICTS = {
    'plain': cs.typed_dict_schema({'a': cs.typed_dict_field(cs.int_schema()),
                                   'b': cs.typed_dict_field(cs.str_schema(), required=False)}),
    'excluded': cs.typed_dict_schema({'a': cs.typed_dict_field(cs.int_schema()),
                                      'secret': cs.typed_dict_field(cs.str_schema(), serialization_exclude=True)}),
    'aliased': cs.typed_dict_schema({'a': cs.typed_dict_field(cs.int_schema(), serialization_alias='A')}),
    'extras': cs.typed_dict_schema({'a': cs.typed_dict_field(cs.int_schema())}, extra_behavior='allow',
                                   extras_schema=cs.str_schema()),
    'extras-forbidden': cs.typed_dict_schema({'a': cs.typed_dict_field(cs.int_schema())}, extra_behavior='forbid',
                                             extras_schema=cs.str_schema()),
    'int-key': {'type': 'typed-dict', 'fields': {1: cs.typed_dict_field(cs.int_schema())}},
}

TD_VALUES = [{'a': 1}, {'a': 1, 'b': 'x'}, {'a': 1, 'secret': 's'}, {'a': 1, 'z': 'q'}, {'a': 1, 'z': 2}, {},
             {'a': 'x'}, [1], None]


@pytest.mark.parametrize('name', sorted(TYPED_DICTS))
@pytest.mark.parametrize('value', TD_VALUES, ids=repr)
def test_typed_dicts(name, value):
    try:
        s = SchemaSerializer(TYPED_DICTS[name])
    except Exception:
        return
    for kwargs in ({}, {'by_alias': True}, {'exclude_none': True}, {'exclude': {'a'}}):
        for call in (s.to_python, s.to_json):
            try:
                call(value, **kwargs)
            except Exception:
                pass
