#!/usr/bin/env bash
#
# jayos-bitwarden, the command: every verb run against stand-ins for bw, the
# clipboard and its history, in a home and a runtime directory of the suite's
# own, and the SSH verbs against a real ssh-agent the suite starts.
#
#   tests/shell/test-cli.sh
#
# Exit 0 when every case passed, 1 when one failed, 2 when nothing could be
# examined (no jq, or no command). Counted skips print
# `  skip <what> not exercised: <why>`, as JayOS's suites do.
#
# WHY THIS EXISTS. These verbs were JayOS's bitwarden.sh, and what the shell
# sees of them is stdout, stderr and the exit status of a command it runs with
# no terminal: the popup decides "password copied" from the status alone, and
# reads every other answer with JSON.parse. Each case here runs the command
# and reads those. The cases came from JayOS's tools/test-bitwarden.sh, with
# the popup under Qt, the browser's own passwords and the cases that read
# JayOS's own files left there, and from its tools/test-runtime-dir.sh, the
# vault's key going to the session's tmpfs or nowhere; the settings, the
# runtime directory's three steps, the answers with no bw and the contract
# held as run are this package's own. copy_secret and scrub_cliphist are also
# run as functions lifted out of the command by name, as JayOS's suite ran
# them, since a function run in this shell can be waited for where the
# background work of a command that has exited cannot.
#
# NO CASE REACHES A REAL VAULT, CLIPBOARD OR AGENT. The command runs under a
# PATH made of the machine's own, directory by directory in PATH's order, with
# bw, wl-copy, wl-paste, cliphist, ssh-add, ssh-agent and systemctl left out,
# and the stand-ins in a directory of the suite's own ahead of it. systemctl
# is left out with the rest because the command asks systemd's user manager
# for SSH_AUTH_SOCK, which on a desktop names the person's own agent. Every run
# names a runtime directory, and a logind directory, of the suite's own, so
# that no case reaches /run/user/$EUID either. The one real program the SSH
# cases run is an ssh-agent started here on a socket in this suite's
# directory, through a stand-in ssh-add that writes down its argv and runs the
# real one.
#
# JAYOS_BITWARDEN_CLI names the command to run, src/jayos-bitwarden unless set:
# packaging/steps.sh's check names the one it is about to package.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CLI="${JAYOS_BITWARDEN_CLI:-$ROOT/src/jayos-bitwarden}"
CONTRACT="$ROOT/contract"

[[ -r "$CLI" ]] || { echo "  test-cli not exercised: cannot read $CLI" >&2; exit 2; }
for f in verbs.txt status-keys.txt item-keys.txt agent-keys.txt; do
    [[ -r "$CONTRACT/$f" ]] || { echo "  test-cli not exercised: cannot read contract/$f" >&2; exit 2; }
done
if ! command -v jq >/dev/null 2>&1; then
    # Every case reads the command's JSON, or the stand-ins', through jq, and
    # the command itself reads bw's through it: with none, nothing can run.
    echo "  test-cli not exercised: jq is not installed" >&2
    exit 2
fi

# The machine's own, found before anything here changes PATH: the SSH cases
# run the real agent, and a stand-in ssh-add hands each call to the real one.
REAL_SSH_ADD=$(command -v ssh-add 2>/dev/null || true)
REAL_SSH_AGENT=$(command -v ssh-agent 2>/dev/null || true)
REAL_SSH_KEYGEN=$(command -v ssh-keygen 2>/dev/null || true)

# What this shell inherited of the variables the command and the stand-ins
# read is not the cases': a desktop's SSH_AUTH_SOCK names the person's agent.
KNOBS=(BW_STATUS BW_ERR BW_KEY BW_RC BW_ITEM BW_NOTES BW_VALUE BW_LIST BW_LIST_FILE BW_ARCHIVED
       BW_ARCHIVED_REFUSED BW_LOCK_SEES WL_SENSITIVE_SUPPORTED SYSTEMD_SOCK SSH_AUTH_SOCK
       BW_IDLE_LOCK BW_CLIPBOARD_SECONDS BW_LOCK_ON BW_MANAGED_STORAGE SSHD_AUTHORIZED_KEYS QS_RUNTIME
       XDG_STATE_HOME BW_LIST_MEET)
unset "${KNOBS[@]}" SSH_AGENT_PID

WORK="$(mktemp -d "${TMPDIR:-/tmp}/jayos-bitwarden-cli.XXXXXX")" || exit 2
AGENT_PID=""
cleanup() {
    # copy_secret, run as a function here, backgrounds its timed clear and its
    # scrub each time it is called. Left behind, they outlive this suite.
    local jobs_left
    jobs_left=$(jobs -p 2>/dev/null)
    # shellcheck disable=SC2086
    [[ -n "$jobs_left" ]] && kill $jobs_left 2>/dev/null
    [[ -n "$AGENT_PID" ]] && kill "$AGENT_PID" 2>/dev/null
    rm -rf "${WORK:?}"
    return 0
}
trap cleanup EXIT

PASS=0
FAIL=0
SKIP=0
pass() { printf '  \033[32mok\033[0m   %s\n' "$1"; PASS=$((PASS + 1)); }
bad()  { printf '  \033[31mfail\033[0m %s\n' "$1"; FAIL=$((FAIL + 1)); }
# Cases that could not RUN here, counted rather than passed. Uncoloured, with
# the two-space gutter, because tools/check.sh and JayOS's installer grep for
# that.
skip() { printf '  skip %s\n' "$1"; SKIP=$((SKIP + 1)); }
check() { # check <description> <expected> <actual>
    if [[ "$2" == "$3" ]]; then pass "$1"; else
        bad "$1"
        printf '         expected: %s\n' "$2"
        printf '         actual:   %s\n' "$3"
    fi
}
step() { printf '\n%s\n' "$1"; }

# ── the PATH every case runs under ───────────────────────────────────────────
#
# machine_path <dir> <name>...: the machine's PATH as directories of links
# under <dir>, one for each of its directories in its order, every program but
# the names given; prints the new PATH. Directory by directory rather than one
# flat directory, so that a program that looks for the next of its name on
# PATH -- a wrapper in front of rm, say -- still finds it.
machine_path() {
    local into="$1" d f real n=0 out=""
    shift
    local -A leave=() seen=()
    local -a dirs=() found=()
    for f in "$@"; do leave[$f]=1; done
    IFS=: read -ra dirs <<<"$PATH"
    for d in "${dirs[@]}"; do
        [[ "$d" == /* && -d "$d" ]] || continue
        real=$(cd "$d" 2>/dev/null && pwd -P) || continue
        [[ -z "${seen[$real]:-}" ]] || continue
        seen[$real]=1
        n=$((n + 1))
        mkdir -p "$into/$n"
        found=()
        for f in "$d"/*; do
            [[ -x "$f" && ! -d "$f" && -z "${leave[${f##*/}]:-}" ]] && found+=("$f")
        done
        (( ${#found[@]} )) && ln -s -t "$into/$n" -- "${found[@]}" 2>/dev/null
        out="${out:+$out:}$into/$n"
    done
    printf '%s' "$out"
}

LEFT_OUT=(bw wl-copy wl-paste cliphist ssh-add ssh-agent systemctl)
SYS=$(machine_path "$WORK/sys" "${LEFT_OUT[@]}")
SYS_NOJQ=$(machine_path "$WORK/sys-nojq" "${LEFT_OUT[@]}" jq)

# ── the stand-ins ────────────────────────────────────────────────────────────
FAKE="$WORK/fake"
mkdir -p "$FAKE"
export BW_LOG="$WORK/bw.log" ARGV_LOG="$WORK/argv.log" SSHADD_LOG="$WORK/ssh-add.log" SLEEP_LOG="$WORK/sleep.log"
export CLIP="$WORK/clip" HIST="$WORK/hist"
: > "$ARGV_LOG"

# bw: writes down its argv, and whether its environment held BW_NOINTERACTION,
# the master password, the API key and a session, then answers what the case
# says, as bw answers under BW_NOINTERACTION (login.command.ts and
# unlock.command.ts in bitwarden/clients, read).
cat > "$FAKE/bw" <<'STUB'
#!/usr/bin/env bash
{ printf 'argv:'; printf ' %s' "$@"; printf '\n'
  printf 'env: nointeraction=%s master=%s id=%s secret=%s\n' \
      "${BW_NOINTERACTION:-}" "${BW_MASTER:-}" "${BW_CLIENTID:-}" "${BW_CLIENTSECRET:-}"
  printf 'session: %s\n' "${BW_SESSION:-}"; } >> "$BW_LOG"
printf 'bw %s\n' "$*" >> "$ARGV_LOG"
case "$1 ${2:-}" in
    "status "*)       printf '%s' "${BW_STATUS:-}"; exit 0 ;;
    "login --apikey") [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2; exit "${BW_RC:-0}" ;;
    "login "*|"unlock "*)
                      [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2
                      printf '%s' "${BW_KEY:-}"; exit "${BW_RC:-0}" ;;
    "lock "*)         if [[ -n "${BW_LOCK_SEES:-}" ]]; then
                          if [[ -e "$BW_LOCK_SEES" ]]; then echo "lock saw: the session"; else echo "lock saw: no session"; fi >> "$BW_LOG"
                      fi
                      exit 0 ;;
    "logout "*)       exit 0 ;;
    "sync "*)         [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2; exit "${BW_RC:-0}" ;;
    "config server")  [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR"; exit 1; }
                      printf 'Saved setting `config`.\n'; exit 0 ;;
    "get item")       printf '%s' "${BW_ITEM:-}"; exit 0 ;;
    "get notes")      printf '%s' "${BW_NOTES:-}"; exit 0 ;;
    "get password"|"get username"|"get totp")
                      [[ -n "${BW_VALUE:-}" ]] || { echo "Not found." >&2; exit 1; }
                      printf '%s' "$BW_VALUE"; exit 0 ;;
    "list items")     # Each list waits, where a case asks, for the other to
                      # have started, and says whether it did: two asked one
                      # after the other never meet.
                      if [[ -n "${BW_LIST_MEET:-}" ]]; then
                          mine=active other=archived
                          [[ "${3:-}" == --archived ]] && mine=archived other=active
                          : > "$BW_LIST_MEET.$mine"
                          for _ in $(seq 50); do [[ -e "$BW_LIST_MEET.$other" ]] && break; sleep 0.1; done
                          if [[ -e "$BW_LIST_MEET.$other" ]]; then echo "$mine met"; else echo "$mine alone"; fi >> "$BW_LIST_MEET.log"
                      fi
                      if [[ "${3:-}" == --archived ]]; then
                          [[ -n "${BW_ARCHIVED_REFUSED:-}" ]] && { echo "error: unknown option '--archived'" >&2; exit 1; }
                          printf '%s' "${BW_ARCHIVED:-[]}"; exit 0
                      fi
                      # A list too long for one variable comes in a file.
                      [[ -n "${BW_LIST_FILE:-}" ]] && { cat "$BW_LIST_FILE"; exit 0; }
                      printf '%s' "${BW_LIST:-[]}"; exit 0 ;;
    "archive item"|"restore item"|"delete item")
                      [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2; exit "${BW_RC:-0}" ;;
esac
exit 1
STUB

# A clipboard made of files. CLIP holds what the selection offers, one file
# per MIME type, so a wl-copy that REPLACES the offer is distinguishable from
# one that adds to it -- which was the whole bug. wl-copy clears the directory
# first, exactly as the real one cancels the previous data source.
cat > "$FAKE/wl-copy" <<'STUB'
#!/usr/bin/env bash
printf 'wl-copy %s\n' "$*" >> "$ARGV_LOG"
TYPE=text/plain
SENSITIVE=0
CLEAR=0
while (( $# )); do
    case "$1" in
        --type|-t) TYPE="$2"; shift 2 ;;
        --clear|-c) CLEAR=1; shift ;;
        --sensitive)
            # Older wl-clipboard rejects the flag, which is why the caller
            # needs a fallback. Which behaviour this fake has is a fixture.
            [[ "${WL_SENSITIVE_SUPPORTED:-1}" == "1" ]] || {
                echo "wl-copy: unrecognized option '--sensitive'" >&2; exit 1; }
            SENSITIVE=1; shift ;;
        *) shift ;;
    esac
done
rm -rf "$CLIP"; mkdir -p "$CLIP"
(( CLEAR )) && exit 0
cat > "$CLIP/${TYPE//\//__}"
(( SENSITIVE )) && : > "$CLIP/.sensitive"
exit 0
STUB

cat > "$FAKE/wl-paste" <<'STUB'
#!/usr/bin/env bash
printf 'wl-paste %s\n' "$*" >> "$ARGV_LOG"
TYPE=text/plain
while (( $# )); do
    case "$1" in
        --type|-t) TYPE="$2"; shift 2 ;;
        *) shift ;;
    esac
done
F="$CLIP/${TYPE//\//__}"
# No text/plain on offer means a paste gets nothing, which is what a
# type-only wl-copy leaves behind.
[[ -f "$F" ]] || exit 1
cat "$F"
STUB

# cliphist, as a file of tab-separated id<TAB>content lines, newest first.
#
# `list` execs cat rather than running it, so the process writing the list IS
# the one holding stdout. The real cliphist is a Go binary and Go leaves
# SIGPIPE on stdout at its default action, so a reader that stops after one
# line kills it and it exits 141. Run as `cat "$HIST"; exit 0`, this fake
# swallowed that, and a caller reading `cliphist list | head -n1` under
# `pipefail` saw a success the real thing would never have given it.
#
# `delete` writes through a temp file of its own rather than one fixed name:
# two deletes sharing one name can leave the history EMPTY, the second
# truncating the file between the first's grep and its mv. The real cliphist
# writes into a bbolt database under a lock, so a fake that loses the whole
# history under concurrency would be testing its own defect.
cat > "$FAKE/cliphist" <<'STUB'
#!/usr/bin/env bash
printf 'cliphist %s\n' "$*" >> "$ARGV_LOG"
case "${1:-}" in
    list)   [[ -f "$HIST" ]] || exit 0
            exec cat "$HIST" ;;
    decode) read -r line; printf '%s' "${line#*$'\t'}"; exit 0 ;;
    delete) read -r line
            id=${line%%$'\t'*}
            [[ -f "$HIST" ]] || exit 0
            tmp=$(mktemp "$HIST.XXXXXX") || exit 1
            grep -v "^$id"$'\t' "$HIST" > "$tmp" || true
            mv "$tmp" "$HIST"; exit 0 ;;
esac
exit 1
STUB

# systemd's user manager, as far as the command asks it: the session's
# SSH_AUTH_SOCK where the case gives one, and no manager to ask where not.
cat > "$FAKE/systemctl" <<'STUB'
#!/usr/bin/env bash
if [[ "$*" == "--user show-environment" && -n "${SYSTEMD_SOCK:-}" ]]; then
    printf 'LANG=C.UTF-8\nSSH_AUTH_SOCK=%s\n' "$SYSTEMD_SOCK"
    exit 0
fi
echo "Failed to connect to bus: No medium found" >&2
exit 1
STUB

# ssh-add, writing down its argv and handing the call to the real one, so the
# private half can be shown to reach no argv; only where there is a real one.
if [[ -n "$REAL_SSH_ADD" ]]; then
    cat > "$FAKE/ssh-add" <<STUB
#!/usr/bin/env bash
{ printf 'ssh-add'; printf ' %s' "\$@"; printf '\n'; } >> "\$SSHADD_LOG"
printf 'ssh-add %s\n' "\$*" >> "\$ARGV_LOG"
exec "$REAL_SSH_ADD" "\$@"
STUB
fi
chmod +x "$FAKE"/*

# A sleep that writes down how long it was asked for and returns at once: the
# length of the clipboard's timed clear, read where the command sleeps it.
SLEEPY="$WORK/sleepy"
mkdir -p "$SLEEPY"
printf '#!/usr/bin/env bash\nprintf "%%s\\n" "$*" >> "$SLEEP_LOG"\nexit 0\n' > "$SLEEPY/sleep"
chmod +x "$SLEEPY/sleep"

# fake_without <name>...: the stand-ins but those, in a directory of their own.
fake_without() {
    local dir f
    dir="$WORK/fake-without-$(IFS=-; printf '%s' "$*")"
    if [[ ! -d "$dir" ]]; then
        mkdir -p "$dir"
        for f in "$FAKE"/*; do
            [[ " $* " == *" ${f##*/} "* ]] || ln -s "$f" "$dir/${f##*/}"
        done
    fi
    printf '%s' "$dir"
}

# ── running the command ──────────────────────────────────────────────────────
H="$WORK/home"
RT="$WORK/run"
SESSION="$RT/quickshell/bitwarden/session"
mkdir -p "$H" "$RT"
chmod 700 "$RT"
JSON_VERBS=" status login apikey server logout unlock lock list agent "

# run <stdin> <verb> [<arg>...]: the command, in this suite's home and runtime
# directory, under the suite's PATH or RUN_PATH; its stdout in $OUT, its
# stderr in $ERRS and its status in $ST. What bw says is the case's BW_*
# variables; NO_RUNTIME leaves XDG_RUNTIME_DIR out, LOGIND names the logind
# directory (one that does not exist unless given) and HOME_DIR another home.
# Each JSON answer is kept, with its verb, for the contract's cases at the end.
run() {
    local input="$1" k
    shift
    local -a envs=(HOME="${HOME_DIR:-$H}" PATH="${RUN_PATH:-$FAKE:$SYS}"
                   QS_LOGIND_RUNTIME="${LOGIND:-$WORK/no-logind}" BW_LOG="$BW_LOG" ARGV_LOG="$ARGV_LOG"
                   SSHADD_LOG="$SSHADD_LOG" SLEEP_LOG="$SLEEP_LOG" CLIP="$CLIP" HIST="$HIST")
    [[ -n "${NO_RUNTIME:-}" ]] || envs+=(XDG_RUNTIME_DIR="${RUNTIME_DIR:-$RT}")
    for k in "${KNOBS[@]}"; do
        [[ -n "${!k+set}" ]] && envs+=("$k=${!k}")
    done
    : > "$BW_LOG"
    printf '%s' "$input" | env -i "${envs[@]}" bash "$CLI" "$@" >"$WORK/out" 2>"$WORK/err"
    ST=$?
    OUT=$(cat "$WORK/out")
    ERRS=$(cat "$WORK/err")
    if [[ "$JSON_VERBS" == *" ${1:-status} "* ]]; then
        while IFS= read -r k; do printf '%s\t%s\n' "${1:-status}" "$k"; done < "$WORK/out" >> "$WORK/corpus"
    fi
}
argv_of() { sed -n 's/^argv: //p' "$BW_LOG" | paste -sd '|' -; }
env_of()  { sed -n 's/^env: //p' "$BW_LOG" | head -n1; }
# A session the command takes as live, an expiry the seconds given from now.
session_for() { mkdir -p "${SESSION%/*}"; printf '%s\nKEY\n' "$(( $(date +%s) + $1 ))" > "$SESSION"; }
is_there() { if [[ -e "$1" ]]; then echo present; else echo absent; fi; }
mode_of() { stat -c %a "$1" 2>/dev/null || echo none; }

# ── the PATH, before anything runs under it ──────────────────────────────────
step "the PATH every case runs under"
check "reaches none of the machine's bw, wl-copy, wl-paste, cliphist, ssh-add, ssh-agent or systemctl" "" \
    "$(for c in "${LEFT_OUT[@]}"; do PATH="$SYS" command -v "$c"; done)"
check "and the stand-ins are what it finds in front of it" "$FAKE/bw $FAKE/wl-copy $FAKE/cliphist $FAKE/systemctl" \
    "$(PATH="$FAKE:$SYS" command -v bw wl-copy cliphist systemctl | paste -sd' ' -)"
check "while bash, jq, sed and awk are the machine's own" "4" \
    "$(PATH="$SYS" command -v bash jq sed awk | grep -c "^$WORK/sys/")"
check "and the PATH without jq has no jq" "" "$(PATH="$SYS_NOJQ" command -v jq)"

# ── the clipboard, through the functions lifted out by name ──────────────────
#
# copy_secret did three things and got all three wrong at once, and every one
# of them was invisible from the shell: the popup reports "password copied"
# from the exit status, and the exit status was 0 whatever happened.
#
#   the copy        two wl-copy calls. wl-copy does not ADD a MIME type to the
#                   offer already on the clipboard -- it creates a new data
#                   source and cancels the old one -- so the second call,
#                   meant to mark the entry as a password, REPLACED it with
#                   six bytes reading "secret" under a type nothing pastes.
#   the timed clear compares wl-paste's output against the secret before
#                   clearing. wl-paste was answering "secret", so it never
#                   matched and never cleared.
#   the scrub       deleted the newest clipboard-history entry three times
#                   without looking at what it was deleting: one password and
#                   two things you had copied before it.
extract() { # extract <name>
    awk -v fn="$1" '
        $0 ~ "^" fn "\\(\\) \\{" { on = 1 }
        on { print }
        on && /^\}$/ { exit }
    ' "$CLI"
}
for fn in copy_secret scrub_cliphist; do
    if [[ -z "$(extract "$fn")" ]]; then
        echo "  test-cli: $fn() not found in $CLI" >&2
        exit 1
    fi
done
eval "$(extract scrub_cliphist)"
eval "$(extract copy_secret)"

SAVED_PATH=$PATH
PATH="$FAKE:$SYS"
export WL_SENSITIVE_SUPPORTED=1
# Long enough that the timed clear cannot fire during the cases that are not
# about it. It has its own cases further down, with a second. copy_secret,
# eval'd above, reads it.
# shellcheck disable=SC2034
CLEAR_SECONDS=300

reset_clip() { rm -rf "$CLIP"; mkdir -p "$CLIP"; }
# The names are ones this suite made, none with a newline.
# shellcheck disable=SC2010
offered() { ls "$CLIP" 2>/dev/null | grep -v '^\.' | sort | tr '\n' ' ' | sed 's/ $//'; }

# A history file each case alone can see. Every copy_secret forks a scrub loop
# that polls the history for up to 1.5 seconds, looking for the same secret
# every case here uses; with one path for every case, several loops would race
# to delete the same entry out of the same file. A new path per case leaves
# the old loops polling a file nothing writes to any more, which is also what
# they would find on a real machine: the popup that forked them has moved on.
NTH=0
fresh_history() { NTH=$((NTH + 1)); export HIST="$WORK/hist.$NTH"; : > "$HIST"; }

SECRET='hunter2 !$`"'"'"'\'

step "what ends up on the clipboard"
fresh_history
reset_clip
copy_secret "$SECRET" >/dev/null 2>&1
STATUS=$?
check "copy_secret succeeds" "0" "$STATUS"
check "a plain paste gets the secret" "$SECRET" "$(wl-paste --no-newline)"
# THE BUG. The second wl-copy left ONLY this type on the offer, so the
# password was gone and a paste got nothing at all.
check "and text/plain is the type on offer" "text__plain" "$(offered)"
check "the offer is marked sensitive" "present" "$(is_there "$CLIP/.sensitive")"
# Whatever else it does, it must not be the password-manager hint standing
# alone where the password should be.
check "no hint-only offer replaces the secret" "absent" "$(is_there "$CLIP/x-kde-passwordManagerHint")"

# The fallback matters: a password manager that copies NOTHING because a flag
# was rejected is worse than one that copies without the mark.
step "on a wl-clipboard too old for --sensitive"
fresh_history
reset_clip
WL_SENSITIVE_SUPPORTED=0 copy_secret "$SECRET" >/dev/null 2>&1
STATUS=$?
check "it still succeeds" "0" "$STATUS"
check "and the secret is still there" "$SECRET" "$(wl-paste --no-newline)"

# An EMPTY directory, not the machine's own: the point is a machine with no
# wl-copy, and on the machine this is for, the machine's directories have one.
step "on a machine with no wl-copy"
reset_clip
NOBIN="$WORK/nothing"; mkdir -p "$NOBIN"
( PATH="$NOBIN"; copy_secret "$SECRET" >/dev/null 2>&1 )
check "copy_secret reports failure" "1" "$?"

step "what is removed from the clipboard history"
fresh_history
printf 'a\tthe secret goes here\nb\tan address\nc\ta shopping list\n' > "$HIST"
# The watcher records the copy a moment later, as the real one does.
( sleep 0.5; printf '%s\t%s\n' "d" "$SECRET" > "$HIST.pre"
  cat "$HIST" >> "$HIST.pre"; mv "$HIST.pre" "$HIST" ) &
WATCHER=$!
scrub_cliphist "$SECRET"
# scrub_cliphist's last act is to background the loop, so $! is that loop and
# waiting on it is exact, where a guess at how long five passes take is not.
SCRUB=$!
wait "$WATCHER" 2>/dev/null
wait "$SCRUB" 2>/dev/null
# -F: the secret ends in a backslash, so as a basic regular expression it is
# `grep: Trailing backslash`, which counted nothing and passed with the
# password still in the history.
check "the secret is gone from the history" "" \
    "$(grep -Fc "$SECRET" "$HIST" 2>/dev/null | grep -v '^0$' || true)"
# THE OTHER HALF. Three unconditional deletes took the two entries copied
# before the password with it.
check "and nothing else was taken with it" "a b c" \
    "$(cut -f1 "$HIST" | sort | tr '\n' ' ' | sed 's/ $//')"

# An entry that is not the secret is left where it is, however long the
# watcher takes: the loop looks before it deletes.
fresh_history
printf 'x\tsomething else\ny\tand another\n' > "$HIST"
scrub_cliphist "$SECRET"
wait $! 2>/dev/null
check "a history with no secret in it is untouched" "x y" \
    "$(cut -f1 "$HIST" | sort | tr '\n' ' ' | sed 's/ $//')"

# Two scrubs polling the same history at once, which is what copying a second
# password within the first's 1.5 seconds does: whichever gets there first
# takes the entry, and the other finds it gone and leaves the rest alone.
fresh_history
printf 'd\t%s\np\tan address\nq\ta shopping list\n' "$SECRET" > "$HIST"
scrub_cliphist "$SECRET"; ONE=$!
scrub_cliphist "$SECRET"; TWO=$!
wait "$ONE" "$TWO" 2>/dev/null
check "two scrubs at once take the secret and nothing else" "p q" \
    "$(cut -f1 "$HIST" | sort | tr '\n' ' ' | sed 's/ $//')"

# `line=$(cliphist list | head -n1) || break`, under the command's `pipefail`:
# head takes its line and closes the pipe, the kernel kills cliphist part-way
# through writing the rest, pipefail hands the substitution 141, and `|| break`
# walked out of the scrub having deleted nothing. It needs more than a 64 KiB
# pipe buffer to fire, so it was invisible on a three-line fixture and certain
# on a real machine: cliphist keeps 750 entries by default.
step "on a clipboard history bigger than a pipe buffer"
fresh_history
{
    printf 'd\t%s\n' "$SECRET"
    for i in $(seq 1 5000); do
        printf 'e%04d\tan earlier copy, padded out so the list runs past a pipe buffer\n' "$i"
    done
} > "$HIST"
BEFORE=$(wc -l < "$HIST")
# Counted, not a bare guard: the size IS the fixture here, and a case that
# quietly stopped being bigger than a pipe buffer would go on passing while
# testing nothing.
check "the fixture is past a 64 KiB pipe buffer" "yes" \
    "$( (( $(wc -c < "$HIST") > 65536 )) && echo yes || echo no )"
scrub_cliphist "$SECRET"
wait $! 2>/dev/null
check "the secret is gone from a long history too" "" \
    "$(grep -Fc "$SECRET" "$HIST" 2>/dev/null | grep -v '^0$' || true)"
check "and only the secret went" "$((BEFORE - 1))" "$(wc -l < "$HIST")"

# It compares wl-paste's output against the secret before clearing, so that a
# clipboard someone has used since is not wiped from under them.
step "the clipboard clears itself afterwards"
fresh_history
reset_clip
# copy_secret's last act is to background the clear, so $! is the clear, and
# waiting on it is exact where a guess at how long it takes is not.
CLEAR_SECONDS=1 copy_secret "$SECRET" >/dev/null 2>&1
CLEARING=$!
check "the secret is there to begin with" "$SECRET" "$(wl-paste --no-newline)"
wait "$CLEARING" 2>/dev/null
check "and gone a second later" "" "$(wl-paste --no-newline 2>/dev/null || true)"

# Something else copied in the meantime is left alone: the clear is for the
# secret, not for whatever the clipboard happens to hold when it fires.
reset_clip
CLEAR_SECONDS=1 copy_secret "$SECRET" >/dev/null 2>&1
CLEARING=$!
printf 'something a person copied' | wl-copy
wait "$CLEARING" 2>/dev/null
check "but a later copy survives it" "something a person copied" "$(wl-paste --no-newline)"

# `ps` is world-readable. The id goes to cliphist on stdin, as `cliphist list
# | cliphist decode` is meant to be used, and the comparison happens in the
# shell. Read in the functions' code, and then from what every stand-in was
# handed in the cases above.
step "what a bystander can see"
BODY=$(extract scrub_cliphist; extract copy_secret)
check "no secret is passed as a command argument" "" \
    "$(grep -nE 'cliphist (decode|delete) +"?\$(secret|value)' <<< "$BODY" || true)"
check "the secret goes to cliphist on stdin" "1" \
    "$(grep -c "printf '%s\\\\n' \"\$line\" | cliphist decode" <<< "$BODY")"
check "and no stand-in was handed it in its argv, in any case above" "0" \
    "$(grep -cF "$SECRET" "$ARGV_LOG")"
PATH=$SAVED_PATH
unset WL_SENSITIVE_SUPPORTED

# ── copy, through the verb ───────────────────────────────────────────────────
step "copy, through the verb"
session_for 3600
fresh_history
reset_clip
: > "$ARGV_LOG"
BW_VALUE="$SECRET" BW_CLIPBOARD_SECONDS=1 run "" copy id-1 password
check "a password: bw get password, said copied, and exit 0" "password copied|0|get password id-1" \
    "$OUT|$ST|$(argv_of)"
check "on the clipboard, marked sensitive" "$SECRET|present" \
    "$(cat "$CLIP/text__plain" 2>/dev/null)|$(is_there "$CLIP/.sensitive")"
check "and the session's key reached bw in its environment, never its argv" "KEY|0" \
    "$(sed -n 's/^session: //p' "$BW_LOG" | head -n1)|$(grep -c ' KEY' "$ARGV_LOG")"
cleared=""
for _ in $(seq 150); do
    [[ -f "$CLIP/text__plain" ]] || { cleared=yes; break; }
    sleep 0.1
done
check "cleared BW_CLIPBOARD_SECONDS later, by the command's own timer" "yes" "${cleared:-no}"
check "with the secret in no stand-in's argv" "0" "$(grep -cF "$SECRET" "$ARGV_LOG")"

# The unmarked copy, where the scrub is what keeps the password out of the
# history: the newest entry is taken, once it is the secret, by a scrub that
# runs on after the command has exited.
fresh_history
printf 'd\t%s\np\tan address\n' "$SECRET" > "$HIST"
WL_SENSITIVE_SUPPORTED=0 BW_VALUE="$SECRET" BW_CLIPBOARD_SECONDS=1 run "" copy id-1 password
scrubbed=""
for _ in $(seq 150); do
    grep -qF "$SECRET" "$HIST" || { scrubbed=yes; break; }
    sleep 0.1
done
check "copied with no mark, the secret is scrubbed from the history and nothing else" "password copied|yes|p" \
    "$OUT|${scrubbed:-no}|$(cut -f1 "$HIST" | paste -sd' ' -)"

RUN_PATH="$(fake_without wl-copy wl-paste):$SYS" BW_VALUE="$SECRET" run "" copy id-1 password
check "with no wl-copy: exit 1, the reason on stderr, nothing said copied" \
    "1|The clipboard did not take it. Is wl-clipboard installed?|" "$ST|$ERRS|$OUT"
BW_VALUE="" run "" copy id-1 password
check "a field the item does not have: said, and exit 1" "1|That item has no password saved." "$ST|$ERRS"
run "" copy
check "no id: the usage, and exit 1" "1|usage: $(basename "$CLI") copy <id> <field>" "$ST|$ERRS"
BW_VALUE=me run "" copy id-1
check "and no field is the password" "password copied|get password id-1" "$OUT|$(argv_of)"
rm -f "$SESSION"
BW_VALUE="$SECRET" run "" copy id-1 password
check "a locked vault copies nothing, and says to unlock it" \
    "1|The vault has locked, so unlock it to go on.|" "$ST|$ERRS|$(argv_of)"

# ── the settings ─────────────────────────────────────────────────────────────
#
# BW_IDLE_LOCK and BW_CLIPBOARD_SECONDS, from the environment alone, each the
# default where it is not ^[0-9]+$. The idle lock is read off the session an
# unlock writes, its expiry; the clipboard's off what the command asks sleep
# for before it clears.
step "the settings, from the environment alone"
# expiry_is <seconds> <file> <before> <after>: yes where the file's expiry is
# that many seconds from a moment between the two times, which the caller took
# before and after the run that wrote it; else what it is instead.
expiry_is() {
    local expires
    expires=$(head -n1 "$2" 2>/dev/null)
    [[ "$expires" =~ ^[0-9]+$ ]] || { echo "no session"; return; }
    if (( expires - $3 >= $1 && expires - $4 <= $1 )); then echo yes; else echo "$(( expires - $4 )) from the run's end"; fi
}
# idle_is <seconds> [VAR=value...]: an unlock's expiry, checked by expiry_is.
idle_is() {
    local before after
    rm -f "$SESSION"
    before=$(date +%s)
    BW_KEY=SESSIONKEY run $'pw\n' unlock
    after=$(date +%s)
    expiry_is "$1" "$SESSION" "$before" "$after"
}
check "BW_IDLE_LOCK not given: a session lasts 900 seconds unused" "yes" "$(idle_is 900)"
check "BW_IDLE_LOCK=120: 120" "yes" "$(BW_IDLE_LOCK=120 idle_is 120)"
check "BW_IDLE_LOCK=0: 0, a number like any other" "yes" "$(BW_IDLE_LOCK=0 idle_is 0)"
check "BW_IDLE_LOCK=08: eight, in base 10 where bash would have read octal" "yes" "$(BW_IDLE_LOCK=08 idle_is 8)"
for v in soon -5 1.5 ' 120' 9e3 ''; do
    check "BW_IDLE_LOCK='$v': not a whole number of seconds, so 900" "yes" "$(BW_IDLE_LOCK="$v" idle_is 900)"
done
mkdir -p "$H/.config/quickshell"
printf '{"bitwardenIdleLock": 60, "bitwardenClipboardSeconds": 5}\n' > "$H/.config/quickshell/settings.json"
check "and the shell's settings.json is not read: 900 beside its 60" "yes" "$(idle_is 900)"

# clear_after [VAR=value...]: what the timed clear asked sleep for. No
# cliphist on the PATH, so the scrub has nothing to sleep between.
clear_after() {
    local said=""
    session_for 3600
    : > "$SLEEP_LOG"
    RUN_PATH="$SLEEPY:$(fake_without cliphist):$SYS" BW_VALUE=s3cret run "" copy id-1 password
    for _ in $(seq 150); do
        said=$(head -n1 "$SLEEP_LOG")
        [[ -n "$said" ]] && break
        sleep 0.1
    done
    printf '%s' "${said:-nothing}"
}
check "BW_CLIPBOARD_SECONDS not given: a copy is cleared after 30 seconds, settings.json's 5 aside" "30" "$(clear_after)"
check "BW_CLIPBOARD_SECONDS=5: 5" "5" "$(BW_CLIPBOARD_SECONDS=5 clear_after)"
check "BW_CLIPBOARD_SECONDS=007: 7" "7" "$(BW_CLIPBOARD_SECONDS=007 clear_after)"
check "BW_CLIPBOARD_SECONDS=soon: 30" "30" "$(BW_CLIPBOARD_SECONDS=soon clear_after)"
check "BW_CLIPBOARD_SECONDS=-1: 30" "30" "$(BW_CLIPBOARD_SECONDS=-1 clear_after)"
rm -f "$H/.config/quickshell/settings.json" "$SESSION"

# ── the runtime directory ────────────────────────────────────────────────────
#
# JayOS's paths.sh's three steps, which the command repeats so that the
# session is where the shell's doctor looks: the variable; logind's directory
# where it is ours, and not where it is a link or someone else's, with
# QS_LOGIND_RUNTIME standing in for /run/user/$EUID; and the private stand-in,
# made 0700, with neither. Where the command made its state is read from
# which directory gained quickshell/bitwarden, after a lock, which every
# machine can run since it needs no bw.
step "the runtime directory: the variable, then logind's directory, then the stand-in"
RTW="$WORK/rt"
STAND_IN="$RTW/home/.local/state/quickshell-runtime"
mkdir -p "$RTW/home" "$RTW/xdg" "$RTW/logind"
ln -s "$RTW/logind" "$RTW/link"
# Someone else's: a directory handed to nobody where this runs as root, and the
# root directory where it does not -- either way, not ours.
if (( EUID == 0 )); then
    mkdir -p "$RTW/theirs"
    chown 65534:65534 "$RTW/theirs"
    THEIRS="$RTW/theirs"
else
    THEIRS="/"
fi
# made_where <VAR=value>...: where the command made quickshell/bitwarden, from
# a clean start, with QS_LOGIND_RUNTIME naming nothing unless given.
made_where() {
    local -a w=()
    rm -rf "$RTW/xdg/quickshell" "$RTW/logind/quickshell" "$STAND_IN" "$RTW/elsewhere"
    [[ -d "$RTW/theirs" ]] && rm -rf "$RTW/theirs/quickshell"
    env -i HOME="$RTW/home" PATH="$SYS" QS_LOGIND_RUNTIME="$RTW/missing" "$@" \
        bash "$CLI" lock >/dev/null 2>&1
    [[ -d "$RTW/xdg/quickshell/bitwarden" ]] && w+=(xdg)
    [[ -d "$RTW/logind/quickshell/bitwarden" ]] && w+=(logind)
    [[ -d "$STAND_IN/quickshell/bitwarden" ]] && w+=(stand-in)
    [[ -d "$RTW/theirs/quickshell" ]] && w+=(theirs)
    [[ -e "$RTW/elsewhere" ]] && w+=(elsewhere)
    echo "${w[*]:-none}"
}
check "the variable wins whatever else exists" "xdg" \
    "$(made_where XDG_RUNTIME_DIR="$RTW/xdg" QS_LOGIND_RUNTIME="$RTW/logind")"
check "with none, logind's directory when it is ours" "logind" \
    "$(made_where QS_LOGIND_RUNTIME="$RTW/logind")"
check "but not a link at that name" "stand-in" "$(made_where QS_LOGIND_RUNTIME="$RTW/link")"
check "and not one belonging to someone else" "stand-in" "$(made_where QS_LOGIND_RUNTIME="$THEIRS")"
check "with no session at all, the private stand-in" "stand-in" "$(made_where)"
check "made 0700, and the state's directories under it" "700 700 700" \
    "$(mode_of "$STAND_IN") $(mode_of "$STAND_IN/quickshell") $(mode_of "$STAND_IN/quickshell/bitwarden")"
chmod 755 "$STAND_IN"
env -i HOME="$RTW/home" PATH="$SYS" QS_LOGIND_RUNTIME="$RTW/missing" bash "$CLI" lock >/dev/null 2>&1
check "and made 0700 again if it was opened up" "700" "$(mode_of "$STAND_IN")"
check "an inherited QS_RUNTIME is not believed" "xdg" \
    "$(made_where QS_RUNTIME="$RTW/elsewhere" XDG_RUNTIME_DIR="$RTW/xdg")"
check "even where it would have been the fallback" "stand-in" "$(made_where QS_RUNTIME="$RTW/elsewhere")"

# The session is read where it is kept: a live one in logind's directory
# answers unlocked there, and is not read where the variable names another.
mkdir -p "$RTW/logind/quickshell/bitwarden"
printf '%s\nKEY\n' "$(( $(date +%s) + 3600 ))" > "$RTW/logind/quickshell/bitwarden/session"
NO_RUNTIME=1 LOGIND="$RTW/logind" BW_STATUS='{"status":"locked"}' run "" status
check "a session kept in logind's directory is found there" "unlocked" "$(jq -r .state <<< "$OUT" 2>&1)"
RUNTIME_DIR="$RTW/xdg" LOGIND="$RTW/logind" BW_STATUS='{"status":"locked"}' run "" status
check "and not where XDG_RUNTIME_DIR names another directory" "locked" "$(jq -r .state <<< "$OUT" 2>&1)"
rm -rf "$RTW/logind/quickshell"

# A HOME that is a file: the stand-in cannot be made, by root or anyone, and
# the command still answers.
: > "$RTW/afile"
NO_RUNTIME=1 HOME_DIR="$RTW/afile" BW_STATUS='{"status":"locked"}' run "" status
check "a stand-in that cannot be made does not stop the command answering" "1|locked" \
    "$(jq -s length <<< "$OUT" 2>/dev/null)|$(jq -r .state <<< "$OUT" 2>/dev/null)"

rm -rf "$RTW/xdg/quickshell" "$STAND_IN"
env -i HOME="$RTW/home" PATH="$SYS" XDG_RUNTIME_DIR="$RTW/xdg" QS_LOGIND_RUNTIME="$RTW/missing" \
    bash "$CLI" version >/dev/null 2>&1
env -i HOME="$RTW/home" PATH="$SYS" QS_LOGIND_RUNTIME="$RTW/missing" bash "$CLI" version >/dev/null 2>&1
check "version makes nothing, under the variable or the stand-in" "absent|absent" \
    "$(is_there "$RTW/xdg/quickshell")|$(is_there "$STAND_IN")"

# ── the vault's key goes to the session's tmpfs or nowhere ───────────────────
#
# With no runtime directory -- cron, sudo, a system unit -- the third step is
# on disk, where the key would outlive the machine, so an unlock with none
# leaves the vault locked rather than write it there. The guard is the
# variable: logind's directory, found by the second step, is not enough.
step "the vault's key goes to the session's tmpfs or nowhere"
VH="$WORK/vhome"
mkdir -p "$VH"
NO_RUNTIME=1 HOME_DIR="$VH" BW_KEY=SESSIONKEY run $'hunter2\n' unlock
check "with no runtime directory the vault stays locked" \
    "locked|There is no session runtime directory to keep the key in." \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(jq -r .message <<< "$OUT" 2>&1)"
check "bw is never asked for a key" "" "$(argv_of)"
check "and no session file is written anywhere" "" "$(find "$VH" "$RT" -name session 2>/dev/null)"

mkdir -p "$WORK/vlogind"
NO_RUNTIME=1 HOME_DIR="$VH" LOGIND="$WORK/vlogind" BW_KEY=SESSIONKEY run $'hunter2\n' unlock
check "nor with logind's directory alone, which is not the variable" "locked||" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(argv_of)|$(find "$WORK/vlogind" -name session 2>/dev/null)"

NO_RUNTIME=1 HOME_DIR="$VH" BW_STATUS='{"status":"locked"}' BW_KEY=SESSIONKEY run $'user.1234\ns3cret\npw\n' apikey
check "and apikey, which signs in and unlocks, refuses the same way before bw" \
    "unauthenticated|There is no session runtime directory to keep the key in.|" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(jq -r .message <<< "$OUT" 2>&1)|$(argv_of)"
NO_RUNTIME=1 HOME_DIR="$VH" BW_KEY=SESSIONKEY run $'me@example.org\nhunter2\n\n\n' login
check "and so does login, which signs in and keeps a key as unlock does, writing none anywhere" \
    "unauthenticated|There is no session runtime directory to keep the key in.||" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(jq -r .message <<< "$OUT" 2>&1)|$(argv_of)|$(find "$VH" "$RT" -name session 2>/dev/null)"

# The control: the same stand-ins with a runtime directory unlock, so the
# refusal above is the guard's and not a broken fixture's.
VRT="$WORK/vrt"
mkdir -p "$VRT"
chmod 700 "$VRT"
BEFORE=$(date +%s)
RUNTIME_DIR="$VRT" HOME_DIR="$VH" BW_KEY=SESSIONKEY run $'hunter2\n' unlock
AFTER=$(date +%s)
check "with one, it unlocks and the key is kept at <runtime>/quickshell/bitwarden/session" "unlocked|SESSIONKEY" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(sed -n 2p "$VRT/quickshell/bitwarden/session" 2>/dev/null)"
check "the session 0600 and its directories 0700, which JayOS's doctor checks" "600 700 700" \
    "$(mode_of "$VRT/quickshell/bitwarden/session") $(mode_of "$VRT/quickshell/bitwarden") $(mode_of "$VRT/quickshell")"
check "and its first line the expiry, a time in seconds, the idle lock's from the unlock" "yes" \
    "$(expiry_is 900 "$VRT/quickshell/bitwarden/session" "$BEFORE" "$AFTER")"
check "with the master password in bw's environment and in no argv" "unlock --passwordenv BW_MASTER --raw|hunter2" \
    "$(argv_of)|$(env_of | sed -n 's/.* master=\(.*\) id=.*/\1/p')"

# ── status ───────────────────────────────────────────────────────────────────
#
# Its `jq ... || echo unauthenticated` never fired on no input -- jq given none
# prints nothing and exits 0 -- so a `bw status` that printed nothing came out
# as state "", which the settings page read as "not signed in"; beside a
# session file the session check turned it into "unlocked"; and text that was
# not JSON did reach the fallback, and was "unauthenticated". It says
# "unknown" now, with a message saying why.
step "what status says when bw says nothing it can read"
unknown() { printf '{"installed":true,"state":"unknown","message":"Could not read the vault state: %s."}' "$1"; }
rm -f "$SESSION"
RUN_PATH="$FAKE:$SYS_NOJQ" BW_STATUS='{"status":"locked"}' run "" status
check "with no jq: unknown, saying so, not unauthenticated" "$(unknown "jq is not installed")" "$OUT"
BW_STATUS='' run "" status
check "bw status printing nothing: unknown, with why -- not \"\", which read as not signed in" \
    "$(unknown "bw status printed nothing")" "$OUT"
session_for 3600
BW_STATUS='' run "" status
check "and beside a live session: still unknown, not unlocked" "$(unknown "bw status printed nothing")" "$OUT"
rm -f "$SESSION"
BW_STATUS='Error: Cannot find module "./bw.js"' run "" status
check "garbage: unknown, not unauthenticated" \
    "$(unknown "bw status printed something that is not one JSON object")" "$OUT"
BW_STATUS='{"status":"locked"}{"status":"unlocked"}' run "" status
check "two answers run together: unknown, not two states" \
    "$(unknown "bw status printed something that is not one JSON object")" "$OUT"
BW_STATUS='{"userEmail":"a@b.c"}' run "" status
check "an object that names no state: unknown, not unauthenticated" "$(unknown "bw status named no state")" "$OUT"

step "what status says when bw answers"
BW_STATUS='{"status":"locked","userEmail":"a@b.c","lastSync":"2026-10-01T00:00:00.000Z"}' run "" status
check "locked: locked, with the account" \
    '{"installed":true,"state":"locked","email":"a@b.c","lastSync":"2026-10-01T00:00:00.000Z","server":""}' "$OUT"
session_for 3600
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
check "locked beside a live session: unlocked, as before" \
    '{"installed":true,"state":"unlocked","email":"a@b.c","lastSync":"","server":""}' "$OUT"
session_for -5
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
check "beside a session past its idle time: locked, and the session gone" "locked|absent" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$SESSION")"
session_for 3600
BW_STATUS='{"status":"unauthenticated"}' run "" status
check "unauthenticated: unauthenticated, even beside a session" \
    '{"installed":true,"state":"unauthenticated","email":"","lastSync":"","server":""}' "$OUT"
rm -f "$SESSION"
BW_STATUS='{"status":"migrating"}' run "" status
check "a word this does not know goes through as bw said it" "migrating" "$(jq -r .state <<< "$OUT" 2>&1)"
# An account address with a quote and a backslash, which RFC 5321 permits in
# a quoted local part: printed between two literal quotes it was JSON that
# would not parse.
BW_STATUS='{"status":"locked","userEmail":"\"a\\\\b\"@c.d"}' run "" status
check "an address with a quote and a backslash in it comes out as JSON that parses, as it was" \
    '"a\\b"@c.d' "$(jq -r .email <<< "$OUT" 2>&1)"
BW_STATUS='{"status":"unauthenticated","serverUrl":"https://vault.example.org"}' run "" status
check "the server bw names, JSON-encoded as the email is" "https://vault.example.org" "$(jq -r .server <<< "$OUT" 2>&1)"
BW_STATUS='{"status":"unauthenticated","serverUrl":null}' run "" status
check "and the cloud's null is no server" '""' "$(jq -c .server <<< "$OUT" 2>&1)"
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run ""
check "and status is what no verb at all runs" "locked|a@b.c|status" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .email <<< "$OUT")|$(argv_of)"

# ── the sign-in ──────────────────────────────────────────────────────────────
#
# login and apikey, over a bw that writes down what it was given -- its argv,
# and whether its environment held BW_NOINTERACTION, the master password and
# the API key -- and answers what the case says, as login.command.ts answers
# under BW_NOINTERACTION (bitwarden/clients, read).
step "what the sign-in hands bw"
rm -f "$SESSION"
BW_ERR="Login failed. No provider selected." BW_RC=1 run $'a@b.c\nm4ster pass\n\n\n' login
check "no method named: bw login with the password in its environment and none in argv" \
    "login a@b.c --passwordenv BW_MASTER --raw" "$(argv_of)"
check "and BW_NOINTERACTION set, so a prompt nobody can see is never waited on" \
    "nointeraction=true master=m4ster pass id= secret=" "$(env_of)"
check "several methods and none named: the reason is a choice of them" \
    "choose|Choose a two-step method." "$(jq -r .reason <<< "$OUT")|$(jq -r .message <<< "$OUT")"

BW_ERR="Code is required." BW_RC=1 run $'a@b.c\npw\n1\n\n' login
check "email named with no code: --method 1 and no --code, which has bw send it" \
    "login a@b.c --passwordenv BW_MASTER --raw --method 1" "$(argv_of)"
check "and the reason is a code to ask for" "twofactor|A two-step login code is needed." \
    "$(jq -r .reason <<< "$OUT")|$(jq -r .message <<< "$OUT")"

BW_ERR="Two-step token is invalid. Try again." BW_RC=1 run $'a@b.c\npw\n0\n123456\n' login
check "a code refused is two-step still, not a failure of the account" \
    "login a@b.c --passwordenv BW_MASTER --raw --method 0 --code 123456|twofactor" \
    "$(argv_of)|$(jq -r .reason <<< "$OUT")"

BW_KEY="SESSIONKEY" run $'a@b.c\npw\n3\ncccjgjgkhcbbirdrfdnlnghhfgrtnnlgedjlftrbdeut\n' login
check "a YubiKey's OTP signs in, and the session is kept" \
    "unlocked|SESSIONKEY" "$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION" 2>/dev/null)"
check "  the answer nothing but installed and the state" '{"installed":true,"state":"unlocked"}' "$OUT"
rm -f "$SESSION"

run $'a@b.c\npw\n2\n123456\n' login
check "a method the CLI takes no code for is refused, and bw is not run" \
    "There is no such two-step method.|" "$(jq -r .message <<< "$OUT")|$(argv_of)"
run $'\npw\n\n\n' login
check "no email: said, and bw is not run" "No email was given.|" "$(jq -r .message <<< "$OUT")|$(argv_of)"
run $'a@b.c\n\n\n\n' login
check "no password: said, and bw is not run" "No password was given.|" "$(jq -r .message <<< "$OUT")|$(argv_of)"

BW_ERR='Username or password is incorrect. "Try" \again' BW_RC=1 run $'a@b.c\npw\n\n\n' login
check "bw's own words, quotes and a backslash among them, reach the popup as JSON it can read" \
    'Username or password is incorrect. "Try" \again' "$(jq -r .message <<< "$OUT" 2>&1)"
BW_ERR=$'one\ntwo\nthree' BW_RC=1 run $'a@b.c\npw\n\n\n' login
check "its last two lines, joined with no space left after them" "two three" "$(jq -r .message <<< "$OUT" 2>&1)"
BW_ERR=$'a tab\there, a bell\a there' BW_RC=1 run $'a@b.c\npw\n\n\n' login
check "and a control character in them dropped, where it would be JSON that does not parse" \
    "a tabhere, a bell there" "$(jq -r .message <<< "$OUT" 2>&1)"
BW_RC=1 run $'a@b.c\npw\n\n\n' login
check "and none at all is Login failed." "unauthenticated|Login failed." \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"

BW_STATUS='{"status":"locked"}' BW_KEY="APIKEYSESSION" run $'user.1234\ns3cret\npw\n' apikey
check "an API key: bw login --apikey, the key in bw's own variables and in no argv" \
    "login --apikey|status|unlock --passwordenv BW_MASTER --raw" "$(argv_of)"
check "and the key in its environment" "nointeraction=true master= id=user.1234 secret=s3cret" "$(env_of)"
check "signed in past two-step, and unlocked with the master password" \
    "unlocked|APIKEYSESSION" "$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION" 2>/dev/null)"
rm -f "$SESSION"
BW_STATUS='{"status":"unauthenticated"}' BW_ERR="client_id or client_secret is incorrect. Try again." BW_RC=1 \
    run $'user.1234\nwrong\npw\n' apikey
check "a key refused: bw's words, signed out, and no unlock tried" \
    "unauthenticated|client_id or client_secret is incorrect. Try again.|login --apikey|status" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(argv_of)"
BW_STATUS='{"status":"locked"}' run $'user.1234\ns3cret\nwrong\n' apikey
check "signed in, but a password that does not unlock: locked, said so" \
    "locked|Signed in, but the master password did not unlock the vault.|absent" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(is_there "$SESSION")"
run $'user.1234\n\npw\n' apikey
check "a client id with no secret: refused before bw" "The client ID and secret are both needed.|" \
    "$(jq -r .message <<< "$OUT")|$(argv_of)"

# UNLOCK'S REASONS. bw's own line, read apart from the key, where every
# failure said "wrong password, or the vault is not logged in" -- a guess
# between two causes. The words are bw's, from unlock.command.ts in
# bitwarden/clients, read.
step "what unlock says when bw will not unlock"
unlock_says() { BW_ERR="$1" BW_RC=1 run $'pw\n' unlock; }
unlock_says "Invalid master password."
check "a wrong password is said to be one, the vault still locked" \
    "locked|That is not the master password for this account." "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"
unlock_says "You are not logged in."
check "a vault signed out is said to be, and the popup moves to its sign-in" \
    "unauthenticated|This computer is signed out of the vault, so sign in again." \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"
unlock_says $'Unexpected error: "socket hang up"\nat stack line'
check "another reason is bw's own first line, quotes and all, as JSON the popup can read" \
    'locked|The bw command did not unlock the vault: Unexpected error: "socket hang up"' \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"
unlock_says ""
check "and no reason at all says so, and where to see one" \
    "The bw command did not unlock the vault and gave no reason. Try again, or run bw unlock in a terminal to see why." \
    "$(jq -r .message <<< "$OUT")"
check "  and nothing of bw's reason is left beside the session" "" "$(find "$RT" -name 'unlock.*' 2>/dev/null)"
run $'\n' unlock
check "no password given: locked, said, and bw is not run" "locked|No password was given.|" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(argv_of)"

# SYNC'S. It printed nothing on a failure, and the popup said "Vault synced"
# whatever the exit status.
step "sync"
session_for 3600
BW_ERR="getaddrinfo ENOTFOUND vault.example.org" BW_RC=1 run "" sync
check "a sync that fails says bw's reason, and exits 1" \
    "The server did not answer the sync: getaddrinfo ENOTFOUND vault.example.org|1|" "$ERRS|$ST|$OUT"
BW_RC=1 run "" sync
check "  and with no reason, says it did not answer" "The server did not answer the sync|1" "$ERRS|$ST"
BEFORE=$(date +%s)
run "" sync
AFTER=$(date +%s)
check "and one that works says synced and nothing on stderr, and exits 0" "synced||0|sync" "$OUT|$ERRS|$ST|$(argv_of)"
check "  with the session in bw's environment, and its idle time begun again" "KEY|yes" \
    "$(sed -n 's/^session: //p' "$BW_LOG" | head -n1)|$(expiry_is 900 "$SESSION" "$BEFORE" "$AFTER")"
rm -f "$SESSION"
run "" sync
check "a locked vault syncs nothing, and says to unlock it" "1|The vault has locked, so unlock it to go on.|" \
    "$ST|$ERRS|$(argv_of)"

step "the server to sign in to"
run "" server "https://vault.example.org"
check "a server: bw config server, said back as the one now set" \
    "config server https://vault.example.org|https://vault.example.org|unauthenticated" \
    "$(argv_of)|$(jq -r .server <<< "$OUT")|$(jq -r .state <<< "$OUT")"
check "  under BW_NOINTERACTION" "nointeraction=true" "$(env_of | cut -d' ' -f1)"
run "" server "vault example org"
check "and an address that is not one is refused before bw" "That is not a server address.|" \
    "$(jq -r .message <<< "$OUT")|$(argv_of)"
BW_ERR="Logout required before server config update." run "" server "https://vault.example.org"
check "and bw's refusal said in its words" "Logout required before server config update." \
    "$(jq -r .message <<< "$OUT")"

# lock wipes the key before it runs bw lock: JayOS's lock.sh gives the lock a
# deadline, and bw is the slow half.
step "lock and logout"
session_for 3600
BW_LOCK_SEES="$SESSION" run "" lock
check "lock: the session wiped before bw lock runs, and locked said" \
    'lock saw: no session|absent|{"installed":true,"state":"locked"}' \
    "$(grep '^lock saw' "$BW_LOG")|$(is_there "$SESSION")|$OUT"
session_for 3600
run "" logout
check "logout: bw logout, the session gone, and signed out said" \
    'logout|absent|{"installed":true,"state":"unauthenticated"}' "$(argv_of)|$(is_there "$SESSION")|$OUT"

# ── when the vault locks by itself ───────────────────────────────────────────
#
# BW_LOCK_ON: idle, the default, locks after BW_IDLE_LOCK unused and at the
# screen's lock; screen, at the screen's lock alone; restart, at neither, so
# the session lasts until the runtime directory goes. `lock --screen` is the
# screen's lock, JayOS's lock.sh; plain `lock` is the popup's, and locks under
# every one.
step "when the vault locks by itself"
# state_of [VAR=value...]: what status says beside a session past its idle time.
state_of() {
    session_for -5
    BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
    printf '%s|%s' "$(jq -r .state <<< "$OUT")" "$(is_there "$SESSION")"
}
check "BW_LOCK_ON not given: an idle expiry locks it" "locked|absent" "$(state_of)"
check "BW_LOCK_ON=idle: the same" "locked|absent" "$(BW_LOCK_ON=idle state_of)"
check "BW_LOCK_ON=screen: no idle lock, so still unlocked, the session kept" "unlocked|present" \
    "$(BW_LOCK_ON=screen state_of)"
check "BW_LOCK_ON=restart: the same" "unlocked|present" "$(BW_LOCK_ON=restart state_of)"
for v in Screen soon '' ' restart' Never 'never '; do
    check "BW_LOCK_ON='$v': none of the four, so idle" "locked|absent" "$(BW_LOCK_ON="$v" state_of)"
done
before=$(date +%s)
session_for -5
BW_LOCK_ON=screen run "" list
after=$(date +%s)
check "  and a use still writes the idle time, so a move back to idle locks once it is unused" "yes" \
    "$(expiry_is 900 "$SESSION" "$before" "$after")"

# lock_by <how> [VAR=value...]: lock or lock --screen beside a live session:
# the answer's state, whether the session is there, and whether bw lock ran.
lock_by() {
    session_for 3600
    : > "$BW_LOG"
    if [[ "$1" == screen ]]; then run "" lock --screen; else run "" lock; fi
    printf '%s|%s|%s' "$(jq -r .state <<< "$OUT")" "$(is_there "$SESSION")" \
        "$(grep -c '^argv: lock' "$BW_LOG")"
}
check "the screen's lock under idle: locked, the session wiped, bw locked" "locked|absent|1" "$(lock_by screen)"
check "  under screen: the same" "locked|absent|1" "$(BW_LOCK_ON=screen lock_by screen)"
check "  under restart: left unlocked, the session kept, bw not asked" "unlocked|present|0" \
    "$(BW_LOCK_ON=restart lock_by screen)"
rm -f "$SESSION"
BW_LOCK_ON=restart run "" lock --screen
check "  and with no session there, it says locked and makes nothing" '{"installed":true,"state":"locked"}|absent' \
    "$OUT|$(is_there "$SESSION")"
check "the popup's own Lock under restart: locked all the same" "locked|absent|1" "$(BW_LOCK_ON=restart lock_by popup)"
check "  and under screen" "locked|absent|1" "$(BW_LOCK_ON=screen lock_by popup)"

# ── never: the session on the disk ───────────────────────────────────────────
#
# BW_LOCK_ON=never keeps the vault open past the screen's lock, a restart and
# a sign-in, so its session is kept under the person's state directory rather
# than the runtime directory, which goes at the last sign-out. Every verb but
# version settles it first: under never a session the runtime directory holds
# moves to the disk, and under anything else a session on the disk is wiped,
# so leaving never locks the vault. A restart is a runtime directory of the
# suite's own made afresh, empty.
step "never: the session kept on the disk"
KEPT="$H/.local/state/quickshell/bitwarden/session"
key_of() { sed -n 2p "$1" 2>/dev/null; }
rm -f "$SESSION" "$KEPT"
BEFORE=$(date +%s)
BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
AFTER=$(date +%s)
check "an unlock under never keeps the key under the state directory, and none in the runtime directory" \
    "unlocked|NEVERKEY|absent" "$(jq -r .state <<< "$OUT" 2>&1)|$(key_of "$KEPT")|$(is_there "$SESSION")"
check "  0600, its directories 0700" "600 700 700" \
    "$(mode_of "$KEPT") $(mode_of "${KEPT%/*}") $(mode_of "$H/.local/state/quickshell")"
check "  in the runtime file's two lines, the idle time's expiry first" "yes" \
    "$(expiry_is 900 "$KEPT" "$BEFORE" "$AFTER")"

# A restart: the runtime directory gone, and made again empty by the session.
RT2="$WORK/run-after"
mkdir -p "$RT2"
chmod 700 "$RT2"
RUNTIME_DIR="$RT2" BW_LOCK_ON=never BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
check "after a restart, a new runtime directory, the vault is still unlocked" "unlocked" "$(jq -r .state <<< "$OUT" 2>&1)"
RUNTIME_DIR="$RT2" BW_LOCK_ON=never BW_LIST='[{"id":"x","name":"X","type":1}]' run "" list
check "  and lists with the kept key, handed to bw in its environment alone" "x|NEVERKEY|0" \
    "$(jq -r '.[0].id' <<< "$OUT" 2>&1)|$(sed -n 's/^session: //p' "$BW_LOG" | head -n1)|$(grep -c NEVERKEY "$ARGV_LOG")"
printf '%s\nNEVERKEY\n' "$(( $(date +%s) - 5 ))" > "$KEPT"
BW_LOCK_ON=never BW_STATUS='{"status":"locked"}' run "" status
check "  past its idle time it is still unlocked, never having an idle lock" "unlocked|present" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(is_there "$KEPT")"

: > "$BW_LOG"
BW_LOCK_ON=never run "" lock --screen
check "the screen's lock under never leaves it unlocked, the key kept, bw not asked" "unlocked|NEVERKEY|0" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(key_of "$KEPT")|$(grep -c '^argv: lock' "$BW_LOG")"
BW_LOCK_ON=never BW_LOCK_SEES="$KEPT" run "" lock
check "the popup's Lock under never wipes the key from the disk before bw lock runs" \
    'lock saw: no session|absent|{"installed":true,"state":"locked"}' \
    "$(grep '^lock saw' "$BW_LOG")|$(is_there "$KEPT")|$OUT"
BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
BW_LOCK_ON=never run "" logout
check "and so does logout" 'absent|{"installed":true,"state":"unauthenticated"}' "$(is_there "$KEPT")|$OUT"
BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
RUN_PATH="$SYS" BW_LOCK_ON=never run "" lock
check "  and the Lock with no bw at all" "locked|absent" "$(jq -r .state <<< "$OUT" 2>&1)|$(is_there "$KEPT")"

# Into never: a vault unlocked before the change stays unlocked, its key moved.
rm -f "$KEPT"
session_for -5
BW_LOCK_ON=never BW_STATUS='{"status":"locked"}' run "" status
check "a change to never moves a runtime session to the disk, its expiry not read, as a move to restart reads none" \
    "unlocked|KEY|absent" "$(jq -r .state <<< "$OUT" 2>&1)|$(key_of "$KEPT")|$(is_there "$SESSION")"
printf '%s\nOTHERKEY\n' "$(( $(date +%s) + 3600 ))" > "$SESSION"
BW_LOCK_ON=never BW_STATUS='{"status":"locked"}' run "" status
check "  where the disk holds a key already, that one is kept and the runtime's wiped" "unlocked|KEY|absent" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(key_of "$KEPT")|$(is_there "$SESSION")"
printf 'garbage\n' > "$SESSION"
rm -f "$KEPT"
BW_LOCK_ON=never BW_STATUS='{"status":"locked"}' run "" status
check "  and a runtime file with no key is wiped, and nothing moved" "locked|absent|absent" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(is_there "$KEPT")|$(is_there "$SESSION")"

# Out of never: the key on the disk is wiped, so the vault locks, whatever the
# verb and whatever bw says, and version, which makes nothing, leaves it.
for v in idle screen restart '' soon; do
    BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
    BW_LOCK_ON="$v" BW_STATUS='{"status":"locked"}' run "" status
    check "a change from never to '$v' wipes the key from the disk, and the vault is locked" "locked|absent|absent" \
        "$(jq -r .state <<< "$OUT" 2>&1)|$(is_there "$KEPT")|$(is_there "$SESSION")"
done
BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
BW_LOCK_ON=idle BW_STATUS='{"status":"unauthenticated"}' run "" status
check "  even where bw says signed out, and status reads no session" "unauthenticated|absent" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(is_there "$KEPT")"
BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
RUN_PATH="$SYS" BW_LOCK_ON=idle run "" agent
check "  or the verb needs no bw, and there is none" "absent" "$(is_there "$KEPT")"
BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
BW_LOCK_ON=idle run "" version
check "  but version, which makes nothing, leaves it" "present" "$(is_there "$KEPT")"
BW_LOCK_ON=idle run "" lock
check "  and the overwrite before the unlink reaches the file" "absent" "$(is_there "$KEPT")"

# The state directory: XDG_STATE_HOME where it is absolute, ~/.local/state
# where it is relative or not given.
XS="$WORK/xdg-state"
rm -rf "$XS" "$H/.local/state/quickshell/bitwarden"
XDG_STATE_HOME="$XS" BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
check "XDG_STATE_HOME, an absolute path, is where the key is kept" "NEVERKEY|absent" \
    "$(key_of "$XS/quickshell/bitwarden/session")|$(is_there "$KEPT")"
XDG_STATE_HOME="$XS" BW_LOCK_ON=idle run "" status
check "  and wiped from" "absent" "$(is_there "$XS/quickshell/bitwarden/session")"
(cd "$WORK" && XDG_STATE_HOME="relative/state" BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock)
check "a relative XDG_STATE_HOME is no value, so ~/.local/state, and nothing under the directory it ran in" \
    "NEVERKEY|absent" "$(key_of "$KEPT")|$(is_there "$WORK/relative")"
BW_LOCK_ON=never run "" lock

# Nowhere to keep it: a state directory that cannot be made. bw gave a key,
# and the vault is said to stay locked rather than unlocked with nothing kept.
: > "$WORK/state-is-a-file"
XDG_STATE_HOME="$WORK/state-is-a-file" BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
check "where the state directory cannot be made, the unlock says the vault stays locked" \
    "locked|The vault unlocked, but there was nowhere to keep its key, so it stays locked.|absent" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(jq -r .message <<< "$OUT" 2>&1)|$(is_there "$SESSION")"
XDG_STATE_HOME="$WORK/state-is-a-file" BW_LOCK_ON=never BW_KEY=NEVERKEY run $'me@example.org\nhunter2\n\n\n' login
check "  and so does a sign-in" "locked|The vault unlocked, but there was nowhere to keep its key, so it stays locked." \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(jq -r .message <<< "$OUT" 2>&1)"
XDG_STATE_HOME="$WORK/state-is-a-file" BW_LOCK_ON=never BW_STATUS='{"status":"locked"}' BW_KEY=NEVERKEY \
    run $'user.1234\ns3cret\npw\n' apikey
check "  and one with the API key" "locked|The vault unlocked, but there was nowhere to keep its key, so it stays locked." \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(jq -r .message <<< "$OUT" 2>&1)"
session_for 3600
XDG_STATE_HOME="$WORK/state-is-a-file" BW_LOCK_ON=never BW_STATUS='{"status":"locked"}' run "" status
check "  and a runtime session it cannot move is left where it was, and read as locked" "locked|present" \
    "$(jq -r .state <<< "$OUT" 2>&1)|$(is_there "$SESSION")"
rm -f "$SESSION" "$WORK/state-is-a-file"

check "contract/lock-on.txt is the four words these cases ran, idle, the default, first" "idle screen restart never" \
    "$(grep -vE '^[[:space:]]*(#|$)' "$CONTRACT/lock-on.txt" | paste -sd' ' -)"

# ── the browser extension's first server ─────────────────────────────────────
#
# Its first server written where Firefox and Zen read an extension's managed
# storage, by the command's two verbs, in this suite's home, over the
# recording bw.
step "the browser extension's first server"
EXT_ID='{446900e4-71c2-419f-a6a7-df9c091e268b}'
EXT_MARK="Written by JayOS: the server of the Bitwarden popup, which the extension reads as it is first installed"
MAN="$H/.mozilla/managed-storage/$EXT_ID.json"
rm -rf "$H/.mozilla"
run "" server "https://vault.example.org"
check "a self-hosted server chosen in the popup is the extension's first server, under its own ID" \
    "$EXT_ID|storage|https://vault.example.org|644" \
    "$(jq -r '[.name, .type, .data.environment.base] | join("|")' "$MAN" 2>&1)|$(mode_of "$MAN")"
check "  with JayOS's mark, word for word, so a file an earlier install wrote is still this one's" \
    "$EXT_MARK" "$(jq -r .description "$MAN" 2>&1)"
check "and the popup's answer is the server's alone" "unauthenticated|https://vault.example.org" \
    "$(jq -r '[.state, .server] | join("|")' <<< "$OUT")"
ino=$(stat -c %i "$MAN")
run "" extension-server "https://vault.example.org/"
check "the same server again, a trailing slash aside: said, and the file not written" \
    "0|the extension already starts on https://vault.example.org wherever it is first installed|$ino" \
    "$ST|$OUT|$(stat -c %i "$MAN")"
run "" extension-server "https://vault.bitwarden.eu"
check "the EU cloud is written as its own address" \
    "the extension starts on https://vault.bitwarden.eu wherever it is first installed|https://vault.bitwarden.eu" \
    "$OUT|$(jq -r .data.environment.base "$MAN")"
run "" extension-server "https://vault.bitwarden.com"
check "bitwarden.com, the extension's own default: this file taken back" \
    "0|the extension's own default is bitwarden.com, so it needs no server from here|absent" "$ST|$OUT|$(is_there "$MAN")"
rm -rf "$H/.mozilla"
run "" extension-server ""
check "and with none there, ~/.mozilla is not made, which would move a new Firefox's profile" "absent" \
    "$(is_there "$H/.mozilla")"
BW_STATUS='{"status":"locked","serverUrl":"https://bw.example.net"}' run "" extension-server
check "no URL given: bw's own server, read by bw status" "https://bw.example.net|status" \
    "$(jq -r .data.environment.base "$MAN" 2>&1)|$(argv_of)"
BW_STATUS='{"status":"locked","serverUrl":null}' run "" extension-server
check "and the cloud's null takes it back" "absent" "$(is_there "$MAN")"
run "" extension-server 'javascript:alert(1)'
check "an address that is not one is refused, and nothing written" "1|not a server address: javascript:alert(1)|absent" \
    "$ST|$OUT|$(is_there "$MAN")"
mkdir -p "${MAN%/*}"
printf '{"name":"%s","type":"storage","data":{"environment":{"base":"https://theirs.example"}}}\n' "$EXT_ID" > "$MAN"
cp "$MAN" "$WORK/theirs.json"
run "" extension-server "https://vault.example.org"
SAID="$ST|$OUT"
run "" extension-server ""
check "a file of that name that is not this one: said, status 1, and kept through a server and the cloud" \
    "1|$MAN is not this package's, so it is left as it is|same" \
    "$SAID|$(cmp -s "$MAN" "$WORK/theirs.json" && echo same || echo changed)"
# What JayOS's own script wrote before the move, with the same mark: still
# this command's to take back.
jq -n --arg id "$EXT_ID" --arg d "$EXT_MARK" --arg u "https://old.example.org" \
    '{name: $id, description: $d, type: "storage", data: {environment: {base: $u}}}' > "$MAN"
run "" extension-server ""
check "one an earlier JayOS install wrote, by its mark, is taken back" "0|absent" "$ST|$(is_there "$MAN")"
rm -rf "$H/.mozilla"
BW_MANAGED_STORAGE="$WORK/managed" run "" extension-server "https://vault.example.org"
check "BW_MANAGED_STORAGE names another directory, and ~/.mozilla is left alone" \
    "https://vault.example.org|absent" \
    "$(jq -r .data.environment.base "$WORK/managed/$EXT_ID.json" 2>&1)|$(is_there "$H/.mozilla")"
RUN_PATH="$SYS" run "" extension-server
check "with no bw and no URL: nothing to give the extension, said, and exit 0" \
    "0|bw is not installed, so there is no server to give the extension" "$ST|$OUT"

# ── each kind of item ────────────────────────────────────────────────────────
#
# A card's number and code and an identity's email have no name of bw get's,
# and are read out of the item; a note's text is bw get notes. With no wl-copy
# on PATH the copy stops at the clipboard, after the value is read and before
# anything is forked, so "could not reach the clipboard" is a value found and
# "no number on that item" one that was not.
step "what each kind of item copies"
session_for 3600
NOWL="$(fake_without wl-copy wl-paste):$SYS"
copy_says() { # copy_says <item JSON> <id> <field> -> what the copy said on stderr
    RUN_PATH="$NOWL" BW_ITEM="$1" run "" copy "$2" "$3"
    printf '%s' "$ERRS"
}
NOCLIP="The clipboard did not take it. Is wl-clipboard installed?"
check "a card's number, read out of the item and found" "$NOCLIP|get item id-1" \
    "$(copy_says '{"type":3,"card":{"number":"4111111111111111"}}' id-1 number)|$(argv_of)"
check "and a card with no number says so" "That item has no number saved." \
    "$(copy_says '{"type":3,"card":{"code":"123"}}' id-1 number)"
check "a card's security code by its own path" "$NOCLIP" \
    "$(copy_says '{"type":3,"card":{"code":"123"}}' id-1 code)"
check "and a card with no code says so" "That item has no code saved." \
    "$(copy_says '{"type":3,"card":{"number":"4111111111111111"}}' id-1 code)"
check "a login has no card number" "That item has no number saved." "$(copy_says '{"type":1,"login":{}}' id-2 number)"
check "an identity's email is found" "$NOCLIP" \
    "$(copy_says '{"type":4,"identity":{"email":"jay@example.org"}}' id-3 email)"
RUN_PATH="$NOWL" BW_NOTES="the router's password is on the fridge" run "" copy id-4 notes
check "a note's text through bw get notes" "get notes id-4" "$(argv_of)"
check "and a field it does not know is refused" \
    "The field must be password, username, totp, notes, number, code, email, publickey or fingerprint." \
    "$(copy_says '{}' id-5 cvv)"
BW_VALUE=jay run "" copy id-6 username
check "a username through bw get username, copied and said" "username copied|get username id-6|jay" \
    "$OUT|$(argv_of)|$(cat "$CLIP/text__plain" 2>/dev/null)"

step "totp"
BW_VALUE=123456 run "" totp id-7
check "the code printed for display, from bw get totp, and exit 0" "123456|0|get totp id-7" "$OUT|$ST|$(argv_of)"
BW_VALUE="" run "" totp id-8
check "an item with none: bw's status, and nothing said" "1||" "$ST|$OUT|$ERRS"
rm -f "$SESSION"
BW_VALUE=123456 run "" totp id-7
check "a locked vault prints no code, and says to unlock it" "1|The vault has locked, so unlock it to go on.|" \
    "$ST|$ERRS|$OUT"

# bw lists archived items only under --archived (bitwarden/clients#16502,
# read), so list asks both and marks each by its archivedDate; archive and
# unarchive are bw archive item and bw restore item, under BW_NOINTERACTION,
# with bw's reason where it refuses.
step "archived items: listed apart, and archived and brought back through bw"
session_for 3600
ACTIVE='[{"id":"a-1","type":1,"name":"Bank","login":{"username":"me"}}]'
ARCHIVED='[{"id":"z-9","type":1,"name":"Old forum","archivedDate":"2026-11-01T00:00:00.000Z","login":{"username":"me"}}]'
BW_LIST="$ACTIVE" BW_ARCHIVED="$ARCHIVED" BW_LIST_MEET="$WORK/meet" run "" list
check "both lists are asked for, the vault's and the archive's" \
    "list items|list items --archived" "$(argv_of | tr '|' '\n' | LC_ALL=C sort | paste -sd '|' -)"
check "  at once, each started while the other ran" \
    "active met|archived met" "$(LC_ALL=C sort "$WORK/meet.log" 2>/dev/null | paste -sd '|' -)"
check "  and the archive's through a pipe, no file of it left beside the session" "" \
    "$(find "${SESSION%/*}" -type f ! -name session 2>/dev/null)"
check "and each item is in the list once, marked by its archivedDate" "a-1:false z-9:true" \
    "$(jq -r '[.[] | "\(.id):\(.archived)"] | join(" ")' <<< "$OUT")"
# Without Premium bw lists the vault again for --archived: no item is twice,
# and none is called archived.
BW_LIST="$ACTIVE" BW_ARCHIVED="$ACTIVE" run "" list
check "an archive answered with the vault's own items adds nothing, and archives nothing" "1 false" \
    "$(jq -r 'length' <<< "$OUT") $(jq -r '.[0].archived' <<< "$OUT")"
BW_LIST="$ACTIVE" BW_ARCHIVED_REFUSED=1 run "" list
check "a bw that does not know --archived still lists the vault" "a-1:false" \
    "$(jq -r '[.[] | "\(.id):\(.archived)"] | join(" ")' <<< "$OUT")"
BW_LIST="not json" BW_ARCHIVED="$ARCHIVED" run "" list
check "a vault list that does not parse is no list, whatever the archive says" "[]" "$OUT"
# A vault past 128 KiB, the most Linux takes as one argument: the two lists
# are joined on stdin, so a large vault lists whole.
jq -nc '[range(0; 1200) | {id: "big-\(.)", type: 1, name: ("item \(.) " + ("x" * 100))}]' > "$WORK/big.json"
BW_LIST_FILE="$WORK/big.json" BW_ARCHIVED="$ARCHIVED" run "" list
check "a vault of 1200 items, past one argument's 128 KiB, lists whole beside its archive" "1201" \
    "$(jq -r 'length' <<< "$OUT" 2>/dev/null)"
FULL='[{"id":"f-1","type":1,"name":"Mail","favorite":true,"folderId":"fold-1","login":{"username":"me@example.org","password":"pa55","totp":"otpauth://totp/x?secret=ABC","uris":[{"uri":"https://mail.example.org"},{"uri":"https://other.example.org"}]},"notes":"the notes"}]'
BW_LIST="$FULL" run "" list
check "a login: its name, username, first address, a TOTP's presence, kind, star and folder" \
    '{"id":"f-1","name":"Mail","username":"me@example.org","uri":"https://mail.example.org","totp":true,"type":1,"favorite":true,"archived":false,"folderId":"fold-1","publicKey":"","fingerprint":"","loaded":false,"allowed":false}' \
    "$(jq -c '.[0]' <<< "$OUT" 2>&1)"
check "  and none of its secrets: no password, no TOTP seed, no notes" "0|0|0" \
    "$(grep -c pa55 <<< "$OUT")|$(grep -c 'secret=ABC' <<< "$OUT")|$(grep -c 'the notes' <<< "$OUT")"

run "" archive a-1
check "archive is bw archive item, under BW_NOINTERACTION, and says archived" \
    "archived|archive item a-1|nointeraction=true" "$OUT|$(argv_of)|$(env_of | cut -d' ' -f1)"
run "" unarchive z-9
check "unarchive is bw restore item, and says unarchived" "unarchived|restore item z-9" "$OUT|$(argv_of)"
BW_ERR="Archiving items requires a premium membership." BW_RC=1 run "" archive a-1
check "a refusal is bw's own reason, and a failure" "Archiving items requires a premium membership.|1" "$ERRS|$ST"
BW_RC=1 run "" archive a-1
check "  and one with no reason says bw gave none" "bw did not say why|1" "$ERRS|$ST"
run "" archive 'a-1; rm -rf /'
check "an id that is not one is refused, and bw is not run" "usage: $(basename "$CLI") archive <id>|" "$ERRS|$(argv_of)"
# delete is bw delete item, to the vault's trash: never --permanent, which
# leaves nothing to bring back.
run "" delete a-1
check "delete is bw delete item, never --permanent, under BW_NOINTERACTION, and says deleted" \
    "deleted|delete item a-1|nointeraction=true" "$OUT|$(argv_of)|$(env_of | cut -d' ' -f1)"
BW_ERR="You do not have permission to delete this item." BW_RC=1 run "" delete a-1
check "  a refusal is bw's own reason, and a failure" "You do not have permission to delete this item.|1" "$ERRS|$ST"
run "" delete '../a-1'
check "  an id that is not one is refused, and bw is not run" "usage: $(basename "$CLI") delete <id>|" "$ERRS|$(argv_of)"
rm -f "$SESSION"
run "" archive a-1
check "a locked vault archives nothing" "1|" "$ST|$(argv_of)"
run "" delete a-1
check "  and deletes nothing" "1|" "$ST|$(argv_of)"
run "" list
check "and lists nothing" "[]|" "$OUT|$(argv_of)"

# ── an SSH key ───────────────────────────────────────────────────────────────
#
# A vault's SSH key items listed and copied, put into the session's agent,
# and taken out again when the vault locks. Run against a REAL ssh-agent with
# keys ssh-keygen makes here, over the recording bw, which hands back the item
# a case sets; and the stand-in ssh-add, which writes down its argv and runs
# the real one, so the private half can be shown to reach no argv.
step "an SSH key: its public half, and the session's agent"
if [[ -z "$REAL_SSH_ADD" || -z "$REAL_SSH_AGENT" || -z "$REAL_SSH_KEYGEN" ]]; then
    skip "the SSH key cases not exercised: no ssh-agent, ssh-add or ssh-keygen (openssh)"
else
    mkdir -p "$WORK/keys"
    "$REAL_SSH_KEYGEN" -q -t ed25519 -N '' -C 'vault@example.org' -f "$WORK/keys/vault"
    "$REAL_SSH_KEYGEN" -q -t ed25519 -N '' -C 'mine@example.org' -f "$WORK/keys/mine"
    VPUB=$(cat "$WORK/keys/vault.pub")
    VFP=$("$REAL_SSH_KEYGEN" -lf "$WORK/keys/vault.pub" | awk '{ print $2 }')
    SSH_ITEM=$(jq -nc --rawfile priv "$WORK/keys/vault" --arg pub "$VPUB" --arg fp "$VFP" \
        '{id: "ssh-1", type: 5, name: "Release key", sshKey: {privateKey: $priv, publicKey: $pub, keyFingerprint: $fp}}')
    SSH_LIST=$(jq -c '[.]' <<< "$SSH_ITEM")
    AGENT="$WORK/agent.sock"
    AGENT_PID=$("$REAL_SSH_AGENT" -a "$AGENT" -s | sed -n 's/^SSH_AGENT_PID=\([0-9]*\);.*/\1/p')
    SSH_RECORD="$RT/quickshell/bitwarden/ssh/ssh-1.pub"
    export BW_ITEM="$SSH_ITEM" BW_LIST="$SSH_LIST" SSH_AUTH_SOCK="$AGENT"
    in_agent() { SSH_AUTH_SOCK="$AGENT" "$REAL_SSH_ADD" -L 2>/dev/null | awk '{ print $3 }' | sort | paste -sd' ' -; }
    loaded_of() { run "" list; jq -r '.[0].loaded' <<< "$OUT" 2>/dev/null; }

    session_for 3600
    reset_clip
    run "" copy ssh-1 publickey
    check "the public half is copied, and plainly: no --sensitive, kept in history" \
        "publickey copied|$VPUB|absent" "$OUT|$(cat "$CLIP/text__plain" 2>/dev/null)|$(is_there "$CLIP/.sensitive")"
    run "" copy ssh-1 fingerprint
    check "and the fingerprint the same way" "fingerprint copied|$VFP" "$OUT|$(cat "$CLIP/text__plain" 2>/dev/null)"
    BW_CLIPBOARD_SECONDS=0 run "" copy ssh-1 publickey
    sleep 1
    check "  and neither is cleared, however soon a secret would be" "$VPUB" "$(cat "$CLIP/text__plain" 2>/dev/null)"
    run "" list
    check "the list carries its public half and fingerprint, and not its private one" \
        "$VPUB|$VFP|false|0" \
        "$(jq -r '.[0] | "\(.publicKey)|\(.fingerprint)|\(.loaded)"' <<< "$OUT")|$(grep -c 'PRIVATE KEY' <<< "$OUT")"

    : > "$SSHADD_LOG"
    run "" ssh-add ssh-1
    check "into the agent: added, and the agent holds it" "added|vault@example.org" "$OUT|$(in_agent)"
    check "with no lifetime, which the vault's later use could not extend, read from stdin" "ssh-add -q -" \
        "$(grep '^ssh-add -q' "$SSHADD_LOG")"
    check "and the private half in no argv, bw's or ssh-add's" "0" \
        "$(cat "$BW_LOG" "$SSHADD_LOG" "$ARGV_LOG" | grep -c 'PRIVATE KEY')"
    check "its public half kept, to name it to the agent at the lock" "$VPUB|600" \
        "$(cat "$SSH_RECORD" 2>/dev/null)|$(mode_of "$SSH_RECORD")"
    check "and the list says the agent holds it" "true" "$(loaded_of)"

    # A key somebody added by other means is not the vault's to take out.
    SSH_AUTH_SOCK="$AGENT" "$REAL_SSH_ADD" -q "$WORK/keys/mine"
    run "" lock
    check "locking the vault takes its key out of the agent, and only its key" "mine@example.org|absent" \
        "$(in_agent)|$(is_there "$SSH_RECORD")"

    session_for 3600
    run "" ssh-add ssh-1
    run "" ssh-remove ssh-1
    check "ssh-remove takes it out again" "removed|mine@example.org|absent" \
        "$OUT|$(in_agent)|$(is_there "$SSH_RECORD")"

    # A key pasted into the vault, as a copy through the clipboard leaves it:
    # the armour's last line with no newline after it, a Windows copy's
    # carriage returns, blank lines around it, its lines indented. OpenSSH
    # loaded none of them from stdin, and the item above, read whole from the
    # key's file, kept the newline that hid it. Each is run after a copy of
    # its public half, which is the row's first action and was how it was
    # met.
    VRAW=$(cat "$WORK/keys/vault")
    for form in "no final newline" "carriage returns" "blank lines around" "its lines indented"; do
        case "$form" in
            "no final newline")   pasted="$VRAW" ;;
            "carriage returns")   pasted=$(sed 's/$/\r/' "$WORK/keys/vault") ;;
            "blank lines around") pasted=$'\n\n'"$VRAW"$'\n\n' ;;
            "its lines indented") pasted=$(sed 's/^/  /' "$WORK/keys/vault") ;;
        esac
        BW_ITEM=$(jq -c --arg p "$pasted" '.sshKey.privateKey = $p' <<< "$SSH_ITEM")
        run "" copy ssh-1 publickey
        run "" ssh-add ssh-1
        check "a key pasted with $form goes into the agent, after a copy of its public half" \
            "added|mine@example.org vault@example.org" "$OUT|$(in_agent)"
        run "" ssh-remove ssh-1
    done
    BW_ITEM="$SSH_ITEM"
    unset VRAW pasted
    check "and the list says so" "false" "$(loaded_of)"
    run "" ssh-remove ssh-1
    check "a key the vault did not add: said, and exit 1" "1|The vault did not add that key." "$ST|$ERRS"
    run "" ssh-remove '../escape'
    check "  and an id that is not one is refused" "1|usage: $(basename "$CLI") ssh-remove <id>" "$ST|$ERRS"

    # No lifetime under any idle lock or setting: the key's time in the agent
    # is the locks', not a clock's.
    for v in 120 0 soon; do
        for on in idle screen restart; do
            session_for 3600
            : > "$SSHADD_LOG"
            BW_IDLE_LOCK="$v" BW_LOCK_ON="$on" run "" ssh-add ssh-1
            check "BW_IDLE_LOCK=$v, BW_LOCK_ON=$on: no lifetime" "added|ssh-add -q -" \
                "$OUT|$(grep '^ssh-add -q' "$SSHADD_LOG")"
            run "" ssh-remove ssh-1
        done
    done

    # Whether it may log in to this machine: its type and base64 found in
    # authorized_keys, which JayOS's sshd.sh writes.
    AK="$H/.ssh/authorized_keys"
    allowed_of() { run "" list; jq -r '.[0].allowed' <<< "$OUT" 2>/dev/null; }
    session_for 3600
    rm -f "$AK"
    check "no authorized_keys: the key may not log in here" "false" "$(allowed_of)"
    mkdir -p "${AK%/*}"
    printf '%s\n' "from=\"10.0.0.0/8\" $(cut -d' ' -f1,2 <<< "$VPUB") another comment" > "$AK"
    check "found by its type and base64, with options in front and another comment" "true" "$(allowed_of)"
    printf '# %s\n' "$(cut -d' ' -f1,2 <<< "$VPUB")" > "$AK"
    check "and not in a comment" "false" "$(allowed_of)"
    rm -f "$AK"
    printf '%s\n' "$(cut -d' ' -f1,2 <<< "$VPUB") elsewhere" > "$WORK/other_keys"
    SSHD_AUTHORIZED_KEYS="$WORK/other_keys" run "" list
    check "SSHD_AUTHORIZED_KEYS names another file to read" "true" "$(jq -r '.[0].allowed' <<< "$OUT" 2>/dev/null)"

    run "" ssh-add ssh-1
    session_for -5
    run "" list
    check "an idle expiry found on the next use locks the vault and leaves its key signing" \
        "mine@example.org vault@example.org|present|[]|absent" \
        "$(in_agent)|$(is_there "$SSH_RECORD")|$OUT|$(is_there "$SESSION")"
    run "" lock
    check "  until a lock, which still takes it out" "mine@example.org|absent" "$(in_agent)|$(is_there "$SSH_RECORD")"

    session_for 3600
    run "" ssh-add ssh-1
    BW_LOCK_ON=restart run "" lock --screen
    check "the screen's lock under restart leaves it signing" "mine@example.org vault@example.org|present" \
        "$(in_agent)|$(is_there "$SSH_RECORD")"
    BW_LOCK_ON=screen run "" lock --screen
    check "  and under screen takes it out" "mine@example.org|absent" "$(in_agent)|$(is_there "$SSH_RECORD")"
    BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
    BW_LOCK_ON=never run "" ssh-add ssh-1
    BW_LOCK_ON=never run "" lock --screen
    check "  and under never leaves it signing too" "mine@example.org vault@example.org|present" \
        "$(in_agent)|$(is_there "$SSH_RECORD")"
    BW_LOCK_ON=never run "" lock
    check "  until the vault's own Lock, which takes it out with the key on the disk" "mine@example.org|absent|absent" \
        "$(in_agent)|$(is_there "$SSH_RECORD")|$(is_there "$KEPT")"

    session_for 3600
    run "" ssh-add ssh-1
    run "" logout
    check "and so does logging out" "mine@example.org|absent" "$(in_agent)|$(is_there "$SSH_RECORD")"

    # The agent the shell may not have been started with: systemd's.
    session_for 3600
    SSH_AUTH_SOCK='' SYSTEMD_SOCK="$AGENT" run "" ssh-add ssh-1
    check "with no SSH_AUTH_SOCK of its own it finds the session's through systemd" \
        "added|mine@example.org vault@example.org" "$OUT|$(in_agent)"
    SSH_AUTH_SOCK='' SYSTEMD_SOCK="$AGENT" run "" lock
    check "  and the lock finds it there too" "mine@example.org" "$(in_agent)"

    # gcr's own socket in the runtime directory, the last place it looks.
    mkdir -p "$RT/gcr"
    ln -s "$AGENT" "$RT/gcr/ssh"
    session_for 3600
    SSH_AUTH_SOCK='' run "" ssh-add ssh-1
    check "with neither, gcr's socket in the runtime directory" "added|mine@example.org vault@example.org" \
        "$OUT|$(in_agent)"
    SSH_AUTH_SOCK='' run "" agent
    check "  which agent finds as ssh-add does" '{"agent":true}' "$OUT"
    SSH_AUTH_SOCK='' run "" lock
    rm -rf "$RT/gcr"

    session_for 3600
    SSH_AUTH_SOCK='' run "" ssh-add ssh-1
    check "with no agent anywhere it says so, how to start one, and adds nothing" \
        "No SSH agent is running in this session, so start one with: systemctl --user enable --now gcr-ssh-agent.socket.|mine@example.org" \
        "$ERRS|$(in_agent)"
    SSH_AUTH_SOCK='' RUN_PATH="$(fake_without systemctl):$SYS" run "" ssh-add ssh-1
    check "  and the same with no systemctl at all" "No SSH agent is running in this session, so start one with: systemctl --user enable --now gcr-ssh-agent.socket." \
        "$ERRS"
    SSH_AUTH_SOCK='' run "" agent
    check "where agent says there is none" '{"agent":false}' "$OUT"
    run "" agent
    check "  and with one, that there is" '{"agent":true}' "$OUT"
    RUN_PATH="$(fake_without ssh-add):$SYS" run "" ssh-add ssh-1
    check "with no ssh-add: said, with the package that brings it" \
        "1|ssh-add is not installed, and it comes with openssh (pacman -S openssh)." "$ST|$ERRS"
    BW_ITEM='{"id":"ssh-2","type":1,"login":{}}' run "" ssh-add ssh-2
    check "a login is not an SSH key" "That item is not an SSH key." "$ERRS"
    # A key the agent will not take: ssh-add's own reason, which the popup
    # once said nothing of, after what failed -- and none of the key.
    BW_ITEM="$(jq -c '.sshKey.privateKey = "-----BEGIN OPENSSH PRIVATE KEY-----\nbm90IGEga2V5\n-----END OPENSSH PRIVATE KEY-----\n"' <<< "$SSH_ITEM")" \
        run "" ssh-add ssh-1
    check "a key the agent refuses says ssh-add's reason, and adds nothing" \
        "The key would not load: |ssh-add's|0|mine@example.org|absent" \
        "${ERRS%%: *}: |$([[ "${ERRS#*: }" == *"(stdin)"* ]] && echo "ssh-add's" || printf '%s' "${ERRS#*: }")|$(grep -c 'bm90IGEga2V5' <<< "$ERRS")|$(in_agent)|$(is_there "$SSH_RECORD")"
    run "" ssh-add '../escape'
    check "an id that is not one is refused before bw" "usage: $(basename "$CLI") ssh-add <id>|" "$ERRS|$(argv_of)"
    rm -f "$SESSION"
    run "" ssh-add ssh-1
    check "and a locked vault adds nothing, and says to unlock it" \
        "The vault has locked, so unlock it to go on.|mine@example.org" "$ERRS|$(in_agent)"

    kill "$AGENT_PID" 2>/dev/null
    AGENT_PID=""
    unset BW_ITEM BW_LIST SSH_AUTH_SOCK
fi

# ── with no bw ───────────────────────────────────────────────────────────────
step "with no bw"
MISSING='{"installed":false,"state":"missing","message":"The Bitwarden CLI (bw) is not installed."}'
session_for 3600
for verb in status login apikey server logout unlock; do
    RUN_PATH="$SYS" run $'a\nb\nc\n' "$verb"
    check "$verb answers that bw is missing" "$MISSING|0" "$OUT|$ST"
done
RUN_PATH="$SYS" run "" lock
check "lock still answers locked, and the session is gone" '{"installed":true,"state":"locked"}|absent' \
    "$OUT|$(is_there "$SESSION")"
session_for 3600
RUN_PATH="$SYS" run "" list
check "list answers an empty list" "[]|0" "$OUT|$ST"
for verb in copy totp sync archive unarchive delete ssh-add; do
    RUN_PATH="$SYS" run "" "$verb" id-1 password
    check "$verb exits 1 and says nothing" "1||" "$ST|$OUT|$ERRS"
done
RUN_PATH="$SYS" run "" agent
check "agent needs no bw" '{"agent":false}' "$OUT"
RUN_PATH="$SYS" run "" ssh-remove id-1
check "nor does ssh-remove" "1|The vault did not add that key." "$ST|$ERRS"
RUN_PATH="$SYS" run "" version
check "nor version" "0|$(sed -n 's/^VERSION_TEXT=//p' "$CLI")" "$ST|$OUT"
rm -f "$SESSION"

# ── version and the usage ────────────────────────────────────────────────────
step "version and the usage"
run "" version
check "version prints MAJOR.MINOR.PATCH, and exits 0" "yes|0|" \
    "$([[ "$OUT" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] && echo yes || echo "$OUT")|$ST|$ERRS"
run "" frobnicate
check "a verb it does not have: the usage on stderr, naming contract/verbs.txt's verbs in order, and exit 1" \
    "1||usage: $(basename "$CLI") $(grep -vE '^[[:space:]]*(#|$)' "$CONTRACT/verbs.txt" | paste -sd'|' -)" \
    "$ST|$OUT|$ERRS"

# ── stdout is only ever the answer ───────────────────────────────────────────
#
# Every verb whose stdout the shell parses answers one JSON document and
# nothing else, in each state the cases above reached: a diagnostic on stdout
# is a popup that draws nothing.
step "stdout is only ever the answer"
check "every answer of status, login, apikey, server, logout, unlock, lock, list and agent above was one JSON document" "" \
    "$(cut -f2- "$WORK/corpus" | while IFS= read -r line; do
           [[ "$(jq -s length <<< "$line" 2>/dev/null)" == 1 ]] || printf '%s ' "$line"
       done)"
check "  and there were answers of every one of them to read" "agent apikey list lock login logout server status unlock" \
    "$(cut -f1 "$WORK/corpus" | sort -u | paste -sd' ' -)"

# ── the contract, as run ─────────────────────────────────────────────────────
#
# tools/contract.sh reads the code for contract/'s lists; this reads what the
# command printed in every case above, so that a key the code prints from a
# place the generator does not read is found too.
step "what JayOS may read, as run"
contract_list() { grep -vE '^[[:space:]]*(#|$)' "$CONTRACT/$1"; }
check "the keys of status's and the other JSON verbs' objects are status-keys.txt's, every one of them" \
    "$(contract_list status-keys.txt | sort | paste -sd' ' -)" \
    "$(grep -vE $'^(list|agent)\t' "$WORK/corpus" | cut -f2- | jq -r 'keys_unsorted[]' 2>/dev/null | sort -u | paste -sd' ' -)"
check "every item list printed has item-keys.txt's keys, in its order" \
    "$(contract_list item-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^list\t' "$WORK/corpus" | cut -f2- | jq -c '.[] | keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
check "agent's object has agent-keys.txt's" "$(contract_list agent-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^agent\t' "$WORK/corpus" | cut -f2- | jq -r 'keys_unsorted[]' 2>/dev/null | sort -u | paste -sd' ' -)"
check "state is one of contract/README.md's words, or bw's own passed through" \
    "locked migrating missing unauthenticated unknown unlocked" \
    "$(grep -vE $'^(list|agent)\t' "$WORK/corpus" | cut -f2- | jq -r '.state' 2>/dev/null | sort -u | paste -sd' ' -)"
check "and reason is choose or twofactor, from login alone" "login choose|login twofactor" \
    "$(while IFS=$'\t' read -r verb line; do
           r=$(jq -r '.reason // empty' <<< "$line" 2>/dev/null)
           [[ -n "$r" ]] && printf '%s %s\n' "$verb" "$r"
       done < "$WORK/corpus" | sort -u | paste -sd'|' -)"
check "installed is false with missing alone" "false missing" \
    "$(grep -vE $'^(list|agent)\t' "$WORK/corpus" | cut -f2- | jq -r 'select(.installed == false) | "false \(.state)"' 2>/dev/null | sort -u | paste -sd'|' -)"

echo
SKIPPED=""
(( SKIP > 0 )) && SKIPPED=", $SKIP not exercised"
if (( FAIL > 0 )); then
    printf '  \033[31m%d passed, %d failed%s\033[0m\n' "$PASS" "$FAIL" "$SKIPPED"
    exit 1
fi
printf '  \033[32m%d passed%s\033[0m\n' "$PASS" "$SKIPPED"
exit 0
