# Test coverage

Perldantic measures two things:

- **Rust lines.** The core (`crates/perldantic-core`, `ffi`) counted under the Rust tests and the
  Perl tests together. The Perl tests run the core through FFI and XS, and some of it, such as
  `ffi/src/host_input.rs`, nothing else calls.
- **Perl statements.** The modules in `lib/` under the Perl tests, measured with Devel::Cover.

The target is 98% for both. The XS encoder (`Perldantic.xs`) is not measured.

The first measurement (December 2026) gave 88.5% of Rust lines (85.9% of functions) and 95.2% of
Perl statements (85.6% of branches, 95.3% of subroutines).

After the tests for its gaps (December 2026) it gave 98.0% of Rust lines (96.9% of functions)
and 99.3% of Perl statements, and CI has required 98% of both since.

## Measuring

```sh
cd tools && python -m measure.coverage --out ../coverage
```

With `--fail-under-lines 98 --fail-under-perl 98` it also exits with status 1, naming each
target it missed, when Rust lines or Perl statements are below 98%. A Perl target counts as
missed when Devel::Cover is not installed.

The run needs `cargo-llvm-cov`, the `llvm-tools` rustup component, and the distribution's build
dependencies. It measures Perl only when Devel::Cover is installed. The *Coverage* job in
`.github/workflows/ci.yml` runs it on every change with both targets set, fails when either is
missed, and keeps the reports as an artifact.

`tools/measure/coverage.py` works in a scratch copy of the working tree, so an instrumented build
never mixes with a normal one. There it:

1. builds the workspace with cargo-llvm-cov's instrumentation and runs
   `cargo test --workspace --all-targets` (a debug build, see below);
2. builds the distribution and runs `prove -b -r t/` against the core library that the test build
   made, with Devel::Cover when it is installed;
3. merges the profiles of both runs and reports them against the test binaries and that library.

FFI::Build builds the core from `ffi/` alone, where cargo unifies features differently, so its
library would not match the tests' build. Step 2 therefore replaces the library in `blib` with
the one from the test build.

It writes these files to `--out`:

| File | What it is |
|---|---|
| `summary.md` | the totals |
| `rust.txt` | per-file Rust coverage |
| `rust.lcov` | Rust coverage for editors and other tools |
| `perl.txt`, `perl-html/`, `cover_db/` | Devel::Cover's reports and database |

The build is a debug build on purpose. An optimised build copies small functions into every
binary that calls them (cross-crate inlining), and each copy gets its own coverage hash. llvm-cov
reads one copy of each function, the first it meets, so the counts the other binaries made were
lost: with `--release`, llvm-cov warned that 268 functions "have mismatched data", and
`ValidationError::error_count`, which a Rust test calls, showed as never run. The debug build
leaves about a dozen such functions (generic ones the binaries instantiate differently).

The Rust line total counts each source line once: a line is covered when any copy of its code
ran. It is read from `rust.lcov`, where llvm-cov merges the copies of a line. llvm-cov's own
summary (`rust.txt`, and `cargo llvm-cov report`) counts every copy of a function on its own:
each instantiation of a generic function, such as a validator for Perl, Python-like and JSON
input, and the copies the core's own unit-test build makes, which is a separate crate there. A
line that one copy never reaches counts as missed even though the tests run it through another.
In December 2026 that summary gave 97.54% (496 of 20,158 lines missed) for the same run in which
every line but 392 of 19,827 ran (98.02%). The function total in the summary is llvm-cov's.

## What the report leaves out

- dependencies and the standard library (`/.cargo/`, `/rustc/`);
- the Rust test code itself (`/tests/`);
- the Perl tests (`t/`) and the build helpers (`inc/`).

Under Devel::Cover, `t/14-leaks.t` skips: Devel::Cover allocates memory as it counts, and the leak
checks would read that as leaks. Every other test runs.

Code that cannot be reached from any test is removed rather than excluded. Any exception is
listed here with its reason.
