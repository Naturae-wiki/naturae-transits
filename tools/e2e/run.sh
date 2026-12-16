#!/bin/sh
# End-to-end run: this repository's program against the site's real server,
# a throwaway Postgres database and a fake bucket, all on this machine.
#
#   tools/e2e/run.sh <site-checkout> [test-name-filter ...]
#
# (or E2E_SITE=<site-checkout>). See tools/e2e/README.md.
#
# What it does: builds the site (`cargo build` there) and this program
# twice (plain, as volunteers get it, and with the `e2e` feature), creates a
# database named naturae_e2e_<random> on the local Postgres server, runs the
# ignored tests of crates/naturae-transits/tests/e2e.rs one at a time, then
# drops the database, stops every process it started and removes its
# temporary folder, also when a test fails or the run is interrupted.
# It exits non-zero if a build or a test fails.
#
# Environment:
#   E2E_ADMIN_URL  where databases are created and dropped
#                  (default postgres://localhost/postgres, as the OS user)
#   E2E_DATA_DIR   optional folder of real light curves, <dir>/<tic>/*.fits,
#                  added to the first scenario when the stars are there
#   E2E_KEEP=1     keep the temporary folder (logs, state) after the run
set -eu

site=${1:-${E2E_SITE:-}}
if [ -z "$site" ]; then
    echo "usage: $0 <site-checkout> [test-name-filter ...]" >&2
    exit 2
fi
[ "$#" -gt 0 ] && shift
if [ ! -f "$site/Cargo.toml" ] || [ ! -d "$site/src/compute" ] || [ ! -d "$site/migrations" ]; then
    echo "error: $site does not look like a site checkout with volunteer computing" >&2
    exit 1
fi
site=$(cd "$site" && pwd)
root=$(cd "$(dirname "$0")/../.." && pwd)
admin=${E2E_ADMIN_URL:-postgres://localhost/postgres}

for tool in cargo psql; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: $tool is needed" >&2
        exit 1
    fi
done

run_id=$(od -An -N6 -tx1 /dev/urandom | tr -d ' \n')
db=naturae_e2e_$run_id
# The same server as the admin URL, the run's own database.
db_url=${admin%/*}/$db
tmp=$(mktemp -d "${TMPDIR:-/tmp}/naturae-e2e.XXXXXX")
created=0

cleanup() {
    status=$?
    trap - EXIT INT TERM
    # Children the tests left behind (they stop their own unless killed).
    if [ -d "$tmp/pids" ]; then
        for file in "$tmp"/pids/*; do
            [ -e "$file" ] || continue
            pid=$(basename "$file")
            # Only a process that is still one of ours: the site or the program.
            case $(ps -o command= -p "$pid" 2>/dev/null || true) in
            *naturae*) kill -9 "$pid" 2>/dev/null || true ;;
            esac
        done
    fi
    if [ "$created" = 1 ]; then
        psql -X -q -v ON_ERROR_STOP=1 -d "$admin" \
            -c "drop database if exists $db with (force)" >/dev/null ||
            echo "warning: could not drop database $db" >&2
    fi
    if [ "${E2E_KEEP:-}" = 1 ]; then
        echo "kept $tmp" >&2
    else
        rm -rf "$tmp"
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "== building the site ($site)"
(cd "$site" && cargo build --locked)
site_bin=${CARGO_TARGET_DIR:-$site/target}/debug/naturae

echo "== building the program as volunteers get it (no e2e feature)"
(cd "$root" && cargo build -p naturae-transits)
cp "${CARGO_TARGET_DIR:-$root/target}/debug/naturae-transits" "$tmp/naturae-transits-plain"

echo "== building the program and the tests with the e2e feature"
(cd "$root" && cargo test --release -p naturae-transits --features e2e --test e2e --no-run)

echo "== creating database $db"
psql -X -q -v ON_ERROR_STOP=1 -d "$admin" -c "create database $db" >/dev/null
created=1

echo "== running the scenarios"
cd "$root"
E2E_SITE_BIN=$site_bin \
    E2E_SITE_DIR=$site \
    E2E_DATABASE_URL=$db_url \
    E2E_PLAIN_BIN=$tmp/naturae-transits-plain \
    E2E_TMP=$tmp/run \
    cargo test --release -p naturae-transits --features e2e --test e2e -- \
    --ignored --test-threads 1 --nocapture "$@"
echo "== all scenarios passed"
