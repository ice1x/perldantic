#!/bin/sh
# Re-record the conformance cases against the matching pydantic-core release:
#
#   tools/conformance/record.sh [upstream|perldantic]   (both when no argument is given)
#
# - upstream:   tests/conformance/upstream/ from upstream pydantic-core's validator and
#               serializer tests;
# - perldantic: tests/conformance/perldantic/ from Perldantic's own cases
#               (tools/conformance/cases/), which drive pydantic-core where upstream's tests
#               do not reach.
#
# Each suite is recorded twice and only cases identical in both runs are kept, so time-dependent
# tests do not make the committed cases change between recordings.
set -eu

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
VENV="$ROOT/tools/.venv"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
WHICH=${1:-all}

if [ ! -x "$VENV/bin/python" ]; then
    python3 -m venv "$VENV"
fi
"$VENV/bin/pip" install -q -r "$ROOT/tools/requirements-record.txt"

# record <name> <directory to run pytest in> <output directory> <pytest arguments...>
record() {
    name=$1 dir=$2 out=$3
    shift 3
    for run in a b; do
        # Some upstream tests cover schema types newer than the published release and fail
        # against it; their outcomes are still recorded as the release behaves, so failures are
        # tolerated. A fixed hash seed makes set iteration order (and so set -> list outputs)
        # reproducible.
        (cd "$dir" && PYTHONHASHSEED=0 PYTHONDONTWRITEBYTECODE=1 PYTHONPATH="$ROOT/tools" \
            "$VENV/bin/python" -m pytest "$@" -q -p no:cacheprovider -p conformance.recorder \
            --conformance-out="$WORK/$name-$run" >"$WORK/$name-$run.log" 2>&1) || true
        tail -1 "$WORK/$name-$run.log"
    done
    rm -rf "$out"
    PYTHONPATH="$ROOT/tools" "$VENV/bin/python" -m conformance.stabilize \
        "$WORK/$name-a" "$WORK/$name-b" "$out"
    echo "cases written to $out"
}

case $WHICH in
    all|upstream)
        record upstream "$ROOT/upstream/pydantic-core" "$ROOT/tests/conformance/upstream" \
            tests/validators tests/serializers ;;
esac
case $WHICH in
    all|perldantic)
        # the cases are not tests of the tooling: tools/pyproject.toml would make pytest
        # collect them as such, so they run with their own directory as the rootdir
        record perldantic "$ROOT/tools/conformance" "$ROOT/tests/conformance/perldantic" \
            --rootdir=. -c /dev/null cases ;;
esac
