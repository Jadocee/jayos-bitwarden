#!/usr/bin/env bash
#
# tools/check.sh's own gates: which files it reads as scripts, what its
# ShellCheck step answers, and what its step over the three helpers answers.
#
#   tests/shell/test-check.sh
#
# WHY THIS EXISTS. A check that reads fewer files than it should, or calls a
# ShellCheck that checked nothing clean, still ends on "ok, nothing to fix",
# and is then evidence for a tree it never examined. The two functions,
# scripts() and shellcheck_step(), are lifted out of tools/check.sh by name
# and so is sm_helper(),
# and run, rather than tools/check.sh whole, which runs every suite and this
# one among them. (A comment line whose first word is ShellCheck's name is
# read as a directive, so prose here wraps before it.)
#
# RUN: the list in a scratch git repository holding a file of each kind the
# check reads and of each kind it passes by, and in a copy of it outside git;
# the step against stand-in ShellChecks that answer each way ShellCheck can,
# which write down the options they were given; and, where a ShellCheck that
# takes --extended-analysis is installed, the real one over a warning and an
# info seeded into a script. Exit 0 when every case passes, 1 when any fails,
# 2 when it could not run (no git, or no tools/check.sh to read).

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CHECK="$ROOT/tools/check.sh"
[[ -r "$CHECK" ]] || { echo "  test-check not exercised: cannot read tools/check.sh" >&2; exit 2; }
command -v git >/dev/null 2>&1 || { echo "  test-check not exercised: git is not installed" >&2; exit 2; }

WORK="$(mktemp -d "${TMPDIR:-/tmp}/jayos-bitwarden-check-test.XXXXXX")" || exit 2
trap 'rm -rf "${WORK:?}"' EXIT

PASS=0
FAIL=0
SKIP=0
pass() { PASS=$((PASS + 1)); printf '  \033[32mok\033[0m   %s\n' "$1"; }
bad()  { FAIL=$((FAIL + 1)); printf '  \033[31mfail\033[0m %s\n' "$1"; }
skip() { printf '  skip %s\n' "$1"; SKIP=$((SKIP + 1)); }
check() { # check <what> <expected> <actual>
    if [[ "$2" == "$3" ]]; then pass "$1"; else
        bad "$1"; printf '         expected: %s\n' "$2"; printf '         actual:   %s\n' "$3"; fi
}

extract() { # extract <name>: the function, from its opening line to the } that closes it
    awk -v fn="$1" '
        $0 ~ "^" fn "\\(\\) \\{" { on = 1 }
        on { print }
        on && /^\}$/ { exit }
    ' "$CHECK"
}
for fn in scripts shellcheck_step sm_helper; do
    [[ -n "$(extract "$fn")" ]] || { echo "  test-check: $fn() not found in tools/check.sh" >&2; exit 1; }
done
eval "$(extract scripts)"
eval "$(extract shellcheck_step)"

# Git with nothing of this machine's.
export HOME="$WORK/home" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$WORK/home/.gitconfig"
mkdir -p "$HOME"
git config --global user.name scratch
git config --global user.email scratch@example.invalid
git config --global init.defaultBranch main

# ── what the check reads as a script ─────────────────────────────────────────
echo
echo "the scripts tools/check.sh reads"
REPO="$WORK/repo"
mkdir -p "$REPO/packaging/arch" "$REPO/src"
cd "$REPO" || exit 2
git init -q .
printf 'echo a\n' > a.sh
printf '#!/bin/bash\necho b\n' > src/b
printf '#!/usr/bin/env bash\necho c\n' > src/c
printf '#!/bin/sh\necho d\n' > src/d
printf '#!/usr/bin/env -S bash -eu\necho e\n' > src/e
printf '#!/usr/bin/bash\necho i\n' > src/i
printf '#!/usr/bin/env python3\nprint("f")\n' > src/f
printf '#!/bin/zsh\necho h\n' > src/h
printf 'no #! here\n' > notes.txt
printf 'pkgname=x\n' > packaging/arch/PKGBUILD
printf 'echo gone\n' > deleted.sh
ln -s a.sh link.sh
printf 'ignored.sh\n' > .gitignore
printf 'echo ignored\n' > ignored.sh
git add -A && git commit -qm scratch
rm deleted.sh
printf 'echo new\n' > untracked.sh
check "in a checkout: every .sh and every sh or bash #!, tracked or not yet added, and the recipe" \
    "a.sh packaging/arch/PKGBUILD src/b src/c src/d src/e src/i untracked.sh" \
    "$(scripts | LC_ALL=C sort | paste -sd' ' -)"
check "  and not python's #!, zsh's, a text file, a link, an ignored file or one deleted from the tree" "" \
    "$(scripts | grep -xE 'src/f|src/h|notes\.txt|link\.sh|ignored\.sh|deleted\.sh' | paste -sd' ' -)"
OUTSIDE="$WORK/outside"
cp -a "$REPO" "$OUTSIDE"
rm -rf "$OUTSIDE/.git"
check "outside a checkout, every such file under the tree, ignored or not" \
    "a.sh ignored.sh packaging/arch/PKGBUILD src/b src/c src/d src/e src/i untracked.sh" \
    "$(cd "$OUTSIDE" && scripts | LC_ALL=C sort | paste -sd' ' -)"

# ── what the ShellCheck step answers ─────────────────────────────────────────
echo
echo "the ShellCheck step"
# A ShellCheck that writes down its argv and answers as a file says: its
# output, then its status.
SC="$WORK/sc"
mkdir -p "$SC/with" "$SC/without"
cat > "$SC/with/shellcheck" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" > "$SC/argv"
cat "$SC/says" 2>/dev/null
exit "\$(cat "$SC/status" 2>/dev/null || echo 0)"
EOF
chmod +x "$SC/with/shellcheck"
# PATH for the step: the machine's, but no shellcheck of its own, with the
# stand-in in front of it or not.
NO_SC="$WORK/no-sc"
mkdir -p "$NO_SC"
IFS=: read -ra DIRS <<<"$PATH"
for d in "${DIRS[@]}"; do
    [[ "$d" == /* && -d "$d" ]] || continue
    for f in "$d"/*; do
        n=${f##*/}
        [[ "$n" == shellcheck || -e "$NO_SC/$n" || ! -x "$f" || -d "$f" ]] && continue
        ln -s "$f" "$NO_SC/$n"
    done
done
step_says() { # step_says <PATH>: the step's status, then its output
    local out st
    out=$(cd "$REPO" && PATH="$1" shellcheck_step 2>&1); st=$?
    printf '%s|%s' "$st" "$out"
}

said=$(step_says "$NO_SC")
check "with no ShellCheck: a counted skip, and the step passes" \
    "0|  skip ShellCheck not exercised: shellcheck is not installed (pacman -S shellcheck)" "$said"

printf '' > "$SC/says"; echo 0 > "$SC/status"
said=$(step_says "$SC/with:$NO_SC")
check "a ShellCheck that finds nothing: the step passes, counting the scripts" \
    "0|  7 scripts: nothing at warning or above" "$said"
ARGV=$(cat "$SC/argv")
check "  having asked for warning and above, sources followed from each script's directory, no dataflow analysis" \
    "-x -P SCRIPTDIR -S warning --extended-analysis=false -f gcc -- a.sh src/b src/c src/d src/e src/i untracked.sh" \
    "${ARGV%% -- *} -- $(tr ' ' '\n' <<<"${ARGV#* -- }" | LC_ALL=C sort | paste -sd' ' -)"
check "  and the recipe not among the files, whose linter is namcap" "0" "$(grep -c 'PKGBUILD' "$SC/argv")"

printf 'a.sh:1:1: warning: x is referenced but not assigned. [SC2154]\nsrc/b:2:3: error: Couldn'"'"'t parse this. [SC1073]\n' > "$SC/says"
echo 1 > "$SC/status"
said=$(step_says "$SC/with:$NO_SC")
check "findings at warning and above: the step fails, counting and naming them" "1|1|1|1" \
    "${said%%|*}|$(grep -c 'ShellCheck finds 2 problem(s) at warning or above' <<<"$said")|$(grep -c '    a.sh:1:1: warning' <<<"$said")|$(grep -c '    src/b:2:3: error' <<<"$said")"
printf "shellcheck: unrecognized option '--extended-analysis=false'\n" > "$SC/says"
echo 3 > "$SC/status"
said=$(step_says "$SC/with:$NO_SC")
check "a ShellCheck that refuses an option: could not run, which is not a pass" "2|1" \
    "${said%%|*}|$(grep -c 'could not check the scripts (exit 3); it needs 0.10.0 or later' <<<"$said")"
printf 'a.sh:1:1: note: Double quote to prevent globbing. [SC2086]\n' > "$SC/says"
echo 1 > "$SC/status"
said=$(step_says "$SC/with:$NO_SC")
check "  and a failure that names nothing at warning or above is not taken for clean either" "2" "${said%%|*}"
said=$(cd "$WORK/home" && PATH="$SC/with:$NO_SC" shellcheck_step 2>&1); st=$?
check "a tree with no scripts: could not run, having examined nothing" "2|  no scripts found; this step examined nothing" \
    "$st|$said"

# The real one, over a warning seeded into a script and over an info.
REAL=$(command -v shellcheck 2>/dev/null || true)
if [[ -z "$REAL" ]]; then
    skip "the real ShellCheck over seeded findings not exercised: shellcheck is not installed"
elif ! printf '#!/bin/sh\ntrue\n' | "$REAL" --extended-analysis=false -S warning - >/dev/null 2>&1; then
    skip "the real ShellCheck over seeded findings not exercised: $("$REAL" --version 2>/dev/null | sed -n 's/^version: //p') refuses --extended-analysis"
else
    SEEDED="$WORK/seeded"
    mkdir -p "$SEEDED"
    git -C "$SEEDED" init -q .
    printf '#!/usr/bin/env bash\nf() {\n    local d=$(date)\n    printf "%%s\\n" "$d"\n}\nf\n' > "$SEEDED/warning.sh"
    git -C "$SEEDED" add -A && git -C "$SEEDED" commit -qm seeded
    out=$(cd "$SEEDED" && PATH="$(dirname "$REAL"):$NO_SC" shellcheck_step 2>&1); st=$?
    check "a declaration that masks a status (SC2155, a warning): the step fails, naming it" "1|1" \
        "$st|$(grep -c 'warning.sh:3:.*SC2155' <<<"$out")"
    rm "$SEEDED/warning.sh"
    printf '#!/usr/bin/env bash\nx=$1\necho $x\n' > "$SEEDED/info.sh"
    git -C "$SEEDED" add -A && git -C "$SEEDED" commit -qm info
    out=$(cd "$SEEDED" && PATH="$(dirname "$REAL"):$NO_SC" shellcheck_step 2>&1); st=$?
    check "an unquoted expansion (SC2086, an info): the step passes, since info is taste" "0" "$st"
fi

# ── the helpers' step ────────────────────────────────────────────────────────
echo
echo "the helpers' step"
# A cargo whose every subcommand passes but metadata, which prints the JSON
# in $SMC/metadata, and build, which leaves the four programs for readelf; and
# a readelf that prints the NEEDED lines in $SMC/needed for the Secrets
# Manager's helper, $SMC/needed-unlock for the unlock helper,
# $SMC/needed-suggest for suggest's and $SMC/needed-fill for the one that
# fills, and none for a program the build did not leave. Each writes down what
# it was asked.
eval "$(extract sm_helper)"
SMC="$WORK/sm-stand-ins"
mkdir -p "$SMC/with" "$SMC/repo/sm"
: > "$SMC/repo/sm/Cargo.toml"
cat > "$SMC/with/cargo" <<STUB
#!/usr/bin/env bash
printf '%s\\n' "\$1" >> "$SMC/calls"
case "\$1" in
    metadata) cat "$SMC/metadata" ;;
    build) mkdir -p sm/target/release && : > sm/target/release/jayos-bitwarden-sm \
               && : > sm/target/release/jayos-bitwarden-unlock \
               && : > sm/target/release/jayos-bitwarden-suggest \
               && : > sm/target/release/jayos-bitwarden-fill ;;
    *) exit "\$(cat "$SMC/fail-\$1" 2>/dev/null || echo 0)" ;;
esac
STUB
cat > "$SMC/with/readelf" <<STUB
#!/usr/bin/env bash
needed="$SMC/needed"
[[ "\${2:-}" == *-unlock ]] && needed="$SMC/needed-unlock"
[[ "\${2:-}" == *-suggest ]] && needed="$SMC/needed-suggest"
[[ "\${2:-}" == *-fill ]] && needed="$SMC/needed-fill"
[[ -e "\${2:-}" ]] || exit 1
while IFS= read -r lib; do printf ' 0x0000000000000001 (NEEDED)             Shared library: [%s]\\n' "\$lib"; done < "\$needed"
STUB
chmod +x "$SMC/with/cargo" "$SMC/with/readelf"
GPL="GPL-3.0-only OR LicenseRef-Bitwarden-SDK"
crates() { jq -nc --arg l "$1" '{packages: [{name: "bitwarden-core", version: "4.0.0", license: $GPL},
                                           {name: "bitwarden-crypto", version: "4.0.0", license: $l},
                                           {name: "serde", version: "1.0.0", license: "MIT OR Apache-2.0"}]}' --arg GPL "$GPL"; }
NO_CARGO=$(cd "$WORK" && mkdir -p no-cargo && cd no-cargo && for c in bash jq grep sed sort paste tr wc cat mkdir; do
               p=$(command -v "$c") && ln -sf "$p" "$c"; done; pwd)
sm_says() { # sm_says: the step's status, then its output, run in the stand-in repository
    local out st
    out=$(cd "$SMC/repo" && PATH="$SMC/with:$NO_CARGO" sm_helper 2>&1); st=$?
    printf '%s\n%s' "$st" "$out"
}
crates "$GPL" > "$SMC/metadata"
printf 'libc.so.6\nlibgcc_s.so.1\nlibm.so.6\nld-linux-x86-64.so.2\n' > "$SMC/needed"
printf 'libpam.so.0\nlibc.so.6\nlibgcc_s.so.1\n' > "$SMC/needed-unlock"
printf 'libc.so.6\nlibgcc_s.so.1\n' > "$SMC/needed-suggest"
printf 'libc.so.6\nlibgcc_s.so.1\nld-linux-x86-64.so.2\n' > "$SMC/needed-fill"
: > "$SMC/calls"
said=$(sm_says)
check "every crate under the GPL, glibc's and gcc-libs' libraries, and libpam for the unlock helper alone: 0" "0" \
    "$(head -n1 <<< "$said")"
check "  format, Clippy, both profiles' tests, metadata and the release build, each asked" "fmt clippy test test metadata build" \
    "$(paste -sd' ' "$SMC/calls")"
check "  saying how many Bitwarden crates, and which libraries each program links" "1|1|1|1|1" \
    "$(grep -c '^  2 Bitwarden crates, each GPL-3.0-only OR LicenseRef-Bitwarden-SDK$' <<< "$said")|$(grep -c '^  jayos-bitwarden-sm links ld-linux-x86-64.so.2 libc.so.6 libgcc_s.so.1 libm.so.6: ' <<< "$said")|$(grep -c '^  jayos-bitwarden-unlock links libc.so.6 libgcc_s.so.1 libpam.so.0: ' <<< "$said")|$(grep -c '^  jayos-bitwarden-suggest links libc.so.6 libgcc_s.so.1: ' <<< "$said")|$(grep -c '^  jayos-bitwarden-fill links ld-linux-x86-64.so.2 libc.so.6 libgcc_s.so.1: ' <<< "$said")"
crates "LicenseRef-Bitwarden-SDK" > "$SMC/metadata"
said=$(sm_says)
check "a Bitwarden crate under the SDK licence alone: 1, naming it" "1|1" \
    "$(head -n1 <<< "$said")|$(grep -c 'bitwarden-crypto 4.0.0 LicenseRef-Bitwarden-SDK' <<< "$said")"
printf '{"packages":[{"name":"serde","version":"1","license":"MIT"}]}' > "$SMC/metadata"
said=$(sm_says)
check "metadata naming no Bitwarden crate: 2, examined nothing" "2" "$(head -n1 <<< "$said")"
crates "$GPL" > "$SMC/metadata"
printf 'libc.so.6\nlibssl.so.3\n' > "$SMC/needed"
said=$(sm_says)
check "a library the recipe's depends do not provide: 1, naming it" "1|1" \
    "$(head -n1 <<< "$said")|$(grep -c 'jayos-bitwarden-sm links a library the recipe.s depends do not provide: libssl.so.3' <<< "$said")"
printf 'libc.so.6\nlibpam.so.0\n' > "$SMC/needed"
said=$(sm_says)
check "  libpam for the Secrets Manager's helper, which has no PAM to ask: 1" "1|1" \
    "$(head -n1 <<< "$said")|$(grep -c 'jayos-bitwarden-sm links a library the recipe.s depends do not provide: libpam.so.0' <<< "$said")"
printf 'libc.so.6\n' > "$SMC/needed"
printf 'libpam.so.0\nlibkeyutils.so.1\n' > "$SMC/needed-unlock"
said=$(sm_says)
check "  and the unlock helper linking another, keyutils' library among them: 1" "1|1" \
    "$(head -n1 <<< "$said")|$(grep -c 'jayos-bitwarden-unlock links a library the recipe.s depends do not provide: libkeyutils.so.1' <<< "$said")"
printf 'libpam.so.0\nlibc.so.6\n' > "$SMC/needed-unlock"
printf 'libpam.so.0\nlibc.so.6\n' > "$SMC/needed-suggest"
said=$(sm_says)
check "  and suggest's helper linking libpam, which asks no password: 1" "1|1" \
    "$(head -n1 <<< "$said")|$(grep -c 'jayos-bitwarden-suggest links a library the recipe.s depends do not provide: libpam.so.0' <<< "$said")"
printf 'libc.so.6\n' > "$SMC/needed-suggest"
printf 'libpam.so.0\nlibc.so.6\n' > "$SMC/needed-fill"
said=$(sm_says)
check "  nor does the one that fills: 1" "1|1" \
    "$(head -n1 <<< "$said")|$(grep -c 'jayos-bitwarden-fill links a library the recipe.s depends do not provide: libpam.so.0' <<< "$said")"
printf 'libc.so.6\n' > "$SMC/needed-fill"
: > "$SMC/needed"
said=$(sm_says)
check "  and none at all read: 2" "2" "$(head -n1 <<< "$said")"
printf 'libc.so.6\n' > "$SMC/needed"
for sub in fmt clippy test; do
    echo 1 > "$SMC/fail-$sub"
    said=$(sm_says)
    check "cargo $sub failing: 1" "1" "$(head -n1 <<< "$said")"
    rm -f "$SMC/fail-$sub"
done
said=$(cd "$SMC/repo" && PATH="$NO_CARGO" sm_helper 2>&1); st=$?
check "no cargo: 0, with a counted skip naming the package" "0|1" \
    "$st|$(grep -c '^  skip the helpers not exercised: cargo is not installed (pacman -S rust)$' <<< "$said")"
rm -f "$SMC/with/readelf"
said=$(sm_says)
check "no readelf: 0, with a counted skip" "0|1" \
    "$(head -n1 <<< "$said")|$(grep -c "^  skip the helpers' libraries not exercised: readelf is not installed" <<< "$said")"

echo
SKIPPED=""
(( SKIP > 0 )) && SKIPPED=", $SKIP not exercised"
if (( FAIL )); then
    printf '  \033[31m%d passed, %d failed%s\033[0m\n' "$PASS" "$FAIL" "$SKIPPED"
    exit 1
fi
printf '  \033[32m%d passed%s\033[0m\n' "$PASS" "$SKIPPED"
exit 0
