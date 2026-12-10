#!/bin/sh
# The demo world: the real site, a throwaway Postgres database and a fake
# bucket on this machine, with one campaign and a linked computer, and the
# program working against it until you stop it. Meanwhile a second
# volunteer (another account) works the same campaign with the command-line
# program, one star every E2E_DEMO_PACE seconds, and the verifier checks
# the stars with a signal, so the campaign's confirmed count and the app's
# agreement move while you watch. The site serves the demo wiki of
# tools/e2e/wiki-demo (fifteen real pages, see its CREDITS.txt), and a few
# readers open some of them, so "most read" has an order within about a
# minute. Nothing is asked of
# naturae.wiki or of the real TESS bucket, and the OS keychain is never
# touched (the computer's token is in a file of the run).
#
#   tools/e2e/app-demo.sh [--link-by-code] <site-checkout>
#
# (or E2E_SITE=<site-checkout>). See tools/e2e/README.md.
#
# With --link-by-code the computer is not linked when the app opens: the
# window offers to connect it, asks the site for a short code and shows it,
# and the world approves that code by SQL a few seconds later (in place of
# a signed-in browser, as the scenario e2e_link_by_code does). The app then
# keeps its token in the file of the run and waits for "Start working".
# The app opens the test site's /link page in your browser; there is
# nothing to do on it.
#
# The program is the desktop app, built with its `e2e` feature into a
# target folder of its own (target/demo, or $CARGO_TARGET_DIR/demo), so the
# app in target/release
# stays the plain build. That build works only against a test site on
# this computer: it needs --server, --bucket, --token-file and --state-dir
# (loopback addresses only) and says "test site" in its window. Quit it
# (Quit in the menu of its menu-bar icon or in the panel under it, or
# Cmd-Q: closing the window leaves it working) or press Ctrl-C here; a SIGTERM to this script does
# the same. Then the script stops the app, the site and the other
# volunteers, drops the database and removes its temporary folder, as
# run.sh does.
#
# Environment (as for run.sh):
#   E2E_ADMIN_URL  where databases are created and dropped
#                  (default postgres://localhost/postgres, as the OS user)
#   E2E_DATA_DIR   optional folder of real light curves, <dir>/<tic>/*.fits:
#                  up to E2E_DEMO_REAL (default 16) of its stars join the
#                  campaign
#   E2E_DEMO_PACE  seconds the second volunteer rests after each star
#                  (default 15; the app itself never waits for it)
#   E2E_CONTENT_DIR  another wiki for the site to serve, laid out as the
#                  content repository (default tools/e2e/wiki-demo)
#   E2E_KEEP=1     keep the temporary folder (logs, state) after the run
#   E2E_DEMO_APP   run this program instead of the app, with the app's
#                  arguments (for checking this script without a window)
set -eu

link_by_code=0
if [ "${1:-}" = --link-by-code ]; then
    link_by_code=1
    shift
fi
site=${1:-${E2E_SITE:-}}
if [ -z "$site" ]; then
    echo "usage: $0 [--link-by-code] <site-checkout>" >&2
    exit 2
fi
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
db_url=${admin%/*}/$db
tmp=$(mktemp -d "${TMPDIR:-/tmp}/naturae-demo.XXXXXX")
created=0
world_pid=
app_pid=

cleanup() {
    status=$?
    trap - EXIT INT TERM
    # The app runs in the background, so a signal reaches this script at
    # once; it ignores Ctrl-C there, so it is stopped here.
    if [ -n "$app_pid" ]; then
        kill "$app_pid" 2>/dev/null || true
        n=0
        while kill -0 "$app_pid" 2>/dev/null && [ "$n" -lt 25 ]; do
            sleep 0.2
            n=$((n + 1))
        done
        kill -9 "$app_pid" 2>/dev/null || true
    fi
    # The world waits for this file; then it stops its site and the other
    # volunteers by itself.
    : >"$tmp/run/app-world/stop" 2>/dev/null || true
    if [ -n "$world_pid" ]; then
        # Give it a few seconds, then make sure.
        n=0
        while kill -0 "$world_pid" 2>/dev/null && [ "$n" -lt 50 ]; do
            sleep 0.2
            n=$((n + 1))
        done
        # The test program under cargo, then cargo.
        pkill -P "$world_pid" 2>/dev/null || true
        kill "$world_pid" 2>/dev/null || true
    fi
    # Children the world left behind (the site, a volunteer's run), as
    # run.sh does.
    if [ -d "$tmp/run/pids" ]; then
        for file in "$tmp"/run/pids/*; do
            [ -e "$file" ] || continue
            pid=$(basename "$file")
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

demo_target=${CARGO_TARGET_DIR:-$root/target}/demo
if [ -n "${E2E_DEMO_APP:-}" ]; then
    program=$E2E_DEMO_APP
else
    echo "== building the app with the e2e feature (in $demo_target)"
    (cd "$root" && CARGO_TARGET_DIR=$demo_target cargo build --release -p naturae-app --features e2e)
    program=$demo_target/release/naturae-app
fi

echo "== building the world (a test of crates/naturae-transits/tests/e2e.rs)"
(cd "$root" && cargo test --release -p naturae-transits --features e2e --test e2e --no-run)

echo "== creating database $db"
psql -X -q -v ON_ERROR_STOP=1 -d "$admin" -c "create database $db" >/dev/null
created=1

echo "== starting the world"
cd "$root"
# The plain build is not used here; the harness only wants the variable.
E2E_APP_WORLD=1 \
    E2E_APP_LINK=$link_by_code \
    E2E_SITE_BIN=$site_bin \
    E2E_SITE_DIR=$site \
    E2E_DATABASE_URL=$db_url \
    E2E_PLAIN_BIN=/nonexistent \
    E2E_TMP=$tmp/run \
    E2E_CONTENT_DIR=${E2E_CONTENT_DIR:-$root/tools/e2e/wiki-demo} \
    cargo test --release -p naturae-transits --features e2e --test e2e -- \
    --ignored --exact --nocapture e2e_app_world >"$tmp/world.log" 2>&1 &
world_pid=$!

env_file=$tmp/run/app-world/world.env
while [ ! -f "$env_file" ]; do
    if ! kill -0 "$world_pid" 2>/dev/null; then
        echo "error: the world ended before it was ready:" >&2
        tail -40 "$tmp/world.log" >&2
        exit 1
    fi
    sleep 0.2
done
# DEMO_SERVER, DEMO_BUCKET, DEMO_TOKEN_FILE, DEMO_STATE_DIR
. "$env_file"
grep '^\[e2e\] demo world ready' "$tmp/world.log" || true

if [ "$link_by_code" = 1 ]; then
    echo "== the app opens not connected: press Connect; the world approves the code after a few seconds"
else
    echo "== the app works against the demo world; quit it to end the demo"
fi
"$program" --server "$DEMO_SERVER" --bucket "$DEMO_BUCKET" \
    --token-file "$DEMO_TOKEN_FILE" --state-dir "$DEMO_STATE_DIR" &
app_pid=$!
wait "$app_pid" || true
app_pid=
echo "== the app ended; cleaning up"
