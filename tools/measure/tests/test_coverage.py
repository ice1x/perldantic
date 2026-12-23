"""Tests for the coverage measurement: which binaries the report reads, and its totals."""

import json
import sys

import pytest
from faker import Faker

from measure.coverage import (
    CARGO_TEST,
    _run,
    below_targets, cargo_cdylib, lcov_lines, cargo_test_binaries, cover_table, llvm_totals, main,
    perl_statements, summary_markdown,
)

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


COVER_TEXT = """Reading database from /tmp/cover_db


---------------------------------- ------ ------ ------ ------ ------ ------
File                                 stmt   bran   cond    sub   time  total
---------------------------------- ------ ------ ------ ------ ------ ------
blib/lib/Perldantic.pm              100.0   50.0    n/a  100.0    9.0   98.2
blib/lib/Perldantic/Info.pm          53.4   75.0   50.0   52.3    0.0   53.9
Total                                95.2   85.6   65.6   95.3  100.0   89.9
---------------------------------- ------ ------ ------ ------ ------ ------


Run:          t/09-model.t
Perl version: 5.40.5

Uncovered Subroutines
---------------------

Subroutine           Count Location
-------------------- ----- -------------------------------
field_name               0 blib/lib/Perldantic/Info.pm:21
"""


def test_cover_table_is_the_summary_table():
    table = cover_table(COVER_TEXT)
    lines = table.splitlines()
    assert lines[1].startswith('File ')
    assert lines[-2].startswith('Total ')
    assert len(lines) == 7
    assert 'Uncovered' not in table and 'Run:' not in table


def test_perl_statements_is_the_total_statement_coverage():
    assert perl_statements(COVER_TEXT) == pytest.approx(95.2)


def test_perl_statements_need_a_total():
    with pytest.raises(ValueError, match='no Total'):
        perl_statements('nothing here')


def test_run_reads_output_that_is_not_utf8(tmp_path):
    # Devel::Cover's text report prints source lines in Latin-1 (seen in CI: byte 0xe9)
    script = tmp_path / 'latin1.py'
    script.write_text("import sys; sys.stdout.buffer.write(b'caf\\xe9 ok')")
    out = _run([sys.executable, str(script)], cwd=tmp_path, capture=True)
    assert out == 'caf\ufffd ok'


def test_the_rust_tests_build_in_debug_mode():
    # an optimised build gives inlined copies of a function their own coverage hashes, and
    # llvm-cov drops the counts of all but the first copy it reads
    assert '--release' not in CARGO_TEST
    assert CARGO_TEST[:2] == ['cargo', 'test']


def test_nothing_is_below_targets_that_are_met():
    rust = {'lines': 98.5, 'functions': 90.0}
    assert below_targets(rust, 99.1, rust_lines=98, perl_statements=98) == []


def test_targets_are_inclusive():
    assert below_targets({'lines': 98.0, 'functions': 0}, 98.0,
                         rust_lines=98, perl_statements=98) == []


def test_each_missed_target_is_named():
    rust = {'lines': 97.25, 'functions': 99.0}
    assert below_targets(rust, 96.5, rust_lines=98, perl_statements=98) == [
        'Rust lines: 97.25% is below the target of 98%',
        'Perl statements: 96.50% is below the target of 98%',
    ]


def test_a_target_left_unset_is_not_checked():
    rust = {'lines': 10.0, 'functions': 10.0}
    assert below_targets(rust, 10.0, rust_lines=None, perl_statements=None) == []


def test_perl_not_measured_misses_a_perl_target():
    rust = {'lines': 99.0, 'functions': 99.0}
    assert below_targets(rust, None, rust_lines=98, perl_statements=98) == [
        'Perl statements: not measured (Devel::Cover is not installed)',
    ]
    assert below_targets(rust, None, rust_lines=98, perl_statements=None) == []


@pytest.mark.parametrize('flag', ['--fail-under-lines', '--fail-under-perl'])
def test_targets_must_be_percentages(flag, capsys):
    with pytest.raises(SystemExit):
        main([flag, '101'])
    assert 'between 0 and 100' in capsys.readouterr().err


def lcov_record(path, counts):
    lines = [f'SF:{path}'] + [f'DA:{n},{c}' for n, c in counts] + ['end_of_record']
    return '\n'.join(lines)


def test_lcov_lines_count_each_line_once():
    path = f'/{fake.word()}/src/lib.rs'
    text = '\n'.join([
        'TN:',
        lcov_record(path, [(1, 3), (2, 0), (3, 1), (4, 0)]),
        lcov_record(f'/{fake.word()}/src/other.rs', [(10, 0)]),
    ])
    assert lcov_lines(text) == {'found': 5, 'hit': 2, 'percent': 40.0}


def test_lcov_lines_need_data():
    with pytest.raises(ValueError):
        lcov_lines('TN:\n')
