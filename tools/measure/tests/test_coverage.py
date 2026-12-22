"""Tests for the coverage measurement: which binaries the report reads, and its totals."""

import json

import pytest
from faker import Faker

from measure.coverage import cargo_cdylib, cargo_test_binaries, llvm_totals, summary_markdown

Faker.seed(20261223)
fake = Faker()


def artifact(name, *, test, executable):
    return json.dumps({
        'reason': 'compiler-artifact',
        'target': {'name': name, 'kind': ['test' if test else 'lib']},
        'profile': {'test': test},
        'executable': executable,
    })


def test_binaries_are_the_test_executables():
    exe = f'/{fake.word()}/target/debug/deps/validators_int-{fake.hexify("^^^^^^^^")}'
    lines = [
        artifact('perldantic_core', test=False, executable=None),
        artifact('validators_int', test=True, executable=exe),
        json.dumps({'reason': 'build-finished', 'success': True}),
        'Compiling perldantic-core v0.1.0',
    ]
    assert cargo_test_binaries('\n'.join(lines)) == [exe]


def test_binaries_without_an_executable_are_skipped():
    assert cargo_test_binaries(artifact('doc', test=True, executable=None)) == []


def test_binaries_keep_their_order_and_drop_duplicates():
    a, b = '/t/deps/a-1', '/t/deps/b-2'
    lines = [artifact('a', test=True, executable=a), artifact('b', test=True, executable=b),
             artifact('a', test=True, executable=a)]
    assert cargo_test_binaries('\n'.join(lines)) == [a, b]


def export(lines, functions):
    return {'data': [{'totals': {
        'lines': {'count': lines[0], 'covered': lines[1], 'percent': 100 * lines[1] / lines[0]},
        'functions': {'count': functions[0], 'covered': functions[1],
                      'percent': 100 * functions[1] / functions[0]},
    }}]}


def test_llvm_totals():
    totals = llvm_totals(export((200, 190), (40, 38)))
    assert totals == {'lines': pytest.approx(95.0), 'functions': pytest.approx(95.0)}


def test_llvm_totals_need_data():
    with pytest.raises(ValueError, match='no coverage data'):
        llvm_totals({'data': []})


def test_summary_markdown():
    text = summary_markdown({'lines': 98.4567, 'functions': 97.1}, perl='All files  98.2  91.0')
    assert '| Rust lines | 98.46% |' in text
    assert '| Rust functions | 97.10% |' in text
    assert 'All files  98.2  91.0' in text


def test_summary_markdown_without_perl():
    text = summary_markdown({'lines': 90.0, 'functions': 80.0}, perl=None)
    assert 'Devel::Cover is not installed' in text


def test_cdylib_is_the_shared_library_of_the_build():
    out = f'/{fake.word()}/target/release/build/perldantic-ffi/{fake.hexify("^^^^")}/out'
    lines = [
        json.dumps({'reason': 'compiler-artifact', 'target': {'name': 'perldantic_ffi',
                    'kind': ['cdylib', 'rlib']}, 'profile': {'test': True},
                    'executable': f'{out}/perldantic_ffi-1', 'filenames': [f'{out}/perldantic_ffi-1']}),
        json.dumps({'reason': 'compiler-artifact', 'target': {'name': 'perldantic_ffi',
                    'kind': ['cdylib', 'rlib']}, 'profile': {'test': False}, 'executable': None,
                    'filenames': [f'{out}/libperldantic_ffi.so', f'{out}/libperldantic_ffi.rlib']}),
    ]
    assert cargo_cdylib('\n'.join(lines)) == f'{out}/libperldantic_ffi.so'


def test_cdylib_on_macos():
    lines = json.dumps({'reason': 'compiler-artifact', 'target': {'name': 'perldantic_ffi',
                        'kind': ['rlib', 'cdylib']}, 'profile': {'test': False},
                        'filenames': ['/o/libperldantic_ffi.rlib', '/o/libperldantic_ffi.dylib']})
    assert cargo_cdylib(lines) == '/o/libperldantic_ffi.dylib'


def test_cdylib_missing():
    with pytest.raises(ValueError, match='no shared library'):
        cargo_cdylib(artifact('validators_int', test=True, executable='/t/x'))
