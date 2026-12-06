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
# check against suites that only answer. The recipe's functions run with a
# steps.sh that writes down what it was asked.
#
# DEPENDS, RUN. Where a compiled package proves what it links with readelf,
# this one proves what it runs: every verb is run with nothing on PATH but the
# commands of the packages the recipe's depends and optdepends name, each
# through a shim that writes down its name, so that a command no package
# there provides is "command not found", and a package there that the command
# never runs is named. bw, wl-copy, wl-paste, cliphist, ssh-add and systemctl
# are stand-ins, under their packages' names, so no case reaches a real vault,
# clipboard or agent; the rest are the machine's own, from /usr/bin where Arch
# puts them. Then the same verbs again with optdepends' commands gone, which
# the command must run only where they are installed.
#
# Exit 0 when every case passes, 1 when any fails, 2 when it could not run.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
STEPS="$ROOT/packaging/steps.sh"
RECIPE="$ROOT/packaging/arch/PKGBUILD"
FILES="$ROOT/contract/files.txt"
CLI="$ROOT/src/jayos-bitwarden"
for f in "$STEPS" "$RECIPE" "$FILES" "$CLI" "$ROOT/VERSION" "$ROOT/LICENSE" "$ROOT/contract/steps.txt"; do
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
cp -p "$CLI" "$TREE/src/"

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
check "the command is 755, everything else 644" "755|" \
    "$(stat -c %a "$PKG"/usr/bin/* | paste -sd' ' -)|$(cd "$PKG" && find . -type f ! -path './usr/bin/*' ! -perm 644 | paste -sd' ' -)"
check "the command installed is the tree's, byte for byte" "same" \
    "$(cmp -s "$CLI" "$PKG/usr/bin/jayos-bitwarden" && echo same || echo changed)"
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
OUT=$(bash "$TREE/packaging/steps.sh" fetch 2>&1); ST=$?
check "fetch: nothing to fetch, so exit 0, nothing said and nothing changed" "0||same" \
    "$ST|$OUT|$([[ "$(cd "$TREE" && find . -printf '%p %s %T@\n' | sort)" == "$BEFORE" ]] && echo same || echo changed)"
OUT=$(bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "build: the command parses, so exit 0" "0|" "$ST|$OUT"
printf '\ncase x in\n' >> "$TREE/src/jayos-bitwarden"
OUT=$(bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "a command that does not parse: refused" 1 "$ST"
says "saying so" "src/jayos-bitwarden does not parse" "$OUT"
cp -p "$CLI" "$TREE/src/jayos-bitwarden"
mv "$TREE/src/jayos-bitwarden" "$WORK/cli.away"
OUT=$(bash "$TREE/packaging/steps.sh" build 2>&1); ST=$?
check "and no command at all: refused" "1|1" "$ST|$(grep -c 'no src/jayos-bitwarden' <<< "$OUT")"
mv "$WORK/cli.away" "$TREE/src/jayos-bitwarden"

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
OUT=$(bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "every suite passing: exit 0" 0 "$ST"
check "and every suite check runs was handed the tree's command" \
    "$(for s in $SUITES; do printf '%s %s|' "$s" "$TREE/src/jayos-bitwarden"; done | sed 's/|$//')" \
    "$(paste -sd'|' "$WORK/suite.cli")"
check "which is test-cli.sh, the suite of the command" "test-cli.sh" "$(tr ' ' '\n' <<<"$SUITES" | grep -xF test-cli.sh)"
echo 1 > "$WORK/suite.status"
OUT=$(bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "a suite failing: refused" 1 "$ST"
echo 2 > "$WORK/suite.status"
OUT=$(bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
check "and its 2 is a failure too, over the command about to be packaged" 1 "$ST"
says "saying the suite's status" "tests/shell/test-cli.sh exited 2" "$OUT"
rm -f "$WORK/suite.status"
mv "$TREE/tests/shell/test-cli.sh" "$WORK/suite.away"
OUT=$(bash "$TREE/packaging/steps.sh" check 2>&1); ST=$?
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
check "arch: any, for a bash script" "any" "$(recipe_array arch | paste -sd' ' -)"
check "makedepends: git, for JayOS's recipe's source line" "git" "$(recipe_array makedepends | paste -sd' ' -)"
check "checkdepends: openssh, whose agent the check's SSH cases start" "openssh" \
    "$(recipe_array checkdepends | paste -sd' ' -)"
check "options: !debug, since nothing is compiled" "!debug" "$(recipe_array options | paste -sd' ' -)"
check "licence: MIT" "MIT" "$(recipe_array license | paste -sd' ' -)"
check "and no install file: nothing runs when it lands" "" "$(sed -n 's/^install=//p' "$RECIPE")"
check "every optdepends entry says what it is for" "" \
    "$(recipe_array optdepends | grep -vE '^[a-z0-9-]+: [^ ]' || true)"

# ── depends, against the commands the command runs ───────────────────────────
echo
echo "depends and optdepends, against what the command runs"
# Each a list of words, so that " $DEPENDS " can be asked for " <package> ".
DEPENDS=$(recipe_array depends | paste -sd' ' -)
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
)
declare -A OWNER=()
for p in "${!PROVIDES[@]}"; do
    for c in ${PROVIDES[$p]}; do OWNER[$c]=$p; done
done
STANDINS=(bw wl-copy wl-paste cliphist ssh-add systemctl)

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
    '{id: "ssh-1", type: 5, name: "Tour", sshKey: {privateKey: "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n", publicKey: $pub, keyFingerprint: "SHA256:tour"}}')
standin bw "$(cat <<EOF
case "\$1 \${2:-}" in
    "status "*) printf '%s' '{"status":"locked","userEmail":"a@b.c","serverUrl":"https://vault.example.org"}' ;;
    "login --apikey") : ;;
    "login "*|"unlock "*) printf KEY ;;
    "get item") printf '%s' $(printf '%q' "$TOUR_ITEM") ;;
    "get password"|"get totp") printf s3cret ;;
    "list items") printf '%s' $(printf '%q' "[$TOUR_ITEM]") ;;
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
tour() {
    local input="$1"
    shift
    local -a envs=(HOME="$TOUR/home" PATH="${TOUR_RUN_PATH:-$TOUR_PATH}" XDG_RUNTIME_DIR="$TOUR/run"
                   QS_LOGIND_RUNTIME="$TOUR/no-logind" TRACE="$TRACE" CLIP="$TOUR/clip" TOUR_PUB="$TOUR_PUB"
                   SOCK="$SOCK" BW_CLIPBOARD_SECONDS=0 BASH_ENV="$TOUR/bash-env")
    [[ -n "${TOUR_SOCK:-}" ]] && envs+=(SSH_AUTH_SOCK="$TOUR_SOCK")
    printf '%s' "$input" | env -i "${envs[@]}" "$CLI" "$@" >> "$TOUR/out" 2>> "$TOUR/err"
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
    tour "" copy ssh-1 password
    tour "" copy ssh-1 publickey
    tour "" totp ssh-1
    tour "" sync
    tour "" archive ssh-1
    tour "" unarchive ssh-1
    tour "" ssh-add ssh-1
    tour "" ssh-remove ssh-1
    tour "" ssh-add ssh-1
    TOUR_SOCK="" tour "" agent
    tour "" extension-server
    tour "" extension-server ""
    tour "" lock
    tour "" logout
    tour "" frobnicate
}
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
    check "every command it ran is one a package there provides" "" \
        "$(while IFS= read -r c; do
               [[ " $DEPENDS $OPTIONAL " == *" ${OWNER[$c]:-none} "* ]] || printf '%s ' "$c"
           done <<<"$RAN")"
    check "and every package depends names gave it a command it ran" "" \
        "$(for p in $DEPENDS; do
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
