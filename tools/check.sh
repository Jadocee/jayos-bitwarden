#!/usr/bin/env bash
#
# Everything this repository checks, in one run.
#
#   tools/check.sh
#
# Exit 0: everything that ran passed; the cases a suite ran past without
# exercising -- its counted skips, `  skip ...` lines -- are named in the
# summary, and the last line says how many. 1: something failed. 2: nothing
# failed but a whole step could not run -- no scripts found, a ShellCheck too
# old for the options given -- which is a different answer from "clean" and is
# reported as one. A check that examined nothing must not be counted as a
# check that found nothing, and a run that skipped a case must not end on the
# line a full run prints.
#
# The same three statuses as JayOS's suites, because JayOS's installer reads
# its own suites' answers the same way, and as the other jayos-* packages'
# tools/check.sh, whose shape this is.
#
# What runs: every script's syntax, ShellCheck over every script, the contract
# against the code, the four helpers' format, lints, tests,
# licences and libraries, and then every tests/shell/test-*.sh over this
# tree's command. tools/release.sh runs this over a
# worktree of the commit it is asked to tag, and the release workflow runs it
# at the tag.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 2

FAILED=()
SKIPPED=()
PARTIAL=()

# Each step's output, kept for the skip count below while it streams.
LOG=$(mktemp "${TMPDIR:-/tmp}/jayos-bitwarden-check.XXXXXX") || {
    echo "could not make a scratch file; nothing was examined"
    exit 2
}
trap 'rm -f "$LOG"' EXIT

step() { printf '\n\033[1m%s\033[0m\n' "$1"; }

# run <name> <command...>: 0 passes, 2 is "could not run", anything else fails.
#
# A 0 is not the whole answer. A suite that runs past a case the machine
# cannot ask -- the SSH cases, where openssh is not installed -- says so with a
# counted `  skip ...` line while exiting 0, because a machine without it is
# not a machine with findings. Looking at the status alone, this would end on
# "ok, nothing to fix", byte for byte what a run that asked everything
# prints. So the skips of a step that passed are collected and named in the
# summary, and the status is left alone -- JayOS's install.sh does the same in
# its skips_within(), for the same reason. The skips of a step that failed or
# could not run are not: FAILED and "not exercised" already say more.
# `^  skip ` with its trailing space, the shape every suite's skip() prints.
run() {
    local name="$1" status line
    shift
    "$@" | tee "$LOG"
    status=${PIPESTATUS[0]}
    case $status in
        0)  while IFS= read -r line; do
                PARTIAL+=("$name: ${line#  skip }")
            done < <(grep -E '^  skip ' "$LOG")
            ;;
        2) SKIPPED+=("$name") ;;
        *) FAILED+=("$name") ;;
    esac
}

# The scripts: every .sh, every file whose first line is a bash or sh #!, the
# command among them, and the recipe. Those git knows of, tracked or not yet
# added, minus what .gitignore names (makepkg's src/ and pkg/), or every such
# file in the tree outside a git checkout -- where `git ls-files` lists
# nothing, and a step over nothing would report clean having examined
# nothing.
#
# Untracked as well as tracked: tracked alone skipped every file not yet
# added, so a new script with an error in it passed. A tracked file deleted
# from the work tree is passed by, rather than reported as an error, and so is
# a link, whose file is listed under its own name if it is here at all.
scripts() {
    local path first
    # "true", not merely exit 0: inside a .git directory it exits 0 and
    # prints "false", and ls-files there lists nothing.
    if [[ "$(git rev-parse --is-inside-work-tree 2>/dev/null)" == true ]]; then
        git ls-files --cached --others --exclude-standard
    else
        find . \( -path ./.git -o -path ./packaging/arch/src -o -path ./packaging/arch/pkg \) -prune \
            -o -type f -print | sed 's|^\./||'
    fi | while IFS= read -r path; do
        [[ -f "$path" && ! -L "$path" ]] || continue
        if [[ "$path" == *.sh || "$path" == packaging/arch/PKGBUILD ]]; then
            printf '%s\n' "$path"
            continue
        fi
        # At most a line's start: a file with no newline has nothing to stop at.
        first=""
        IFS= read -r -n 128 first <"$path" 2>/dev/null
        [[ "$first" =~ ^\#![[:space:]]*/[^[:space:]]*/(env[[:space:]]+(-S[[:space:]]+)?)?(ba)?sh([[:space:]]|$) ]] \
            && printf '%s\n' "$path"
    done
}

step "shell syntax"
syntax() {
    local f bad=0 n=0
    while IFS= read -r f; do
        n=$((n + 1))
        bash -n "$f" || { echo "  syntax error in $f"; bad=1; }
    done < <(scripts)
    if (( n == 0 )); then
        echo "  no scripts found; this step examined nothing"
        return 2
    fi
    echo "  $n files parse"
    return "$bad"
}
run "shell syntax" syntax

# SHELLCHECK, AT SEVERITY WARNING, as JayOS holds its own shell: info and style
# are what ShellCheck itself files as taste, and a gate over taste is argued
# with rather than obeyed. A finding that is wrong for the code it is on is
# disabled on the line above that code, with the reason above the directive.
# The recipe is left out: makepkg defines its names, and its linter is namcap.
#
# Without ShellCheck's dataflow analysis, --extended-analysis=false, for the
# memory it takes over a long suite, as JayOS's check runs it; ShellCheck took
# the option from 0.10.0, and an older one that refuses it has checked
# nothing, so that is "could not run". No ShellCheck at all is a counted skip,
# as JayOS counts it: a machine without it is not a machine with findings.
step "ShellCheck"
shellcheck_step() {
    local f output status found
    local -a files=()
    while IFS= read -r f; do
        [[ "$f" == packaging/arch/PKGBUILD ]] || files+=("$f")
    done < <(scripts)
    if (( ${#files[@]} == 0 )); then
        echo "  no scripts found; this step examined nothing"
        return 2
    fi
    if ! command -v shellcheck >/dev/null 2>&1; then
        echo "  skip ShellCheck not exercised: shellcheck is not installed (pacman -S shellcheck)"
        return 0
    fi
    output=$(shellcheck -x -P SCRIPTDIR -S warning --extended-analysis=false -f gcc -- "${files[@]}" 2>&1)
    status=$?
    if (( status == 0 )); then
        echo "  ${#files[@]} scripts: nothing at warning or above"
        return 0
    fi
    found=$(grep -cE '^[^:]+:[0-9]+:[0-9]+: (error|warning): ' <<<"$output")
    if (( found > 0 )); then
        echo "  ShellCheck finds $found problem(s) at warning or above:"
        grep -E '^[^:]+:[0-9]+:[0-9]+: (error|warning): ' <<<"$output" | sed 's/^/    /'
        return 1
    fi
    # 2 is a file it could not read, 3 and 4 a ShellCheck that refused an
    # option given here: none of them is a pass.
    echo "  ShellCheck could not check the scripts (exit $status); it needs 0.10.0 or later:"
    grep -v '^[[:space:]]*$' <<<"$output" | head -n 8 | sed 's/^/    /'
    return 2
}
run "ShellCheck" shellcheck_step

step "contract"
run "contract" bash tools/contract.sh

# ── the helpers ──────────────────────────────────────────────────────────────
#
# sm/, the one compiled part, a workspace of four programs -- the Secrets
# Manager's helper and, in sm/unlock/, the PIN's and the face's, in
# sm/suggest/, suggest's, and in sm/fill/, the one that fills -- whose default
# members are all four, so that each cargo command below covers every one:
# formatted as its rustfmt.toml says, clean under Clippy with every warning an
# error, its tests passing in both profiles -- the debug build's against a
# server of the tests' own over http, which a release build refuses, and the
# release build's that refusal -- and two things the packaging suite cannot see
# without building it. Every crate of Bitwarden's it builds on is licensed
# "GPL-3.0-only OR LicenseRef-Bitwarden-SDK", read from cargo metadata, so no
# crate under the SDK licence alone comes in by a dependency's new version; and
# each program built links only glibc's and gcc-libs' libraries, and the unlock
# helper PAM's libpam.so.0 besides, the recipe's depends for them, read with
# readelf.
# Without cargo it says so and counts it, as ShellCheck's step does.
step "the helpers (sm/)"
sm_helper() {
    local manifest=sm/Cargo.toml bin needed foreign licences failed=0
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  skip the helpers not exercised: cargo is not installed (pacman -S rust)"
        return 0
    fi
    [[ -f "$manifest" ]] || { echo "  no sm/Cargo.toml; this step examined nothing"; return 2; }
    cargo fmt --manifest-path "$manifest" --check || { echo "  sm/ is not formatted; cargo fmt --manifest-path sm/Cargo.toml"; return 1; }
    cargo clippy --manifest-path "$manifest" --all-targets --locked -- -D warnings || return 1
    # Every program's tests, though one's fail, so that one run names them all.
    cargo test --manifest-path "$manifest" --locked --no-fail-fast || failed=1
    cargo test --manifest-path "$manifest" --locked --release --no-fail-fast || failed=1
    (( failed == 0 )) || return 1
    licences=$(cargo metadata --manifest-path "$manifest" --locked --format-version 1 2>/dev/null \
        | jq -r '.packages[] | select(.name | startswith("bitwarden")) | "\(.name) \(.version) \(.license)"') \
        || { echo "  cargo metadata could not be read"; return 1; }
    [[ -n "$licences" ]] || { echo "  cargo metadata named no Bitwarden crate; nothing was examined"; return 2; }
    foreign=$(grep -vF ' GPL-3.0-only OR LicenseRef-Bitwarden-SDK' <<< "$licences")
    if [[ -n "$foreign" ]]; then
        echo "  a Bitwarden crate not under the GPL:"
        printf '    %s\n' "$foreign"
        return 1
    fi
    echo "  $(wc -l <<< "$licences") Bitwarden crates, each GPL-3.0-only OR LicenseRef-Bitwarden-SDK"
    cargo build --manifest-path "$manifest" --locked --release || return 1
    if ! command -v readelf >/dev/null 2>&1; then
        echo "  skip the helpers' libraries not exercised: readelf is not installed (pacman -S binutils)"
        return 0
    fi
    local allowed='libc\.so\.6|libm\.so\.6|libgcc_s\.so\.1|ld-linux-[a-z0-9-]+\.so\.[0-9]+'
    for bin in sm/target/release/jayos-bitwarden-{sm,unlock,suggest,fill}; do
        needed=$(readelf -d "$bin" | sed -n 's/.*(NEEDED).*\[\(.*\)\]$/\1/p' | sort | paste -sd' ' -)
        [[ -n "$needed" ]] || { echo "  readelf found no library $bin links; nothing was examined"; return 2; }
        if [[ "$bin" == *-unlock ]]; then
            foreign=$(tr ' ' '\n' <<< "$needed" | grep -vxE "$allowed|libpam\\.so\\.0" || true)
        else
            foreign=$(tr ' ' '\n' <<< "$needed" | grep -vxE "$allowed" || true)
        fi
        if [[ -n "$foreign" ]]; then
            echo "  ${bin##*/} links a library the recipe's depends do not provide: ${foreign//$'\n'/ }"
            return 1
        fi
        echo "  ${bin##*/} links $needed: the recipe's depends', and nothing else"
    done
}
run "the helpers" sm_helper

# nullglob, so a tree with no suites runs none rather than one named by the
# unexpanded pattern -- which failed as "No such file or directory" -- and the
# count says so: no suites is "examined nothing", not "nothing failed".
shopt -s nullglob
suites=(tests/shell/test-*.sh)
shopt -u nullglob
if (( ${#suites[@]} == 0 )); then
    echo "  no suites under tests/shell; nothing was examined there"
    SKIPPED+=("tests/shell")
fi
for suite in ${suites[@]+"${suites[@]}"}; do
    step "$suite"
    run "$suite" bash "$suite"
done

echo
if (( ${#FAILED[@]} )); then
    printf 'FAILED: %s\n' "${FAILED[@]}"
fi
if (( ${#SKIPPED[@]} )); then
    printf 'not exercised: %s\n' "${SKIPPED[@]}"
fi
if (( ${#PARTIAL[@]} )); then
    echo "ran, but not every case:"
    printf '  %s\n' "${PARTIAL[@]}"
fi
if (( ${#FAILED[@]} )); then
    exit 1
elif (( ${#SKIPPED[@]} )); then
    exit 2
fi
if (( ${#PARTIAL[@]} )); then
    echo "ok, nothing to fix; ${#PARTIAL[@]} case(s) not exercised, listed above"
else
    echo "ok, nothing to fix"
fi
