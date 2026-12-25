#!/usr/bin/env bash
#
# The build, check and install steps of the jayos-bitwarden package.
#
#   steps.sh fetch               the helpers' crates, as their Cargo.lock
#                                pins them
#   steps.sh build               the command, read through bash -n, and the
#                                four helpers, built from those crates alone
#   steps.sh check               tests/shell's suite of the command, and the
#                                helpers' own tests, over the tree
#   steps.sh package <pkgdir>    install everything under <pkgdir>
#
# Every step works on the tree this script sits in. Exit 0 when the step did
# what it says, 1 when it did not, with a line on stderr saying why.
#
# WHY A SCRIPT, AND NOT THE STEPS WRITTEN INTO A RECIPE
#
# Two recipes build this package. packaging/arch/PKGBUILD builds the checkout
# it sits in; JayOS's pkgbuilds/jayos-bitwarden/PKGBUILD clones the release it
# pins -- a signed tag, and the commit that tag named when it was pinned
# (docs/RELEASES.md) -- and builds that. Two recipes that each spelled out the
# file list would drift, and the drift that matters is silent: a contract
# installed by one recipe and not the other is a machine that cannot say which
# release it runs, with nothing failing. So both call this, and the only thing
# either recipe owns is where its sources come from. jayos-todoist's
# packaging/steps.sh is the model, for the same reason.
#
# FOUR VERBS, THE SAME FOUR EVERY jayos-* PACKAGE'S steps.sh ANSWERS. The
# verbs and their arguments are the interface JayOS's recipe calls, so that
# JayOS's recipe for this package has the shape of its others: prepare()
# fetches, build() builds, check() checks and package() packages. The command
# is a bash script, which build asks bash to parse, so that a release that
# does not is refused before it is packaged rather than found by the shell's
# first call. The four helpers, sm/'s workspace -- the Secrets Manager's,
# jayos-bitwarden-sm; the PIN's and the face's, jayos-bitwarden-unlock, in
# sm/unlock/; suggest's, jayos-bitwarden-suggest, in sm/suggest/; and the one
# that fills, jayos-bitwarden-fill, in sm/fill/ -- are Rust, built as Arch
# builds a Rust package: every crate fetched in prepare() against Cargo.lock,
# and built, tested and packaged from what was fetched alone (--frozen), so
# that the build reads no network and no crate the lockfile does not pin.
# contract/steps.txt lists the verbs; renaming one breaks JayOS's build. What
# `package` installs is contract/files.txt, which JayOS reads to know where
# the command is, and tests/shell/test-packaging.sh holds this verb to that
# list exactly, both ways.

set -uo pipefail

ROOT="$(cd "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/.." && pwd)"
CLI="$ROOT/src/jayos-bitwarden"
# The two files bw's node loads: the one in every bw, and the one in the bw
# that checks a master password.
PRELOADS=("$ROOT/src/bw-ends.cjs" "$ROOT/src/bw-alone.cjs")
PKG=jayos-bitwarden
# The Secrets Manager helper: its manifest, where cargo builds it, and the
# program built. The target directory is set for every cargo run here, so a
# CARGO_TARGET_DIR of the caller's cannot put the program where package does
# not look.
SM_MANIFEST="$ROOT/sm/Cargo.toml"
SM_TARGET="$ROOT/sm/target"
SM_BIN="$SM_TARGET/release/jayos-bitwarden-sm"
# The PIN's and the face's helper, suggest's and the one that fills, members
# of the same workspace, which every cargo command over SM_MANIFEST builds and
# tests with the first.
UNLOCK_BIN="$SM_TARGET/release/jayos-bitwarden-unlock"
SUGGEST_BIN="$SM_TARGET/release/jayos-bitwarden-suggest"
FILL_BIN="$SM_TARGET/release/jayos-bitwarden-fill"
# The suites check runs over the command, under tests/shell (step_check says
# why these and not the others).
CHECK_SUITES=(test-cli.sh)

die() { echo "steps.sh: $*" >&2; exit 1; }

# sm_cargo <arg>...: cargo over the helper's manifest and target directory,
# on the stable toolchain where rustup chooses one, as Arch's Rust package
# guidelines set it; Arch's own rust package ignores the name.
sm_cargo() {
    [[ -f "$SM_MANIFEST" ]] || die "no sm/Cargo.toml in $ROOT, so the Secrets Manager helper cannot be built"
    command -v cargo >/dev/null 2>&1 || die "cargo is not installed, and the Secrets Manager helper is Rust (pacman -S rust)"
    RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}" CARGO_TARGET_DIR="$SM_TARGET" \
        cargo "$@" --manifest-path "$SM_MANIFEST"
}

usage() {
    echo "usage: steps.sh fetch | build | check | package <pkgdir>" >&2
    exit 1
}

# The crates for the host alone, as Arch's guidelines fetch them, so that a
# crate for another platform is not downloaded.
step_fetch() {
    local host=""
    command -v rustc >/dev/null 2>&1 && host=$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')
    if [[ -n "$host" ]]; then
        sm_cargo fetch --locked --target "$host" || die "cargo could not fetch the Secrets Manager helper's crates"
    else
        sm_cargo fetch --locked || die "cargo could not fetch the Secrets Manager helper's crates"
    fi
}

step_build() {
    [[ -f "$CLI" ]] || die "no src/jayos-bitwarden in $ROOT, so nothing can be built"
    bash -n "$CLI" || die "src/jayos-bitwarden does not parse"
    # Parsed by the node that would load them, where there is one: node ends
    # at once over a file it cannot load, and with it the bw it was loading.
    local file
    for file in "${PRELOADS[@]}"; do
        [[ -f "$file" ]] || die "no src/${file##*/} in $ROOT, which the command loads into bw"
        ! command -v node >/dev/null 2>&1 || node --check "$file" || die "src/${file##*/} does not parse"
    done
    sm_cargo build --frozen --release || die "the Secrets Manager helper did not build"
    [[ -f "$SM_BIN" && -x "$SM_BIN" ]] || die "cargo built no sm/target/release/jayos-bitwarden-sm"
    [[ -f "$UNLOCK_BIN" && -x "$UNLOCK_BIN" ]] || die "cargo built no sm/target/release/jayos-bitwarden-unlock"
    [[ -f "$SUGGEST_BIN" && -x "$SUGGEST_BIN" ]] || die "cargo built no sm/target/release/jayos-bitwarden-suggest"
    [[ -f "$FILL_BIN" && -x "$FILL_BIN" ]] || die "cargo built no sm/target/release/jayos-bitwarden-fill"
}

step_check() {
    local suite status
    [[ -f "$CLI" ]] || die "no src/jayos-bitwarden in $ROOT to check"
    # The command, run the way JayOS runs it, over stand-ins for bw and the
    # clipboard and a runtime directory of the suite's own: never the
    # machine's vault, clipboard or agent. A 2 is a failure here -- a suite
    # saying it examined nothing, over the command about to be packaged --
    # since jq, which the suite reads the command's JSON with, is in this
    # recipe's depends, and openssh, whose agent the SSH cases start, in its
    # checkdepends. test-packaging.sh and test-release.sh hold the recipe and
    # the release scripts rather than the command a package carries, so they
    # are tools/check.sh's alone.
    for suite in "${CHECK_SUITES[@]}"; do
        [[ -f "$ROOT/tests/shell/$suite" ]] || die "no tests/shell/$suite to run the command against"
        JAYOS_BITWARDEN_CLI="$CLI" bash "$ROOT/tests/shell/$suite"
        status=$?
        (( status == 0 )) || die "tests/shell/$suite exited $status against the command about to be packaged"
    done
    # The helper's own, in the release profile build built, so the crates
    # are not built again: its checks of a request, and the program as
    # packaged refusing a server that is not https (sm/tests/release.rs). The
    # whole program run against a server of the tests' own needs http, which
    # only a debug build speaks, and is tools/check.sh's.
    sm_cargo test --frozen --release || die "the Secrets Manager helper's tests failed"
}

step_package() {
    local pkgdir share file
    [[ -n "${1:-}" ]] || usage
    pkgdir=$1
    share="$pkgdir/usr/share"

    # /usr/bin itself: JayOS's bitwarden.sh hands its verbs to
    # /usr/bin/jayos-bitwarden by that path, as its shell runs its other
    # packages' commands (its paths.sh's QS_PKG_BIN, and Paths.qml's pkgBin).
    install -Dm755 "$CLI" "$pkgdir/usr/bin/jayos-bitwarden" \
        || die "could not install src/jayos-bitwarden"

    # /usr/lib/jayos-bitwarden: what the command finds at
    # ../lib/jayos-bitwarden/ from wherever it really is, and never on PATH,
    # where none of it is a command a person runs. bw-ends.cjs, which node
    # loads into each bw the command runs, so that bw ends once it has
    # answered, and bw-alone.cjs, which it loads into the one that checks a
    # master password, so that it reaches no server; no programs, so 644.
    for file in "${PRELOADS[@]}"; do
        install -Dm644 "$file" "$pkgdir/usr/lib/$PKG/${file##*/}" \
            || die "could not install src/${file##*/}"
    done
    # The Secrets Manager's helper.
    [[ -f "$SM_BIN" ]] || die "no sm/target/release/jayos-bitwarden-sm to install; run steps.sh build first"
    install -Dm755 "$SM_BIN" "$pkgdir/usr/lib/$PKG/jayos-bitwarden-sm" \
        || die "could not install the Secrets Manager helper"
    # And the PIN's and the face's, found the same way, and handed the PIN
    # and the session key on its stdin.
    [[ -f "$UNLOCK_BIN" ]] || die "no sm/target/release/jayos-bitwarden-unlock to install; run steps.sh build first"
    install -Dm755 "$UNLOCK_BIN" "$pkgdir/usr/lib/$PKG/jayos-bitwarden-unlock" \
        || die "could not install the unlock helper"
    # And suggest's, which is told no secret.
    [[ -f "$SUGGEST_BIN" ]] || die "no sm/target/release/jayos-bitwarden-suggest to install; run steps.sh build first"
    install -Dm755 "$SUGGEST_BIN" "$pkgdir/usr/lib/$PKG/jayos-bitwarden-suggest" \
        || die "could not install the suggestion helper"
    # And the one that fills, which a login goes through, so root's and
    # nobody else's to write, as the browsers it lets in have to be.
    [[ -f "$FILL_BIN" ]] || die "no sm/target/release/jayos-bitwarden-fill to install; run steps.sh build first"
    install -Dm755 "$FILL_BIN" "$pkgdir/usr/lib/$PKG/jayos-bitwarden-fill" \
        || die "could not install the helper that fills"

    # The contract, for a machine that wants to compare what it runs against
    # what a desktop built on this vendored.
    install -d "$share/$PKG/contract" || die "could not make the contract directory"
    install -m644 "$ROOT"/contract/* "$share/$PKG/contract/" || die "could not install the contract"

    install -Dm644 "$ROOT/LICENSE" -t "$share/licenses/$PKG/" || die "could not install the licence"
}

case "${1:-}" in
    fetch)   step_fetch ;;
    build)   step_build ;;
    check)   step_check ;;
    package) step_package "${2:-}" ;;
    *)       usage ;;
esac
