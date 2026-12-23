"""Inputs of less common kinds: decimals from tuples, big integers and booleans where numbers,
dates and durations are expected, enum members with a mixin type, and arguments with odd
keyword names."""

import enum
from decimal import Decimal

import pytest
from pydantic_core import ArgsKwargs, SchemaValidator

BIG = 10**30


@pytest.mark.parametrize('value', [
    (0, (1, 2), -1), (1, (1, 2, 3), 2), (0, (1,), 'F'), (1, (), 'F'), (0, (), 'n'), (0, (), 'N'),
    (0, (1,)), (0, ('a',), 1), (0, 5, 1), (2, (1,), 0), BIG, -BIG, True, False, 1.5, '1e3', Decimal('NaN'),
], ids=repr)
@pytest.mark.parametrize('schema', [
    {'type': 'decimal'}, {'type': 'decimal', 'allow_inf_nan': True}, {'type': 'decimal', 'gt': 0},
    {'type': 'decimal', 'max_digits': 3}, {'type': 'decimal', 'decimal_places': 1},
], ids=repr)
def test_decimals(schema, value):
    v = SchemaValidator(schema)
    for strict in (None, True):
        try:
            v.validate_python(value, strict=strict)
        except Exception:
            pass


@pytest.mark.parametrize('schema', [
    {'type': 'datetime'}, {'type': 'date'}, {'type': 'time'}, {'type': 'timedelta'},
    {'type': 'int'}, {'type': 'float'}, {'type': 'bool'}, {'type': 'str'},
], ids=repr)
@pytest.mark.parametrize('value', [BIG, -BIG, 2**63, True, False, 1.0, float('inf'), '1' * 25], ids=repr)
def test_big_and_boolean_numbers(schema, value):
    v = SchemaValidator(schema)
    for strict in (None, True):
        try:
            v.validate_python(value, strict=strict)
        except Exception:
            pass


class Colour(enum.IntEnum):
    RED = 1
    GREEN = 2


class Size(str, enum.Enum):
    S = 's'
    M = 'm'


class Ratio(float, enum.Enum):
    HALF = 0.5
    ONE = 1.0


class Flag(enum.Enum):
    ON = True
    OFF = False


ENUMS = {
    'int': {'type': 'enum', 'cls': Colour, 'members': list(Colour), 'sub_type': 'int'},
    'str': {'type': 'enum', 'cls': Size, 'members': list(Size), 'sub_type': 'str'},
    'float': {'type': 'enum', 'cls': Ratio, 'members': list(Ratio), 'sub_type': 'float'},
}


@pytest.mark.parametrize('name', sorted(ENUMS))
@pytest.mark.parametrize('value', [1, '1', 1.0, 2.5, 's', 'x', 0.5, '0.5', True, BIG, None], ids=repr)
def test_enums(name, value):
    v = SchemaValidator(ENUMS[name])
    for strict in (None, True):
        try:
            v.validate_python(value, strict=strict)
        except Exception:
            pass


@pytest.mark.parametrize('member', [Colour.RED, Size.S, Ratio.HALF, Flag.ON, Flag.OFF], ids=repr)
@pytest.mark.parametrize('schema', [
    {'type': 'int'}, {'type': 'float'}, {'type': 'str'}, {'type': 'bool'}, {'type': 'decimal'},
], ids=repr)
def test_enum_members_as_plain_values(schema, member):
    v = SchemaValidator(schema)
    for strict in (None, True):
        try:
            v.validate_python(member, strict=strict)
        except Exception:
            pass


ARGUMENTS = {
    'type': 'arguments',
    'arguments_schema': [
        {'name': 'a', 'mode': 'positional_or_keyword', 'schema': {'type': 'int'}},
        {'name': 'b', 'mode': 'keyword_only', 'schema': {'type': 'default', 'schema': {'type': 'int'}, 'default': 0}},
    ],
    'var_kwargs_schema': {'type': 'int'},
}


@pytest.mark.parametrize('value', [
    ArgsKwargs((1,), {'z': 2}), ArgsKwargs((1,), {'z': 'x'}), ArgsKwargs((), {'a': 1, 'b': 'x', 'c': 'y'}),
    ArgsKwargs((1, 2)), {'a': 1, 'q': 3}, {'a': 1, 'q': 'x'}, [1], (1,), 'nope',
], ids=repr)
def test_arguments(value):
    v = SchemaValidator(ARGUMENTS)
    try:
        v.validate_python(value)
    except Exception:
        pass
    try:
        SchemaValidator({**ARGUMENTS, 'var_kwargs_mode': 'uniform'}).validate_python(value)
    except Exception:
        pass
