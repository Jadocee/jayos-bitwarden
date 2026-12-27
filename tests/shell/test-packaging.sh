#!/usr/bin/env bash
#
# The package: its version, said in three places; what packaging/steps.sh
# installs against contract/files.txt; the gates its build and check put in
# front of a package; the recipe's calls of the steps and its lists; and its
# depends against the commands the command runs. jayos-todoist's
# tests/shell/test-packaging.sh is the model, case for case where the two
# packages agree.
#
#   tests/shell/test-packaging.sh
#
# RUN, not read: `steps.sh package` installs into a scratch pkgdir from a
# scratch copy of this tree, and what lands is held to contract/files.txt
# exactly -- a file installed that the list does not name fails, and so does a
# path the list names that nothing installed -- because JayOS reads that list
# to find the command. `steps.sh build` and `check` run over scratch trees,
# check against suites that only answer, and with a cargo that writes down
# what it was asked: the helper's real build, tests, Clippy and the
# libraries it links are tools/check.sh's. The recipe's functions run with a
# steps.sh that writes down what it was asked.
#
# DEPENDS, RUN. Where a compiled package proves what it links with readelf,
# this one proves what it runs: every verb is run with nothing on PATH but the
# commands of the packages the recipe's depends and optdepends name, each
# through a shim that writes down its name, so that a command no package
# there provides is "command not found", and a package there that the command
# never runs is named. bw, wl-copy, wl-paste, cliphist, ssh-add, systemctl,
# bws and secret-tool are stand-ins, under their packages' names, so no case
# reaches a real vault, clipboard, agent, Secrets Manager or keyring; the rest
# are the machine's own, from /usr/bin where Arch puts them, ssh-keygen among
# them. Then the same verbs again with optdepends' commands gone, which
# the command must run only where they are installed.
#
# Exit 0 when every case passes, 1 when any fails, 2 when it could not run.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
STEPS="$ROOT/packaging/steps.sh"
RECIPE="$ROOT/packaging/arch/PKGBUILD"
FILES="$ROOT/contract/files.txt"
CLI="$ROOT/src/jayos-bitwarden"
PRELOADS=("$ROOT/src/bw-ends.cjs" "$ROOT/src/bw-alone.cjs")
SM="$ROOT/sm"
for f in "$STEPS" "$RECIPE" "$FILES" "$CLI" "${PRELOADS[@]}" "$ROOT/VERSION" "$ROOT/LICENSE" "$ROOT/contract/steps.txt" \
         "$SM/Cargo.toml" "$SM/Cargo.lock"; do
    [[ -r "$f" ]] || { echo "test-packaging not exercised: cannot read ${f#"$ROOT"/}" >&2; exit 2; }
done

WORK="$(mktemp -d "${TMPDIR:-/tmp}/jayos-bitwarden-packaging.XXXXXX")" || exit 2
AGENT_PID=""
cleanup() {
    [[ -n "$AGENT_PID" ]] && kill "$AGENT_PID" 2>/dev/null
    rm -rf "${WORK:?}"
    return 0
}
trap cleanup EXIT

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
says() { if grep -qF -- "$2" <<< "$3"; then pass "$1"; else
             bad "$1"; printf '         wanted: %s\n' "$2"; printf '%s\n' "$3" | sed 's/^/         got:    /'; fi; }
# The recipe's array <name>=(...), one element a line, quotes dropped: makepkg
# reads it as bash, and so does this, in a shell of its own. The recipe is
# makepkg's file, whose linter is namcap, so ShellCheck is not sent into it.
# shellcheck source=/dev/null
recipe_array() { (source "$RECIPE" >/dev/null 2>&1; eval "printf '%s\n' \"\${$1[@]}\""); }

# ── one version, three places ────────────────────────────────────────────────
echo
echo "the version"
VERSION=$(head -n 1 "$ROOT/VERSION")
PKGVER=$(sed -n 's/^pkgver=//p' "$RECIPE")
check "VERSION is MAJOR.MINOR.PATCH" "1" "$([[ "$VERSION" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] && echo 1)"
check "the checkout recipe's pkgver is VERSION's, on one line" "$VERSION" "$PKGVER"
check "and so is the command's, written out" "$VERSION" "$(sed -n 's/^VERSION_TEXT=//p' "$CLI")"
check "and the Secrets Manager helper's, in sm/Cargo.toml" "$VERSION" \
    "$(sed -n '/^\[package\]/,/^\[/{s/^version = "\(.*\)"$/\1/p;}' "$SM/Cargo.toml")"
check "and the unlock helper's, in sm/unlock/Cargo.toml" "$VERSION" \
    "$(sed -n '/^\[package\]/,/^\[/{s/^version = "\(.*\)"$/\1/p;}' "$SM/unlock/Cargo.toml")"
check "and the suggestion helper's, in sm/suggest/Cargo.toml" "$VERSION" \
    "$(sed -n '/^\[package\]/,/^\[/{s/^version = "\(.*\)"$/\1/p;}' "$SM/suggest/Cargo.toml")"
check "and the one that fills', in sm/fill/Cargo.toml" "$VERSION" \
    "$(sed -n '/^\[package\]/,/^\[/{s/^version = "\(.*\)"$/\1/p;}' "$SM/fill/Cargo.toml")"
check "which \`jayos-bitwarden version\` prints" "$VERSION" \
    "$(env -i HOME="$WORK" PATH="/usr/bin:/bin" XDG_RUNTIME_DIR="$WORK" bash "$CLI" version 2>&1)"

# ── what package installs, against files.txt ─────────────────────────────────
echo
echo "steps.sh package, against contract/files.txt"
# A scratch tree: everything the steps read, so the cases change nothing of
# this checkout's.
TREE="$WORK/tree"
mkdir -p "$TREE/src"
cp -R "$ROOT/packaging" "$ROOT/contract" "$TREE/"
cp "$ROOT/LICENSE" "$ROOT/VERSION" "$TREE/"
cp -p "$CLI" "${PRELOADS[@]}" "$TREE/src/"
# The helper's sources, and not what cargo built here.
mkdir -p "$TREE/sm"
cp "$SM/Cargo.toml" "$SM/Cargo.lock" "$TREE/sm/"
cp -R "$SM/src" "$TREE/sm/"
mkdir -p "$TREE/sm/unlock"
cp -R "$SM/unlock/Cargo.toml" "$SM/unlock/src" "$TREE/sm/unlock/"
mkdir -p "$TREE/sm/suggest"
cp -R "$SM/suggest/Cargo.toml" "$SM/suggest/src" "$TREE/sm/suggest/"
mkdir -p "$TREE/sm/fill"
cp -R "$SM/fill/Cargo.toml" "$SM/fill/src" "$TREE/sm/fill/"

# path_without <command>...: a directory of links to every program on PATH
# but those named, printed, for a PATH on which they are not found wherever
# the machine keeps them.
path_without() {
    local dir="$WORK/path-without-$*" d f name
    dir=${dir// /-}
    [[ -d "$dir" ]] && { printf '%s' "$dir"; return; }
    mkdir -p "$dir"
    IFS=: read -ra dirs <<< "$PATH"
    for d in "${dirs[@]}"; do
        for f in "$d"/*; do
            name=${f##*/}
            [[ -x "$f" && ! -e "$dir/$name" && " $* " != *" $name "* ]] && ln -s "$f" "$dir/$name"
        done
    done
    printf '%s' "$dir"
}

# A cargo and a rustc that write down what they were asked and in what
# environment, and a build that leaves a program where cargo would.
# CARGO_FAIL makes cargo fail, CARGO_EMPTY build nothing, and CARGO_NO_UNLOCK,
# CARGO_NO_SUGGEST and CARGO_NO_FILL build every helper but that one.
CARGO_BIN="$WORK/cargo-bin"
mkdir -p "$CARGO_BIN"
cat > "$CARGO_BIN/cargo" <<STUB
#!/usr/bin/env bash
printf '%s|%s|%s\\n' "\$*" "\${CARGO_TARGET_DIR:-}" "\${RUSTUP_TOOLCHAIN:-}" >> "$WORK/cargo.calls"
[[ -n "\${CARGO_FAIL:-}" ]] && { echo "error: could not compile" >&2; exit 101; }
if [[ "\$1" == build && -z "\${CARGO_EMPTY:-}" ]]; then
    mkdir -p "\$CARGO_TARGET_DIR/release"
    printf '#!/bin/sh\\necho helper\\n' > "\$CARGO_TARGET_DIR/release/jayos-bitwarden-sm"
    chmod 755 "\$CARGO_TARGET_DIR/release/jayos-bitwarden-sm"
    if [[ -z "\${CARGO_NO_UNLOCK:-}" ]]; then
        printf '#!/bin/sh\\necho unlock\\n' > "\$CARGO_TARGET_DIR/release/jayos-bitwarden-unlock"
        chmod 755 "\$CARGO_TARGET_DIR/release/jayos-bitwarden-unlock"
    fi
    if [[ -z "\${CARGO_NO_SUGGEST:-}" ]]; then
        printf '#!/bin/sh\\necho suggest\\n' > "\$CARGO_TARGET_DIR/release/jayos-bitwarden-suggest"
        chmod 755 "\$CARGO_TARGET_DIR/release/jayos-bitwarden-suggest"
    fi
    if [[ -z "\${CARGO_NO_FILL:-}" ]]; then
        printf '#!/bin/sh\\necho fill\\n' > "\$CARGO_TARGET_DIR/release/jayos-bitwarden-fill"
        chmod 755 "\$CARGO_TARGET_DIR/release/jayos-bitwarden-fill"
    fi
fi
exit 0
STUB
printf '#!/usr/bin/env bash\nprintf "rustc 1.100.1\\nhost: x86_64-unknown-linux-gnu\\n"\n' > "$CARGO_BIN/rustc"
chmod +x "$CARGO_BIN/cargo" "$CARGO_BIN/rustc"
WITH_CARGO="$CARGO_BIN:$PATH"
cargo_calls() { paste -sd'#' "$WORK/cargo.calls" 2>/dev/null; }
# The helpers as build leaves them, for the package cases before the build's.
mkdir -p "$TREE/sm/target/release"
printf '#!/bin/sh\necho built\n' > "$TREE/sm/target/release/jayos-bitwarden-sm"
printf '#!/bin/sh\necho unlock built\n' > "$TREE/sm/target/release/jayos-bitwarden-unlock"
printf '#!/bin/sh\necho suggest built\n' > "$TREE/sm/target/release/jayos-bitwarden-suggest"
printf '#!/bin/sh\necho fill built\n' > "$TREE/sm/target/release/jayos-bitwarden-fill"
chmod 755 "$TREE"/sm/target/release/jayos-bitwarden-{sm,unlock,suggest,fill}

PKG="$WORK/pkg"
OUT=$(bash "$TREE/packaging/steps.sh" package "$PKG" 2>&1); ST=$?
check "package exits 0" 0 "$ST"
WANT=$(grep -vE '^[[:space:]]*(#|$)' "$FILES" | LC_ALL=C sort)
GOT=$( (cd "$PKG" && find . -type f -o -type l) | sed 's|^\./||' | LC_ALL=C sort)
check "it installs every path files.txt names, and nothing else" "$WANT" "$GOT"
EXTRA=$(comm -13 <(printf '%s\n' "$WANT") <(printf '%s\n' "$GOT"))
MISSING=$(comm -23 <(printf '%s\n' "$WANT") <(printf '%s\n' "$GOT"))
[[ -n "$EXTRA" ]] && printf '         installed, not listed: %s\n' "${EXTRA//$'\n'/ }"
[[ -n "$MISSING" ]] && printf '         listed, not installed: %s\n' "${MISSING//$'\n'/ }"
check "the command and the four helpers are 755, everything else 644" "755|755 755 755 755|" \
    "$(stat -c %a "$PKG"/usr/bin/* | paste -sd' ' -)|$(stat -c %a "$PKG"/usr/lib/jayos-bitwarden/jayos-* | paste -sd' ' -)|$(cd "$PKG" && find . -type f ! -path './usr/bin/*' ! -path './usr/lib/jayos-bitwarden/jayos-*' ! -perm 644 | paste -sd' ' -)"
for file in "${PRELOADS[@]}"; do
    name=${file##*/}
    check "$name installed is the tree's, byte for byte, beside the helpers" "same" \
        "$(cmp -s "$file" "$PKG/usr/lib/jayos-bitwarden/$name" && echo same || echo changed)"
    mv "$TREE/src/$name" "$WORK/preload.away"
    OUT=$(bash "$TREE/packaging/steps.sh" package "$WORK/pkg-no-$name" 2>&1); ST=$?
    check "  package without it: refused, saying so" "1|1" "$ST|$(grep -c "could not install src/$name" <<< "$OUT")"
    OUT=$(bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
    check "  and so is build, before anything is built" "1|1" "$ST|$(grep -c "no src/$name in" <<< "$OUT")"
    if command -v node >/dev/null 2>&1; then
        printf 'const {\n' > "$TREE/src/$name"
        OUT=$(bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
        check "  and one node cannot read, which would stop the bw that loads it" "1|1" \
            "$ST|$(grep -c "src/$name does not parse" <<< "$OUT")"
    else
        skip "a $name that does not parse not exercised: node is not installed"
    fi
    mv "$WORK/preload.away" "$TREE/src/$name"
done
check "the command installed is the tree's, byte for byte" "same" \
    "$(cmp -s "$CLI" "$PKG/usr/bin/jayos-bitwarden" && echo same || echo changed)"
check "the helper installed is the one build left, byte for byte, beside the command's lib" "same" \
    "$(cmp -s "$TREE/sm/target/release/jayos-bitwarden-sm" "$PKG/usr/lib/jayos-bitwarden/jayos-bitwarden-sm" && echo same || echo changed)"
mv "$TREE/sm/target/release/jayos-bitwarden-sm" "$WORK/helper.away"
OUT=$(bash "$TREE/packaging/steps.sh" package "$WORK/pkg-nohelper" 2>&1); ST=$?
check "package with no helper built: refused" 1 "$ST"
says "saying to build first" "no sm/target/release/jayos-bitwarden-sm to install; run steps.sh build first" "$OUT"
mv "$WORK/helper.away" "$TREE/sm/target/release/jayos-bitwarden-sm"
check "the unlock helper installed is the one build left, byte for byte, beside the other" "same" \
    "$(cmp -s "$TREE/sm/target/release/jayos-bitwarden-unlock" "$PKG/usr/lib/jayos-bitwarden/jayos-bitwarden-unlock" && echo same || echo changed)"
mv "$TREE/sm/target/release/jayos-bitwarden-unlock" "$WORK/unlock.away"
OUT=$(bash "$TREE/packaging/steps.sh" package "$WORK/pkg-nounlock" 2>&1); ST=$?
check "package with no unlock helper built: refused" 1 "$ST"
says "saying to build first" "no sm/target/release/jayos-bitwarden-unlock to install; run steps.sh build first" "$OUT"
mv "$WORK/unlock.away" "$TREE/sm/target/release/jayos-bitwarden-unlock"
check "and so is the suggestion helper" "same" \
    "$(cmp -s "$TREE/sm/target/release/jayos-bitwarden-suggest" "$PKG/usr/lib/jayos-bitwarden/jayos-bitwarden-suggest" && echo same || echo changed)"
mv "$TREE/sm/target/release/jayos-bitwarden-suggest" "$WORK/suggest.away"
OUT=$(bash "$TREE/packaging/steps.sh" package "$WORK/pkg-nosuggest" 2>&1); ST=$?
check "package with no suggestion helper built: refused" 1 "$ST"
says "saying to build first" "no sm/target/release/jayos-bitwarden-suggest to install; run steps.sh build first" "$OUT"
mv "$WORK/suggest.away" "$TREE/sm/target/release/jayos-bitwarden-suggest"
check "and so is the one that fills" "same" \
    "$(cmp -s "$TREE/sm/target/release/jayos-bitwarden-fill" "$PKG/usr/lib/jayos-bitwarden/jayos-bitwarden-fill" && echo same || echo changed)"
mv "$TREE/sm/target/release/jayos-bitwarden-fill" "$WORK/fill.away"
OUT=$(bash "$TREE/packaging/steps.sh" package "$WORK/pkg-nofill" 2>&1); ST=$?
check "package with no helper that fills built: refused" 1 "$ST"
says "saying to build first" "no sm/target/release/jayos-bitwarden-fill to install; run steps.sh build first" "$OUT"
mv "$WORK/fill.away" "$TREE/sm/target/release/jayos-bitwarden-fill"
check "the contract it installs lists itself: files.txt names every file in contract/" "" \
    "$(cd "$ROOT/contract" && for f in *; do grep -qxF "usr/share/jayos-bitwarden/contract/$f" "$FILES" || echo "$f"; done)"
check "and the contract installed is the tree's, byte for byte" "" \
    "$(cd "$ROOT/contract" && for f in *; do cmp -s "$f" "$PKG/usr/share/jayos-bitwarden/contract/$f" || echo "$f"; done)"

OUT=$(bash "$TREE/packaging/steps.sh" package 2>&1); ST=$?
check "package with no pkgdir: refused, with the usage" "1" "$ST"
says "naming the verbs" "usage: steps.sh fetch | build | check | package <pkgdir>" "$OUT"
OUT=$(bash "$TREE/packaging/steps.sh" frobnicate 2>&1); ST=$?
check "a verb steps.sh does not have: refused" 1 "$ST"
mv "$TREE/src/jayos-bitwarden" "$WORK/cli.away"
OUT=$(bash "$TREE/packaging/steps.sh" package "$WORK/pkg2" 2>&1); ST=$?
check "package with no command: refused" 1 "$ST"
says "saying so" "could not install src/jayos-bitwarden" "$OUT"
mv "$WORK/cli.away" "$TREE/src/jayos-bitwarden"

# ── fetch and build ──────────────────────────────────────────────────────────
echo
echo "steps.sh fetch and build"
BEFORE=$(cd "$TREE" && find . -printf '%p %s %T@\n' | sort)
: > "$WORK/cargo.calls"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" fetch 2>&1); ST=$?
check "fetch: exit 0, nothing said and nothing in the tree changed" "0||same" \
    "$ST|$OUT|$([[ "$(cd "$TREE" && find . -printf '%p %s %T@\n' | sort)" == "$BEFORE" ]] && echo same || echo changed)"
check "  cargo fetch --locked of the host's crates alone, over the helper's manifest, on stable" \
    "fetch --locked --target x86_64-unknown-linux-gnu --manifest-path $TREE/sm/Cargo.toml|$TREE/sm/target|stable" \
    "$(cargo_calls)"
: > "$WORK/cargo.calls"
mv "$CARGO_BIN/rustc" "$WORK/rustc.away"
OUT=$(PATH="$CARGO_BIN:$(path_without rustc)" bash "$TREE/packaging/steps.sh" fetch 2>&1); ST=$?
check "  with no rustc to name the host, every platform's" \
    "0|fetch --locked --manifest-path $TREE/sm/Cargo.toml|$TREE/sm/target|stable" "$ST|$(cargo_calls)"
mv "$WORK/rustc.away" "$CARGO_BIN/rustc"
OUT=$(CARGO_FAIL=1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" fetch 2>&1); ST=$?
check "a fetch cargo fails: refused, saying so" "1|1" "$ST|$(grep -c "cargo could not fetch the Secrets Manager helper's crates" <<< "$OUT")"
OUT=$(PATH="$(path_without cargo)" bash "$TREE/packaging/steps.sh" fetch 2>&1); ST=$?
check "and with no cargo at all: refused, naming the package" "1|1" "$ST|$(grep -c 'cargo is not installed, and the Secrets Manager helper is Rust (pacman -S rust)' <<< "$OUT")"

: > "$WORK/cargo.calls"
rm -f "$TREE/sm/target/release/jayos-bitwarden-sm"
OUT=$(CARGO_TARGET_DIR="$WORK/elsewhere" RUSTUP_TOOLCHAIN=1.100.1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "build: the command parses and the helper builds, so exit 0" "0|" "$ST|$OUT"
check "  cargo build --frozen --release, into the tree's sm/target whatever CARGO_TARGET_DIR the caller had, on the toolchain asked for" \
    "build --frozen --release --manifest-path $TREE/sm/Cargo.toml|$TREE/sm/target|1.100.1" "$(cargo_calls)"
check "  leaving the four programs package installs" "yes yes yes yes" \
    "$(for f in sm unlock suggest fill; do [[ -x "$TREE/sm/target/release/jayos-bitwarden-$f" ]] && echo yes || echo no; done | paste -sd' ' -)"
rm -f "$TREE/sm/target/release/jayos-bitwarden-unlock"
OUT=$(CARGO_NO_UNLOCK=1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "  a cargo that built the Secrets Manager's helper and not the unlock helper: refused" "1|1" \
    "$ST|$(grep -c 'cargo built no sm/target/release/jayos-bitwarden-unlock' <<< "$OUT")"
rm -f "$TREE/sm/target/release/jayos-bitwarden-suggest"
OUT=$(CARGO_NO_SUGGEST=1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "  nor one that built those two and not the suggestion helper" "1|1" \
    "$ST|$(grep -c 'cargo built no sm/target/release/jayos-bitwarden-suggest' <<< "$OUT")"
rm -f "$TREE/sm/target/release/jayos-bitwarden-fill"
OUT=$(CARGO_NO_FILL=1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "  nor one that built those three and not the one that fills" "1|1" \
    "$ST|$(grep -c 'cargo built no sm/target/release/jayos-bitwarden-fill' <<< "$OUT")"
OUT=$(CARGO_FAIL=1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "a helper that does not build: refused" "1|1" "$ST|$(grep -c 'the Secrets Manager helper did not build' <<< "$OUT")"
rm -f "$TREE/sm/target/release/jayos-bitwarden-sm"
OUT=$(CARGO_EMPTY=1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "  nor a cargo that says it built and left no program" "1|1" "$ST|$(grep -c 'cargo built no sm/target/release/jayos-bitwarden-sm' <<< "$OUT")"
mv "$TREE/sm/Cargo.toml" "$WORK/manifest.away"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "  nor a tree with no helper to build" "1|1" "$ST|$(grep -c 'no sm/Cargo.toml in' <<< "$OUT")"
mv "$WORK/manifest.away" "$TREE/sm/Cargo.toml"
printf '\ncase x in\n' >> "$TREE/src/jayos-bitwarden"
: > "$WORK/cargo.calls"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "a command that does not parse: refused, before the helper is built" "1|" "$ST|$(cargo_calls)"
says "saying so" "src/jayos-bitwarden does not parse" "$OUT"
cp -p "$CLI" "$TREE/src/jayos-bitwarden"
mv "$TREE/src/jayos-bitwarden" "$WORK/cli.away"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "and no command at all: refused" "1|1" "$ST|$(grep -c 'no src/jayos-bitwarden' <<< "$OUT")"
mv "$WORK/cli.away" "$TREE/src/jayos-bitwarden"
PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" build >/dev/null 2>&1

# ── the gates check puts in front of a package ───────────────────────────────
echo
echo "steps.sh check"
# Suites that answer as a file says and write down which command they were
# handed: the gates are steps.sh's, and what the suites find is their own
# business.
mkdir -p "$TREE/tests/shell"
SUITES=$(sed -n 's/^CHECK_SUITES=(\(.*\))$/\1/p' "$STEPS")
for s in $SUITES; do
    printf '#!/usr/bin/env bash\nprintf "%%s %%s\\n" %q "$JAYOS_BITWARDEN_CLI" >> %q\nexit "$(cat %q 2>/dev/null || echo 0)"\n' \
        "$s" "$WORK/suite.cli" "$WORK/suite.status" > "$TREE/tests/shell/$s"
done
: > "$WORK/suite.cli"
: > "$WORK/cargo.calls"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "every suite passing: exit 0" 0 "$ST"
check "  and the helper's own tests run, in the release profile build built" \
    "test --frozen --release --manifest-path $TREE/sm/Cargo.toml|$TREE/sm/target|stable" "$(cargo_calls)"
check "and every suite check runs was handed the tree's command" \
    "$(for s in $SUITES; do printf '%s %s|' "$s" "$TREE/src/jayos-bitwarden"; done | sed 's/|$//')" \
    "$(paste -sd'|' "$WORK/suite.cli")"
check "which is test-cli.sh, the suite of the command" "test-cli.sh" "$(tr ' ' '\n' <<<"$SUITES" | grep -xF test-cli.sh)"
OUT=$(CARGO_FAIL=1 PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "the helper's tests failing: refused" "1|1" "$ST|$(grep -c "the Secrets Manager helper's tests failed" <<< "$OUT")"
echo 1 > "$WORK/suite.status"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "a suite failing: refused" 1 "$ST"
echo 2 > "$WORK/suite.status"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "and its 2 is a failure too, over the command about to be packaged" 1 "$ST"
says "saying the suite's status" "tests/shell/test-cli.sh exited 2" "$OUT"
rm -f "$WORK/suite.status"
mv "$TREE/tests/shell/test-cli.sh" "$WORK/suite.away"
OUT=$(PATH="$WITH_CARGO" bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "a suite that is not there: refused" "1|1" "$ST|$(grep -c 'no tests/shell/test-cli.sh' <<< "$OUT")"
mv "$WORK/suite.away" "$TREE/tests/shell/test-cli.sh"

# ── the recipe calls the steps, and nothing else ─────────────────────────────
echo
echo "packaging/arch/PKGBUILD"
# Its functions, run as makepkg runs them -- each in its own errexit shell --
# with startdir in a scratch tree whose steps.sh writes down what it is asked.
RT="$WORK/recipe"
mkdir -p "$RT/packaging/arch"
cp "$RECIPE" "$RT/packaging/arch/PKGBUILD"
printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$*" >> %q\n' "$WORK/steps.calls" > "$RT/packaging/steps.sh"
: > "$WORK/steps.calls"
for fn in prepare build check package; do
    (cd "$RT/packaging/arch" && startdir="$RT/packaging/arch" srcdir="$WORK/src" pkgdir="$WORK/pkgdir" \
        bash -eE -c "source ./PKGBUILD; $fn") || bad "the recipe's $fn() failed"
done
check "prepare, build, check and package call fetch, build, check and package <pkgdir>" \
    "fetch|build|check|package $WORK/pkgdir" "$(paste -sd'|' "$WORK/steps.calls")"
check "every verb it calls is one contract/steps.txt lists" "" \
    "$(cut -d' ' -f1 "$WORK/steps.calls" | while IFS= read -r v; do
        grep -vE '^#' "$ROOT/contract/steps.txt" | cut -d' ' -f1 | grep -xF "$v" >/dev/null || echo "$v"; done)"
check "arch: x86_64 and aarch64, for the compiled helper" "x86_64 aarch64" "$(recipe_array arch | paste -sd' ' -)"
check "makedepends: cargo for the helper, and git for JayOS's recipe's source line" "cargo git" \
    "$(recipe_array makedepends | paste -sd' ' -)"
check "checkdepends: openssh, whose agent the check's SSH cases start" "openssh" \
    "$(recipe_array checkdepends | paste -sd' ' -)"
check "options: !lto and !debug, the helper's profile doing both" "!lto !debug" "$(recipe_array options | paste -sd' ' -)"
check "licence: MIT, and the GPL, version 3 alone, that the helper takes Bitwarden's SDK crates under" "MIT GPL-3.0-only" \
    "$(recipe_array license | paste -sd' ' -)"

# ── the helper's crates ──────────────────────────────────────────────────────
echo
echo "sm/Cargo.lock: Bitwarden's GPL crates, and not its SDK-licensed ones"
# The bitwarden-* crates of sdk-internal at 4.0.0 are "GPL-3.0-only OR
# LicenseRef-Bitwarden-SDK", and taken under the GPL; the `bitwarden` and
# `bitwarden-sm` crates are under Bitwarden's SDK licence alone, whose grant
# is for an application offered to nobody else (sm/Cargo.toml). The names and
# versions are read here from the lockfile, with no cargo; tools/check.sh
# reads each crate's licence through cargo metadata.
LOCKED=$(awk '/^\[\[package\]\]/ { name = "" } /^name = / { gsub(/"/, "", $3); name = $3 }
              /^version = / && name ~ /^bitwarden/ { gsub(/"/, "", $3); print name " " $3 }' "$SM/Cargo.lock" | sort)
check "no bitwarden or bitwarden-sm crate in the lockfile" "" "$(awk '$1 == "bitwarden" || $1 == "bitwarden-sm"' <<< "$LOCKED")"
check "and every Bitwarden crate it does hold is sdk-internal's 4.0.0" "" "$(awk '$2 != "4.0.0"' <<< "$LOCKED")"
check "  of which there are some, so the rule read a lockfile" "yes" "$([[ $(wc -l <<< "$LOCKED") -gt 5 ]] && echo yes)"
check "and sm/Cargo.toml pins every one it names, its tests' too, exactly" \
    'bitwarden-api-api = "=4.0.0"|bitwarden-auth = { version = "=4.0.0"|bitwarden-core = { version = "=4.0.0"|bitwarden-crypto = "=4.0.0"|bitwarden-encoding = "=4.0.0"' \
    "$(grep -oE '^bitwarden-[a-z-]+ = (\{ version = )?"=4\.0\.0"' "$SM/Cargo.toml" | sort | paste -sd'|' -)"
check "and no install file: nothing runs when it lands" "" "$(sed -n 's/^install=//p' "$RECIPE")"
check "every optdepends entry says what it is for" "" \
    "$(recipe_array optdepends | grep -vE '^[a-z0-9-]+: [^ ]' || true)"

# ── depends, against the commands the command runs ───────────────────────────
echo
echo "depends and optdepends, against what the command runs"
# Each a list of words, so that " $DEPENDS " can be asked for " <package> ".
DEPENDS=$(recipe_array depends | paste -sd' ' -)
# The packages depends names for the helpers' libraries, the authorities the
# Secrets Manager's trusts a server through and the list of sites the
# suggestion helper and the one that fills read, which no tour of the command's
# verbs runs:
# tools/check.sh holds the programs built to linking glibc's and gcc-libs'
# libraries, and the unlock helper pam's libpam.so.0 besides, through readelf,
# sm/tests/server.rs runs the first with no authorities, and
# sm/suggest/src/suffix.rs names publicsuffix-list's one file.
LINKED="glibc gcc-libs pam ca-certificates publicsuffix-list"
OPTIONAL=$(recipe_array optdepends | sed 's/:.*//' | paste -sd' ' -)

# The commands each package provides that a script might run, on Arch. Not
# every command of every package: enough that a command the code takes up is
# found in its package, and a command found in no package here fails.
declare -A PROVIDES=(
    [bash]="bash sh"
    [jq]="jq"
    [coreutils]="[ arch b2sum base32 base64 basename basenc cat chcon chgrp chmod chown chroot cksum comm cp
                 csplit cut date dd df dir dircolors dirname du echo env expand expr factor false fmt fold
                 groups head hostid id install join link ln logname ls md5sum mkdir mkfifo mknod mktemp mv
                 nice nl nohup nproc numfmt od paste pathchk pinky pr printenv printf ptx pwd readlink
                 realpath rm rmdir runcon seq sha1sum sha224sum sha256sum sha384sum sha512sum shred shuf
                 sleep sort split stat stdbuf stty sum sync tac tail tee test timeout touch tr true truncate
                 tsort tty uname unexpand uniq unlink users vdir wc who whoami yes"
    [sed]="sed"
    [grep]="grep egrep fgrep"
    [gawk]="awk gawk"
    [bitwarden-cli]="bw"
    [wl-clipboard]="wl-copy wl-paste"
    [cliphist]="cliphist"
    [openssh]="scp sftp ssh ssh-add ssh-agent ssh-keygen ssh-keyscan"
    [systemd]="busctl journalctl loginctl systemctl systemd-run"
    [bws]="bws"
    [libsecret]="secret-tool"
    [curl]="curl"
)
declare -A OWNER=()
for p in "${!PROVIDES[@]}"; do
    for c in ${PROVIDES[$p]}; do OWNER[$c]=$p; done
done
STANDINS=(bw wl-copy wl-paste cliphist ssh-add systemctl bws secret-tool curl)

TOUR="$WORK/tour"
TRACE="$TOUR/trace"
mkdir -p "$TOUR/home/.ssh" "$TOUR/run" "$TOUR/standins" "$TOUR/shims" "$TOUR/clip"
chmod 700 "$TOUR/run"
: > "$TRACE"
MACHINE_PATH=$PATH

# A socket file for the agent the session has: the command asks only whether
# there is one, and the stand-in ssh-add never connects to it.
SOCK="$TOUR/agent.sock"
if command -v python3 >/dev/null 2>&1; then
    python3 -I -c 'import socket, sys; socket.socket(socket.AF_UNIX).bind(sys.argv[1])' "$SOCK" 2>/dev/null
elif command -v ssh-agent >/dev/null 2>&1; then
    AGENT_PID=$(ssh-agent -a "$SOCK" -s 2>/dev/null | sed -n 's/^SSH_AGENT_PID=\([0-9]*\);.*/\1/p')
fi

# The stand-ins, each writing down its name, then answering as the command
# needs to go on; with the machine's PATH for their own commands, so that
# nothing they run is counted as the command's.
standin() { # standin <name> <body>
    printf '#!/bin/bash\nPATH=%q\nprintf "%%s\\n" %q >> "$TRACE"\n%s\n' "$MACHINE_PATH" "$1" "$2" > "$TOUR/standins/$1"
    chmod +x "$TOUR/standins/$1"
}
TOUR_PUB="ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAbcdefghijklmnopqrstuvwxyz0123456789ABCDEF tour@example.org"
TOUR_ITEM=$(jq -nc --arg pub "$TOUR_PUB" \
    '{id: "ssh-1", type: 5, name: "Tour", sshKey: {privateKey: "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n", publicKey: $pub, keyFingerprint: "SHA256:tour"},
      login: {password: "s3cret", totp: "JBSWY3DPEHPK3PXP"}}')
standin bw "$(cat <<EOF
case "\$1 \${2:-}" in
    "status "*) printf '%s' '{"status":"locked","userEmail":"a@b.c","serverUrl":"https://vault.example.org"}' ;;
    "login --apikey") : ;;
    "login "*|"unlock "*) printf KEY ;;
    "get item") printf '%s' $(printf '%q' "$TOUR_ITEM") ;;
    "get totp") printf s3cret ;;
    "list items") printf '%s' $(printf '%q' "[$TOUR_ITEM]") ;;
    "config server") printf 'https://bitwarden.com\n' ;;
    "get template") case "\${3:-}" in
                        item) printf '%s\n' '{"type":1,"name":"Item name","notes":null,"favorite":false,"fields":[],"login":null,"secureNote":null,"card":null,"identity":null,"sshKey":null,"reprompt":0}' ;;
                        *) printf '%s\n' '{"uris":[],"username":"jdoe","password":"myp@ssword123","totp":null}' ;;
                    esac ;;
    "encode "*) base64 -w0; printf '\n' ;;
    "create item") cat >/dev/null; printf '%s\n' '{"id":"new-1","object":"item"}' ;;
    "edit item") cat >/dev/null; printf '%s\n' '{"id":"ssh-1","object":"item"}' ;;
    "generate"*) printf 'Gen3rated-Pa55word\n' ;;
    "list folders") printf '%s\n' '[{"id":"fold-1","name":"Work"}]' ;;
    "list organizations") printf '%s\n' '[{"id":"org-1","name":"Acme"}]' ;;
    "list collections") printf '%s\n' '[{"id":"col-1","name":"Ops","organizationId":"org-1"}]' ;;
    "create folder"|"edit folder") cat >/dev/null; printf '%s\n' '{"id":"fold-2","name":"F","object":"folder"}' ;;
    "move "*|"edit item-collections") cat >/dev/null; printf '%s' $(printf '%q' "$TOUR_ITEM") ;;
    "create attachment") printf '%s\n' '{"id":"ssh-1","attachments":[{"id":"att-1","fileName":"f"}]}' ;;
    "get attachment") while (( \$# )); do [[ "\$1" == --output ]] && { printf x > "\$2"; shift; }; shift; done ;;
    "send list") printf '%s\n' '[{"id":"s-1","name":"S","type":0,"accessUrl":"https://send.example.org/#a/k","deletionDate":"2026-12-20T00:00:00Z"}]' ;;
    "send get") printf '%s\n' '{"id":"s-1","name":"S","type":0,"text":{"text":"t3xt","hidden":false},"key":"k","accessUrl":"https://send.example.org/#a/k"}' ;;
    "send create"|"send edit") cat >/dev/null; printf '%s\n' '{"id":"s-1","accessUrl":"https://send.example.org/#a/k"}' ;;
    "send remove-password") printf '%s\n' '{"id":"s-1","accessUrl":"https://send.example.org/#a/k"}' ;;
    "send receive") printf '%s\n' '{"type":0,"text":{"text":"r3ceived"}}' ;;
esac
exit 0
EOF
)"
standin bws "$(cat <<'EOF'
while [[ "${1:-}" == --color || "${1:-}" == --output ]]; do shift 2; done
case "${1:-} ${2:-}" in
    "project list") printf '%s\n' '[{"id":"p-1","name":"Production"}]' ;;
    "secret list") printf '%s\n' '[{"id":"s-1","projectId":"p-1","key":"K","value":"v4lue","note":"","revisionDate":"2026-01-01T00:00:00Z"}]' ;;
    "secret get"|"secret edit") printf '%s\n' '{"id":"s-1","projectId":"p-1","key":"K","value":"v4lue","note":""}' ;;
    "secret delete") printf '1 secret deleted successfully.\n' ;;
esac
exit 0
EOF
)"
standin secret-tool "$(cat <<'EOF'
case "${1:-}" in
    store) cat > "$TOUR_KEYRING" ;;
    lookup) [[ -f "$TOUR_KEYRING" ]] || exit 1; cat "$TOUR_KEYRING" ;;
    clear) [[ -f "$TOUR_KEYRING" ]] || exit 1; rm -f "$TOUR_KEYRING" ;;
esac
exit 0
EOF
)"
standin wl-copy 'cat > "$CLIP/text"; exit 0'
standin wl-paste 'cat "$CLIP/text" 2>/dev/null'
standin cliphist "$(cat <<'EOF'
case "${1:-}" in
    list) printf '1\ts3cret\n' ;;
    decode) read -r line; printf '%s' "${line#*$'\t'}" ;;
    delete) cat >/dev/null ;;
esac
exit 0
EOF
)"
standin ssh-add 'case "$*" in *-L*) printf "%s\n" "$TOUR_PUB" ;; *" -") cat >/dev/null ;; esac; exit 0'
standin systemctl '[[ "$*" == "--user show-environment" ]] && printf "SSH_AUTH_SOCK=%s\n" "$SOCK"; exit 0'
# curl, the probe of whether the server can be reached: never the machine's,
# which would reach the network, and a server that answers.
standin curl 'printf 200; exit 0'

# A shim for each command of every package depends and optdepends name, but
# the stand-ins: it writes down its name and runs the machine's program,
# looked for first in /usr/bin and /bin, where Arch's packages put them.
for p in $DEPENDS $OPTIONAL; do
    for c in ${PROVIDES[$p]:-}; do
        [[ " ${STANDINS[*]} " == *" $c "* ]] && continue
        real=$(PATH="/usr/bin:/bin:$MACHINE_PATH" command -v "$c" 2>/dev/null) || continue
        [[ "$real" == /* ]] || continue
        printf '#!/bin/sh\nprintf "%%s\\n" %s >> "$TRACE"\nexec %s "$@"\n' "$c" "$real" > "$TOUR/shims/$c"
        chmod +x "$TOUR/shims/$c"
    done
done
# Every stand-in, whether the recipe names its package or not: the command
# asks for bw, cliphist, ssh-add and systemctl before it runs them, so one
# whose package the recipe left out would otherwise go unasked, and the
# package unnoticed.
TOUR_PATH="$TOUR/standins:$TOUR/shims"

# A command that is not there is written down by bash's own handler for one,
# defined in the file BASH_ENV names, which a non-interactive bash -- the
# command's #! -- reads as it starts: "command not found" goes to the
# command's stderr, and the command sends most of its programs' stderr to
# /dev/null, so a missing program it runs that way would say nothing.
MISSING="$TOUR/missing"
: > "$MISSING"
printf 'command_not_found_handle() { printf "%%s\\n" "$1" >> %q; return 127; }\n' "$MISSING" > "$TOUR/bash-env"

# tour <stdin> <verb> [<arg>...]: the command, run by its own #! as a package
# runs it, with nothing but those on PATH; what it said kept for the end.
# The command as the package lays it out, with a helper that answers as
# sm/src/main.rs does: found beside the command, not on PATH, and so not a
# command a package has to provide.
TOUR_CLI="$TOUR/usr/bin/jayos-bitwarden"
install -Dm755 "$CLI" "$TOUR_CLI"
mkdir -p "$TOUR/usr/lib/jayos-bitwarden"
cat > "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-sm" <<'EOF'
#!/bin/bash
cat >/dev/null
case "${1:-}" in
    create) printf '{"id":"s-new"}\n' ;;
    edit) printf '{"id":"%s"}\n' "${2:-}" ;;
esac
EOF
chmod 755 "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-sm"
# And the unlock helper, as sm/unlock/src/main.rs answers, with bash's
# builtins alone, so that what it runs is never counted as the command's: a
# PIN set, a session sealed and opened, and no face's key held.
cat > "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-unlock" <<'EOF'
#!/bin/bash
case "${1:-}" in
    pin-set) IFS= read -r pin; printf 'pin\n' > "$2" ;;
    seal) IFS= read -r key || true; printf '%s' "$key" > "$3" ;;
    open) IFS= read -r pin; [[ -f "$3" ]] || exit 4; IFS= read -r key < "$3" || true; printf '%s' "$key" ;;
    face-has|face-get) exit 8 ;;
    face-drop) ;;
    *) exit 2 ;;
esac
EOF
chmod 755 "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-unlock"
# And suggest's, answering that nothing is known of the window.
printf '#!/bin/bash\nIFS= read -r -d "" ask || true\necho "{\\"for\\":\\"\\",\\"items\\":[]}"\n' > "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-suggest"
chmod 755 "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-suggest"
# And the one that fills, gone as soon as it was asked for.
printf '#!/bin/bash\necho "{\\"$1\\":true}"\n' > "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-fill"
chmod 755 "$TOUR/usr/lib/jayos-bitwarden/jayos-bitwarden-fill"
tour() {
    local input="$1"
    shift
    local -a envs=(HOME="$TOUR/home" PATH="${TOUR_RUN_PATH:-$TOUR_PATH}" XDG_RUNTIME_DIR="$TOUR/run"
                   QS_LOGIND_RUNTIME="$TOUR/no-logind" TRACE="$TRACE" CLIP="$TOUR/clip" TOUR_PUB="$TOUR_PUB"
                   SOCK="$SOCK" BW_CLIPBOARD_SECONDS=0 BASH_ENV="$TOUR/bash-env" TOUR_KEYRING="$TOUR/keyring")
    [[ -n "${TOUR_SOCK:-}" ]] && envs+=(SSH_AUTH_SOCK="$TOUR_SOCK")
    printf '%s' "$input" | env -i "${envs[@]}" "$TOUR_CLI" "$@" >> "$TOUR/out" 2>> "$TOUR/err"
    # A line apiece: totp prints its code with no newline of its own.
    printf '\n' >> "$TOUR/out"
}
# Every verb, and the paths through each that run something of their own.
every_verb() {
    tour "" version
    tour "" status
    tour "" server "https://vault.example.org"
    tour $'a@b.c\npw\n\n\n' login
    tour $'id\nsecret\npw\n' apikey
    tour $'pw\n' unlock
    printf '%s\n' "$TOUR_PUB" > "$TOUR/home/.ssh/authorized_keys"
    tour "" list
    tour '{"window":{"pid":1}}' suggest
    tour "" copy ssh-1 password
    tour "" copy ssh-1 publickey
    tour "" totp ssh-1
    # The master password asked for again, checked over a copy of this file.
    mkdir -p "$TOUR/home/.config/Bitwarden CLI"
    printf '{"user_u_token_accessToken":"t"}' > "$TOUR/home/.config/Bitwarden CLI/data.json"
    tour $'pw\n' copy ssh-1 totp --master
    tour "" fill-helper
    tour "" fill-greeting
    tour "" fill-login ssh-1
    tour "" sync
    tour "" archive ssh-1
    tour "" unarchive ssh-1
    tour "" ssh-add ssh-1
    tour "" ssh-remove ssh-1
    tour "" ssh-add ssh-1
    TOUR_SOCK="" tour "" agent
    tour "" item ssh-1
    tour "" reveal ssh-1 privatekey
    tour "" copy ssh-1 field:PIN
    tour "" totp-now ssh-1
    tour '{"name":"Renamed"}' edit ssh-1
    tour '{"type":"login","name":"New","login":{"password":"N3w"}}' create
    tour '{"name":"Made here"}' ssh-create
    tour "$TOUR_IMPORT" ssh-import
    tour "" generate --length 20
    tour "" generate --passphrase --copy
    tour "0.tour-token" sm-token
    tour "" sm-status
    tour "" sm-projects
    tour "" sm-list
    tour "" sm-copy s-1
    tour "" sm-reveal s-1
    tour '{"key":"K","value":"v","projectId":"p-1"}' sm-create
    tour '{"note":"moved"}' sm-edit s-1
    tour "" sm-delete s-1
    tour "" sm-forget
    tour "" extension-server
    tour "" extension-server ""
    tour $'2468\n' pin-set
    tour $'2468\n' fill-login ssh-1 --pin
    tour "" lock
    tour $'2468\n' unlock --pin
    tour "" unlock --face
    tour "" face-on
    tour "" face-off
    tour "" folders
    tour "" folder-create Work
    tour "" folder-rename fold-1 Work
    tour "" folder-delete fold-1
    tour "" move ssh-1 fold-1
    tour "" organizations
    tour "" collections org-1
    tour "" share ssh-1 org-1 col-1
    tour "" collections-set ssh-1 col-1
    tour "" trash
    tour "" restore ssh-1
    tour "" delete ssh-1 --permanent
    printf 'attached\n' > "$TOUR/home/attach.txt"
    tour "" attachment-add ssh-1 "$TOUR/home/attach.txt"
    rm -f "$TOUR/home/saved.txt"
    tour "" attachment-save ssh-1 att-1 "$TOUR/home/saved.txt"
    tour "" attachment-delete ssh-1 att-1
    tour "" sends
    tour '{"type":"text","name":"S","text":"t3xt","deletionDays":7}' send-create
    printf 'sent\n' > "$TOUR/home/send.txt"
    tour '{"type":"file","name":"F","file":"'"$TOUR/home/send.txt"'","deletionDays":1}' send-create
    tour '{"name":"S2"}' send-edit s-1
    tour "" send-text s-1
    tour "" send-remove-password s-1
    tour "" send-delete s-1
    tour "" send-receive "https://send.example.org/#a/k"
    tour "" pin-clear
    tour "" lock --master
    tour "" lock
    tour "" logout
    tour "" frobnicate
}
# A private key for ssh-import, made by the machine's ssh-keygen where there
# is one, or none, which ssh-import refuses having run nothing new.
TOUR_IMPORT='{"name":"Imported"}'
if command -v ssh-keygen >/dev/null 2>&1 && ssh-keygen -q -t ed25519 -N '' -C tour -f "$WORK/tour-key" </dev/null >/dev/null 2>&1; then
    TOUR_IMPORT=$(jq -nc --rawfile k "$WORK/tour-key" '{name: "Imported", privateKey: $k}')
fi
if [[ ! -S "$SOCK" ]]; then
    skip "depends against what the command runs not exercised: neither python3 nor ssh-agent could make a socket for the session's agent"
else
    TOUR_SOCK="$SOCK" every_verb
    # copy's scrub and timed clear run on after it has exited: their cliphist
    # and wl-paste are the command's too.
    for _ in $(seq 150); do
        grep -qx cliphist "$TRACE" && grep -qx wl-paste "$TRACE" && break
        sleep 0.1
    done
    RAN=$(sort -u "$TRACE")
    check "every verb ran, and found every command it runs among those depends and optdepends name" "|" \
        "$(sort -u "$MISSING" | paste -sd' ' -)|$(grep -E 'command not found|No such file' "$TOUR/err" | sort -u)"
    check "  having answered each verb, so the run reached each verb's commands" \
        "password copied|publickey copied|s3cret|synced|archived|unarchived|added|removed|{\"agent\":true}" \
        "$(grep -xE 'password copied|publickey copied|s3cret|synced|archived|unarchived|added|removed|\{"agent":true\}' \
            "$TOUR/out" | awk '!seen[$0]++' | paste -sd'|' -)"
    # tour_said <word> <file> <pattern>: the word where the file has a line
    # the pattern matches whole.
    tour_said() { grep -qxE -- "$3" "$TOUR/$2" && printf '%s' "$1"; }
    check "  and each of 1.3.0's verbs, the Secrets Manager's among them" \
        "item|totp|edit|create|generate|copied|token|projects|list|reveal|sm-create|sm-edit|deleted|forgotten" \
        "$(tour_said item out '\{"id":"ssh-1",.*"sshKey":.*')|$(tour_said totp err 'That item has no TOTP saved\.')|$(tour_said edit out '\{"id":"ssh-1"\}')|$(tour_said create out '\{"id":"new-1"\}')|$(tour_said generate out 'Gen3rated-Pa55word')|$(tour_said copied out '\{"copied":true\}')|$(tour_said token out '\{"installed":true,"token":true,"server":""\}')|$(tour_said projects out '\[\{"id":"p-1","name":"Production"\}\]')|$(tour_said list out '.*"projectName":"Production".*')|$(tour_said reveal out 'v4lue')|$(tour_said sm-create out '\{"id":"s-new"\}')|$(tour_said sm-edit out '\{"id":"s-1"\}')|$(tour_said deleted out '\{"deleted":true\}')|$(tour_said forgotten out '\{"installed":true,"token":false,"server":""\}')"
    check "  and each of 1.4.0's verbs: the PIN's, folders, organisations, the trash, attachments and Send" \
        "pin|folders|folder|collections|shared|restored|attached|saved|sends|send|text|received" \
        "$(tour_said pin out '\{"installed":true,"state":"unlocked","pinSet":true,"pin":true,.*')|$(tour_said folders out '\[\{"id":"fold-1","name":"Work"\}\]')|$(tour_said folder out '\{"id":"fold-2"\}')|$(tour_said collections out '\[\{"id":"col-1","name":"Ops","organizationId":"org-1"\}\]')|$(tour_said shared out 'shared')|$(tour_said restored out 'restored')|$(tour_said attached out '\{"id":"att-1"\}')|$(tour_said saved out 'saved')|$(tour_said sends out '\[\{"id":"s-1",.*"fileName":""\}\]')|$(tour_said send out '\{"id":"s-1","accessUrl":"https://send.example.org/#a/k"\}')|$(tour_said text out 't3xt')|$(tour_said received out '\{"type":"text","text":"r3ceived"\}')"
    check "  and 1.6.0's suggest" "suggest" "$(tour_said suggest out '\{"for":"","items":\[\]\}')"
    check "  and 1.7.0's --master, and what fills" "copied|helper|greeting|2" \
        "$(tour_said copied out 'totp copied')|$(tour_said helper out '\{"run":true\}')|$(tour_said greeting out '\{"greet":true\}')|$(grep -c '^{"uris":\[\],"username":""}$' "$TOUR/out")"
    if command -v ssh-keygen >/dev/null 2>&1; then
        check "  and ssh-create and ssh-import, through the machine's ssh-keygen" "2" \
            "$(grep -c '^{"id":"new-1","publicKey":"ssh-ed25519 ' "$TOUR/out")"
    else
        skip "ssh-create and ssh-import on the tour not exercised: no ssh-keygen (openssh)"
    fi
    check "every command it ran is one a package there provides" "" \
        "$(while IFS= read -r c; do
               [[ " $DEPENDS $OPTIONAL " == *" ${OWNER[$c]:-none} "* ]] || printf '%s ' "$c"
           done <<<"$RAN")"
    check "the packages depends names that the command does not run are the helpers' libraries, authorities and list alone" "$LINKED" \
        "$(for p in $DEPENDS; do [[ -n "${PROVIDES[$p]:-}" ]] || printf '%s\n' "$p"; done | paste -sd' ' -)"
    check "and every other package depends names gave it a command it ran" "" \
        "$(for p in $DEPENDS; do
               [[ " $LINKED " == *" $p "* ]] && continue
               hit=""
               for c in ${PROVIDES[$p]:-}; do grep -qxF -- "$c" <<<"$RAN" && { hit=1; break; }; done
               [[ -n "$hit" ]] || printf '%s ' "$p"
           done)"
    check "  as did every package optdepends names" "" \
        "$(for p in $OPTIONAL; do
               hit=""
               for c in ${PROVIDES[$p]:-}; do grep -qxF -- "$c" <<<"$RAN" && { hit=1; break; }; done
               [[ -n "$hit" ]] || printf '%s ' "$p"
           done)"
    check "  bash among them, by the command's own #!" "bash" "$(grep -xF bash <<<"$RAN")"

    # And optdepends' commands gone: the same verbs, nothing missing, since
    # the command asks for each before it runs it.
    mkdir -p "$TOUR/required"
    for c in "${STANDINS[@]}"; do
        [[ " $DEPENDS " == *" ${OWNER[$c]} "* ]] && ln -s "$TOUR/standins/$c" "$TOUR/required/$c"
    done
    : > "$TOUR/err"; : > "$TOUR/out"; : > "$MISSING"
    TOUR_RUN_PATH="$TOUR/required:$TOUR/shims-required"
    mkdir -p "$TOUR/shims-required"
    for f in "$TOUR/shims"/*; do
        [[ " $DEPENDS " == *" ${OWNER[${f##*/}]} "* ]] && ln -s "$f" "$TOUR/shims-required/${f##*/}"
    done
    TOUR_SOCK="$SOCK" every_verb
    check "with what optdepends names not installed, every verb still finds every command it runs" "|" \
        "$(sort -u "$MISSING" | paste -sd' ' -)|$(grep -E 'command not found|No such file' "$TOUR/err" | sort -u)"
    check "  and answers: copying, and saying there is no ssh-add to load a key with" "password copied|yes" \
        "$(grep -m1 '^password copied$' "$TOUR/out")|$(grep -q 'ssh-add is not installed' "$TOUR/err" && echo yes || echo no)"
    unset TOUR_RUN_PATH
fi

echo
SKIPPED=""
(( SKIP > 0 )) && SKIPPED=", $SKIP not exercised"
if (( FAIL )); then
    printf '  \033[31m%d passed, %d failed%s\033[0m\n' "$PASS" "$FAIL" "$SKIPPED"
    exit 1
fi
printf '  \033[32m%d passed%s\033[0m\n' "$PASS" "$SKIPPED"
exit 0
