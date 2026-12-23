"""Coverage of the Rust core under the Rust tests and the Perl tests together, and of the Perl
modules under the Perl tests.

    python -m measure.coverage [--out coverage] [--work DIR]
                               [--fail-under-lines PCT] [--fail-under-perl PCT]

copies the working tree (tracked and untracked files that git does not ignore) to a scratch
directory, so the instrumented build never mixes with a normal one, and there:

1. builds with cargo-llvm-cov's instrumentation (`cargo llvm-cov show-env`) and runs
   `cargo test --workspace --all-targets`;
2. builds the distribution (`perl Makefile.PL && make`), puts the core library the test build
   made in its place, and runs the Perl tests, with Devel::Cover when it is installed;
3. merges the profiles of both runs and reports them against the test binaries and that
   library.

It writes `rust.txt` (per file), `rust.lcov`, `perl.txt` and `cover_db/` (Devel::Cover) and
`summary.md` to `--out`, and prints the summary. With `--fail-under-lines` or
`--fail-under-perl` it exits with status 1 when Rust lines or Perl statements are below that
percentage. docs/COVERAGE.md describes the targets.
"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# What the report leaves out: dependencies, the standard library, and the tests themselves.
IGNORE = r'(/\.cargo/|/rustc/|/tests/)'
# A debug build: optimised builds copy small functions into every binary that calls them
# (cross-crate inlining), each copy with its own coverage hash, and llvm-cov keeps only the first
# copy of a function it reads, so the counts of the others would be lost.
CARGO_TEST = ['cargo', 'test', '--workspace', '--all-targets']


def cargo_test_binaries(messages: str) -> list[str]:
    """The test executables in the output of `cargo test --no-run --message-format=json`."""
    binaries = []
    for line in messages.splitlines():
        if not line.startswith('{'):
            continue
        message = json.loads(line)
        if message.get('reason') != 'compiler-artifact' or not message['profile']['test']:
            continue
        exe = message.get('executable')
        if exe and exe not in binaries:
            binaries.append(exe)
    return binaries


def cargo_cdylib(messages: str) -> str:
    """The shared library (cdylib) the build in `cargo ... --message-format=json` output made."""
    for line in messages.splitlines():
        if not line.startswith('{'):
            continue
        message = json.loads(line)
        if (message.get('reason') != 'compiler-artifact' or message['profile']['test']
                or 'cdylib' not in message['target']['kind']):
            continue
        for name in message.get('filenames', []):
            if name.endswith(('.so', '.dylib')):
                return name
    raise ValueError('the build made no shared library')


def lcov_lines(text: str) -> dict[str, float]:
    """Lines found and hit in an lcov report, each source line counted once: a line is covered
    when any copy of its code ran (docs/COVERAGE.md explains why this is the measure)."""
    found = hit = 0
    for line in text.splitlines():
        if line.startswith('DA:'):
            found += 1
            if int(line[3:].split(',')[1]) > 0:
                hit += 1
    if not found:
        raise ValueError('the lcov report has no lines')
    return {'found': found, 'hit': hit, 'percent': 100 * hit / found}


def llvm_totals(export: dict) -> dict[str, float]:
    """Line and function percentages from `llvm-cov export -summary-only`."""
    if not export.get('data'):
        raise ValueError('llvm-cov exported no coverage data')
    totals = export['data'][0]['totals']
    return {'lines': totals['lines']['percent'], 'functions': totals['functions']['percent']}


def cover_table(text: str) -> str:
    """The per-file summary table of `cover -report text`, from its first rule to the rule
    after the Total row."""
    lines = text.splitlines()
    start = next(i for i, line in enumerate(lines) if line.startswith('---'))
    end = next(i for i, line in enumerate(lines) if line.startswith('Total')) + 1
    return '\n'.join(lines[start:end + 1])


def perl_statements(text: str) -> float:
    """The total statement coverage in `cover -report text`."""
    for line in text.splitlines():
        if line.startswith('Total'):
            return float(line.split()[1])
    raise ValueError('the Devel::Cover report has no Total row')


def below_targets(rust: dict[str, float], perl: float | None, *,
                  rust_lines: float | None, perl_statements: float | None) -> list[str]:
    """The targets the totals miss, one message each; a target of None is not checked."""
    missed = []
    if rust_lines is not None and rust['lines'] < rust_lines:
        missed.append(f'Rust lines: {rust["lines"]:.2f}% is below the target of {rust_lines:g}%')
    if perl_statements is not None:
        if perl is None:
            missed.append('Perl statements: not measured (Devel::Cover is not installed)')
        elif perl < perl_statements:
            missed.append(
                f'Perl statements: {perl:.2f}% is below the target of {perl_statements:g}%')
    return missed


def summary_markdown(rust: dict[str, float], *, perl: str | None) -> str:
    lines = ['## Coverage', '', '| | |', '|---|---|',
             f'| Rust lines | {rust["lines"]:.2f}% |',
             f'| Rust functions | {rust["functions"]:.2f}% |', '']
    if perl is None:
        lines += ['Perl: Devel::Cover is not installed, so the Perl modules were not measured.']
    else:
        lines += ['Perl (Devel::Cover):', '', '```', perl, '```']
    return '\n'.join(lines) + '\n'


def _run(cmd, *, cwd, env=None, capture=False) -> str:
    shown = ' '.join(map(str, cmd[:6])) + (' ...' if len(cmd) > 6 else '')
    print('+', shown, file=sys.stderr, flush=True)
    # Devel::Cover's text report prints source lines as they are, Latin-1 among them
    done = subprocess.run(cmd, cwd=cwd, env=env, check=True, text=True, errors='replace',
                          stdout=subprocess.PIPE if capture else None)
    return done.stdout if capture else ''


def _copy_tree(source: Path, work: Path) -> None:
    files = subprocess.run(['git', '-C', str(source), 'ls-files', '-co', '--exclude-standard', '-z'],
                           check=True, capture_output=True).stdout.decode().split('\0')
    for name in filter(None, files):
        src = source / name
        if not src.is_file():
            continue
        dest = work / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dest)


def _instrumented_env(work: Path) -> dict[str, str]:
    env = dict(os.environ)
    out = _run(['cargo', 'llvm-cov', 'show-env', '--sh'], cwd=work, capture=True)
    for line in out.splitlines():
        if line.startswith('export '):
            key, _, value = line.removeprefix('export ').partition('=')
            env[key] = shlex.split(value)[0] if value else ''
    return env


def _llvm_tool(name: str) -> str:
    sysroot = Path(_run(['rustc', '--print', 'sysroot'], cwd=ROOT, capture=True).strip())
    found = sorted(sysroot.glob(f'lib/rustlib/*/bin/{name}'))
    if not found:
        raise SystemExit(f'{name} not found: rustup component add llvm-tools')
    return str(found[0])


def _perl_has_cover(work: Path) -> bool:
    return subprocess.run(['perl', '-MDevel::Cover', '-e1'], cwd=work,
                          capture_output=True).returncode == 0


def measure(work: Path, out: Path) -> tuple[str, dict[str, float], float | None]:
    """The summary, the Rust totals and the Perl statement total (None when not measured)."""
    env = _instrumented_env(work)
    _run(['cargo', 'llvm-cov', 'clean', '--workspace'], cwd=work, env=env)
    _run(CARGO_TEST, cwd=work, env=env)
    messages = _run([*CARGO_TEST, '--no-run', '--message-format=json'],
                    cwd=work, env=env, capture=True)
    binaries = cargo_test_binaries(messages)
    # the core library as the test build made it: the Perl tests run this one, so that every
    # object the report reads comes from one build (FFI::Build builds from ffi/ alone, where
    # cargo unifies features differently, and its functions would not match the tests')
    library = Path(cargo_cdylib(messages))
    tested = out / f'libperldantic_ffi-tested{library.suffix}'
    shutil.copy2(library, tested)

    # the distribution itself builds without instrumentation: its library is replaced
    _run(['perl', 'Makefile.PL'], cwd=work)
    _run(['make'], cwd=work)
    for built in (work / 'blib').rglob(f'libPerldantic{library.suffix}'):
        shutil.copy2(tested, built)
    perl_env = dict(env)
    cover = _perl_has_cover(work)
    if cover:
        perl_env['HARNESS_PERL_SWITCHES'] = (
            f'-MDevel::Cover=-db,{out / "cover_db"},-silent,1,-ignore,^t/,-ignore,^inc/')
    _run(['prove', '-b', '-r', f'-j{os.cpu_count() or 2}', 't/'], cwd=work, env=perl_env)

    profdata = out / 'rust.profdata'
    _run([_llvm_tool('llvm-profdata'), 'merge', '-sparse',
          *map(str, sorted(Path(env['CARGO_LLVM_COV_TARGET_DIR']).glob('*.profraw'))),
          '-o', str(profdata)], cwd=work)
    cov = [_llvm_tool('llvm-cov')]
    objects = [str(tested)]
    for exe in binaries:
        objects += ['-object', exe]
    common = [f'-instr-profile={profdata}', f'-ignore-filename-regex={IGNORE}', *objects]
    (out / 'rust.txt').write_text(_run([*cov, 'report', *common], cwd=work, capture=True))
    lcov = _run([*cov, 'export', '-format=lcov', *common], cwd=work, capture=True)
    (out / 'rust.lcov').write_text(lcov)
    rust = llvm_totals(json.loads(
        _run([*cov, 'export', '-summary-only', *common], cwd=work, capture=True)))
    # llvm-cov's own line total counts every copy of a function apart; the target is per line
    rust['lines'] = lcov_lines(lcov)['percent']

    perl = None
    perl_total = None
    if cover:
        text = _run(['cover', str(out / 'cover_db'), '-report', 'text'], cwd=work, capture=True)
        (out / 'perl.txt').write_text(text)
        _run(['cover', str(out / 'cover_db'), '-report', 'html', '-outputdir',
              str(out / 'perl-html')], cwd=work, capture=True)
        perl = cover_table(text)
        perl_total = perl_statements(text)
    summary = summary_markdown(rust, perl=perl)
    (out / 'summary.md').write_text(summary)
    return summary, rust, perl_total


def _percentage(text: str) -> float:
    value = float(text)
    if not 0 <= value <= 100:
        raise argparse.ArgumentTypeError(f'{text} is not between 0 and 100')
    return value


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--out', type=Path, default=Path('coverage'), help='where the reports go')
    parser.add_argument('--work', type=Path, help='the scratch directory (default: a new one)')
    parser.add_argument('--fail-under-lines', type=_percentage, metavar='PCT',
                        help='fail when Rust lines are below PCT percent')
    parser.add_argument('--fail-under-perl', type=_percentage, metavar='PCT',
                        help='fail when Perl statements are below PCT percent')
    args = parser.parse_args(argv)

    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    work = args.work.resolve() if args.work else Path(tempfile.mkdtemp(prefix='perldantic-cov-'))
    if work.exists() and any(work.iterdir()):
        raise SystemExit(f'{work} is not empty')
    work.mkdir(parents=True, exist_ok=True)
    _copy_tree(ROOT, work)
    summary, rust, perl = measure(work, out)
    sys.stdout.write(summary)
    missed = below_targets(rust, perl, rust_lines=args.fail_under_lines,
                           perl_statements=args.fail_under_perl)
    for message in missed:
        print(message, file=sys.stderr)
    return 1 if missed else 0


if __name__ == '__main__':
    sys.exit(main())
