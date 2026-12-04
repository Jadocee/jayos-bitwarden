#!/usr/bin/env bash
#
# The build, check and install steps of the jayos-bitwarden package.
#
#   steps.sh fetch               nothing to fetch: the package is one bash script
#   steps.sh build               the command, read through bash -n
#   steps.sh check               tests/shell's suite of the command, over the tree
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
# FOUR VERBS FOR A PACKAGE WITH NOTHING TO COMPILE. The verbs and their
# arguments are the interface JayOS's recipe calls, the same four every
# jayos-* package's steps.sh answers, so that JayOS's recipe for this package
# has the shape of its others: prepare() fetches, build() builds, check()
# checks and package() packages. fetch has nothing to do, since a bash script
# needs nothing downloaded to be built, and build has nothing to compile, so it
# asks bash whether the command parses: a release that does not is refused
# before it is packaged rather than found by the shell's first call.
# contract/steps.txt lists the verbs; renaming one breaks JayOS's build. What
# `package` installs is contract/files.txt, which JayOS reads to know where
# the command is, and tests/shell/test-packaging.sh holds this verb to that
# list exactly, both ways.

set -uo pipefail

ROOT="$(cd "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/.." && pwd)"
CLI="$ROOT/src/jayos-bitwarden"
PKG=jayos-bitwarden
# The suites check runs over the command, under tests/shell (step_check says
# why these and not the others).
CHECK_SUITES=(test-cli.sh)

die() { echo "steps.sh: $*" >&2; exit 1; }

usage() {
    echo "usage: steps.sh fetch | build | check | package <pkgdir>" >&2
    exit 1
}

step_fetch() {
    :
}

step_build() {
    [[ -f "$CLI" ]] || die "no src/jayos-bitwarden in $ROOT, so nothing can be built"
    bash -n "$CLI" || die "src/jayos-bitwarden does not parse"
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
}

step_package() {
    local pkgdir share
    [[ -n "${1:-}" ]] || usage
    pkgdir=$1
    share="$pkgdir/usr/share"

    # /usr/bin itself: JayOS's bitwarden.sh hands its verbs to
    # /usr/bin/jayos-bitwarden by that path, as its shell runs its other
    # packages' commands (its paths.sh's QS_PKG_BIN, and Paths.qml's pkgBin).
    install -Dm755 "$CLI" "$pkgdir/usr/bin/jayos-bitwarden" \
        || die "could not install src/jayos-bitwarden"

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
