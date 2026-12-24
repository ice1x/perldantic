# perldantic

Pydantic for Perl, with its philosophy inherited, on a Python-free port of the `pydantic-core` Rust engine. See [docs/PLAN.md](docs/PLAN.md).

## Installation

Perldantic needs Perl 5.36 or newer and a C compiler. It is not on CPAN yet; install a release
from [GitHub](https://github.com/ice1x/perldantic/releases):

```sh
cpanm https://github.com/ice1x/perldantic/releases/download/v0.1.0/Perldantic-0.01.tar.gz
```

Its core is built with Rust (`cargo`, 1.88 or newer) when that is installed. From the next
release on, releases also ship the core prebuilt for Linux (x86_64 and aarch64, glibc 2.28 or
newer) and macOS (Apple silicon and Intel), which installation fetches and checks otherwise;
0.01 needs Rust.

`PERLDANTIC_BUILD=source` or `PERLDANTIC_BUILD=prebuilt` chooses. From a checkout:
`perl Makefile.PL && make && make test && make install`. Start with
[Perldantic](lib/Perldantic.pm)'s documentation (`perldoc Perldantic`), or with
[docs/MIGRATING_FROM_PYDANTIC.md](docs/MIGRATING_FROM_PYDANTIC.md) if you know pydantic.

## Quick start

A model is a package with `use Perldantic`: its `has` lines are the schema, and Perldantic
validates every object against it.

```perl
use v5.36;

package Ticket {
    use Perldantic;    # makes Ticket a Perldantic model; imports `has` and the types (Int, Str, ...)

    # a type and pydantic's constraints per field
    has id     => (is => 'ro', isa => Int, required => 1, gt => 0);
    has title  => (is => 'ro', isa => Str, required => 1, max_length => 200);
    has status => (is => 'ro', isa => Enum[qw(open done)], default => 'open');
    has tags   => (is => 'ro', isa => ArrayRef[Str], default => sub { [] });
}

# new validates and converts: the string "42" becomes the number 42
my $ticket = Ticket->new(id => '42', title => 'Login fails');

# pydantic's model methods
say $ticket->model_dump_json;   # {"id":42,"title":"Login fails","status":"open","tags":[]}
my $copy   = Ticket->model_validate_json('{"id": 7, "title": "Crash"}');
my $schema = Ticket->model_json_schema;    # JSON Schema, as Perl data

# invalid input dies with a Perldantic::ValidationError listing every problem
eval { Ticket->new(id => 0) };
say "$_->{loc}[0]: $_->{msg}" for @{$@->errors};
# id: Input should be greater than 0
# title: Field required
```

More in [examples/](examples/) (models, JSON, validators, enum classes, `validate_call`, Moo
classes), in `perldoc Perldantic`, and, for pydantic users, in
[docs/MIGRATING_FROM_PYDANTIC.md](docs/MIGRATING_FROM_PYDANTIC.md).

## Performance

Against Moo + Type::Tiny (Type::Tiny::XS installed) on the same models, 200 orders of 10 items
each (2,200 objects), median call on an Apple M1 Max:

| Operation | Perldantic | Moo + Type::Tiny | |
|---|---:|---:|---:|
| Build objects: `validate` / `new` | 1.62 ms | 8.02 ms | 5.0× faster |
| Build lazy objects: `validate(..., lazy => 1)` / `new` | 0.89 ms | 8.74 ms | 9.8× faster |
| Check only: `check` / Type::Tiny `check` | 0.77 ms | 1.92 ms | 2.5× faster |
| Dump to Perl data: `dump` / hand-written `to_data` | 1.89 ms | 1.65 ms | 1.15× slower |
| Dump to JSON: `dump_json` / `to_data` + JSON::XS | 1.42 ms | 2.42 ms | 1.7× faster |
| Dump lazy objects to JSON | 0.55 ms | 2.64 ms | 4.8× faster |

Lazy objects (opt-in) keep the validated data in the core until an object is read; reading
every field of every object afterwards is slower than building them in full. Method, more
numbers and where the time goes: [docs/BENCHMARKS.md](docs/BENCHMARKS.md); reproduce with
`perl -Iblib/lib -Iblib/arch tools/bench/compare.pl 200`.

## Tests

`cargo test --workspace` runs the Rust core's tests, including the cases recorded from
pydantic-core; `make test` runs the Perl tests. CI requires 98% coverage of the Rust core's
lines (under both suites) and of the Perl modules' statements: see
[docs/COVERAGE.md](docs/COVERAGE.md).

## Tasks

- [x] 00001 — Scaffold & upstream import
  - [x] 00002 — Cargo workspace: `crates/perldantic-core`, `ffi/`
  - [x] 00003 — CPAN dist skeleton: `Makefile.PL` (FFI::Build::MM), `cpanfile`, `lib/Perldantic.pm` stub
  - [x] 00004 — CI: cargo fmt/clippy/test + prove, Perl 5.36/5.38/5.40, Linux & macOS
  - [x] 00005 — `upstream/UPSTREAM.md`: base commit `0384c970e`, upstream → perldantic file map
  - [x] 00006 — `NOTICE` with pydantic-core MIT attribution
  - [x] 00007 — `docs/DIVERGENCES.md`: register of intentional deviations from pydantic
- [x] 00008 — Python-free core foundation
  - [x] 00009 — `Value` neutral data model
  - [x] 00010 — `CoreError` / `CoreResult` replacing `PyErr` / `PyResult`
  - [x] 00011 — Schema as a `core_schema`-compatible dict (`Value`) read via `SchemaDict` accessors, like upstream; JSON → `Value` parsing (jiter)
  - [x] 00012 — Port `errors/`: `ErrorType` codes & message templates, `ValLineError`, `Location`
  - [x] 00013 — `ValidationError` output identical to pydantic `errors()` / `json()`
  - [x] 00014 — Port `Input` trait without `'py`; `input_json.rs` on jiter without `python`
  - [x] 00015 — `input_value.rs`: `Input` for `Value`
  - [x] 00016 — `ValidationState`, `RecursionGuard`, `Definitions`
- [x] 00017 — Conformance suite
  - [x] 00018 — Case format spec: schema + input + mode → output | errors
  - [x] 00019 — Extractor of cases from `pydantic-core/tests/validators`
  - [x] 00020 — Rust conformance runner in `cargo test`
- [x] 00021 — P0 validators
  - [x] 00022 — `Undef`, `Any`, `Bool` (core: `none`, `any`, `bool`)
  - [x] 00023 — `Int` (incl. big ints), `Num` (core: `int`, `float`)
  - [x] 00024 — `Str` (constraints, pattern), `Bytes` (core: `str`, `bytes`)
  - [x] 00025 — `Literal[]`, `Maybe[]`, defaults (core: `literal`, `nullable`, `default`)
  - [x] 00026 — `ArrayRef[]`, `Tuple[]`, `HashRef[]` / `Map[]` (core: `list`, `tuple`, `dict`)
  - [x] 00027 — Unions: smart, left-to-right, tagged (core: `union`, `tagged-union`)
  - [x] 00028 — Models: fields, fields set, extra keys (core: `model-fields`, `model`)
  - [x] 00029 — Recursive types (core: `definitions`, `definition-ref`)
  - [x] 00030 — Lax-or-strict switch, custom errors (core: `lax-or-strict`, `custom-error`)
- [x] 00031 — Serialization & JSON Schema
  - [x] 00032 — Serializer `Value` → JSON (serde)
  - [x] 00033 — Serializer `Value` → `Value`: include/exclude, by_alias, exclude_none/unset/defaults
  - [x] 00034 — JSON Schema generator (Draft 2020-12, `$defs`) for P0 types
  - [x] 00035 — Snapshot tests against pydantic output
- [x] 00036 — FFI (C ABI)
  - [x] 00037 — Handles: validator new/free, validate, serialize, json_schema, string_free
  - [x] 00038 — Panic safety: `catch_unwind` on every export
  - [x] 00039 — C header generation (cbindgen)
- [x] 00040 — Perl MVP
  - [x] 00041 — `Perldantic::FFI` binding (FFI::Platypus, FFI::Build::File::Cargo)
  - [x] 00042 — `Perldantic::Types` in Types::Standard vocabulary: Any Undef Bool Int Num Str Bytes Maybe[] Optional[] ArrayRef[] Tuple[] HashRef[] Map[] Dict[] Enum[] Literal[] InstanceOf[]
  - [x] 00043 — Moo/Moose-style models: `use Perldantic` replaces `use Moo`; `has` with Moo options + constraints, `new` validates, `extends`/`BUILD`; `model_config`
  - [x] 00044 — `model_validate[_json]`, `model_dump[_json]`, `model_json_schema`, `model_copy`, `model_fields_set`
  - [x] 00045 — `Perldantic::TypeAdapter`
  - [x] 00046 — Exception objects (never string dies): `Perldantic::Error` base, `ValidationError` (errors, error_count, json, stringification), `SchemaError`, `UsageError`, `SerializationError`, `InternalError`
  - [x] 00047 — Lazy per-class validator cache
  - [x] 00048 — Perl conformance runner `t/conformance.t`
  - [x] 00049 — Leak tests (Test::LeakTrace)
  - [x] 00077 — Roles (`with`) and method modifiers for models; model objects passed as input kept, not copied
  - [x] 00076 — Perl input type in the core: Perl-worded error messages (hash/array reference, undef), sorted hash keys, arrays as strict tuples
- [x] 00050 — P1 types & callbacks
  - [x] 00051 — `Date`, `Time`, `DateTime`, `Duration` (core: `date`, `time`, `datetime`, `timedelta`; speedate; Time::Moment / DateTime)
  - [x] 00052 — `Decimal` (Math::BigFloat), `Uuid`, `Url` (core: `decimal`, `uuid`, `url` / `multi-host-url`)
  - [x] 00053 — `Enum[]`, unique arrays, chains, `Json`, `Dict[]` (core: `enum`, `set`, `frozenset`, `chain`, `json`, `typed-dict`)
  - [x] 00054 — `function-before/after/wrap/plain` via `HostCallback`
  - [x] 00055 — Perl `field_validator`, `model_validator`, `field_serializer`, `model_serializer`, `computed_field`
  - [x] 00056 — `InstanceOf[]` and Type::Tiny interop
- [x] 00057 — Native SV bridge
  - [x] 00058 — Native encoder (XS): Perl data to wire JSON in C, numbers vs strings from SV flags
  - [x] 00059 — One-pass decoding (no bignum, parser filters) and cached class plans for building objects
  - [x] 00060 — Benchmarks vs phase 1 and Type::Tiny+Moo → `docs/BENCHMARKS.md`
- [x] 00061 — Integration scenarios
  - [x] 00062 — CBT journal entry
  - [x] 00063 — Story/book editor: recursive chapters
  - [x] 00064 — IT task manager: tagged union by kind, deadlines
  - [x] 00065 — ERP order: Decimal totals, cross-field model validator
  - [x] 00066 — Bug tracker: URL/UUID, `extra => 'forbid'`, JSON import/export
- [ ] 00067 — Docs & release 0.1.0
  - [x] 00078 — Perl vocabulary instead of Python's everywhere a Perl user looks: error codes, messages, contexts and input reprs; serializer warnings; type names, options and methods named after Python types (no aliases: nothing is released yet)
  - [x] 00068 — POD for all modules
  - [x] 00069 — `docs/MIGRATING_FROM_PYDANTIC.md`
  - [ ] 00070 — CPAN release `Perldantic-0.01`, tag `v0.1.0`
- [x] 00071 — Backlog (post-0.1)
  - [x] 00072 — `arguments` / `call`: Perl sub signature validation (`Perldantic::Call`'s `validate_call`)
  - [x] 00073 — Moo/Moose integration: Perldantic types as `isa` (and coercions) in Moo classes, and as Type::Tiny types (Type::API protocol) in Moose
  - [x] 00074 — Prebuilt binaries: the core library built for Linux and macOS by the release workflow, fetched and checksum-checked by Makefile.PL when Rust is missing
  - [x] 00075 — Automated upstream sync: a weekly report of pydantic-core changes since the base commit, mapped to the port (`tools/upstream/report.py`, kept in an `upstream-sync` issue)
  - [x] 00080 — No JSON at the boundary: a binary wire format, and validation reading Perl data in place (docs/BENCHMARKS.md)
  - [x] 00079 — Perl enum classes: declare enum members in a Perl package and validate them with the core `enum` schema (the core and the wire already carry enum members)
  - [x] 00081 — Lazy model objects, opt-in (`lazy => 1` per call, `model_config lazy => 1`, or a TypeAdapter's config): validated data stays in the core until an object is read (validation ~10x faster than Moo); not the default, since such objects hold nothing until read (Moo compatibility)
- [x] 00082 — Test coverage of 98% (`docs/COVERAGE.md`)
  - [x] 00083 — Measuring it: the Rust core under the Rust and the Perl tests together, the Perl modules with Devel::Cover, in CI
  - [x] 00084 — Tests for what the report shows uncovered
  - [x] 00085 — A CI gate below 98%
- [x] 00086 — The schema options still refused as "host callbacks are not implemented", now that host functions work: `serialization_exclude_if`, `default_factory`, an enum's `missing` (`_missing_` in Perl), the `round_trip` option, `pydantic_js_functions` / `pydantic_js_annotation_functions` (a model's `__get_pydantic_json_schema__` in Perl) and `json_schema_extra` functions are done; a model's `post_init` and `custom_init` stay refused, as the host builds objects after validation (docs/DIVERGENCES.md #23)
- [x] 00087 — Lint exceptions and invariants, after a review of the failure modes of AI-written Rust: every local lint exception is `#[expect(lint, reason = "...")]` (clippy's `allow_attributes`), invariants that `expect` held between modules are types (`VarKwargs`, function serializers' `Called`, `DefinitionRef::read_filled`), a method only tests used is gone, and the two bugs this turned up are fixed (integer seconds of 2^32 days wrapped around, docs/DIVERGENCES.md #25; Perldantic::Duration lost microseconds beyond ~285 years)
- [x] 00088 — Findings of a [korsai](https://github.com/PfauLabs/korsai) v0.21.0 scan: a union's `auto_collapse` of the wrong type was taken for true (docs/DIVERGENCES.md #26), three needless clones in JSON Schema generation, and the wire decoder's `expect`s on host data replaced by patterns; the rest judged false positives or upstream's structure

MIT — see [LICENSE](LICENSE) and `NOTICE`.
