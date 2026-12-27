#!/usr/bin/env bash
#
# jayos-bitwarden, the command: every verb run against stand-ins for bw, bws,
# secret-tool, the clipboard and its history, in a home and a runtime
# directory of the suite's own, the SSH verbs against a real ssh-agent the
# suite starts, and ssh-create and ssh-import against the real ssh-keygen.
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
# NO CASE REACHES A REAL VAULT, CLIPBOARD, AGENT, SECRETS MANAGER OR
# KEYRING. The command runs under a PATH made of the machine's own, directory
# by directory in PATH's order, with bw, wl-copy, wl-paste, cliphist,
# ssh-add, ssh-agent, systemctl, ssh-keygen, bws and secret-tool left out,
# and the stand-ins in a directory of the suite's own ahead of it. systemctl
# is left out with the rest because the command asks systemd's user manager
# for SSH_AUTH_SOCK, which on a desktop names the person's own agent, and
# secret-tool because it would reach the person's own keyring. Every run
# names a runtime directory, and a logind directory, of the suite's own, so
# that no case reaches /run/user/$EUID either. The real programs the SSH
# cases run are an ssh-agent started here on a socket in this suite's
# directory, through a stand-in ssh-add that writes down its argv and runs
# the real one, and ssh-keygen, through a stand-in that does the same.
#
# NO SECRET IN AN ARGV. Every stand-in writes its argv to one log, and the
# cases look there for each secret they hand the command -- a password, a
# hidden field, a private key, a token, a Secrets Manager value -- and find
# none, where bw encode's, secret-tool's and the item's own stdin carry them.
#
# JAYOS_BITWARDEN_CLI names the command to run, src/jayos-bitwarden unless set:
# packaging/steps.sh's check names the one it is about to package.

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CLI="${JAYOS_BITWARDEN_CLI:-$ROOT/src/jayos-bitwarden}"
CONTRACT="$ROOT/contract"

[[ -r "$CLI" ]] || { echo "  test-cli not exercised: cannot read $CLI" >&2; exit 2; }
for f in verbs.txt status-keys.txt item-keys.txt agent-keys.txt item-detail-keys.txt totp-keys.txt sm-status-keys.txt sm-item-keys.txt \
         folder-keys.txt organization-keys.txt collection-keys.txt send-keys.txt trash-keys.txt send-made-keys.txt \
         send-received-keys.txt suggest-ask-keys.txt suggest-keys.txt suggest-words.txt; do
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
       XDG_STATE_HOME BW_LIST_MEET BW_SERVER BW_GENERATED BW_NO_TEMPLATES BW_SM_SERVER
       BWS_PROJECTS BWS_SECRETS BWS_ERR BWS_RC BWS_GOOD_TOKEN BWS_ORGLESS BWS_SERVER_URL BWS_ACCESS_TOKEN
       SM_TOKEN_GIVEN SM_SERVER KEY_DIR SECRET_DENY SMH_ERR SMH_OUT SM_HELPER
       BW_LIVE_KEY BW_PIN_AFTER_RESTART BW_FACE BW_FACE_SERVICE FACE_SAYS FACE_RING_DENY BW_TRASH BW_FOLDERS
       BW_ORGS BW_COLLECTIONS BW_SENDS BW_SEND BW_SEND_ACCESS BW_SEND_PASSWORD_IS BW_SEND_PASSWORD
       XDG_DOWNLOAD_DIR UNLOCK_HELPER SAVE_DIR BW_OFFLINE_KEYS CURL_SAYS REACH UPLOAD_WHY UPLOADED LEFT
       http_proxy https_proxy HTTPS_PROXY ALL_PROXY no_proxy BW_VAULT BW_VAULT_UNREAD
       NODE_OPTIONS BW_NODE BW_LEFT XDG_CONFIG_HOME BITWARDENCLI_APPDATA_DIR SUGGEST_HELPER SUGGEST_RC
       DBUS_SESSION_BUS_ADDRESS BW_MASTER_IS BW_SESSION AGAIN AGAIN_DIR CODE PERIOD DIGITS MASTER_GIVEN
       NODE_REQUIRE BW_ITEM_REFUSED FILL_HELPER FILL_SOCKET FILL_GREETS BW_SYNC_FAILS
       BW_CLEANEXIT BW_QUIET BW_RESPONSE BW_PRETTY BW_RAW BW_SERVE BITWARDENCLI_DEBUG)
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
# The four keys every status-shaped answer ends with, as they are with no PIN
# set and no face held: A PIN OR A FACE's cases below set them.
HELD=',"pinSet":false,"pin":false,"pinTries":5,"face":false'
# The three status puts after server from 1.5.0, as they are with the server
# reached, no key held and no offline key: OFFLINE's cases below set them.
REACHED=',"offline":false,"pendingKeys":0,"offlineKey":"none"'
# contract_list <file>: a contract file's list, its header left out.
contract_list() { grep -vE '^[[:space:]]*(#|$)' "$CONTRACT/$1"; }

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

LEFT_OUT=(bw wl-copy wl-paste cliphist ssh-add ssh-agent systemctl ssh-keygen bws secret-tool curl)
SYS=$(machine_path "$WORK/sys" "${LEFT_OUT[@]}")
SYS_NOJQ=$(machine_path "$WORK/sys-nojq" "${LEFT_OUT[@]}" jq)

# ── the stand-ins ────────────────────────────────────────────────────────────
FAKE="$WORK/fake"
mkdir -p "$FAKE"
export BW_LOG="$WORK/bw.log" ARGV_LOG="$WORK/argv.log" SSHADD_LOG="$WORK/ssh-add.log" SLEEP_LOG="$WORK/sleep.log"
export CLIP="$WORK/clip" HIST="$WORK/hist"
# What bw encode, bw create item and bw edit item were handed on stdin, and
# what bws and secret-tool were run with; the keyring, a file holding the one
# secret secret-tool keeps.
export STDIN_LOG="$WORK/stdin.log" MADE="$WORK/made.json" EDITED="$WORK/edited.json"
export BWS_LOG="$WORK/bws.log" KEYRING="$WORK/keyring" KEYGEN_LOG="$WORK/ssh-keygen.log" SMH_LOG="$WORK/sm-helper.log"
# What the unlock helper was handed, and the stand-in keyring a face's key is
# kept in; and every probe of a server, with its argv and the proxy its
# environment held.
export SUGGEST_LOG="$WORK/suggest.log" FILL_LOG="$WORK/fill.log" UNLOCK_LOG="$WORK/unlock.log" FACE_RING="$WORK/face-ring" CURL_LOG="$WORK/curl.log"
: > "$ARGV_LOG"
: > "$STDIN_LOG"

# bw: writes down its argv, and whether its environment held BW_NOINTERACTION,
# a master password, the API key and a session, then answers what the case
# says, as bw answers under BW_NOINTERACTION (login.command.ts and
# unlock.command.ts in bitwarden/clients, read). The file --passwordfile names
# is read for its first line, as NodeUtils.readFirstLine reads it, and written
# down with whether it was a pipe. BW_MASTER_IS, where a case names it, is the
# account's master password, which an unlock then holds what it read to, and
# says what the data directory it was given holds: a copy, where a master
# password is asked for again. With BW_CLEANEXIT it ends with 0 whatever it
# refused, as bw does (processResponse in bw's bundle at 2026.2.0, read), and
# it writes down which of bw's switches it was started with.
#
# The entry is written in one write: list and totp-now run two bw at once,
# and an entry written a piece at a time was interleaved with the other's,
# so that neither line read as an argv.
cat > "$FAKE/bw" <<'STUB'
#!/usr/bin/env bash
trap '[[ -z "${BW_CLEANEXIT:-}" ]] || exit 0' EXIT
switches=""
for word in BW_CLEANEXIT BW_QUIET BW_RESPONSE BW_PRETTY BW_RAW BW_SERVE BITWARDENCLI_DEBUG; do
    [[ -z "${!word+set}" ]] || switches+=" $word"
done
typed="" before=""
for word in "$@"; do
    if [[ "$before" == --passwordfile ]]; then
        kind=file; [[ -p "$word" ]] && kind=pipe
        IFS= read -r typed < "$word"
        typed="$kind $typed"
    fi
    before="$word"
done
entry=$(printf 'argv:'; printf ' %s' "$@"; printf '\n'
        printf 'env: nointeraction=%s master=%s id=%s secret=%s\n' \
            "${BW_NOINTERACTION:-}" "${BW_MASTER:-}" "${BW_CLIENTID:-}" "${BW_CLIENTSECRET:-}"
        [[ -z "$typed" ]] || printf 'typed: %s\n' "$typed"
        [[ -z "$switches" ]] || printf 'switches:%s\n' "$switches"
        printf 'session: %s' "${BW_SESSION:-}")
printf '%s\n' "$entry" >> "$BW_LOG"
printf 'bw %s\n' "$*" >> "$ARGV_LOG"
# BW_VAULT, where a case names one, is a vault of several items, a file each
# named by its id: get item reads one, list items lists them all, create
# item adds one under a new id and delete item takes one away, so that what
# one verb made the next can read, as the offline cases need.
if [[ -n "${BW_VAULT:-}" ]]; then
    case "$1 ${2:-}" in
        "get item")
            # BW_VAULT_UNREAD: an SSH key just made that bw does not give back,
            # as a request that reached the server and a cache not yet
            # written would leave it.
            [[ -n "${BW_VAULT_UNREAD:-}" && "${3:-}" == made-* ]] \
                && [[ "$(jq -r .type "$BW_VAULT/$3.json" 2>/dev/null)" == 5 ]] && { echo "Not found." >&2; exit 1; }
            [[ -f "$BW_VAULT/${3:-}.json" ]] || { echo "Not found." >&2; exit 1; }
            cat "$BW_VAULT/$3.json"; exit 0 ;;
        "list items")
            [[ "${3:-}" == --archived || "${3:-}" == --trash ]] && { echo '[]'; exit 0; }
            shopt -s nullglob; files=("$BW_VAULT"/*.json)
            if (( ${#files[@]} )); then jq -cs . "${files[@]}"; else echo '[]'; fi; exit 0 ;;
        "create item")
            in=$(cat)
            printf 'create: %s\n' "$in" >> "$STDIN_LOG"
            [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
            json=$(printf '%s' "$in" | base64 -d 2>/dev/null) || { echo "Error parsing the encoded request data." >&2; exit 1; }
            n=$(( $(find "$BW_VAULT" -name '*.json' | wc -l) + 1 ))
            while [[ -e "$BW_VAULT/made-$n.json" ]]; do n=$((n + 1)); done
            printf '%s' "$json" | jq -c --arg id "made-$n" '. + {id: $id, object: "item"}' > "$BW_VAULT/made-$n.json"
            cat "$BW_VAULT/made-$n.json"; exit 0 ;;
        "delete item")
            [[ -f "$BW_VAULT/${3:-}.json" ]] || { echo "Not found." >&2; exit 1; }
            rm -f "$BW_VAULT/$3.json"; exit 0 ;;
    esac
fi
case "$1 ${2:-}" in
    "status "*)       printf '%s' "${BW_STATUS:-}"; exit 0 ;;
    "login --apikey") [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2; exit "${BW_RC:-0}" ;;
    "unlock --check") # Whether the session key in its environment opens the
                      # vault: BW_LIVE_KEY is the one bw's data was last
                      # unlocked with, as unlock --check reads it (program.ts).
                      [[ -n "${BW_SESSION:-}" && "${BW_SESSION:-}" == "${BW_LIVE_KEY:-}" ]] \
                          && { echo "Vault is unlocked!"; exit 0; }
                      echo "Vault is locked." >&2; exit 1 ;;
    "login "*|"unlock "*)
                      if [[ -n "${BW_MASTER_IS:-}" ]]; then
                          at=${BITWARDENCLI_APPDATA_DIR:-none}
                          { printf 'alone: %s %s %s\n' "$(stat -c %a "$at")" "$(stat -c %a "$at/data.json")" \
                                "$(jq -c 'keys' "$at/data.json")"
                            printf 'alone at: %s\n' "$at"
                            printf 'alone proxies: %s %s\n' "${http_proxy:-none}" "${https_proxy:-none}"; } >> "$BW_LOG" 2>&1
                          [[ -z "${BW_ERR:-}" ]] || { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                          if [[ "$typed" != "pipe $BW_MASTER_IS" ]]; then
                              printf '%s\n\n%s\n' "ERROR bitwarden_crypto::keys::master_key: error=The decryption operation failed" \
                                  "The provided key is not the expected type" >&2
                              exit 1
                          fi
                          printf 'A-NEW-KEY'; exit 0
                      fi
                      [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2
                      printf '%s' "${BW_KEY:-}"; exit "${BW_RC:-0}" ;;
    "lock "*)         if [[ -n "${BW_LOCK_SEES:-}" ]]; then
                          if [[ -e "$BW_LOCK_SEES" ]]; then echo "lock saw: the session"; else echo "lock saw: no session"; fi >> "$BW_LOG"
                      fi
                      exit 0 ;;
    "logout "*)       exit 0 ;;
    "sync "*)         # BW_SYNC_FAILS, for a sync after a sign-in that did not fail.
                      [[ -z "${BW_SYNC_FAILS:-}" ]] || { echo "Syncing failed: no answer."; echo "no answer" >&2; exit 1; }
                      [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2; exit "${BW_RC:-0}" ;;
    "config server")  # With no address, the server bw is set to, as getOrSetServer
                      # says it: bitwarden.com where none is set.
                      [[ -z "${3:-}" ]] && { printf '%s\n' "${BW_SERVER:-https://bitwarden.com}"; exit 0; }
                      [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR"; exit 1; }
                      printf 'Saved setting `config`.\n'; exit 0 ;;
    "get template")   # bw's own templates, example values and all, as
                      # CipherExport.template() and its kinds' make them.
                      [[ -n "${BW_NO_TEMPLATES:-}" ]] && { echo "Not found." >&2; exit 1; }
                      case "${3:-}" in
                          item) printf '%s\n' '{"passwordHistory":[],"revisionDate":null,"creationDate":null,"deletedDate":null,"archivedDate":null,"organizationId":null,"collectionIds":null,"folderId":null,"type":1,"name":"Item name","notes":"Some notes about this item.","favorite":false,"fields":[],"login":null,"secureNote":null,"card":null,"identity":null,"sshKey":null,"reprompt":0}' ;;
                          item.login) printf '%s\n' '{"uris":[],"username":"jdoe","password":"myp@ssword123","totp":"JBSWY3DPEHPK3PXP","fido2Credentials":[]}' ;;
                          item.securenote) printf '%s\n' '{"type":0}' ;;
                          item.card) printf '%s\n' '{"cardholderName":"John Doe","brand":"visa","number":"4242424242424242","expMonth":"04","expYear":"2023","code":"123"}' ;;
                          item.identity) printf '%s\n' '{"title":"Mr","firstName":"John","middleName":"William","lastName":"Doe","address1":"123 Any St","address2":"Apt #123","address3":null,"city":"New York","state":"NY","postalCode":"10001","country":"US","company":"Acme Inc.","email":"john@company.com","phone":"5555551234","ssn":"000-123-4567","username":"jdoe","passportNumber":"US-123456789","licenseNumber":"D123-12-123-12333"}' ;;
                          *) echo "Unknown template object." >&2; exit 1 ;;
                      esac
                      exit 0 ;;
    "encode "*)       # Base 64 of stdin, as EncodeCommand writes it, with the
                      # line processResponse puts after it.
                      in=$(cat; printf .); in=${in%.}
                      printf 'encode: %s\n' "$in" >> "$STDIN_LOG"
                      printf '%s' "$in" | base64 -w0; printf '\n'; exit 0 ;;
    "create item"|"edit item")
                      # The encoded JSON on stdin, decoded and kept; the answer
                      # is the whole item, secrets and all, as bw's is.
                      in=$(cat)
                      printf '%s: %s\n' "$1" "$in" >> "$STDIN_LOG"
                      [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit "${BW_RC:-1}"; }
                      json=$(printf '%s' "$in" | base64 -d 2>/dev/null) || { echo "Error parsing the encoded request data." >&2; exit 1; }
                      if [[ "$1" == create ]]; then
                          printf '%s\n' "$json" > "$MADE"
                          printf '%s' "$json" | jq -c '. + {id: "new-1", object: "item"}'
                      else
                          printf '%s\n' "$json" > "$EDITED"
                          printf '%s' "$json" | jq -c '. + {object: "item"}'
                      fi
                      exit 0 ;;
    "generate"*)      [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2
                      printf '%s\n' "${BW_GENERATED-Gen3rated-Pa55word}"; exit "${BW_RC:-0}" ;;
    "get item")       [[ -z "${BW_ITEM_REFUSED:-}" ]] || { echo "Not found." >&2; exit 1; }
                      # No item and a reason: bw's "Not found.", as bw says it.
                      [[ -z "${BW_ITEM:-}" && -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                      # A case that gives a value and no item means the login,
                      # or the note, that holds it.
                      if [[ -z "${BW_ITEM:-}" && -n "${BW_VALUE:-}${BW_NOTES:-}" ]]; then
                          printf '%s\n%s' "${BW_NOTES:-}" "${BW_VALUE:-}" | jq -Rsc 'split("\n")
                              | {id: "id", type: 1, notes: .[0], login: {username: .[1], password: .[1], totp: "JBSWY3DPEHPK3PXP"}, reprompt: 0}'
                          exit 0
                      fi
                      printf '%s' "${BW_ITEM:-}"; exit 0 ;;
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
                      if [[ "${3:-}" == --trash ]]; then
                          [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                          printf '%s' "${BW_TRASH:-[]}"; exit 0
                      fi
                      if [[ "${3:-}" == --archived ]]; then
                          [[ -n "${BW_ARCHIVED_REFUSED:-}" ]] && { echo "error: unknown option '--archived'" >&2; exit 1; }
                          printf '%s' "${BW_ARCHIVED:-[]}"; exit 0
                      fi
                      # A list too long for one variable comes in a file.
                      [[ -n "${BW_LIST_FILE:-}" ]] && { cat "$BW_LIST_FILE"; exit 0; }
                      printf '%s' "${BW_LIST:-[]}"; exit 0 ;;
    "archive item"|"restore item"|"delete item"|"delete folder"|"delete attachment")
                      [[ -n "${BW_ERR:-}" ]] && printf '%s\n' "$BW_ERR" >&2; exit "${BW_RC:-0}" ;;
    "list folders")   printf '%s' "${BW_FOLDERS:-[]}"; exit 0 ;;
    "list organizations")
                      printf '%s' "${BW_ORGS:-[]}"; exit 0 ;;
    "list collections")
                      [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                      printf '%s' "${BW_COLLECTIONS:-[]}"; exit 0 ;;
    "create folder"|"edit folder"|"edit item-collections"|"move "*)
                      # Encoded JSON on stdin, decoded and kept; a folder's
                      # answer is the folder, and the others' the whole item.
                      in=$(cat)
                      json=$(printf '%s' "$in" | base64 -d 2>/dev/null) || { echo "Error parsing the encoded request data." >&2; exit 1; }
                      printf '%s %s: %s\n' "$1" "$2" "$json" >> "$STDIN_LOG"
                      [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                      case "$1 $2" in
                          "create folder") printf '%s' "$json" | jq -c '. + {object: "folder", id: "fold-new"}' ;;
                          "edit folder") printf '%s' "$json" | jq -c --arg id "$3" '. + {object: "folder", id: $id}' ;;
                          *) printf '%s\n' "${BW_ITEM:-{\"id\":\"i-1\"}}" ;;
                      esac
                      exit 0 ;;
    "create attachment")
                      # The item, with the file it was given attached, as
                      # createAttachment answers.
                      [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                      printf '%s' "${BW_ITEM:-{\}}" | jq -c '.attachments = ((.attachments // []) + [{id: "att-new", fileName: "new.txt", size: "5", sizeName: "5 Bytes"}])'
                      exit 0 ;;
    "get attachment") # Written where --output says, 0600, as saveFile writes it.
                      [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                      out=""
                      while (( $# )); do [[ "$1" == --output ]] && { out=$2; shift; }; shift; done
                      [[ -n "$out" ]] || exit 1
                      ( umask 077; printf 'ATTACHED-BYTES' > "$out" )
                      echo "Saved $out"; exit 0 ;;
    "send list")      printf '%s' "${BW_SENDS:-[]}"; exit 0 ;;
    "send get")       [[ -n "${BW_SEND:-}" ]] || { echo "Not found." >&2; exit 1; }
                      printf '%s' "$BW_SEND"; exit 0 ;;
    "send create"|"send edit")
                      in=$(cat)
                      json=$(printf '%s' "$in" | base64 -d 2>/dev/null) || { echo "Error parsing the encoded request data." >&2; exit 1; }
                      printf '%s %s: %s\n' "$1" "$2" "$json" >> "$STDIN_LOG"
                      [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }
                      if [[ "$2" == create ]]; then
                          printf '%s\n' "$json" > "$MADE"
                          printf '%s' "$json" | jq -c '. + {object: "send", id: "send-new", accessId: "acc", accessUrl: "https://send.example.org/#acc/KEYPART", passwordSet: (.password != null)} | del(.password)'
                      else
                          printf '%s\n' "$json" > "$EDITED"
                          printf '%s' "$json" | jq -c '. + {accessUrl: "https://send.example.org/#acc/KEYPART"} | del(.password)'
                      fi
                      exit 0 ;;
    "send delete")    [[ -n "${BW_ERR:-}" ]] && { printf '%s\n' "$BW_ERR" >&2; exit 1; }; exit 0 ;;
    "send remove-password")
                      [[ -n "${BW_SEND:-}" ]] || { echo "Not found." >&2; exit 1; }
                      printf '%s' "$BW_SEND" | jq -c '.passwordSet = false'; exit 0 ;;
    "send receive")   # A Send of BW_SEND_ACCESS's, behind BW_SEND_PASSWORD_IS
                      # where it has a password, read as receive.command.ts
                      # reads one under BW_NOINTERACTION: none given is
                      # "Password required", a wrong one "Invalid password".
                      printf 'receive env: sendpw=%s nointeraction=%s\n' "${BW_SEND_PASSWORD:-}" "${BW_NOINTERACTION:-}" >> "$BW_LOG"
                      obj=0 out="" envname=""
                      shift 2; shift
                      while (( $# )); do
                          case "$1" in
                              --obj) obj=1 ;;
                              --output) out=$2; shift ;;
                              --passwordenv) envname=$2; shift ;;
                          esac
                          shift
                      done
                      given=""
                      [[ -n "$envname" ]] && given=${!envname:-}
                      if [[ -n "${BW_SEND_PASSWORD_IS:-}" ]]; then
                          [[ -n "$given" ]] || { echo "Password required" >&2; exit 1; }
                          [[ "$given" == "$BW_SEND_PASSWORD_IS" ]] || { echo "Invalid password" >&2; exit 1; }
                      fi
                      [[ -n "${BW_SEND_ACCESS:-}" ]] || { echo "Not found." >&2; exit 1; }
                      if (( obj )); then printf '%s' "$BW_SEND_ACCESS"; exit 0; fi
                      [[ -n "$out" ]] || exit 1
                      ( umask 077; printf 'SENT-FILE-BYTES' > "$out" ); echo "Saved $out"; exit 0 ;;
esac
exit 1
STUB

# curl, as the probe runs it (OFFLINE in the command): it writes down its
# argv and the proxy its environment held, then answers as CURL_SAYS says --
# online, the default, an HTTP status from the server; offline, curl's own
# "couldn't connect", with no status; hang, a server that never answers,
# which only the command's own bounds end; and refused, a proxy that refuses
# the tunnel, curl's 56 with the proxy's 403 and no server status.
cat > "$FAKE/curl" <<'STUB'
#!/usr/bin/env bash
{ printf 'argv:'; printf ' %s' "$@"; printf '\n'
  printf 'env: https_proxy=%s\n' "${https_proxy:-${HTTPS_PROXY:-}}"; } >> "$CURL_LOG"
printf 'curl %s\n' "$*" >> "$ARGV_LOG"
case "${CURL_SAYS:-online}" in
    online) printf '200'; exit 0 ;;
    notfound) printf '404'; exit 0 ;;
    offline) printf '000'; exit 7 ;;
    refused) printf '000'; exit 56 ;;
    hang) sleep 60; printf '000'; exit 28 ;;
esac
exit 2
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

# bws, as crates/bws at bws-v2.1.0 answers (read): its global options first,
# then project list, secret list -- every secret with its value -- secret get,
# edit and delete; a token it does not know refused as color-eyre lays a
# failure out, and one that names no organisation logged, with nothing
# printed and status 0. It writes down its argv and the token and server its
# environment held.
cat > "$FAKE/bws" <<'STUB'
#!/usr/bin/env bash
entry=$(printf 'argv:'; printf ' %s' "$@"; printf '\n'
        printf 'env: token=%s server=%s' "${BWS_ACCESS_TOKEN:-}" "${BWS_SERVER_URL:-}")
printf '%s\n' "$entry" >> "$BWS_LOG"
printf 'bws %s\n' "$*" >> "$ARGV_LOG"
while [[ "${1:-}" == --color || "${1:-}" == --output ]]; do shift 2; done
fail() { printf 'Error: \n   0: %s\n\nLocation:\n   crates/bws/src/main.rs:69\n' "$1" >&2; exit 1; }
[[ -n "${BWS_ACCESS_TOKEN:-}" ]] || fail "Missing access token"
[[ "$BWS_ACCESS_TOKEN" == "${BWS_GOOD_TOKEN:-0.good-token}" ]] || fail "Access token is not in a valid format"
if [[ -n "${BWS_ORGLESS:-}" ]]; then
    echo "[2026-12-15T00:00:00Z ERROR bws] Access token isn't associated to an organization." >&2
    exit 0
fi
[[ -n "${BWS_ERR:-}" ]] && fail "$BWS_ERR"
case "${1:-} ${2:-}" in
    "project list") printf '%s\n' "${BWS_PROJECTS:-[]}" ;;
    "secret list")  printf '%s\n' "${BWS_SECRETS:-[]}" ;;
    "secret get")   out=$(printf '%s' "${BWS_SECRETS:-[]}" | jq -c --arg id "${3:-}" '.[] | select(.id == $id)')
                    [[ -n "$out" ]] || fail "Resource not found."
                    printf '%s\n' "$out" ;;
    "secret edit")  out=$(printf '%s' "${BWS_SECRETS:-[]}" | jq -c --arg id "${3:-}" '.[] | select(.id == $id)')
                    [[ -n "$out" ]] || fail "Resource not found."
                    printf '%s\n' "$out" ;;
    "secret delete") printf '1 secret deleted successfully.\n' ;;
    *) fail "unexpected $*" ;;
esac
exit 0
STUB

# jayos-bitwarden-sm, this package's Secrets Manager helper, as sm/src/main.rs
# answers: the request on stdin, the token in BWS_ACCESS_TOKEN, and {"id"} on
# stdout, or one sentence on stderr and 1. It writes down its argv, the token
# and server it was handed and its stdin, and is found beside the command,
# never on PATH, so it lives in the command's laid-out tree below.
SM_STUB=$(cat <<'STUB'
#!/usr/bin/env bash
printf 'jayos-bitwarden-sm %s\n' "$*" >> "$ARGV_LOG"
{
    printf 'argv:'; printf ' %s' "$@"; printf '\n'
    printf 'env: token=%s server=%s\n' "${BWS_ACCESS_TOKEN:-}" "${BWS_SERVER_URL:-}"
    printf 'stdin: %s\n' "$(cat)"
} >> "$SMH_LOG"
[[ -n "${SMH_ERR:-}" ]] && { printf '%s\n' "$SMH_ERR" >&2; exit 1; }
[[ -n "${SMH_OUT+set}" ]] && { printf '%s\n' "$SMH_OUT"; exit 0; }
case "${1:-}" in
    create) printf '{"id":"s-new"}\n' ;;
    edit) printf '{"id":"%s"}\n' "${2:-}" ;;
    *) echo "usage: jayos-bitwarden-sm create | edit <id>" >&2; exit 1 ;;
esac
STUB
)

# jayos-bitwarden-unlock, the PIN's and the face's helper, as its src/main.rs
# answers, with none of its cryptography: the record holds the PIN, the
# sealed session the key, both in the clear, and the keyring is a file,
# FACE_RING, holding the key and its timeout, so that no case reaches the
# person's own keyring or camera. FACE_SAYS is what PAM answers: yes, no or
# noservice. It writes down its argv, and what came on its stdin, to
# UNLOCK_LOG. The cases further on run the real helper, where one is built,
# for everything but the face.
UNLOCK_STUB=$(cat <<'STUB'
#!/usr/bin/env bash
printf 'jayos-bitwarden-unlock %s\n' "$*" >> "$ARGV_LOG"
verb=${1:-}
case "$verb" in
    pin-set|seal|open|face-put) in=$(cat; printf .); in=${in%.} ;;
    *) in="" ;;
esac
printf '%s: %s\n' "$*" "$in" >> "$UNLOCK_LOG"
line=${in%%$'\n'*}
case "$verb" in
    pin-set)
        (( ${#line} >= 4 && ${#line} <= 64 )) || { echo "A PIN is 4 to 64 characters, none of them a control character." >&2; exit 2; }
        printf 'PIN:%s\n' "$line" > "$2"; rm -f "$3" ;;
    seal)
        [[ -f "$2" ]] || { echo "There is no PIN set." >&2; exit 3; }
        [[ -n "$in" ]] || exit 2
        printf 'sealed:%s' "$in" > "$3"; rm -f "$4" ;;
    open)
        [[ -f "$2" ]] || { echo "There is no PIN set." >&2; exit 3; }
        [[ -f "$3" ]] || { echo "There is no session sealed to the PIN." >&2; exit 4; }
        spent=$(cat "$4" 2>/dev/null || echo 0)
        (( spent >= $5 )) && { rm -f "$3"; exit 5; }
        echo $((spent + 1)) > "$4"
        if [[ "PIN:$line" != "$(cat "$2")" ]]; then
            (( spent + 1 >= $5 )) && { rm -f "$3"; echo "Too many wrong PINs, so the sealed session is wiped." >&2; exit 5; }
            echo "That is not the PIN." >&2; exit 6
        fi
        rm -f "$4"
        key=$(cat "$3"); printf '%s' "${key#sealed:}" ;;
    face-put)
        [[ -n "${FACE_RING_DENY:-}" ]] && { echo "The kernel's keyring did not take the key: Operation not permitted" >&2; exit 1; }
        printf '%s\n%s\n' "$in" "$2" > "$FACE_RING" ;;
    face-has)
        [[ -f "$FACE_RING" ]] || exit 8 ;;
    face-get)
        [[ -f "$FACE_RING" ]] || { echo "No key is held for a face, so unlock with the master password or the PIN once." >&2; exit 8; }
        case "${FACE_SAYS:-yes}" in
            no) echo "The face was not recognised." >&2; exit 9 ;;
            noservice) echo "/etc/pam.d/$2 is not there, so face unlock is not set up (jayos-hello's setup writes it)." >&2; exit 10 ;;
        esac
        head -n1 "$FACE_RING" | tr -d '\n' ;;
    face-drop)
        rm -f "$FACE_RING" ;;
    *) exit 2 ;;
esac
STUB
)

# The command as a package lays it out, so that it finds its helper where
# an installed one does: usr/bin/jayos-bitwarden, and the helper at
# usr/lib/jayos-bitwarden/. A copy, so the tree's command is never changed,
# and every case runs it.
LAID="$WORK/laid/usr"
install -Dm755 "$CLI" "$LAID/bin/jayos-bitwarden"
install -d "$LAID/lib/jayos-bitwarden"
printf '%s\n' "$SM_STUB" > "$LAID/lib/jayos-bitwarden/jayos-bitwarden-sm"
chmod 755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-sm"
printf '%s\n' "$UNLOCK_STUB" > "$LAID/lib/jayos-bitwarden/jayos-bitwarden-unlock"
chmod 755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-unlock"
# suggest's helper, a stand-in that writes down what it is handed: its argv,
# its stdin and whatever it was given of a session.
cat > "$LAID/lib/jayos-bitwarden/jayos-bitwarden-suggest" <<'STUB'
#!/usr/bin/env bash
printf 'jayos-bitwarden-suggest %s\n' "$*" >> "$ARGV_LOG"
{ printf 'argv: %s|%s\n' "$#" "$*"; printf 'session: %s\n' "${BW_SESSION-none}"; printf 'stdin: '; cat; printf '\n'; } > "$SUGGEST_LOG"
[[ -n "${SUGGEST_RC:-}" ]] && { echo "What came on stdin is not a window and its items: line 1, column 2." >&2; exit "$SUGGEST_RC"; }
echo '{"for":"site","name":"bank.example","source":"title","sure":false,"insecure":false,"titleNames":"","items":[{"id":"a-1","why":"address"}],"learn":""}'
STUB
chmod 755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-suggest"
# The helper that fills, a stand-in that writes down each word it was given,
# who started it and, where it is to stay, what comes on its stdin.
cat > "$LAID/lib/jayos-bitwarden/jayos-bitwarden-fill" <<'STUB'
#!/usr/bin/env bash
printf 'jayos-bitwarden-fill %s\n' "$*" >> "$ARGV_LOG"
{ printf 'words:'; printf ' <%s>' "$@"; printf '\n'; printf 'session: %s\n' "${BW_SESSION-none}"; printf 'started by: %s\n' "$PPID"; } > "$FILL_LOG"
case "$1" in
    run) { printf 'stdin: '; cat; printf '\n'; } >> "$FILL_LOG"; echo '{"listening":true}'; exit 7 ;;
    greet) [[ -n "${FILL_GREETS:-}" ]] || exit 1; echo "$FILL_GREETS" ;;
esac
STUB
chmod 755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-fill"
# And what node loads into a bw that is a script for node, which the stand-in
# above is not: BW ENDS's cases below run one that is.
install -Dm644 "$ROOT/src/bw-ends.cjs" "$LAID/lib/jayos-bitwarden/bw-ends.cjs"
install -Dm644 "$ROOT/src/bw-alone.cjs" "$LAID/lib/jayos-bitwarden/bw-alone.cjs"
CLI="$LAID/bin/jayos-bitwarden"

# secret-tool, as libsecret's tool/secret-tool.c answers (read): store reads
# the secret from stdin to its end, lookup writes it with no newline and
# fails where there is none, clear fails where there was nothing to clear.
# The keyring is one file, for the one item this command keeps.
cat > "$FAKE/secret-tool" <<'STUB'
#!/usr/bin/env bash
printf 'secret-tool %s\n' "$*" >> "$ARGV_LOG"
verb=$1; shift
label=""
[[ "${1:-}" == --label=* ]] && { label=${1#--label=}; shift; }
[[ "$*" == "service jayos-bitwarden kind bws-token" ]] || { echo "secret-tool: no such attributes: $*" >&2; exit 1; }
case "$verb" in
    store)  [[ -n "$label" ]] || { echo "secret-tool: must specify a label for the new item" >&2; exit 2; }
            in=$(cat; printf .); in=${in%.}
            printf 'store: %s\n' "$in" >> "$STDIN_LOG"
            [[ -n "${SECRET_DENY:-}" ]] && { echo "secret-tool: Cannot create an item in a locked collection" >&2; exit 1; }
            printf '%s' "$in" > "$KEYRING" ;;
    lookup) [[ -f "$KEYRING" ]] || exit 1
            cat "$KEYRING" ;;
    clear)  [[ -f "$KEYRING" ]] || exit 1
            rm -f "$KEYRING" ;;
    *)      exit 2 ;;
esac
exit 0
STUB

# ssh-keygen, writing down its argv and handing the call to the real one, so
# a key's private half can be shown to reach no argv; only where there is a
# real one.
if [[ -n "$REAL_SSH_KEYGEN" ]]; then
    cat > "$FAKE/ssh-keygen" <<STUB
#!/usr/bin/env bash
{ printf 'ssh-keygen'; printf ' %s' "\$@"; printf '\n'; } >> "\$KEYGEN_LOG"
printf 'ssh-keygen %s\n' "\$*" >> "\$ARGV_LOG"
exec "$REAL_SSH_KEYGEN" "\$@"
STUB
fi

# jq and env, writing down their argv and handing the call to the machine's
# own: the two programs the command hands words to as arguments -- jq's
# --arg, env's NAME=value -- so that a secret handed either way would be
# found in the log the cases read, as one handed to a stand-in is. Every
# other program the command runs reads what it works on from stdin.
for prog in jq env; do
    real=$(PATH="$SYS" command -v "$prog") || continue
    printf '#!/bin/sh\nprintf "%%s %%s\\n" %s "$*" >> "$ARGV_LOG"\nexec %s "$@"\n' "$prog" "$real" > "$FAKE/$prog"
done
unset prog real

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
# A PIN OR A FACE's files: the mark that bw may hold the vault's key, the
# PIN's record and count, and the sealed session in the runtime directory and
# on the disk.
KEPT_DIR="$H/.local/state/quickshell/bitwarden"
MARK="$KEPT_DIR/bw-unlocked"
mkdir -p "$H" "$RT"
chmod 700 "$RT"
JSON_VERBS=" status login apikey server logout unlock lock pin-set pin-clear face-on face-off list agent "
NEW_JSON_VERBS=" item totp-now edit create ssh-create ssh-import sm-status sm-token sm-forget sm-projects sm-list sm-copy sm-create sm-edit sm-delete folders folder-create folder-rename organizations collections collections-set trash attachment-add sends send-create send-edit send-remove-password send-receive suggest "
: > "$WORK/corpus-new"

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
                   SSHADD_LOG="$SSHADD_LOG" SLEEP_LOG="$SLEEP_LOG" CLIP="$CLIP" HIST="$HIST"
                   STDIN_LOG="$STDIN_LOG" MADE="$MADE" EDITED="$EDITED" BWS_LOG="$BWS_LOG" KEYRING="$KEYRING"
                   KEYGEN_LOG="$KEYGEN_LOG" SMH_LOG="$SMH_LOG" UNLOCK_LOG="$UNLOCK_LOG" FACE_RING="$FACE_RING"
                   CURL_LOG="$CURL_LOG" SUGGEST_LOG="$SUGGEST_LOG" FILL_LOG="$FILL_LOG")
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
    # The new verbs' answers apart from the first ones', whose cases read the
    # corpus above as the first verbs' alone. generate answers JSON only with
    # --copy, and its password is no JSON.
    if [[ "$NEW_JSON_VERBS" == *" ${1:-status} "* || ( "${1:-}" == generate && " $* " == *" --copy "* ) ]]; then
        while IFS= read -r k; do printf '%s\t%s\n' "$1" "$k"; done < "$WORK/out" >> "$WORK/corpus-new"
    fi
}
# bw's argv, a run's every call but the probe's own `bw config server`, which
# asks where the server is before a verb that needs it (OFFLINE in the
# command) and has cases of its own below: argv_all keeps it.
argv_all() { sed -n 's/^argv: //p' "$BW_LOG" | paste -sd '|' -; }
argv_of() { sed -n 's/^argv: //p' "$BW_LOG" | grep -vx 'config server' | paste -sd '|' -; }
# The same, sorted: the bw a pipeline starts together, bw encode and the bw
# it feeds, write down their argv in whichever order the scheduler runs them.
argv_sorted() { sed -n 's/^argv: //p' "$BW_LOG" | grep -vx 'config server' | LC_ALL=C sort | paste -sd '|' -; }
# The session of the first bw that is not the probe's.
session_of() { awk '/^argv: / { probe = ($0 == "argv: config server") } /^session: / && !probe { sub(/^session: ?/, ""); print; exit }' "$BW_LOG"; }
# What the file --passwordfile named held, after what kind of file it was.
typed_of() { sed -n 's/^typed: //p' "$BW_LOG" | head -n 1; }
# The environment of the first bw that is not the probe's.
env_of()  { awk '/^argv: / { probe = ($0 == "argv: config server") } /^env: / && !probe { sub(/^env: /, ""); print; exit }' "$BW_LOG"; }
# A session the command takes as live, an expiry the seconds given from now.
session_for() { mkdir -p "${SESSION%/*}"; printf '%s\nKEY\n' "$(( $(date +%s) + $1 ))" > "$SESSION"; }
is_there() { if [[ -e "$1" ]]; then echo present; else echo absent; fi; }
mode_of() { stat -c %a "$1" 2>/dev/null || echo none; }

# ── the PATH, before anything runs under it ──────────────────────────────────
step "the PATH every case runs under"
check "reaches none of the machine's bw, wl-copy, wl-paste, cliphist, ssh-add, ssh-agent, systemctl, ssh-keygen, bws or secret-tool" "" \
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
check "a password: read out of bw get item, said copied, and exit 0" "password copied|0|get item id-1" \
    "$OUT|$ST|$(argv_of)"
check "on the clipboard, marked sensitive" "$SECRET|present" \
    "$(cat "$CLIP/text__plain" 2>/dev/null)|$(is_there "$CLIP/.sensitive")"
check "and the session's key reached bw in its environment, never its argv" "KEY|0" \
    "$(session_of)|$(grep -c ' KEY' "$ARGV_LOG")"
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
check "and no field is the password" "password copied|get item id-1" "$OUT|$(argv_of)"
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
check "with the master password down a pipe, and in no argv and no environment" \
    "unlock --passwordfile /dev/stdin --raw|pipe hunter2|0|0" \
    "$(argv_of)|$(typed_of)|$(grep -c '^argv: .*hunter2' "$BW_LOG")|$(grep -c '^env: .*hunter2' "$BW_LOG")"

# ── status ───────────────────────────────────────────────────────────────────
#
# Its `jq ... || echo unauthenticated` never fired on no input -- jq given none
# prints nothing and exits 0 -- so a `bw status` that printed nothing came out
# as state "", which the settings page read as "not signed in"; beside a
# session file the session check turned it into "unlocked"; and text that was
# not JSON did reach the fallback, and was "unauthenticated". It says
# "unknown" now, with a message saying why.
step "what status says when bw says nothing it can read"
unknown() { printf '{"installed":true,"state":"unknown","message":"Could not read the vault state: %s."%s}' "$1" "$HELD"; }
rm -f "$SESSION"
RUN_PATH="$(fake_without jq):$SYS_NOJQ" BW_STATUS='{"status":"locked"}' run "" status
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
    '{"installed":true,"state":"locked","email":"a@b.c","lastSync":"2026-10-01T00:00:00.000Z","server":""'"$REACHED$HELD"'}' "$OUT"
session_for 3600
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
check "locked beside a live session: unlocked, as before" \
    '{"installed":true,"state":"unlocked","email":"a@b.c","lastSync":"","server":""'"$REACHED$HELD"'}' "$OUT"
session_for -5
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
check "beside a session past its idle time: locked, and the session gone" "locked|absent" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$SESSION")"
session_for 3600
BW_STATUS='{"status":"unauthenticated"}' run "" status
check "unauthenticated: unauthenticated, even beside a session" \
    '{"installed":true,"state":"unauthenticated","email":"","lastSync":"","server":""'"$REACHED$HELD"'}' "$OUT"
rm -f "$SESSION"
BW_STATUS='{"status":"migrating"}' run "" status
check "a word this does not know goes through as bw said it" "migrating" "$(jq -r .state <<< "$OUT" 2>&1)"
# An account address with a quote and a backslash, which RFC 5321 permits in
# a quoted local part: printed between two literal quotes it was JSON that
# would not parse.
BW_STATUS='{"status":"locked","userEmail":"\"a\\\\b\"@c.d"}' run "" status
check "an address with a quote and a backslash in it comes out as JSON that parses, as it was" \
    '"a\\b"@c.d' "$(jq -r .email <<< "$OUT" 2>&1)"
# Every part of the answer is read a line each, so a line's end in one of them
# must not push the rest along.
BW_STATUS='{"status":"odd\n\"state\\","userEmail":"a\n@c.d","lastSync":"2026-10-01T00:00:00.000Z\n","serverUrl":"https://vault\n.example.org"}' run "" status
check "a line's end, a quote or a backslash in any of them moves nothing along" \
    '["oddstate","a\n@c.d","2026-10-01T00:00:00.000Z","https://vault\n.example.org"]' \
    "$(jq -c '[.state, .email, .lastSync, .server]' <<< "$OUT" 2>&1)"
BW_STATUS='{"status":["locked"],"userEmail":"a@b.c"}' run "" status
check "a state that is no word is none" "$(unknown "bw status named no state")" "$OUT"
BW_STATUS='{"status":"unauthenticated","serverUrl":"https://vault.example.org"}' run "" status
check "the server bw names, JSON-encoded as the email is" "https://vault.example.org" "$(jq -r .server <<< "$OUT" 2>&1)"
BW_STATUS='{"status":"unauthenticated","serverUrl":null}' run "" status
check "and the cloud's null is no server" '""' "$(jq -c .server <<< "$OUT" 2>&1)"
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run ""
check "and status is what no verb at all runs" "locked|a@b.c|status" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .email <<< "$OUT")|$(argv_of)"

# --early: whether the vault is open, said before bw has been asked. The bw
# here waits until the first line has been read, so a line that waited for bw
# would never come.
step "status --early says whether the vault is open before bw has answered"
mkdir -p "$WORK/waits"
printf '#!/usr/bin/env bash\nfor _ in $(seq 500); do [[ -e %q ]] && break; sleep 0.02; done\nexec %q "$@"\n' \
    "$WORK/go" "$FAKE/bw" > "$WORK/waits/bw"
chmod +x "$WORK/waits/bw"
FIRST=""
early() { # early: status --early's first line in $FIRST, read with bw still waiting, and all it said in $OUT
    rm -f "$WORK/go"
    : > "$WORK/out"
    RUN_PATH="$WORK/waits:$FAKE:$SYS" run "" status --early &
    for _ in $(seq 250); do
        [[ -s "$WORK/out" ]] && break
        sleep 0.02
    done
    FIRST=$(cat "$WORK/out")
    : > "$WORK/go"
    wait "$!"
    OUT=$(cat "$WORK/out")
}
LOCKED_SAID='{"installed":true,"state":"locked","email":"a@b.c","lastSync":"","server":""'"$REACHED$HELD"'}'
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' early
check "no session: not open, with the ways in, while bw has said nothing" \
    '{"installed":true,"early":true,"open":false'"$HELD"'}' "$FIRST"
check "then the answer proper, on a line of its own, as status gives it" "$FIRST"$'\n'"$LOCKED_SAID" "$OUT"
session_for 3600
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' early
check "a live session: open" '{"installed":true,"early":true,"open":true'"$HELD"'}' "$FIRST"
check "and the key in neither line" "0" "$(grep -c KEY <<< "$OUT")"
session_for -5
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' early
check "one past its idle time: not open, and the session gone" "false|absent" "$(jq -r .open <<< "$FIRST")|$(is_there "$SESSION")"
rm -f "$SESSION"
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
check "without it, the answer alone" "$LOCKED_SAID" "$OUT"
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status --sooner
check "and so with any other word" "$LOCKED_SAID" "$OUT"
RUN_PATH="$(fake_without bw):$SYS" run "" status --early
check "with no bw: missing, and nothing before it" "1|missing" "$(wc -l <<< "$OUT")|$(jq -r .state <<< "$OUT")"
RUN_PATH="$(fake_without jq):$SYS_NOJQ" BW_STATUS='{"status":"locked"}' run "" status --early
check "and with no jq" "$(unknown "jq is not installed")" "$OUT"

# ── the sign-in ──────────────────────────────────────────────────────────────
#
# login and apikey, over a bw that writes down what it was given -- its argv,
# and whether its environment held BW_NOINTERACTION, the master password and
# the API key -- and answers what the case says, as login.command.ts answers
# under BW_NOINTERACTION (bitwarden/clients, read).
step "what the sign-in hands bw"
rm -f "$SESSION"
BW_ERR="Login failed. No provider selected." BW_RC=1 run $'a@b.c\nm4ster pass\n\n\n' login
check "no method named: bw login with the password down a pipe and none in argv" \
    "login a@b.c --passwordfile /dev/stdin --raw|pipe m4ster pass" "$(argv_of)|$(typed_of)"
check "and BW_NOINTERACTION set, so a prompt nobody can see is never waited on, and no password in its environment" \
    "nointeraction=true master= id= secret=" "$(env_of)"
check "several methods and none named: the reason is a choice of them" \
    "choose|Choose a two-step method." "$(jq -r .reason <<< "$OUT")|$(jq -r .message <<< "$OUT")"

BW_ERR="Code is required." BW_RC=1 run $'a@b.c\npw\n1\n\n' login
check "email named with no code: --method 1 and no --code, which has bw send it" \
    "login a@b.c --passwordfile /dev/stdin --raw --method 1" "$(argv_of)"
check "and the reason is a code to ask for" "twofactor|A two-step login code is needed." \
    "$(jq -r .reason <<< "$OUT")|$(jq -r .message <<< "$OUT")"

BW_ERR="Two-step token is invalid. Try again." BW_RC=1 run $'a@b.c\npw\n0\n123456\n' login
check "a code refused is two-step still, not a failure of the account" \
    "login a@b.c --passwordfile /dev/stdin --raw --method 0 --code 123456|twofactor" \
    "$(argv_of)|$(jq -r .reason <<< "$OUT")"

BW_KEY="SESSIONKEY" run $'a@b.c\npw\n3\ncccjgjgkhcbbirdrfdnlnghhfgrtnnlgedjlftrbdeut\n' login
check "a YubiKey's OTP signs in, and the session is kept" \
    "unlocked|SESSIONKEY" "$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION" 2>/dev/null)"
check "  the answer nothing but installed and the state" '{"installed":true,"state":"unlocked"'"$HELD"'}' "$OUT"
# The session and the mark the sign-in left that bw holds the vault's key,
# so that the next cases start from a vault nobody unlocked: with the mark
# and nothing to unlock with, a run locks bw first (A PIN OR A FACE, below).
rm -f "$SESSION" "$MARK"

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
    "login --apikey|status|unlock --passwordfile /dev/stdin --raw|pipe pw" "$(argv_of)|$(typed_of)"
check "and the key in its environment" "nointeraction=true master= id=user.1234 secret=s3cret" "$(env_of)"
check "signed in past two-step, and unlocked with the master password" \
    "unlocked|APIKEYSESSION" "$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION" 2>/dev/null)"
rm -f "$SESSION" "$MARK"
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

# A SIGN-IN THAT FETCHED NOTHING, which bw 2026.2.0 leaves now and then: when
# the account last synced is not in its data file, and it is synced before the
# answer. The files are laid out as that bw lays its own out.
step "a sign-in that bw left without the vault is synced"
SIGNED="$WORK/bwdata-signed"
mkdir -p "$SIGNED"
signed_in() { # signed_in <what the data file says beside the account>
    printf '{"global_account_activeAccountId":"u-1","user_u-1_token_accessToken":"t"%s}' "$1" > "$SIGNED/data.json"
    rm -f "$SESSION" "$MARK"
}
# The session the sync was run with.
synced_with() { awk '/^argv: / { on = ($0 == "argv: sync") } /^session: / && on { print $2 }' "$BW_LOG"; }
SIGNS="login a@b.c --passwordfile /dev/stdin --raw"
export BITWARDENCLI_APPDATA_DIR="$SIGNED"
signed_in ""
BW_KEY="SESSIONKEY" run $'a@b.c\npw\n\n\n' login
check "never synced: a sync after it, with the new key, and the answer as it was" \
    "$SIGNS|sync|SESSIONKEY|unlocked" "$(argv_of)|$(synced_with)|$(jq -r .state <<< "$OUT")"
signed_in ',"user_u-1_sync_lastSync":null'
BW_KEY="SESSIONKEY" run $'a@b.c\npw\n\n\n' login
check "  and so where it says null" "$SIGNS|sync" "$(argv_of)"
signed_in ',"user_u-2_sync_lastSync":"2026-12-25T18:33:49.560Z"'
BW_KEY="SESSIONKEY" run $'a@b.c\npw\n\n\n' login
check "  and where another account's is the one that is there" "$SIGNS|sync" "$(argv_of)"
signed_in ',"user_u-1_sync_lastSync":"2026-12-25T18:33:49.560Z"'
BW_KEY="SESSIONKEY" run $'a@b.c\npw\n\n\n' login
check "synced as it signed in: no second one" "$SIGNS" "$(argv_of)"
for DATA_SAYS in '' '{' '[]' '{"activeUserId":"u-1"}' '{"global_account_activeAccountId":null}'; do
    signed_in ""
    printf '%s' "$DATA_SAYS" > "$SIGNED/data.json"
    BW_KEY="SESSIONKEY" run $'a@b.c\npw\n\n\n' login
    check "a data file that says nothing of it, '$DATA_SAYS': left at that" "$SIGNS|unlocked" "$(argv_of)|$(jq -r .state <<< "$OUT")"
done
signed_in ""
BW_ERR="Login failed." BW_RC=1 run $'a@b.c\npw\n\n\n' login
check "a sign-in refused: no sync" "$SIGNS|unauthenticated" "$(argv_of)|$(jq -r .state <<< "$OUT")"
signed_in ""
BW_STATUS='{"status":"locked"}' BW_KEY="APIKEYSESSION" run $'user.1234\ns3cret\npw\n' apikey
check "an API key's sign-in: synced once it is unlocked, with the new key" \
    "login --apikey|status|unlock --passwordfile /dev/stdin --raw|sync|APIKEYSESSION|unlocked" \
    "$(argv_of)|$(synced_with)|$(jq -r .state <<< "$OUT")"
signed_in ""
BW_SYNC_FAILS=1 BW_KEY="SESSIONKEY" run $'a@b.c\npw\n\n\n' login
check "a sync that fails takes nothing from the sign-in: open, and none of its words in the answer" \
    "$SIGNS|sync|unlocked|null||SESSIONKEY" \
    "$(argv_of)|$(jq -r '"\(.state)|\(.message)"' <<< "$OUT")|$ERRS|$(sed -n 2p "$SESSION" 2>/dev/null)"
unset BITWARDENCLI_APPDATA_DIR
rm -f "$SESSION" "$MARK"

# UNLOCK'S REASONS. bw's own line, read apart from the key, where every
# failure said "wrong password, or the vault is not logged in" -- a guess
# between two causes. The words are bw's: the first from before bw 2026.2.0,
# from unlock.command.ts in bitwarden/clients, read, and the two lines after it
# what 2026.2.0 says of a wrong password, run.
step "what unlock says when bw will not unlock"
unlock_says() { BW_ERR="$1" BW_RC=1 run $'pw\n' unlock; }
unlock_says "Invalid master password."
check "a wrong password is said to be one, the vault still locked" \
    "locked|That is not the master password for this account." "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"
unlock_says $'ERROR bitwarden_crypto::keys::master_key: error=The decryption operation failed\n\nThe provided key is not the expected type'
check "  and so in the words bw 2026.2.0 has for one" \
    "locked|That is not the master password for this account." "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"
unlock_says "The provided key is not the expected type"
check "  its second line alone, as a bw that logs nothing would say it" \
    "That is not the master password for this account." "$(jq -r .message <<< "$OUT")"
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
    "$(session_of)|$(expiry_is 900 "$SESSION" "$BEFORE" "$AFTER")"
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
    'lock saw: no session|absent|{"installed":true,"state":"locked"'"$HELD"'}' \
    "$(grep '^lock saw' "$BW_LOG")|$(is_there "$SESSION")|$OUT"
session_for 3600
run "" logout
check "logout: bw logout, the session gone, and signed out said" \
    'logout|absent|{"installed":true,"state":"unauthenticated"'"$HELD"'}' "$(argv_of)|$(is_there "$SESSION")|$OUT"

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
check "  and with no session there, it says locked and makes nothing" '{"installed":true,"state":"locked"'"$HELD"'}|absent' \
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
    "$(jq -r '.[0].id' <<< "$OUT" 2>&1)|$(session_of)|$(grep -c NEVERKEY "$ARGV_LOG")"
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
    'lock saw: no session|absent|{"installed":true,"state":"locked"'"$HELD"'}' \
    "$(grep '^lock saw' "$BW_LOG")|$(is_there "$KEPT")|$OUT"
BW_LOCK_ON=never BW_KEY=NEVERKEY run $'hunter2\n' unlock
BW_LOCK_ON=never run "" logout
check "and so does logout" 'absent|{"installed":true,"state":"unauthenticated"'"$HELD"'}' "$(is_there "$KEPT")|$OUT"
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
check "a note's text, read out of the item and found" "$NOCLIP|get item id-4" "$ERRS|$(argv_of)"
check "and a field it does not know is refused" \
    "The field must be password, username, totp, notes, number, code, email, publickey, fingerprint or field:<name>." \
    "$(copy_says '{}' id-5 cvv)"
BW_VALUE=jay run "" copy id-6 username
check "a username through bw get username, copied and said" "username copied|get username id-6|jay" \
    "$OUT|$(argv_of)|$(cat "$CLIP/text__plain" 2>/dev/null)"

step "totp"
BW_VALUE=123456 run "" totp id-7
check "the code printed for display, from bw get totp, the item read beside it, and exit 0" \
    "123456|0|get item id-7|get totp id-7" "$OUT|$ST|$(argv_sorted)"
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
BW_LIST='[{"id":"a-1"' BW_ARCHIVED="$ARCHIVED" run "" list
check "  nor one cut short" "[]" "$OUT"
BW_LIST='{"id":"a-1"}' BW_ARCHIVED="$ARCHIVED" run "" list
check "  nor one that is no array" "[]" "$OUT"
BW_LIST="$ACTIVE" BW_ARCHIVED='{"id":"z-9"}' run "" list
check "and an archive that is no array is no archive" "a-1:false" \
    "$(jq -r '[.[] | "\(.id):\(.archived)"] | join(" ")' <<< "$OUT")"
# The two lists' texts are told apart by a record separator, which JSON never
# holds as itself: a name that has one says it as an escape.
BW_LIST="$(jq -nc '[{id: "a-1", type: 1, name: "One\u001e[]\u001eTwo"}]')" BW_ARCHIVED="$ARCHIVED" run "" list
check "a name with the lists' own separator in it: whole, and the archive beside it" '"One\u001e[]\u001eTwo"|2' \
    "$(jq -c '.[0].name' <<< "$OUT")|$(jq -r length <<< "$OUT")"
# A vault past 128 KiB, the most Linux takes as one argument: the two lists
# are joined on stdin, so a large vault lists whole.
jq -nc '[range(0; 1200) | {id: "big-\(.)", type: 1, name: ("item \(.) " + ("x" * 100))}]' > "$WORK/big.json"
BW_LIST_FILE="$WORK/big.json" BW_ARCHIVED="$ARCHIVED" run "" list
check "a vault of 1200 items, past one argument's 128 KiB, lists whole beside its archive" "1201" \
    "$(jq -r 'length' <<< "$OUT" 2>/dev/null)"
FULL='[{"id":"f-1","type":1,"name":"Mail","favorite":true,"folderId":"fold-1","login":{"username":"me@example.org","password":"pa55","totp":"otpauth://totp/x?secret=ABC","uris":[{"uri":"https://mail.example.org","match":null},{"uri":"https://other.example.org","match":3},{"uri":null,"match":0},{"uri":""}]},"notes":"the notes"}]'
BW_LIST="$FULL" run "" list
check "a login: its name, username, first address, a TOTP's presence, kind, star and folder, and every address with how it is matched" \
    '{"id":"f-1","name":"Mail","username":"me@example.org","uri":"https://mail.example.org","totp":true,"type":1,"favorite":true,"archived":false,"folderId":"fold-1","publicKey":"","fingerprint":"","loaded":false,"allowed":false,"organizationId":"","collectionIds":[],"attachments":0,"pending":false,"uris":[{"uri":"https://mail.example.org","match":null},{"uri":"https://other.example.org","match":3}],"reprompt":false}' \
    "$(jq -c '.[0]' <<< "$OUT" 2>&1)"
check "  and none of its secrets: no password, no TOTP seed, no notes" "0|0|0" \
    "$(grep -c pa55 <<< "$OUT")|$(grep -c 'secret=ABC' <<< "$OUT")|$(grep -c 'the notes' <<< "$OUT")"
# A name and password some write into an address, before its host: no part of
# whose site it is, and nothing the caller is to be handed with a list.
BW_LIST='[{"id":"f-2","type":1,"name":"Router","login":{"uris":[{"uri":"https://home.example/a@b","match":null},{"uri":"http://admin:pa55@router.example:8080/x?u=a@b","match":1},{"uri":"https://me@mail.example","match":0},{"uri":"ftp://a:pa55@pa55@files.example/","match":2},{"uri":"https://[a-z]+@x\\.example/","match":4},{"uri":"me@example.org","match":3}]}}]' run "" list
check "a name and password written into an address left out of its addresses, an @ anywhere else kept" \
    '["https://home.example/a@b","http://router.example:8080/x?u=a@b","https://mail.example","ftp://files.example/","https://[a-z]+@x\\.example/","me@example.org"]|0' \
    "$(jq -c '[.[0].uris[].uri]' <<< "$OUT" 2>&1)|$(grep -c pa55 <<< "$OUT")"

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
run "" archive '--help'
check "  and one that starts with a dash, which bw would read as an option" "usage: $(basename "$CLI") archive <id>|" \
    "$ERRS|$(argv_of)"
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
    # THE MASTER PASSWORD, ASKED FOR AGAIN, below, for a key whose item asks.
    # The cases with no agent are there, with the other verbs'.
    AGAIN_KEY=$(jq -c '. + {id: "ssh-3", reprompt: 1}' <<< "$SSH_ITEM")
    SSH_AUTH_SOCK="$AGENT" "$REAL_SSH_ADD" -q -d "$WORK/keys/vault.pub" 2>/dev/null
    : > "$SSHADD_LOG"
    BW_ITEM="$AGAIN_KEY" run "" ssh-add ssh-3
    check "a key whose item asks for the master password again: refused with 3, and the agent handed nothing" \
        "3|This item asks for your master password again.||mine@example.org" \
        "$ST|$ERRS|$OUT$(grep '^ssh-add -q' "$SSHADD_LOG")|$(in_agent)"
    mkdir -p "$WORK/bwdata"
    printf '{"user_u_token_accessToken":"t"}' > "$WORK/bwdata/data.json"
    BW_MASTER_IS=hunter2 BITWARDENCLI_APPDATA_DIR="$WORK/bwdata" BW_ITEM="$AGAIN_KEY" run $'hunter3\n' ssh-add ssh-3 --master
    check "  with a wrong one: 4, and neither the item asked for nor the agent" \
        "4|That is not the master password for this account.|unlock --passwordfile /dev/stdin --raw|mine@example.org" \
        "$ST|$ERRS|$(argv_of)|$(in_agent)"
    BW_MASTER_IS=hunter2 BITWARDENCLI_APPDATA_DIR="$WORK/bwdata" BW_ITEM="$AGAIN_KEY" run $'hunter2\n' ssh-add ssh-3 --master
    check "  with the right one: in the agent" "0|added|mine@example.org vault@example.org" "$ST|$OUT|$(in_agent)"
    run "" ssh-remove ssh-3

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

# ── one item, its secrets and its edits ──────────────────────────────────────
#
# item, reveal, copy's custom field, totp-now, edit and create, over the
# recording bw: what each asks bw, what it prints, and that no secret reaches
# an argv -- the item's, the new password, a hidden field's value -- while
# stdin carries what bw needs. bw encode's, create's and edit's stdin is
# written down, and what create and edit were handed is decoded and kept.
LOCKED_SAYS="The vault has locked, so unlock it to go on."
step "item: one item for the edit form, without its secrets"
session_for 3600
LOGIN='{"id":"i-1","type":1,"name":"Mail","notes":"the notes","favorite":true,"folderId":"fold-1","login":{"username":"me@example.org","password":"Old-pa55word","totp":"otpauth://totp/Mail?secret=JBSWY3DPEHPK3PXP&period=60&digits=8","uris":[{"match":2,"uri":"https://mail.example.org"},{"match":null,"uri":"https://other.example.org"}]},"fields":[{"name":"PIN","value":"4321","type":1,"linkedId":null},{"name":"PIN","value":"8765","type":1,"linkedId":null},{"name":"Recovery","value":"recovery words","type":0,"linkedId":null},{"name":"Admin","value":"true","type":2,"linkedId":null},{"name":"Who","value":null,"type":3,"linkedId":100}]}'
: > "$ARGV_LOG"
# The same login, an organisation's from 1.4.0, in a collection and with a
# file attached, whose size bw gives as a string of bytes and item as a
# number.
LOGIN_SHARED=$(jq -c '. + {organizationId: "org-1", collectionIds: ["col-1"],
    attachments: [{id: "att-1", fileName: "scan.pdf", size: "2048", sizeName: "2 KB", url: "https://files.example.org/att-1"}]}' <<< "$LOGIN")
BW_ITEM="$LOGIN_SHARED" run "" item i-1
check "a login: bw get item, and one line of JSON with every field but its secrets" \
    '0|get item i-1|{"id":"i-1","type":1,"name":"Mail","notes":"the notes","favorite":true,"folderId":"fold-1","archived":false,"organizationId":"org-1","collectionIds":["col-1"],"attachments":[{"id":"att-1","fileName":"scan.pdf","size":2048,"sizeName":"2 KB"}],"reprompt":false,"login":{"username":"me@example.org","uris":["https://mail.example.org","https://other.example.org"],"hasPassword":true,"hasTotp":true},"fields":[{"name":"PIN","type":1,"value":null},{"name":"PIN","type":1,"value":null},{"name":"Recovery","type":0,"value":"recovery words"},{"name":"Admin","type":2,"value":"true"},{"name":"Who","type":3,"value":null}]}' \
    "$ST|$(argv_of)|$OUT"
check "  no password, no TOTP key and no hidden field's value in it" "0|0|0|0" \
    "$(grep -c 'Old-pa55word' <<< "$OUT")|$(grep -c JBSWY3DPEHPK3PXP <<< "$OUT")|$(grep -c 4321 <<< "$OUT")|$(grep -c 8765 <<< "$OUT")"
BW_ITEM='{"id":"c-1","type":3,"name":"Visa","card":{"cardholderName":"J Doe","brand":"Visa","number":"4111111111111111","expMonth":"04","expYear":"2030","code":"987"}}' run "" item c-1
check "a card: its holder, brand and expiry, and whether a number and a code are saved, but neither" \
    '{"cardholderName":"J Doe","brand":"Visa","expMonth":"04","expYear":"2030","hasNumber":true,"hasCode":true}|0|false' \
    "$(jq -c .card <<< "$OUT")|$(grep -cE '4111111111111111|987' <<< "$OUT")|$(jq -c 'has("login")' <<< "$OUT")"
BW_ITEM='{"id":"d-1","type":4,"name":"Me","identity":{"title":"Dr","firstName":"Jay","lastName":"Doe","email":"jay@example.org","ssn":"000-11-2222","passportNumber":"P123","licenseNumber":"L456"}}' run "" item d-1
check "an identity: its fourteen fields, and no ssn, passport or licence number" \
    'title firstName middleName lastName username company email phone address1 address2 city state postalCode country|0' \
    "$(jq -r '.identity | keys_unsorted | join(" ")' <<< "$OUT")|$(grep -cE '000-11-2222|P123|L456' <<< "$OUT")"
BW_ITEM='{"id":"k-1","type":5,"name":"Deploy","sshKey":{"privateKey":"-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n","publicKey":"ssh-ed25519 AAAAKEY","keyFingerprint":"SHA256:abc"}}' run "" item k-1
check "an SSH key: its public half and fingerprint, and not its private one" \
    '{"publicKey":"ssh-ed25519 AAAAKEY","fingerprint":"SHA256:abc"}|0' \
    "$(jq -c .sshKey <<< "$OUT")|$(grep -c 'PRIVATE KEY' <<< "$OUT")"
BW_ITEM='{"id":"n-1","type":2,"name":"Router","notes":"on the fridge","secureNote":{"type":0},"archivedDate":"2026-11-01T00:00:00.000Z"}' run "" item n-1
check "a note: its text, archived, and no kind's keys at all, with fields an empty list" \
    'on the fridge|true|id type name notes favorite folderId archived organizationId collectionIds attachments reprompt fields|[]' \
    "$(jq -r .notes <<< "$OUT")|$(jq -r .archived <<< "$OUT")|$(jq -r 'keys_unsorted | join(" ")' <<< "$OUT")|$(jq -c .fields <<< "$OUT")"
BW_ITEM="" BW_ERR="Not found." run "" item i-9
check "an item bw does not have: bw's reason, and exit 1" "1|Not found.|" "$ST|$ERRS|$OUT"
run "" item '../i-1'
check "an id that is not one: the usage, and bw not run" "1|usage: $(basename "$CLI") item <id>|" "$ST|$ERRS|$(argv_of)"
rm -f "$SESSION"
BW_ITEM="$LOGIN" run "" item i-1
check "a locked vault shows nothing, and says to unlock it" "1|$LOCKED_SAYS||" "$ST|$ERRS|$OUT|$(argv_of)"

step "reveal: the one secret a person asked to see"
session_for 3600
# out_chars: what the last run printed, a character apiece as od -c shows
# them, so that its newlines are counted rather than taken off by a command
# substitution.
out_chars() { od -An -c "$WORK/out" | tr -s ' \n' ' ' | sed 's/^ //; s/ $//'; }
BW_ITEM="$LOGIN" run "" reveal i-1 password
check "the password, with one newline after it, and exit 0" "O l d - p a 5 5 w o r d \\n|0" \
    "$(out_chars)|$ST"
check "  from bw get item, with nothing of the item in an argv" "get item i-1|0" \
    "$(argv_of)|$(grep -c 'Old-pa55word' "$ARGV_LOG")"
BW_ITEM="$LOGIN" run "" reveal i-1 totp
check "the TOTP key, not a code" "otpauth://totp/Mail?secret=JBSWY3DPEHPK3PXP&period=60&digits=8" "$OUT"
BW_ITEM="$LOGIN" run "" reveal i-1 field:PIN
check "a hidden field by its name, the first of that name" "4321|0" "$OUT|$ST"
BW_ITEM="$LOGIN" run "" reveal i-1 field:Admin
check "  and a boolean field's value too" "true" "$OUT"
BW_ITEM="$LOGIN" run "" reveal i-1 field:Nope
check "a field the item does not have: said, and exit 1" "1|That item has no field named Nope.|" "$ST|$ERRS|$OUT"
BW_ITEM='{"id":"c-1","type":3,"card":{"number":"4111111111111111","code":"987"}}' run "" reveal c-1 number
check "a card's number" "4111111111111111" "$OUT"
BW_ITEM='{"id":"c-1","type":3,"card":{"number":"4111111111111111","code":"987"}}' run "" reveal c-1 code
check "  and its code" "987" "$OUT"
KEYTEXT=$'-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjE=\n-----END OPENSSH PRIVATE KEY-----\n'
BW_ITEM=$(jq -nc --arg k "$KEYTEXT" '{id: "k-1", type: 5, sshKey: {privateKey: $k}}') run "" reveal k-1 privatekey
check "an SSH key's private half whole, its own last newline and one more" "same" \
    "$(cmp -s "$WORK/out" <(printf '%s\n' "$KEYTEXT") && echo same || echo changed)"
BW_ITEM='{"id":"n-1","type":2}' run "" reveal n-1 password
check "a secret the item does not have: said, and exit 1" "1|That item has no password saved." "$ST|$ERRS"
BW_ITEM="$LOGIN" run "" reveal i-1 notes
check "a field reveal does not show: refused" \
    "1|The field must be password, totp, number, code, privatekey or field:<name>.|" "$ST|$ERRS|$OUT"
run "" reveal i-1
check "no field: the usage" "1|usage: $(basename "$CLI") reveal <id> <field>" "$ST|$ERRS"
run "" reveal '-x' password
check "  and an id that is not one, bw not run" "1|usage: $(basename "$CLI") reveal <id> <field>|" "$ST|$ERRS|$(argv_of)"
rm -f "$SESSION"
BW_ITEM="$LOGIN" run "" reveal i-1 password
check "a locked vault reveals nothing, and bw is not run" "1|$LOCKED_SAYS||" "$ST|$ERRS|$OUT|$(argv_of)"

# cleared_soon: yes once the clipboard is empty, as the copied secret's timed
# clear leaves it, within fifteen seconds.
cleared_soon() {
    local _
    for _ in $(seq 150); do
        [[ -f "$CLIP/text__plain" ]] || { echo yes; return; }
        sleep 0.1
    done
    echo no
}
step "copy: a custom field by its name"
session_for 3600
fresh_history
reset_clip
BW_ITEM="$LOGIN" BW_CLIPBOARD_SECONDS=1 run "" copy i-1 field:PIN
check "a hidden field: copied and marked" "field:PIN copied|0|4321|present" \
    "$OUT|$ST|$(cat "$CLIP/text__plain" 2>/dev/null)|$(is_there "$CLIP/.sensitive")"
check "  and cleared by the clipboard's timer" "yes" "$(cleared_soon)"
check "  from bw get item, and the value in no argv" "get item i-1|0" "$(argv_of)|$(grep -c 4321 "$ARGV_LOG")"
RUN_PATH="$NOWL" BW_ITEM="$LOGIN" run "" copy i-1 field:Recovery
check "a text field is found" "1|$NOCLIP" "$ST|$ERRS"
BW_ITEM="$LOGIN" run "" copy i-1 field:Admin
check "  but a boolean one is no field to copy" "1|That item has no field named Admin." "$ST|$ERRS"
BW_ITEM="$LOGIN" run "" copy i-1 field:Nope
check "  nor one the item does not have" "1|That item has no field named Nope." "$ST|$ERRS"
BW_ITEM="$LOGIN" run "" copy i-1 field:
check "and field: with no name is no field" \
    "1|The field must be password, username, totp, notes, number, code, email, publickey, fingerprint or field:<name>." "$ST|$ERRS"

step "totp-now: the code, with what a countdown needs"
session_for 3600
BEFORE=$(date +%s)
BW_ITEM="$LOGIN" BW_VALUE=12345678 run "" totp-now i-1
AFTER=$(date +%s)
REM=$(jq -r .remaining <<< "$OUT" 2>/dev/null)
check "the period and digits from the key's otpauth URI, and the code from bw get totp" \
    '0|{"code":"12345678","period":60,"digits":8}|get item i-1|get totp i-1' \
    "$ST|$(jq -c 'del(.remaining)' <<< "$OUT")|$(argv_of | tr '|' '\n' | LC_ALL=C sort | paste -sd'|' -)"
check "  the seconds left in this period, counted from the epoch" "yes" \
    "$( [[ "$REM" =~ ^[0-9]+$ ]] && (( REM == 60 - AFTER % 60 || REM == 60 - BEFORE % 60 )) && echo yes || echo "$REM")"
check "  in the key order contract/totp-keys.txt lists" "code period remaining digits" \
    "$(jq -r 'keys_unsorted | join(" ")' <<< "$OUT")"
check "  and the TOTP key in no argv and not in the answer, nor the code in an argv" "0|0|0" \
    "$(grep -c JBSWY3DPEHPK3PXP "$ARGV_LOG")|$(grep -c JBSWY3DPEHPK3PXP <<< "$OUT")|$(grep -c 12345678 "$ARGV_LOG")"
BW_ITEM='{"id":"t-1","type":1,"login":{"totp":"JBSWY3DPEHPK3PXP"}}' BW_VALUE=123456 run "" totp-now t-1
check "a key with no URI: 30 seconds and 6 digits" "30|6" "$(jq -r '"\(.period)|\(.digits)"' <<< "$OUT")"
BW_ITEM='{"id":"t-2","type":1,"login":{"totp":"steam://JBSWY3DPEHPK3PXP"}}' BW_VALUE=7W6CJ run "" totp-now t-2
check "a Steam key: 30 seconds, 5 of Steam's letters" "7W6CJ|30|5" "$(jq -r '"\(.code)|\(.period)|\(.digits)"' <<< "$OUT")"
BW_ITEM='{"id":"t-3","type":1,"login":{"totp":"otpauth://totp/x?secret=A&period=0&digits=12"}}' BW_VALUE=1234567890 run "" totp-now t-3
check "a URI's period of 0 is 1, and its 12 digits 10, as bw's SDK reads them" "1|10" \
    "$(jq -r '"\(.period)|\(.digits)"' <<< "$OUT")"
BW_ITEM='{"id":"t-4","type":1,"login":{"username":"me"}}' BW_VALUE="" run "" totp-now t-4
check "an item with no TOTP: said, and exit 1" "1|That item has no TOTP saved.|" "$ST|$ERRS|$OUT"
run "" totp-now 'i 1'
check "an id that is not one: the usage, and bw not run" "1|usage: $(basename "$CLI") totp-now <id>|" "$ST|$ERRS|$(argv_of)"
rm -f "$SESSION"
BW_ITEM="$LOGIN" BW_VALUE=12345678 run "" totp-now i-1
check "a locked vault gives no code, and bw is not run" "1|$LOCKED_SAYS||" "$ST|$ERRS|$OUT|$(argv_of)"

# THE MASTER PASSWORD, ASKED FOR AGAIN, in the command: an item marked in any
# of Bitwarden's apps, which bw hands out like any other.
#
# HANDS_OUT holds a row for each verb that hands out something of an item: its
# words, the item it is run on, what it prints once it is answered, and which
# of bw's commands must not have been run where it is not. contract/reprompt.txt
# is held to the rows both ways, so a verb that joins the list is run here, and
# one that hands something out and is not on it has to be put there by hand:
# nothing here can know that.
step "an item that asks for the master password again"
session_for 3600
ASKS_SAYS="This item asks for your master password again."
WRONG_SAYS="That is not the master password for this account."
UNLOCKS="unlock --passwordfile /dev/stdin --raw"
DATA="$WORK/bwdata"
mkdir -p "$DATA"
cat > "$DATA/data.json" <<'JSON'
{"stateVersion":73,"global_account_activeAccountId":"u","__PROTECTED__u_user_auto":"SEALED-KEY",
 "user_u_ciphers_ciphers":{"i-1":{"name":"VAULT-ITEM"}},"user_u_folder_folders":{},"user_u_collection_collections":{},
 "user_u_encryptedSend_sendUserEncrypted":{},"user_u_masterPassword_masterKeyEncryptedUserKey":"USER-KEY",
 "user_u_token_accessToken":"ACCESS","user_u_token_refreshToken":"REFRESH"}
JSON
DATA_WAS=$(cat "$DATA/data.json"; stat -c %Y.%i "$DATA/data.json")
export BITWARDENCLI_APPDATA_DIR="$DATA"
LOGIN_ASKS=$(jq -c '. + {reprompt: 1}' <<< "$LOGIN")
# Read by name, from the table's rows.
# shellcheck disable=SC2034
CARD_ASKS='{"id":"i-1","type":3,"name":"Card","card":{"number":"4111111111111111","code":"123"},"reprompt":1}'
# shellcheck disable=SC2034
WHO_ASKS='{"id":"i-1","type":4,"name":"Me","identity":{"email":"me@example.org"},"reprompt":1}'
KEY_ASKS='{"id":"i-1","type":5,"name":"Key","sshKey":{"privateKey":"-----BEGIN OPENSSH PRIVATE KEY-----\nPRIV\n-----END OPENSSH PRIVATE KEY-----","publicKey":"ssh-ed25519 PUB me","keyFingerprint":"SHA256:FP"},"reprompt":1}'
SAVED="$WORK/again-saved.txt"
clip_is() { cat "$CLIP/text__plain" 2>/dev/null; }
no_trace() { # what a check of the password could have left behind it
    printf '%s%s' "$(find "$RT/quickshell/bitwarden" -name 'again.*' -o -name 'why.*' | sed 's|.*/||' | paste -sd' ' -)" \
        "$([[ "$(cat "$DATA/data.json"; stat -c %Y.%i "$DATA/data.json")" == "$DATA_WAS" ]] || echo " bw's data file changed")"
}
HANDS_OUT=(
    "item i-1|LOGIN_ASKS|{\"id\":\"i-1\"|-"
    "copy i-1|LOGIN_ASKS|password copied|-"
    "copy i-1 password|LOGIN_ASKS|password copied|-"
    "copy i-1 totp|LOGIN_ASKS|totp copied|-"
    "copy i-1 notes|LOGIN_ASKS|notes copied|-"
    "copy i-1 field:PIN|LOGIN_ASKS|field:PIN copied|-"
    "copy i-1 number|CARD_ASKS|number copied|-"
    "copy i-1 code|CARD_ASKS|code copied|-"
    "copy i-1 email|WHO_ASKS|email copied|-"
    "reveal i-1 password|LOGIN_ASKS|Old-pa55word|-"
    "reveal i-1 totp|LOGIN_ASKS|otpauth://totp/Mail?secret=JBSWY3DPEHPK3PXP&period=60&digits=8|-"
    "reveal i-1 field:PIN|LOGIN_ASKS|4321|-"
    "reveal i-1 number|CARD_ASKS|4111111111111111|-"
    "reveal i-1 code|CARD_ASKS|123|-"
    "reveal i-1 privatekey|KEY_ASKS|-----BEGIN OPENSSH PRIVATE KEY-----|-"
    "totp i-1|LOGIN_ASKS|12345678|-"
    "totp-now i-1|LOGIN_ASKS|{\"code\":\"12345678\"|-"
    "share i-1 org-1 col-1|LOGIN_ASKS|shared|move"
    "collections-set i-1 col-3|LOGIN_ASKS|{\"id\":\"i-1\"|edit"
    "attachment-save i-1 att-1 $SAVED|LOGIN_ASKS|saved|get attachment"
    "fill-login i-1|LOGIN_ASKS|{\"uris\":[{\"uri\":\"https://mail.example.org\"|-"
)
check "every verb contract/reprompt.txt names has a row here, or its cases with the agent, and no other verb has" \
    "$(contract_list reprompt.txt | LC_ALL=C sort | paste -sd' ' -)" \
    "$({ printf '%s\n' "${HANDS_OUT[@]}" | cut -d' ' -f1; echo ssh-add; } | LC_ALL=C sort -u | paste -sd' ' -)"
for row in "${HANDS_OUT[@]}"; do
    IFS='|' read -r verb which says never <<< "$row"
    read -ra words <<< "$verb"
    # shellcheck disable=SC2154 # $which names it, a variable of this section.
    item=${!which}
    reset_clip
    rm -f "${SAVED:?}"
    : > "$STDIN_LOG"
    BW_ITEM="$item" BW_VALUE=12345678 BW_COLLECTIONS='[]' run "" "${words[@]}"
    check "${verb/$WORK\//}: refused with 3, in words, and nothing let out" \
        "3|$ASKS_SAYS|||absent|0|" \
        "$ST|$ERRS|$OUT|$(clip_is)|$(is_there "$SAVED")|$( [[ "$never" == - ]] && echo 0 || grep -c "^argv: $never" "$BW_LOG")|$(no_trace)"
    BW_ITEM="$item" BW_VALUE=12345678 BW_MASTER_IS="hunter2 \$x" run $'hunter2 $y\n' "${words[@]}" --master
    check "  with a wrong password: 4, and bw never asked for the item" "4|$WRONG_SAYS|||absent|$UNLOCKS|" \
        "$ST|$ERRS|$OUT|$(clip_is)|$(is_there "$SAVED")|$(argv_of)|$(no_trace)"
    BW_ITEM="$item" BW_VALUE=12345678 BW_MASTER_IS="hunter2 \$x" run $'hunter2 $x\n' "${words[@]}" --master
    check "  with the right one: its answer, the password checked first" "0||yes|$UNLOCKS|" \
        "$ST|$ERRS|$([[ "$OUT" == "$says"* ]] && echo yes || echo "$OUT")|$(argv_of | cut -d'|' -f1)|$(no_trace)"
done

BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'\n' reveal i-1 password --master
check "an empty line for a password: 3, as with none, and bw not run at all" "3|$ASKS_SAYS||" "$ST|$ERRS|$OUT|$(argv_of)"
BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run "" reveal i-1 password --master
check "  and so is no line" "3|$ASKS_SAYS||" "$ST|$ERRS|$OUT|$(argv_of)"
BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run "hunter2" reveal i-1 password --master
check "  a line with no newline after it is a password still" "0|Old-pa55word" "$ST|$OUT"
AGAIN=1 MASTER_GIVEN=1 CODE=99999999 BW_ITEM="$LOGIN_ASKS" BW_VALUE=12345678 run "" totp i-1
check "an environment that says it was answered already is not believed" "3|$ASKS_SAYS|" "$ST|$ERRS|$OUT"
MASTER_GIVEN=1 BW_ITEM="$LOGIN" run "" reveal i-1 password
check "  nor one that says a password was given, for an item that asks for none" "0|Old-pa55word" "$ST|$OUT"
BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' item i-1 --master
check "the item, once it was answered, says that it asks, as one that does not says so" "true false" \
    "$(jq -r .reprompt <<< "$OUT") $(BW_ITEM="$LOGIN" run "" item i-1; jq -r .reprompt <<< "$OUT")"

BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' reveal i-1 password --master
check "the password goes to bw down a pipe, in no argv and no environment" "pipe hunter2|0|0" \
    "$(typed_of)|$(grep -c '^argv: .*hunter2' "$BW_LOG")|$(grep -c '^env: .*hunter2' "$BW_LOG")"
check "  which unlocks a copy of its data file, 0600 in a directory 0700, with what an unlock reads and no more" \
    'alone: 700 600 ["global_account_activeAccountId","stateVersion","user_u_masterPassword_masterKeyEncryptedUserKey","user_u_token_accessToken"]' \
    "$(grep '^alone: ' "$BW_LOG")"
check "  made in the runtime directory and gone with the answer, in no session of the vault's, with no proxy to go out by" \
    "$RT/quickshell/bitwarden/again.|absent||http://127.0.0.1:0 http://127.0.0.1:0" \
    "$(sed -n 's/^alone at: \(.*again\.\).*/\1/p' "$BW_LOG")|$(is_there "$(sed -n 's/^alone at: //p' "$BW_LOG")")|$(session_of)|$(sed -n 's/^alone proxies: //p' "$BW_LOG")"
check "  the session as it was, and the key that unlock made in it nowhere" "KEY|0" \
    "$(sed -n 2p "$SESSION")|$(cat "$WORK/out" "$WORK/err" "$SESSION" | grep -c A-NEW-KEY)"
check "  and nothing of it on the clipboard's log, or any stand-in's" "0" "$(cat "$ARGV_LOG" "$STDIN_LOG" | grep -c hunter2)"

BW_ERR="Something else went wrong." BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' reveal i-1 password --master
check "bw refusing for another reason is not a wrong password: 1, with its words" \
    "1|Your master password could not be checked: Something else went wrong.|$UNLOCKS|" "$ST|$ERRS|$(argv_of)|$OUT$(no_trace)"
BW_ITEM="$LOGIN_ASKS" BW_KEY="" run $'hunter2\n' reveal i-1 password --master
check "bw ending as if all were well and giving no key: no more is it a right one" \
    "1|Your master password could not be checked|$UNLOCKS|" "$ST|$ERRS|$(argv_of)|$OUT$(no_trace)"
for words in "reveal i-1 password" "copy i-1" "fill-login i-1"; do
    read -ra words <<< "$words"
    reset_clip
    BW_CLEANEXIT=1 BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter3\n' "${words[@]}" --master
    check "BW_CLEANEXIT, by which bw ends so whatever it refused: ${words[0]} with a wrong password is wrong still" \
        "4|$WRONG_SAYS|||$UNLOCKS|" "$ST|$ERRS|$OUT|$(clip_is)|$(argv_of)|$(no_trace)"
done
rm -f "$SESSION"
BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' reveal i-1 password --master
check "a locked vault says so, and checks nothing: a password typed for one item does not open the vault" \
    "1|$LOCKED_SAYS|||absent" "$ST|$ERRS|$OUT|$(argv_of)|$(is_there "$SESSION")"
session_for 3600

mkdir -p "$WORK/bwdata-late" "$WORK/bwdata-none"
printf '{"user_u_token' > "$WORK/bwdata-late/data.json"
( sleep 0.4; printf '%s' '{"user_u_token_accessToken":"t"}' > "$WORK/bwdata-late/data.json" ) &
LATE=$!
BITWARDENCLI_APPDATA_DIR="$WORK/bwdata-late" BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' reveal i-1 password --master
check "bw's data file caught half written: copied once it is whole" "0|Old-pa55word" "$ST|$OUT"
wait "$LATE"
BITWARDENCLI_APPDATA_DIR="$WORK/bwdata-none" BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' reveal i-1 password --master
check "  and none there at all: 1, saying so, and bw not run" \
    "1|Your master password could not be checked, since bw's data file could not be read.||" "$ST|$ERRS|$OUT|$(argv_of)$(no_trace)"

LEFT_OLD="$RT/quickshell/bitwarden/again.oldone" LEFT_NEW="$RT/quickshell/bitwarden/again.newone"
leave_copies() {
    mkdir -p "$LEFT_OLD" "$LEFT_NEW"
    echo '{}' > "$LEFT_OLD/data.json"
    echo '{}' > "$LEFT_NEW/data.json"
    touch -d '2 minutes ago' "$LEFT_OLD"
}
leave_copies
BW_ITEM="$LOGIN_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' reveal i-1 password --master
check "a copy that a killed check left is taken away by the next, and one still being made is not" "absent|present" \
    "$(is_there "$LEFT_OLD")|$(is_there "$LEFT_NEW")"
leave_copies
run "" lock
check "  and both by a lock" "absent|absent" "$(is_there "$LEFT_OLD")|$(is_there "$LEFT_NEW")"
session_for 3600
leave_copies
run "" logout
check "  and by a sign-out" "absent|absent" "$(is_there "$LEFT_OLD")|$(is_there "$LEFT_NEW")"
session_for 3600

step "  and what it does not ask for"
BW_ITEM="$LOGIN_ASKS" BW_VALUE=me@example.org run "" copy i-1 username
check "a user name, as Bitwarden's apps have it" "0|username copied|me@example.org" "$ST|$OUT|$(clip_is)"
BW_ITEM="$KEY_ASKS" run "" copy i-1 publickey
check "an SSH key's public half" "0|publickey copied|ssh-ed25519 PUB me" "$ST|$OUT|$(clip_is)"
BW_ITEM="$KEY_ASKS" run "" copy i-1 fingerprint
check "  and its fingerprint" "0|fingerprint copied|SHA256:FP" "$ST|$OUT|$(clip_is)"
BW_ITEM="$KEY_ASKS" BW_MASTER_IS=hunter2 run "" copy i-1 publickey --master
check "  given --master with nothing on stdin, it is copied all the same: there is nothing to check" "0|publickey copied|get item i-1" \
    "$ST|$OUT|$(argv_of)"
BW_LIST="[$LOGIN_ASKS,$(jq -c '. + {id: "i-2"}' <<< "$LOGIN")]" run "" list
check "the list, which says which items ask and nothing more of them" "0|true false|0" \
    "$ST|$(jq -r 'map(.reprompt) | join(" ")' <<< "$OUT")|$(grep -c 'Old-pa55word\|recovery words\|the notes' <<< "$OUT")"
BW_ITEM="$LOGIN_ASKS" run '{"name":"New name"}' edit i-1
check "an edit, which hands nothing out, and leaves the mark as it was" "0|1" "$ST|$(jq -r .reprompt "$EDITED")"
BW_ITEM="$LOGIN_ASKS" run "" delete i-1
check "a delete" "0|deleted" "$ST|$OUT"
BW_ITEM="$LOGIN_ASKS" run "" archive i-1
check "an archive" "0|archived" "$ST|$OUT"
BW_ITEM="$LOGIN_ASKS" run "" delete i-1 --master
check "and --master is no word of a verb that never asks: the usage" "1|usage: $(basename "$CLI") delete <id> [--permanent]" "$ST|$ERRS"

step "  and which items ask"
for mark in 0 null missing; do
    if [[ "$mark" == missing ]]; then item="$LOGIN"; else item=$(jq -c --argjson m "$mark" '. + {reprompt: $m}' <<< "$LOGIN"); fi
    BW_ITEM="$item" run "" reveal i-1 password
    check "reprompt $mark: does not" "0|Old-pa55word" "$ST|$OUT"
done
for mark in 1 2 true; do
    BW_ITEM=$(jq -c --argjson m "$mark" '. + {reprompt: $m}' <<< "$LOGIN") run "" reveal i-1 password
    check "reprompt $mark: does, a kind this command does not know among them" "3|" "$ST|$OUT"
done
for words in "share i-1 org-1 col-1" "collections-set i-1 col-3" "attachment-save i-1 att-1 $SAVED" "totp i-1" "totp-now i-1" "reveal i-1 password" "copy i-1 password" "fill-login i-1"; do
    read -ra words <<< "$words"
    rm -f "${SAVED:?}"
    BW_ERR="Not found." BW_VALUE="" run "" "${words[@]}"
    check "${words[0]}: an item bw will not give, so nobody knows whether it asks, is refused" "1||absent|0" \
        "$ST|$OUT|$(is_there "$SAVED")|$(grep -c '^argv: \(move\|edit\|get attachment\)' "$BW_LOG")"
done
for words in "totp i-1" "totp-now i-1" "copy i-1 totp"; do
    read -ra words <<< "$words"
    reset_clip
    BW_ITEM_REFUSED=1 BW_VALUE=12345678 run "" "${words[@]}"
    check "${words[*]}: a code bw gives for an item it did not is kept back, the item's mark being unread" "1|||0" \
        "$ST|$OUT|$(clip_is)|$(grep -c 12345678 <<< "$ERRS")"
done
unset BITWARDENCLI_APPDATA_DIR

# HOW bw ANSWERS IS NOT THE ENVIRONMENT'S TO CHOOSE. bw reads switches from it
# that change what it says and the status it ends with, and a terminal can hold
# any of them, and a session key of bw's own beside this command's. A verb of
# each kind is run without and with all of them: its answer, its status and
# what it asks of bw are one and the same, and no bw was given one.
step "bw's own switches, where the environment holds them"
switched() {
    BW_CLEANEXIT=1 BW_QUIET=true BW_RESPONSE=true BW_PRETTY=true BW_RAW=true BW_SERVE=true \
        BITWARDENCLI_DEBUG=true BW_SESSION=STRAY run "$@"
}
: > "$BW_LOG"
BW_LOG="$BW_LOG" ARGV_LOG="$ARGV_LOG" BW_RAW=true BW_QUIET="" "$FAKE/bw" lock
check "the stand-in writes down each one it was given, an empty one as well" " BW_QUIET BW_RAW" "$(sed -n 's/^switches://p' "$BW_LOG")"
for row in "status|" "list|" "item i-1|" "reveal i-1 password|" "copy i-1|" "totp-now i-1|" "fill-login i-1|" \
    'edit i-1|{"name":"New name"}' "generate|" "sync|" "unlock|hunter2" "lock|"; do
    IFS='|' read -r verb typed <<< "$row"
    read -ra words <<< "$verb"
    said=()
    for how in run switched; do
        session_for 3600
        reset_clip
        BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' BW_ITEM="$LOGIN" BW_LIST="[$LOGIN]" BW_VALUE=12345678 BW_KEY=NEWKEY \
            "$how" "$typed"$'\n' "${words[@]}"
        # The seconds a code has left are fewer by the second run.
        said+=("$ST|$(sed -E 's/"remaining":[0-9]+/"remaining":N/' <<< "$OUT")|$ERRS|$(argv_sorted)|$(clip_is)")
    done
    check "$verb: answered as without them, by a bw that was given none" "${said[0]}|yes|0|0" \
        "${said[1]}|$([[ -n "$(argv_of)" ]] && echo yes)|$(grep -c '^switches:' "$BW_LOG")|$(grep -c '^session: STRAY' "$BW_LOG")"
done
rm -f "$SESSION"

step "edit: a patch merged with the item bw has"
session_for 3600
# edited <jq>: what bw edit item was handed, decoded, through the filter.
edited() { jq -c "$1" "$EDITED" 2>/dev/null; }
: > "$ARGV_LOG"; : > "$STDIN_LOG"; rm -f "$EDITED"
PATCH='{"name":"Mail, new","login":{"password":"N3w-pa55word","uris":["https://mail.example.org","https://new.example.org"]},"fields":[{"name":"PIN","type":1,"value":"1111"},{"name":"PIN","type":1,"value":null},{"name":"Who","type":3,"value":null},{"name":"Note","type":0,"value":"plain"}]}'
BW_ITEM="$LOGIN" run "$PATCH" edit i-1
check "bw get item, bw encode and bw edit item, and the id said" '0|get item i-1|encode|edit item i-1|{"id":"i-1"}' \
    "$ST|$(argv_of)|$OUT"
check "a key given is set, and one not given kept" \
    '"Mail, new"|"the notes"|true|"fold-1"|"me@example.org"|"N3w-pa55word"|"otpauth://totp/Mail?secret=JBSWY3DPEHPK3PXP&period=60&digits=8"' \
    "$(edited '.name')|$(edited '.notes')|$(edited '.favorite')|$(edited '.folderId')|$(edited '.login.username')|$(edited '.login.password')|$(edited '.login.totp')"
check "  the addresses replaced, one already there keeping its match rule" \
    '[{"match":2,"uri":"https://mail.example.org"},{"match":null,"uri":"https://new.example.org"}]' "$(edited '.login.uris')"
check "  the fields replaced whole, in the order given" "PIN:1 PIN:1 Who:3 Note:0" \
    "$(jq -r '[.fields[] | "\(.name):\(.type)"] | join(" ")' "$EDITED" 2>/dev/null)"
check "  a hidden field given a value takes it, and one sent null keeps its own, the second PIN the second's" \
    '"1111"|"8765"' "$(edited '.fields[0].value')|$(edited '.fields[1].value')"
check "  and a linked field kept whole, its link with it" '{"name":"Who","value":null,"type":3,"linkedId":100}' \
    "$(edited '.fields[2]')"
check "the new password in no argv, and on bw encode's stdin" "0|1" \
    "$(grep -c 'N3w-pa55word' "$ARGV_LOG")|$(grep '^encode: ' "$STDIN_LOG" | grep -c 'N3w-pa55word')"
check "  and none of the item's secrets in any argv" "0" "$(grep -cE 'Old-pa55word|JBSWY3DPEHPK3PXP|4321|8765' "$ARGV_LOG")"
BW_ITEM="$LOGIN" run '{"notes":""}' edit i-1
check "\"\" clears a key, and the rest of the item is as it was, the fields among it" \
    '""|5|"4321"' "$(edited '.notes')|$(edited '.fields | length')|$(edited '.fields[0].value')"
BW_ITEM="$LOGIN" run '{"fields":[]}' edit i-1
check "  and fields: [] takes every field away" "[]" "$(edited '.fields')"
rm -f "$EDITED"
BW_ITEM="$LOGIN" run '{"card":{"number":"1"}}' edit i-1
check "a kind's keys on an item of another kind: refused, and nothing handed to bw edit item" \
    "1|That item is not a card, so it has no card to set.|get item i-1|absent" "$ST|$ERRS|$(argv_of)|$(is_there "$EDITED")"
BW_ITEM="$LOGIN" run '{"login":{"passwd":"x"}}' edit i-1
check "  a key no box is for, refused" "1|login has no passwd to set." "$ST|$ERRS"
BW_ITEM="$LOGIN" run '{"nmae":"x"}' edit i-1
check "  on the item itself too" "1|An item has no nmae to set." "$ST|$ERRS"
BW_ITEM="$LOGIN" run '{"fields":[{"name":"Gone","type":3}]}' edit i-1
check "  a linked field the item does not have, refused" "1|A linked field is only kept, and that item has none named Gone." "$ST|$ERRS"
BW_ITEM="$LOGIN" run '{"favorite":"yes"}' edit i-1
check "  favorite that is not true or false, refused" "1|favorite must be true or false." "$ST|$ERRS"
run 'not json' edit i-1
check "something that is not one JSON object: refused before bw" \
    "1|The changes must come on stdin as one JSON object.|" "$ST|$ERRS|$(argv_of)"
BW_ITEM="" BW_ERR="Not found." run '{"name":"x"}' edit i-9
check "an item bw does not have: bw's reason, and bw edit item not run" "1|Not found.|get item i-9" "$ST|$ERRS|$(argv_of)"
BW_ITEM="$LOGIN" BW_ERR="You do not have permission to edit this." run '{"name":"x"}' edit i-1
check "an edit bw refuses: its reason, and exit 1" "1|You do not have permission to edit this.|" "$ST|$ERRS|$OUT"
run '{"name":"x"}' edit '$(x)'
check "an id that is not one: the usage, and bw not run" "1|usage: $(basename "$CLI") edit <id>|" "$ST|$ERRS|$(argv_of)"
rm -f "$SESSION"
BW_ITEM="$LOGIN" run '{"name":"x"}' edit i-1
check "a locked vault edits nothing" "1|$LOCKED_SAYS|" "$ST|$ERRS|$(argv_of)"

step "create: a new item from bw's templates, their examples taken out"
session_for 3600
made() { jq -c "$1" "$MADE" 2>/dev/null; }
: > "$ARGV_LOG"; : > "$STDIN_LOG"; rm -f "$MADE"
run '{"type":"login","name":"New site","folderId":"fold-2","login":{"username":"me","password":"Fr3sh-pa55word","uris":["https://new.example.org"]},"fields":[{"name":"PIN","type":1,"value":"2468"}]}' create
check "a login: the two templates, bw encode and bw create item, and only the id said" \
    '0|create item|encode|get template item|get template item.login|{"id":"new-1"}' \
    "$ST|$(argv_of | tr '|' '\n' | LC_ALL=C sort | paste -sd'|' -)|$OUT"
check "  of the kind given, with what was given" \
    '1|"New site"|"fold-2"|{"uris":[{"match":null,"uri":"https://new.example.org"}],"username":"me","password":"Fr3sh-pa55word","totp":null,"fido2Credentials":[]}|[{"name":"PIN","value":"2468","type":1,"linkedId":null}]' \
    "$(made .type)|$(made .name)|$(made .folderId)|$(made .login)|$(made .fields)"
check "  and none of the templates' examples: no password, TOTP key, username, name or notes of theirs" "0|null" \
    "$(grep -cE 'myp@ssword123|JBSWY3DPEHPK3PXP|jdoe|Item name|Some notes' "$MADE")|$(made .notes)"
check "  the password in no argv, on bw encode's stdin, and not in the answer bw create gave back" "0|1|0" \
    "$(grep -c 'Fr3sh-pa55word' "$ARGV_LOG")|$(grep '^encode: ' "$STDIN_LOG" | grep -c 'Fr3sh-pa55word')|$(grep -c 'Fr3sh-pa55word' <<< "$OUT")"
run '{"type":"note","name":"Router","notes":"on the fridge"}' create
check "a note: a secure note's own, its text in notes" '2|{"type":0}|"on the fridge"|null' \
    "$(made .type)|$(made .secureNote)|$(made .notes)|$(made .login)"
run '{"type":"card","name":"Visa","card":{"number":"4111111111111111","code":"987","expMonth":"04"}}' create
check "a card, with nothing of the template's John Doe" '3|{"cardholderName":null,"brand":null,"number":"4111111111111111","expMonth":"04","expYear":null,"code":"987"}' \
    "$(made .type)|$(made .card)"
run '{"type":"identity","name":"Me","identity":{"firstName":"Jay","email":"jay@example.org"}}' create
check "an identity, the template's ssn and passport taken out" '4|"Jay"|"jay@example.org"|null|null' \
    "$(made .type)|$(made .identity.firstName)|$(made .identity.email)|$(made .identity.ssn)|$(made .identity.passportNumber)"
rm -f "$MADE"
run '{"type":"login"}' create
check "no name: refused before bw" "1|A new item needs a name.|" "$ST|$ERRS|$(argv_of)"
run '{"type":"sshkey","name":"x"}' create
check "a kind create does not make: refused before bw" "1|The type must be login, note, card or identity.|" "$ST|$ERRS|$(argv_of)"
run '{"type":"note","name":"x","login":{"password":"p"}}' create
check "  a kind's keys on another kind, refused before bw" "1|That item is not a login, so it has no login to set.|" \
    "$ST|$ERRS|$(argv_of)"
run '{"type":"login","name":"x","folderId":"../f"}' create
check "  and a folder that is not an id" "1|folderId is not the id of a folder." "$ST|$ERRS"
run '[]' create
check "something that is not one JSON object: refused before bw" "1|The item must come on stdin as one JSON object.|" \
    "$ST|$ERRS|$(argv_of)"
BW_NO_TEMPLATES=1 run '{"type":"login","name":"x"}' create
check "no template from bw: said, and nothing made" "1|bw gave no template to make the item from.|absent" \
    "$ST|$ERRS|$(is_there "$MADE")"
BW_ERR="Creating this item type is restricted by organizational policy." run '{"type":"login","name":"x"}' create
check "a create bw refuses: its reason, and exit 1" "1|Creating this item type is restricted by organizational policy.|" \
    "$ST|$ERRS|$OUT"
rm -f "$SESSION"
run '{"type":"login","name":"x"}' create
check "a locked vault makes nothing" "1|$LOCKED_SAYS|" "$ST|$ERRS|$(argv_of)"

# ── a new SSH key, made here or pasted ───────────────────────────────────────
#
# ssh-create and ssh-import, with the real ssh-keygen behind a stand-in that
# writes down its argv: the key made or read in a directory of the runtime
# directory's, its three parts handed to bw create item on stdin, and nothing
# of the key left behind or in any argv.
step "ssh-create and ssh-import: a key's three parts, made into an item"
STATE_KEYS="${SESSION%/*}"
left_behind() { find "$STATE_KEYS" -mindepth 1 -maxdepth 1 ! -name session ! -name ssh 2>/dev/null | paste -sd' ' -; }
if [[ -z "$REAL_SSH_KEYGEN" ]]; then
    skip "ssh-create and ssh-import not exercised: no ssh-keygen (openssh)"
else
    session_for 3600
    : > "$ARGV_LOG"; : > "$KEYGEN_LOG"; rm -f "$MADE"
    run '{"name":"Deploy","comment":"deploy@example.org","notes":"for the server"}' ssh-create
    MADE_PRIV=$(jq -r .sshKey.privateKey "$MADE" 2>/dev/null)
    MADE_PUB=$(jq -r .sshKey.publicKey "$MADE" 2>/dev/null)
    check "ssh-create: an Ed25519 key with its comment and no passphrase, by ssh-keygen" "0|ssh-keygen -q -t ed25519 -N  -C deploy@example.org" \
        "$ST|$(grep -- '-t ed25519' "$KEYGEN_LOG" | sed 's/ -f .*//')"
    check "  made into an SSH key item, the three parts from ssh-keygen" \
        "5|\"Deploy\"|\"for the server\"|-----BEGIN OPENSSH PRIVATE KEY-----|ssh-ed25519|deploy@example.org" \
        "$(made .type)|$(made .name)|$(made .notes)|$(head -n1 <<< "$MADE_PRIV")|$(cut -d' ' -f1 <<< "$MADE_PUB")|$(cut -d' ' -f3 <<< "$MADE_PUB")"
    check "  its fingerprint ssh-keygen's of its public half" \
        "$(printf '%s\n' "$MADE_PUB" | "$REAL_SSH_KEYGEN" -lf - 2>/dev/null | awk '{ print $2 }')" "$(jq -r .sshKey.keyFingerprint "$MADE" 2>/dev/null)"
    check "  answered with the new id, the public half and the fingerprint, and not the private half" \
        "new-1|$MADE_PUB|$(jq -r .sshKey.keyFingerprint "$MADE" 2>/dev/null)|0" \
        "$(jq -r '"\(.id)|\(.publicKey)|\(.fingerprint)"' <<< "$OUT" 2>&1)|$(grep -c 'PRIVATE KEY' <<< "$OUT")"
    check "  the private half in no argv, on bw encode's stdin" "0|1" \
        "$(grep -c "$(sed -n 2p <<< "$MADE_PRIV")" "$ARGV_LOG")|$(grep '^encode: ' "$STDIN_LOG" | grep -cF "$(sed -n 2p <<< "$MADE_PRIV")")"
    check "  and nothing of the key left in the state directory" "" "$(left_behind)"
    run '{"name":"Deploy"}' ssh-create
    check "  no comment: none, the public half its type and key alone" "0|2" "$ST|$(made '.sshKey.publicKey | split(" ") | length')"

    : > "$KEYGEN_LOG"
    run '{"comment":"x"}' ssh-create
    check "no name: refused, and ssh-keygen not run" "1|A new SSH key needs a name.|" "$ST|$ERRS|$(cat "$KEYGEN_LOG")"
    run $'{"name":"x","comment":"two\\nlines"}' ssh-create
    check "  a comment of two lines, refused" "1|The comment must be one line." "$ST|$ERRS"
    run '{"name":"x","passphrase":"p"}' ssh-create
    check "  and a key it does not take" "1|A new SSH key has no passphrase to set." "$ST|$ERRS"
    BW_ERR="The SSH key could not be imported: UnsupportedKeyType" run '{"name":"Deploy"}' ssh-create
    check "a create bw refuses: its reason, and still nothing of the key left" \
        "1|The SSH key could not be imported: UnsupportedKeyType|" "$ST|$ERRS|$(left_behind)"
    RUN_PATH="$(fake_without ssh-keygen):$SYS" run '{"name":"Deploy"}' ssh-create
    check "with no ssh-keygen: said, with the package that brings it" \
        "1|ssh-keygen is not installed, and it comes with openssh (pacman -S openssh)." "$ST|$ERRS"
    # The runtime directory's third step, on the disk: a key made there
    # would reach the disk, so none is.
    DISK_RT="$H/.local/state/quickshell-runtime/quickshell/bitwarden"
    mkdir -p "$DISK_RT"
    printf '%s\nKEY\n' "$(( $(date +%s) + 3600 ))" > "$DISK_RT/session"
    : > "$KEYGEN_LOG"
    NO_RUNTIME=1 run '{"name":"Deploy"}' ssh-create
    check "with the runtime directory on the disk: refused, and ssh-keygen not run" \
        "1|There is no session runtime directory to make the key in.|" "$ST|$ERRS|$(cat "$KEYGEN_LOG")"
    rm -rf "$H/.local/state/quickshell-runtime"

    mkdir -p "$WORK/import"
    "$REAL_SSH_KEYGEN" -q -t ed25519 -N '' -C 'pasted@example.org' -f "$WORK/import/plain"
    "$REAL_SSH_KEYGEN" -q -t ed25519 -N 'a passphrase' -C 'locked@example.org' -f "$WORK/import/locked"
    PASTED=$(sed 's/$/\r/' "$WORK/import/plain")
    PASTED=${PASTED%$'\r'}
    : > "$ARGV_LOG"; : > "$STDIN_LOG"; rm -f "$MADE"
    run "$(jq -nc --arg k "  $PASTED" '{name: "Pasted", privateKey: $k}')" ssh-import
    check "ssh-import: a key pasted with carriage returns, indented and with no last newline, laid out and read" \
        "0|same|$(cut -d' ' -f1,2 "$WORK/import/plain.pub")" \
        "$ST|$(cmp -s <(jq -j .sshKey.privateKey "$MADE" 2>/dev/null) "$WORK/import/plain" && echo same || echo changed)|$(made .sshKey.publicKey | tr -d '"' | cut -d' ' -f1,2)"
    check "  its fingerprint, and the answer's" \
        "$("$REAL_SSH_KEYGEN" -lf "$WORK/import/plain.pub" | awk '{ print $2 }')|$("$REAL_SSH_KEYGEN" -lf "$WORK/import/plain.pub" | awk '{ print $2 }')" \
        "$(jq -r .sshKey.keyFingerprint "$MADE" 2>/dev/null)|$(jq -r .fingerprint <<< "$OUT" 2>&1)"
    check "  read by ssh-keygen -y with an empty passphrase, from a file, and the key in no argv" "1|0" \
        "$(grep -c '^ssh-keygen -y -P  -f ' "$KEYGEN_LOG")|$(grep -cF "$(sed -n 2p "$WORK/import/plain")" "$ARGV_LOG")"
    check "  and nothing of it left behind" "" "$(left_behind)"
    rm -f "$MADE"
    run "$(jq -nc --rawfile k "$WORK/import/locked" '{name: "Locked", privateKey: $k}')" ssh-import
    check "a key with a passphrase: refused, saying how to take it off, nothing made and nothing left" \
        "1|That key has a passphrase. Take it off with ssh-keygen -p, then import the key again.|absent|" \
        "$ST|$ERRS|$(is_there "$MADE")|$(left_behind)"
    # KEY_DIR from the caller is not this run's: a directory it names is
    # never what the cleanup removes.
    mkdir -p "$WORK/precious"
    KEY_DIR="$WORK/precious" run '{"name":"Junk","privateKey":"not a key at all"}' ssh-import
    check "  something that is no key: ssh-keygen's reason, without the file it was read from" \
        "1|ssh-keygen could not read that key: |no path||present" \
        "$ST|${ERRS%%: *}: |$([[ "$ERRS" == *"$STATE_KEYS"* || "$ERRS" == *key.* ]] && echo "a path" || echo "no path")|$(left_behind)|$(is_there "$WORK/precious")"
    run '{"name":"Nothing"}' ssh-import
    check "  and no key at all, refused" "1|There is no private key to import." "$ST|$ERRS"
    rm -f "$SESSION"
    run '{"name":"Deploy"}' ssh-create
    check "a locked vault makes no key" "1|$LOCKED_SAYS|" "$ST|$ERRS|$(argv_of)"
fi

# ── generate ─────────────────────────────────────────────────────────────────
#
# bw generate, which needs no unlock: each flag checked, then handed as bw's
# own, and the password printed, or with --copy put on the clipboard as a
# copied secret is.
step "generate: a password or a passphrase, whatever the vault's state"
rm -f "$SESSION"
gen_argv() { run "" generate "$@"; printf '%s|%s' "$ST" "$(argv_of)"; }
run "" generate
check "no flags: all four kinds of character, which bw's own default is not" \
    "0|generate --uppercase --lowercase --number --special" "$ST|$(argv_of)"
check "  printed with one newline, with the vault locked, and no session handed to bw" "Gen3rated-Pa55word|1|" \
    "$OUT|$(wc -l < "$WORK/out")|$(session_of)"
check "--length 20 --upper --digits: those, as bw's own" "0|generate --length=20 --uppercase --number" \
    "$(gen_argv --length 20 --upper --digits)"
check "--lower --special" "0|generate --lowercase --special" "$(gen_argv --lower --special)"
check "a passphrase: --words, --separator, --capitalize and --number as bw's" \
    "0|generate --passphrase --words=5 --separator=_ --capitalize --includeNumber" \
    "$(gen_argv --passphrase --words 5 --separator _ --capitalize --number)"
check "  a dash as the separator, given as --separator=-" "0|generate --passphrase --separator=-" \
    "$(gen_argv --passphrase --separator -)"
check "  and a space" "0|generate --passphrase --separator= " "$(gen_argv --passphrase --separator ' ')"
check "--length 5 and 128, the two ends" "0|generate --length=5 --uppercase --lowercase --number --special 0|generate --length=128 --uppercase --lowercase --number --special" \
    "$(gen_argv --length 5) $(gen_argv --length 128)"
check "--length 08 is eight, in base 10" "0|generate --length=8 --uppercase --lowercase --number --special" "$(gen_argv --length 08)"
for v in 4 129 x '' -5 1e3; do
    run "" generate --length "$v"
    check "--length '$v': refused, and bw not run" "1|The length must be a whole number from 5 to 128.|" "$ST|$ERRS|$(argv_of)"
done
check "--words 3 and 20, the two ends" "0|generate --passphrase --words=3 0|generate --passphrase --words=20" \
    "$(gen_argv --passphrase --words 3) $(gen_argv --passphrase --words 20)"
for v in 2 21 three; do
    run "" generate --passphrase --words "$v"
    check "--words '$v': refused" "1|The number of words must be a whole number from 3 to 20.|" "$ST|$ERRS|$(argv_of)"
done
for v in '"' "'" ab '' $'\t'; do
    run "" generate --passphrase --separator "$v"
    check "--separator $(printf '%q' "$v"): refused" "1|The separator must be one printable character, and not a quote.|" \
        "$ST|$ERRS|$(argv_of)"
done
run "" generate --passphrase --length 20
check "a password's flag with --passphrase: refused" \
    "1|--length, --upper, --lower, --digits and --special are a password's, and not a passphrase's.|" "$ST|$ERRS|$(argv_of)"
run "" generate --words 4
check "  and a passphrase's without it" \
    "1|--words, --separator, --capitalize and --number are a passphrase's, so give --passphrase with them.|" "$ST|$ERRS|$(argv_of)"
run "" generate --length
check "a value missing: refused" "1|--length needs a value after it.|" "$ST|$ERRS|$(argv_of)"
run "" generate --ambiguous
check "a flag generate does not take: refused" "1|generate does not take --ambiguous.|" "$ST|$ERRS|$(argv_of)"
BW_GENERATED="" BW_ERR="Something went wrong." BW_RC=1 run "" generate
check "nothing from bw: its reason, and exit 1" "1|Something went wrong.|" "$ST|$ERRS|$OUT"
fresh_history
reset_clip
BW_GENERATED="C0pied-Pa55word" BW_CLIPBOARD_SECONDS=1 run "" generate --copy
check "--copy: onto the clipboard, marked, and only {\"copied\":true} said" \
    '0|{"copied":true}|C0pied-Pa55word|present' \
    "$ST|$OUT|$(cat "$CLIP/text__plain" 2>/dev/null)|$(is_there "$CLIP/.sensitive")"
check "  cleared by the clipboard's timer" "yes" "$(cleared_soon)"
: > "$SLEEP_LOG"
BW_GENERATED="C0pied-Pa55word" RUN_PATH="$SLEEPY:$(fake_without cliphist):$SYS" BW_CLIPBOARD_SECONDS=9 run "" generate --copy
cleared_after=""
for _ in $(seq 150); do cleared_after=$(head -n1 "$SLEEP_LOG"); [[ -n "$cleared_after" ]] && break; sleep 0.1; done
check "  after BW_CLIPBOARD_SECONDS" "9" "${cleared_after:-nothing}"
check "  and the password in no argv" "0" "$(grep -cE 'C0pied-Pa55word|Gen3rated-Pa55word' "$ARGV_LOG")"
RUN_PATH="$(fake_without wl-copy wl-paste):$SYS" run "" generate --copy
check "  with no wl-copy: said, and nothing printed" "1|$NOCLIP|" "$ST|$ERRS|$OUT"

# ── Secrets Manager ──────────────────────────────────────────────────────────
#
# The sm- verbs, over a bws and a secret-tool that write down their argv and
# what came on their stdin and in bws's environment: the token kept in the
# keyring and handed to bws in its environment alone, a secret's value never
# printed but by sm-reveal and never in any argv, and each verb without bws,
# without a token, and with both.
step "Secrets Manager: bws, and the token in the keyring"
TOKEN="0.good-token"
PROJECTS='[{"id":"p-1","organizationId":"o-1","name":"Production","creationDate":"2026-01-01T00:00:00Z","revisionDate":"2026-01-02T00:00:00Z"},{"id":"p-2","organizationId":"o-1","name":"Staging","creationDate":"2026-01-01T00:00:00Z","revisionDate":"2026-01-02T00:00:00Z"}]'
SECRETS='[{"id":"s-1","organizationId":"o-1","projectId":"p-1","key":"DB_PASSWORD","value":"Sm-value-0ne","note":"the database","creationDate":"2026-01-01T00:00:00Z","revisionDate":"2026-02-01T00:00:00Z"},{"id":"s-2","organizationId":"o-1","projectId":"p-9","key":"API_KEY","value":"Sm-value-tw0","note":"","creationDate":"2026-01-01T00:00:00Z","revisionDate":"2026-02-02T00:00:00Z"}]'
export BWS_PROJECTS="$PROJECTS" BWS_SECRETS="$SECRETS"
NOBWS="$(fake_without bws):$SYS"
NOKEYRING="$(fake_without secret-tool):$SYS"
bws_argv() { sed -n 's/^argv: //p' "$BWS_LOG" | paste -sd '|' -; }
bws_env() { sed -n 's/^env: //p' "$BWS_LOG" | sort -u | paste -sd '|' -; }
rm -f "$KEYRING"
: > "$BWS_LOG"

RUN_PATH="$NOBWS" run "" sm-status
check "sm-status with no bws and no token" '0|{"installed":false,"token":false,"server":""}' "$ST|$OUT"
RUN_PATH="$(fake_without bws secret-tool):$SYS" run "" sm-status
check "  nor secret-tool, which it does not need to answer" '0|{"installed":false,"token":false,"server":""}' "$ST|$OUT"
BW_SERVER=https://vault.example.org run "" sm-status
check "the server: the vault's own, as bw config server says it" '{"installed":true,"token":false,"server":"https://vault.example.org"}|config server' \
    "$OUT|$(argv_all)"
BW_SERVER=https://bitwarden.com run "" sm-status
check "  none for bw's https://bitwarden.com, the US cloud, where bws goes by itself" '""' "$(jq -c .server <<< "$OUT")"
BW_SM_SERVER=https://sm.example.org/ BW_SERVER=https://vault.example.org run "" sm-status
check "  BW_SM_SERVER where it is set, its slash taken off, and bw not asked" '"https://sm.example.org"|' \
    "$(jq -c .server <<< "$OUT")|$(argv_of)"
BW_SM_SERVER='not a server' BW_SERVER=https://vault.example.org run "" sm-status
check "  a BW_SM_SERVER that is no address is no value, so bw's" '"https://vault.example.org"' "$(jq -c .server <<< "$OUT")"
RUN_PATH="$(fake_without bw):$SYS" run "" sm-status
check "  and with no bw, none" '""' "$(jq -c .server <<< "$OUT")"

step "sm-token: checked by bws, then kept in the keyring"
: > "$ARGV_LOG"; : > "$STDIN_LOG"; : > "$BWS_LOG"
RUN_PATH="$NOBWS" run "$TOKEN" sm-token
check "with no bws: said, and nothing kept" "1|bws is not installed.|absent" "$ST|$ERRS|$(is_there "$KEYRING")"
RUN_PATH="$NOKEYRING" run "$TOKEN" sm-token
check "with no secret-tool: said, and bws not asked" \
    "1|secret-tool is not installed, so there is nowhere to keep the access token. It comes with libsecret (pacman -S libsecret).|" \
    "$ST|$ERRS|$(bws_argv)"
run "" sm-token
check "no token on stdin: said" "1|No access token was given.|" "$ST|$ERRS|$(bws_argv)"
run "0.bad-token" sm-token
check "a token bws refuses: its reason, and nothing kept" \
    "1|bws did not take that token: Access token is not in a valid format|absent" "$ST|$ERRS|$(is_there "$KEYRING")"
BWS_ORGLESS=1 run "$TOKEN" sm-token
check "  one bws logs as having no organisation, with nothing printed: the log's words, and nothing kept" \
    "1|bws did not take that token: Access token isn't associated to an organization.|absent" "$ST|$ERRS|$(is_there "$KEYRING")"
SECRET_DENY=1 run "$TOKEN"$'\n' sm-token
check "a keyring that will not keep it: its reason, and exit 1" \
    "1|The keyring did not keep the token: secret-tool: Cannot create an item in a locked collection|absent" \
    "$ST|$ERRS|$(is_there "$KEYRING")"
: > "$BWS_LOG"
BW_SM_SERVER=https://sm.example.org run "$TOKEN"$'\r\n' sm-token
check "a good one: checked with bws project list, kept, and sm-status said" \
    '0|--color no --output json project list|{"installed":true,"token":true,"server":"https://sm.example.org"}' \
    "$ST|$(bws_argv)|$OUT"
check "  the keyring holding it exactly, with no newline or carriage return" "same" \
    "$(cmp -s "$KEYRING" <(printf '%s' "$TOKEN") && echo same || echo changed)"
check "  stored under a label, with service jayos-bitwarden and kind bws-token, from secret-tool's stdin" \
    "secret-tool store --label=Bitwarden Secrets Manager access token (jayos-bitwarden) service jayos-bitwarden kind bws-token|store: $TOKEN" \
    "$(grep '^secret-tool store' "$ARGV_LOG" | tail -n1)|$(grep '^store: ' "$STDIN_LOG" | tail -n1)"
check "  handed to bws in its environment, with the server" "token=$TOKEN server=https://sm.example.org" "$(bws_env)"
check "  and in no argv, bws's, secret-tool's or anything's" "0" "$(grep -cF "$TOKEN" "$ARGV_LOG")"

step "sm-projects, sm-list, sm-copy and sm-reveal"
: > "$BWS_LOG"
run "" sm-projects
check "sm-projects: each project's id and name" '0|[{"id":"p-1","name":"Production"},{"id":"p-2","name":"Staging"}]|--color no --output json project list' \
    "$ST|$OUT|$(bws_argv)"
check "  the kept token in bws's environment, and no server for the US cloud" "token=$TOKEN server=" "$(bws_env)"
: > "$BWS_LOG"
BWS_SERVER_URL=https://elsewhere.example BWS_ACCESS_TOKEN=0.inherited SM_TOKEN_GIVEN=0.inherited SM_SERVER=https://elsewhere.example \
    run "" sm-projects
check "  and none of the caller's BWS_SERVER_URL, BWS_ACCESS_TOKEN, SM_TOKEN_GIVEN or SM_SERVER reaching bws" \
    "0|token=$TOKEN server=" "$ST|$(bws_env)"
: > "$BWS_LOG"
BW_SM_SERVER=https://sm.example.org run "" sm-list
check "sm-list: every secret's id, key, note, project and its name, and when it changed" \
    '0|[{"id":"s-1","key":"DB_PASSWORD","note":"the database","projectId":"p-1","projectName":"Production","revisionDate":"2026-02-01T00:00:00Z"},{"id":"s-2","key":"API_KEY","note":"","projectId":"p-9","projectName":"","revisionDate":"2026-02-02T00:00:00Z"}]' \
    "$ST|$OUT"
check "  and no value, though bws gave every one" "0" "$(grep -cE 'Sm-value-0ne|Sm-value-tw0' <<< "$OUT")"
check "  from bws project list and bws secret list, each with the server" \
    "--color no --output json project list|--color no --output json secret list|token=$TOKEN server=https://sm.example.org" \
    "$(bws_argv)|$(bws_env)"
BWS_ERR="Received error message from server: [403 Forbidden]" run "" sm-list
check "  and where bws refuses, its reason" "1|Received error message from server: [403 Forbidden]|" "$ST|$ERRS|$OUT"
fresh_history
reset_clip
: > "$BWS_LOG"
BW_CLIPBOARD_SECONDS=1 run "" sm-copy s-1
check "sm-copy: bws secret get, and the value onto the clipboard, marked" \
    '0|{"copied":true}|--color no --output json secret get s-1|Sm-value-0ne|present' \
    "$ST|$OUT|$(bws_argv)|$(cat "$CLIP/text__plain" 2>/dev/null)|$(is_there "$CLIP/.sensitive")"
check "  and cleared by the clipboard's timer" "yes" "$(cleared_soon)"
run "" sm-reveal s-2
check "sm-reveal: the value, with one newline after it" "S m - v a l u e - t w 0 \\n|0" "$(out_chars)|$ST"
run "" sm-reveal s-404
check "  a secret bws has not: its reason, and nothing printed" "1|Resource not found.|" "$ST|$ERRS|$OUT"
run "" sm-copy '--all'
check "  an id that is not one: the usage, and bws not run" "1|usage: $(basename "$CLI") sm-copy <id>" "$ST|$ERRS"

step "sm-create and sm-edit: through jayos-bitwarden-sm, the value on its stdin"
smh_argv() { sed -n 's/^argv: //p' "$SMH_LOG" | paste -sd '|' -; }
smh_env() { sed -n 's/^env: //p' "$SMH_LOG" | sort -u | paste -sd '|' -; }
smh_stdin() { sed -n 's/^stdin: //p' "$SMH_LOG" | tail -n1; }
: > "$BWS_LOG"; : > "$ARGV_LOG"; : > "$SMH_LOG"
NEW_SECRET='{"key":"NEW_KEY","value":"Sm-value-thr33","note":"n","projectId":"p-1"}'
BWS_SERVER_URL=https://elsewhere.example run "$NEW_SECRET" sm-create
check "sm-create: the helper's create, and the id it said" '0|{"id":"s-new"}|create' "$ST|$OUT|$(smh_argv)"
check "  handed the request whole on its stdin" "$NEW_SECRET" "$(smh_stdin)"
check "  the kept token in its environment, and no server for the US cloud, not even the caller's" \
    "token=$TOKEN server=" "$(smh_env)"
check "  and bws never run" "" "$(bws_argv)"
: > "$SMH_LOG"
BW_SM_SERVER=https://sm.example.org/ BWS_SERVER_URL=https://elsewhere.example BWS_ACCESS_TOKEN=0.inherited \
    run '{"value":"Sm-value-f0ur"}' sm-edit s-1
check "sm-edit of the value: the helper's edit of that id, and the id said" '0|{"id":"s-1"}|edit s-1' \
    "$ST|$OUT|$(smh_argv)"
check "  the server handed as bws is, and none of the caller's token or server" \
    "token=$TOKEN server=https://sm.example.org" "$(smh_env)"
check "  and the value on its stdin alone" '{"value":"Sm-value-f0ur"}' "$(smh_stdin)"
: > "$SMH_LOG"; : > "$BWS_LOG"
run '{"key":"-DB_PASS","note":"moved","projectId":"p-2"}' sm-edit s-1
check "sm-edit of the key, note and project: the helper too, one way to change a secret, and no bws" \
    '0|edit s-1|{"key":"-DB_PASS","note":"moved","projectId":"p-2"}|' "$ST|$(smh_argv)|$(smh_stdin)|$(bws_argv)"
SMH_ERR="This access token may not change that secret." run '{"value":"v"}' sm-edit s-1
check "  a refusal of the helper's: its sentence, and nothing on stdout" \
    "1|This access token may not change that secret.|" "$ST|$ERRS|$OUT"
SMH_ERR="" SMH_OUT='{"id":"--all"}' run '{"value":"v"}' sm-edit s-1
check "  an id from the helper that is no id: refused" "1|jayos-bitwarden-sm did not say the secret's id.|" \
    "$ST|$ERRS|$OUT"
SMH_OUT='not json' run "$NEW_SECRET" sm-create
check "  nor an answer that is not its JSON" "1|jayos-bitwarden-sm did not say the secret's id." "$ST|$ERRS"
SMH_OUT='{"id":"s-9","value":"Sm-value-0ne"}' run "$NEW_SECRET" sm-create
check "  and only the id said again, whatever else it printed" '0|{"id":"s-9"}' "$ST|$OUT"
: > "$SMH_LOG"
run '{"key":"NEW_KEY","value":"v"}' sm-create
check "  what it was given checked first, the helper not run: no project" "1|A new secret needs a project.|" \
    "$ST|$ERRS|$(smh_argv)"
run '{"key":"NEW_KEY","value":"v","projectId":"p-1","colour":"red"}' sm-create
check "  and a key it does not take" "1|A secret has no colour to set." "$ST|$ERRS"
run '{"key":"K","projectId":"p-1"}' sm-create
check "  and a new secret with no value" "1|A new secret needs a value." "$ST|$ERRS"
run '{}' sm-edit s-1
check "  nothing to change: said" "1|There is nothing to change." "$ST|$ERRS"
run '{"projectId":"../p"}' sm-edit s-1
check "  a project that is not an id: refused" "1|projectId is not the id of a project." "$ST|$ERRS"
run 'nope' sm-edit s-1
check "  something that is not one JSON object: refused" "1|The secret must come on stdin as one JSON object." "$ST|$ERRS"
run '{"key":"K"}' sm-edit
check "  no id: the usage" "1|usage: $(basename "$CLI") sm-edit <id>" "$ST|$ERRS"
check "  and none of those reached the helper" "" "$(smh_argv)"
RUN_PATH="$NOBWS" run "$NEW_SECRET" sm-create
check "sm-create needs no bws, which it does not run" '0|{"id":"s-new"}' "$ST|$OUT"
mv "$LAID/lib/jayos-bitwarden/jayos-bitwarden-sm" "$WORK/helper.away"
run "$NEW_SECRET" sm-create
check "with no helper beside the command: said, before anything is read" \
    "1|This package's Secrets Manager helper, jayos-bitwarden-sm, is missing, so install jayos-bitwarden again.|" \
    "$ST|$ERRS|$OUT"
cat > "$FAKE/jayos-bitwarden-sm" <<STUB
#!/usr/bin/env bash
printf '%s\\n' "\$*" >> "$WORK/onpath.log"
echo '{"id":"s-path"}'
STUB
chmod +x "$FAKE/jayos-bitwarden-sm"
: > "$WORK/onpath.log"
run "$NEW_SECRET" sm-create
check "  and one of that name on PATH is never run, nor handed the token" "1|" "$ST|$(cat "$WORK/onpath.log")"
rm -f "$FAKE/jayos-bitwarden-sm"
mv "$WORK/helper.away" "$LAID/lib/jayos-bitwarden/jayos-bitwarden-sm"
chmod 644 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-sm"
run "$NEW_SECRET" sm-create
check "  and one there that cannot be run is missing too" "1|This package's Secrets Manager helper, jayos-bitwarden-sm, is missing, so install jayos-bitwarden again." \
    "$ST|$ERRS"
chmod 755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-sm"
ln -s "$CLI" "$WORK/jayos-bitwarden-link"
: > "$SMH_LOG"
printf '%s' "$NEW_SECRET" | env -i HOME="$H" PATH="$FAKE:$SYS" XDG_RUNTIME_DIR="$RT" ARGV_LOG="$ARGV_LOG" \
    SMH_LOG="$SMH_LOG" KEYRING="$KEYRING" BWS_LOG="$BWS_LOG" bash "$WORK/jayos-bitwarden-link" sm-create >"$WORK/out" 2>"$WORK/err"
check "run through a link, the helper is found beside where the command really is" "0|create" "$?|$(smh_argv)"
rm -f "$WORK/jayos-bitwarden-link"
check "and no secret's value in any argv, in any case above" "0" \
    "$(grep -cE 'Sm-value-0ne|Sm-value-tw0|Sm-value-thr33|Sm-value-f0ur' "$ARGV_LOG")"

step "sm-delete and sm-forget"
: > "$BWS_LOG"
run "" sm-delete s-2
check "sm-delete: bws secret delete, and deleted said" '0|--color no --output json secret delete s-2|{"deleted":true}' \
    "$ST|$(bws_argv)|$OUT"
BWS_ERR="Received error message from server: [404 Not Found]" run "" sm-delete s-2
check "  a delete bws refuses: its reason" "1|Received error message from server: [404 Not Found]|" "$ST|$ERRS|$OUT"
run "" sm-forget
check "sm-forget: the token out of the keyring, and sm-status said" '0|{"installed":true,"token":false,"server":""}|absent' \
    "$ST|$OUT|$(is_there "$KEYRING")"
printf '%s' "$TOKEN" > "$KEYRING"
RUN_PATH="$NOBWS" run "" sm-forget
check "  with no bws too, so a token outlives no bws taken off" '0|{"installed":false,"token":false,"server":""}|absent' \
    "$ST|$OUT|$(is_there "$KEYRING")"
RUN_PATH="$NOKEYRING" run "" sm-forget
check "  and with no secret-tool, nothing to forget" '0|{"installed":true,"token":false,"server":""}' "$ST|$OUT"

step "every sm- verb without bws, and without a token"
printf '%s' "$TOKEN" > "$KEYRING"
for verb in sm-token sm-projects sm-list sm-copy sm-reveal sm-delete; do
    : > "$BWS_LOG"
    RUN_PATH="$NOBWS" run '{"key":"K"}' "$verb" s-1
    check "$verb with no bws: bws is not installed., and exit 1" "1|bws is not installed.|" "$ST|$ERRS|$OUT"
done
rm -f "$KEYRING"
for verb in sm-projects sm-list sm-copy sm-reveal sm-create sm-edit sm-delete; do
    : > "$BWS_LOG"
    run '{"key":"K"}' "$verb" s-1
    check "$verb with no token: said, and bws not run" \
        "1|There is no Secrets Manager access token kept here, so give one first.||" "$ST|$ERRS|$OUT|$(bws_argv)"
done
RUN_PATH="$NOKEYRING" run "" sm-list
check "  and with no secret-tool, which keeps it, said so" \
    "1|secret-tool is not installed, so there is nowhere to keep the access token. It comes with libsecret (pacman -S libsecret)." \
    "$ST|$ERRS"
unset BWS_PROJECTS BWS_SECRETS

# ── a PIN or a face ──────────────────────────────────────────────────────────
#
# pin-set, unlock --pin, the soft lock, lock --master, pin-clear, and the face's
# verbs, against the stand-in jayos-bitwarden-unlock above: what the command
# hands it, on its stdin and in its argv, what it keeps where, and the four
# keys it answers with. The real helper runs further on, where it is built.
SEALED_T="$RT/quickshell/bitwarden/sealed"
SEALED_DISK="$KEPT_DIR/sealed"
PIN_REC="$KEPT_DIR/pin"
PIN_COUNT="$KEPT_DIR/pin-tries"
# held: the four keys of the last answer, as one line.
held() { jq -r '"\(.pinSet) \(.pin) \(.pinTries) \(.face)"' <<< "$OUT" 2>/dev/null; }
bw_locks() { grep -c '^argv: lock' "$BW_LOG"; }
clean_unlocks() { rm -f "$SESSION" "$KEPT" "$MARK" "$PIN_REC" "$PIN_COUNT" "$SEALED_T" "$SEALED_DISK" "$FACE_RING"; }
clean_unlocks

step "pin-set: a PIN for a vault that is unlocked"
run $'2468\n' pin-set
check "with no session: locked, saying so, and no PIN asked for" "locked|$LOCKED_SAYS|absent|0" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(is_there "$PIN_REC")|$(grep -c '^jayos-bitwarden-unlock pin-set' "$ARGV_LOG")"
session_for 3600
: > "$ARGV_LOG"; : > "$UNLOCK_LOG"
run $'2468\n' pin-set
# Every run with BW_FACE not 1 lets go of a face's key (face-drop), which
# these cases read past.
check "with one: the helper's pin-set over the record and the count, then the session sealed to it" \
    "pin-set $PIN_REC $PIN_COUNT|seal $PIN_REC $SEALED_T $PIN_COUNT" \
    "$(sed -n 's/^jayos-bitwarden-unlock //p' "$ARGV_LOG" | grep -v '^face-drop' | paste -sd'|' -)"
check "  the PIN on the helper's stdin, and the session key on seal's" "pin-set $PIN_REC $PIN_COUNT: 2468|seal $PIN_REC $SEALED_T $PIN_COUNT: KEY" \
    "$(grep -vE '^(face-drop|$)' "$UNLOCK_LOG" | paste -sd'|' -)"
check "  and neither in any argv" "0|0" "$(grep -c 2468 "$ARGV_LOG")|$(grep -cw KEY "$ARGV_LOG")"
check "  answering unlocked, a PIN set that can unlock, five tries and no face" "0|unlocked|true true 5 false" \
    "$ST|$(jq -r .state <<< "$OUT")|$(held)"
check "  the record under the state directory, and the sealed session under the runtime directory, 0700 both" \
    "present|present|700|700" "$(is_there "$PIN_REC")|$(is_there "$SEALED_T")|$(mode_of "$KEPT_DIR")|$(mode_of "${SEALED_T%/*}")"
run $'24\n' pin-set
check "a PIN the helper refuses: its reason, still unlocked, and the PIN set before kept" \
    "unlocked|A PIN is 4 to 64 characters, none of them a control character.|PIN:2468" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(cat "$PIN_REC")"

step "the soft lock: a vault a PIN can open is locked without bw lock"
BW_LIVE_KEY=KEY run "" lock
check "lock with the PIN armed: the session wiped, the sealed session kept, and no bw lock" \
    "locked|absent|present|0|true true 5 false" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$SESSION")|$(is_there "$SEALED_T")|$(bw_locks)|$(held)"
BW_STATUS='{"status":"locked","userEmail":"a@b.c"}' run "" status
check "  and status says locked, a PIN can unlock" "locked|true true 5 false|0" \
    "$(jq -r .state <<< "$OUT")|$(held)|$(bw_locks)"

step "unlock --pin"
: > "$ARGV_LOG"; : > "$UNLOCK_LOG"
BW_LIVE_KEY=KEY run $'2468\n' unlock --pin
check "the right PIN: the helper's open, the PIN on its stdin, and the key it gives kept" \
    "open $PIN_REC $SEALED_T $PIN_COUNT 5: 2468|unlocked|KEY" \
    "$(grep '^open ' "$UNLOCK_LOG")|$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION")"
check "  checked with bw unlock --check under that key, in its environment and in no argv" \
    "unlock --check|KEY|0" \
    "$(sed -n 's/^argv: //p' "$BW_LOG" | grep -x 'unlock --check')|$(grep -A2 '^argv: unlock --check' "$BW_LOG" | sed -n 's/^session: //p')|$(grep -c 2468 "$ARGV_LOG")"
check "  and sealed again, the count cleared, five tries" "1|true true 5 false" \
    "$(grep -c '^seal ' "$UNLOCK_LOG")|$(held)"
rm -f "$SESSION"
BW_LIVE_KEY=KEY run $'1111\n' unlock --pin
check "a wrong PIN: locked, saying so, four tries left, and no session" \
    "locked|That is not the PIN.|true true 4 false|absent" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(held)|$(is_there "$SESSION")"
for _ in 1 2 3; do BW_LIVE_KEY=KEY run $'1111\n' unlock --pin; done
check "  three more: one left" "true true 1 false" "$(held)"
: > "$MARK"
BW_LIVE_KEY=KEY run $'1111\n' unlock --pin
check "  the fifth: the sealed session wiped, no tries left, the record kept, and bw locked, since nothing else can open it" \
    "locked|That was the last wrong PIN allowed, so the master password is needed once.|true false 0 false|absent|present|1|absent" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(held)|$(is_there "$SEALED_T")|$(is_there "$PIN_REC")|$(bw_locks)|$(is_there "$MARK")"
BW_LIVE_KEY=KEY run $'2468\n' unlock --pin
check "  and then even the right PIN cannot, until the master password is typed" \
    "locked|The PIN cannot unlock until the master password has been typed once.|true false 0 false" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(held)"
: > "$UNLOCK_LOG"
BW_KEY=NEWKEY run $'hunter2\n' unlock
check "the master password re-arms it, sealing its new key with no PIN asked: five tries, and bw marked" \
    "unlocked|seal $PIN_REC $SEALED_T $PIN_COUNT: NEWKEY|true true 5 false|present" \
    "$(jq -r .state <<< "$OUT")|$(grep '^seal ' "$UNLOCK_LOG")|$(held)|$(is_there "$MARK")"
rm -f "$SESSION"
# With BW_CLEANEXIT in the environment besides, by which bw would say of any
# key that it opens the vault.
BW_CLEANEXIT=1 BW_LIVE_KEY=OTHER run $'2468\n' unlock --pin
check "a sealed key bw no longer takes -- locked in a terminal since -- is wiped, and bw locked" \
    "locked|absent|absent|1" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$SEALED_T")|$(is_there "$SESSION")|$(bw_locks)"
check "  saying the master password is needed" \
    "That key no longer opens the vault, which was locked another way since, so unlock with the master password once." \
    "$(jq -r .message <<< "$OUT")"
run "" unlock --sideways
check "unlock with another flag: refused, and bw not asked" \
    "locked|unlock takes the master password on stdin, or --pin or --face.|" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(argv_of)"
rm -f "$PIN_REC"
run $'2468\n' unlock --pin
check "unlock --pin with no PIN set: said, and no helper asked" "There is no PIN set, so unlock with the master password." \
    "$(jq -r .message <<< "$OUT")"

step "after a restart, and with BW_PIN_AFTER_RESTART"
clean_unlocks
session_for 3600
run $'2468\n' pin-set
RT2="$WORK/run-after-restart"
mkdir -p "$RT2"; chmod 700 "$RT2"
BW_STATUS='{"status":"locked"}' RUNTIME_DIR="$RT2" run "" status
check "a restart, a runtime directory made afresh: the PIN set, but unable to unlock, and bw locked, since nothing can open it" \
    "locked|true false 5 false|1|absent" "$(jq -r .state <<< "$OUT")|$(held)|$(bw_locks)|$(is_there "$MARK")"
RUNTIME_DIR="$RT2" run $'2468\n' unlock --pin
check "  unlock --pin says the master password is needed first" \
    "The PIN cannot unlock until the master password has been typed once." "$(jq -r .message <<< "$OUT")"
BW_PIN_AFTER_RESTART=1 BW_STATUS='{"status":"unlocked"}' run "" status
check "BW_PIN_AFTER_RESTART=1: the sealed session moved onto the disk, 0600, and wiped from the runtime directory" \
    "present|absent|600|true true 5 false" \
    "$(is_there "$SEALED_DISK")|$(is_there "$SEALED_T")|$(mode_of "$SEALED_DISK")|$(held)"
BW_STATUS='{"status":"locked"}' BW_PIN_AFTER_RESTART=1 RUNTIME_DIR="$RT2" run "" status
check "  so that after a restart the PIN can still unlock" "true true 5 false|0" "$(held)|$(bw_locks)"
BW_LIVE_KEY=KEY BW_PIN_AFTER_RESTART=1 RUNTIME_DIR="$RT2" run $'2468\n' unlock --pin
check "  and does" "unlocked|open $PIN_REC $SEALED_DISK $PIN_COUNT 5: 2468" \
    "$(jq -r .state <<< "$OUT")|$(grep '^open ' "$UNLOCK_LOG" | tail -n1)"
BW_STATUS='{"status":"unlocked"}' run "" status
check "set back to 0, the sealed session moves back to the runtime directory, and off the disk" \
    "present|absent" "$(is_there "$SEALED_T")|$(is_there "$SEALED_DISK")"

step "lock --master, pin-clear and logout"
clean_unlocks
session_for 3600
run $'2468\n' pin-set
BW_FACE=1 run "" face-on
BW_FACE=1 run "" lock --master
check "lock --master: the session, the sealed session and the face's key gone, and bw locked; the record kept" \
    "locked|absent|absent|absent|1|present|true false 5 false" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$SESSION")|$(is_there "$SEALED_T")|$(is_there "$FACE_RING")|$(bw_locks)|$(is_there "$PIN_REC")|$(held)"
session_for 3600
run $'2468\n' pin-set
run "" pin-clear
check "pin-clear: the record, the count and the sealed session gone; the vault still unlocked" \
    "unlocked|absent|absent|false false 5 false" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$PIN_REC")|$(is_there "$SEALED_T")|$(held)"
run $'2468\n' pin-set
run "" lock
: > "$MARK"
run "" pin-clear
check "  and over a vault soft-locked with nothing else to open it, bw locked" "locked|1|absent" \
    "$(jq -r .state <<< "$OUT")|$(bw_locks)|$(is_there "$MARK")"
session_for 3600
run $'2468\n' pin-set
run "" logout
check "logout: the PIN's record, count and sealed session gone with the account, and no mark" \
    "unauthenticated|absent|absent|absent|false false 5 false" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$PIN_REC")|$(is_there "$SEALED_T")|$(is_there "$MARK")|$(held)"
check "pin-set and pin-clear, every answer one JSON object with the four keys" "" \
    "$(grep -E $'^(pin-set|pin-clear)\t' "$WORK/corpus" | cut -f2- | jq -r 'select(has("pinSet") and has("pin") and has("pinTries") and has("face") | not)' 2>&1)"

step "a face"
clean_unlocks
: > "$UNLOCK_LOG"
BW_FACE=1 BW_KEY=FACEKEY run $'hunter2\n' unlock
check "BW_FACE=1: an unlock puts its key in the keyring, the idle lock its timeout, on the helper's stdin" \
    "face-put 900: FACEKEY|unlocked|false false 5 true" \
    "$(grep '^face-put' "$UNLOCK_LOG")|$(jq -r .state <<< "$OUT")|$(held)"
check "  and the key in no argv" "0" "$(grep -c FACEKEY "$ARGV_LOG")"
BW_FACE=1 run "" lock
check "lock with a face's key held: soft, no bw lock" "locked|0|false false 5 true" \
    "$(jq -r .state <<< "$OUT")|$(bw_locks)|$(held)"
: > "$ARGV_LOG"
BW_FACE=1 BW_LIVE_KEY=FACEKEY run "" unlock --face
check "unlock --face: the helper asked of quickshell-lock-howdy, and the key it gives kept" \
    "face-get quickshell-lock-howdy|unlocked|FACEKEY" \
    "$(sed -n 's/^jayos-bitwarden-unlock //p' "$ARGV_LOG" | grep '^face-get')|$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION")"
rm -f "$SESSION"
: > "$ARGV_LOG"
BW_FACE=1 BW_FACE_SERVICE=my-face BW_LIVE_KEY=FACEKEY run "" unlock --face
check "  BW_FACE_SERVICE names another service" "face-get my-face" \
    "$(sed -n 's/^jayos-bitwarden-unlock //p' "$ARGV_LOG" | grep '^face-get')"
rm -f "$SESSION"
BW_FACE=1 FACE_SAYS=no BW_LIVE_KEY=FACEKEY run "" unlock --face
check "a face not recognised: locked, the helper's words, the key still held" \
    "locked|The face was not recognised.|absent|present" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(is_there "$SESSION")|$(is_there "$FACE_RING")"
BW_FACE=1 FACE_SAYS=noservice BW_LIVE_KEY=FACEKEY run "" unlock --face
check "no face service: said" "locked|/etc/pam.d/quickshell-lock-howdy is not there, so face unlock is not set up (jayos-hello's setup writes it)." \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"
run "" unlock --face
check "unlock --face with BW_FACE not 1: said, and the key let go of by the run's settling" \
    "locked|Face unlock is off, so turn it on in the vault's settings first.|absent|false false 5 false" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(is_there "$FACE_RING")|$(held)"
BW_FACE=1 run "" unlock --face
check "with no key held: the helper's words" \
    "No key is held for a face, so unlock with the master password or the PIN once." "$(jq -r .message <<< "$OUT")"
printf 'STALE\n900\n' > "$FACE_RING"
BW_FACE=1 BW_LIVE_KEY=FACEKEY run "" unlock --face
check "a held key bw no longer takes: let go of, locked, and saying so" "locked|absent" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$FACE_RING")"
session_for 3600
BW_FACE=1 run "" face-on
check "face-on: the session put in the keyring now" "unlocked|KEY|false false 5 true" \
    "$(jq -r .state <<< "$OUT")|$(head -n1 "$FACE_RING")|$(held)"
BW_FACE=1 BW_LOCK_ON=screen run "" face-on
check "  under a setting with no idle lock, with no timeout" "0" "$(sed -n 2p "$FACE_RING")"
run "" face-on
check "  and with BW_FACE not 1, refused" "unlocked|Face unlock is off, so turn it on in the vault's settings first." \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"
BW_FACE=1 FACE_RING_DENY=1 run "" face-on
check "  a keyring that will not take it: its words" "The kernel's keyring did not take the key: Operation not permitted" \
    "$(jq -r .message <<< "$OUT")"
BW_FACE=1 run "" face-on
: > "$UNLOCK_LOG"
BW_FACE=1 BW_LIST='[]' run "" list
check "a use of the session, under idle, makes the face's key new with its timeout" "face-put 900: KEY" \
    "$(grep -m1 '^face-put' "$UNLOCK_LOG")"
BW_FACE=1 run "" face-off
check "face-off: the key let go of" "unlocked|absent|false false 5 false" \
    "$(jq -r .state <<< "$OUT")|$(is_there "$FACE_RING")|$(held)"
: > "$UNLOCK_LOG"
BW_FACE=1 BW_LIST='[]' run "" list
check "  and a use after it puts none back" "" "$(grep '^face-put' "$UNLOCK_LOG")"
rm -f "$SESSION"
run "" face-on
check "face-on with the vault locked: said" "locked|$LOCKED_SAYS" "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")"

step "with the helper missing"
clean_unlocks
mv "$LAID/lib/jayos-bitwarden/jayos-bitwarden-unlock" "$WORK/unlock.away"
session_for 3600
run $'2468\n' pin-set
check "pin-set: unlocked, and the package said to be broken" \
    "unlocked|This package's unlock helper, jayos-bitwarden-unlock, is missing, so install jayos-bitwarden again.|false false 5 false" \
    "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(held)"
run "" lock
check "and a lock is a lock, bw's too" "locked|1" "$(jq -r .state <<< "$OUT")|$(bw_locks)"
mv "$WORK/unlock.away" "$LAID/lib/jayos-bitwarden/jayos-bitwarden-unlock"
clean_unlocks

# The real helper, where one is built: sm/target's, release or debug, which
# tools/check.sh and packaging/steps.sh build before this suite runs. Its PIN
# verbs are the real ones, Argon2id at the cost the program derives at; its
# face verbs are the stand-in's, through a wrapper in front of it, so that no
# case reaches the person's own keyring, whose key of this name a real
# face-drop would let go of.
step "the real jayos-bitwarden-unlock: a PIN, at the cost it derives at"
REAL_UNLOCK=""
for b in "$ROOT/sm/target/release/jayos-bitwarden-unlock" "$ROOT/sm/target/debug/jayos-bitwarden-unlock"; do
    [[ -x "$b" ]] && { REAL_UNLOCK=$b; break; }
done
if [[ -z "$REAL_UNLOCK" ]]; then
    skip "the real unlock helper not exercised: none is built under sm/target (cargo build --manifest-path sm/Cargo.toml)"
else
    REAL="$WORK/real/usr"
    install -Dm755 "$CLI" "$REAL/bin/jayos-bitwarden"
    install -Dm755 "$REAL_UNLOCK" "$REAL/lib/jayos-bitwarden/real-unlock"
    install -Dm755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-unlock" "$REAL/lib/jayos-bitwarden/stand-in-unlock"
    printf '#!/usr/bin/env bash\ncase "${1:-}" in face-*) exec %q "$@" ;; esac\nexec %q "$@"\n' \
        "$REAL/lib/jayos-bitwarden/stand-in-unlock" "$REAL/lib/jayos-bitwarden/real-unlock" \
        > "$REAL/lib/jayos-bitwarden/jayos-bitwarden-unlock"
    chmod 755 "$REAL/lib/jayos-bitwarden/jayos-bitwarden-unlock"
    LAID_CLI=$CLI
    CLI="$REAL/bin/jayos-bitwarden"
    clean_unlocks
    session_for 3600
    run $'2468\n' pin-set
    check "pin-set: unlocked, a PIN that can unlock" "unlocked|true true 5 false" "$(jq -r .state <<< "$OUT")|$(held)"
    check "  the record 0600, Argon2id at 64 MiB and three passes or more, one lane, and no PIN in it" \
        "600|argon2id|yes|1|0" \
        "$(mode_of "$PIN_REC")|$(jq -r .kdf "$PIN_REC")|$(jq -r 'if .memoryKiB >= 65536 and .iterations >= 3 then "yes" else "no" end' "$PIN_REC")|$(jq -r .parallelism "$PIN_REC")|$(grep -c 2468 "$PIN_REC")"
    check "  the sealed session 0600, and the key not in it" "600|0" "$(mode_of "$SEALED_T")|$(grep -c KEY "$SEALED_T")"
    BW_LIVE_KEY=KEY run "" lock
    BW_LIVE_KEY=KEY run $'2468\n' unlock --pin
    check "a soft lock, then the PIN: the key it was sealed with, kept again" "unlocked|KEY" \
        "$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION")"
    rm -f "$SESSION"
    for _ in 1 2 3 4; do BW_LIVE_KEY=KEY run $'1111\n' unlock --pin; done
    check "four wrong PINs: one try left, the sealed session still there" "That is not the PIN.|true true 1 false|present" \
        "$(jq -r .message <<< "$OUT")|$(held)|$(is_there "$SEALED_T")"
    BW_LIVE_KEY=KEY run $'1111\n' unlock --pin
    check "  the fifth wipes it" "true false 0 false|absent" "$(held)|$(is_there "$SEALED_T")"
    BW_KEY=KEY2 run $'hunter2\n' unlock
    check "the master password seals its own key, with no PIN asked" "unlocked|true true 5 false" \
        "$(jq -r .state <<< "$OUT")|$(held)"
    rm -f "$SESSION"
    BW_LIVE_KEY=KEY2 run $'2468\n' unlock --pin
    check "  which the PIN then opens" "unlocked|KEY2" "$(jq -r .state <<< "$OUT")|$(sed -n 2p "$SESSION")"
    CLI=$LAID_CLI
    clean_unlocks
fi

# ── offline ──────────────────────────────────────────────────────────────────
#
# OFFLINE in the command: the probe, through the stand-in curl, what status
# says of it, and every verb that needs the server refused at once with the
# reason and nothing changed, while the reading verbs read on; then HELD
# KEYS, with the real unlock helper where one is built: the offline key made
# at an unlock, a key held offline, sealed so that only the vault opens it,
# listed, loaded, refused when the key on the disk was changed, uploaded,
# discarded, and the offline key rotated and forgotten.
OFFLINE_SAYS="The Bitwarden server cannot be reached from this computer, so nothing was changed. Try again once it is online."
OFFKEY="$KEPT_DIR/offline-key"
OFFCHANGED="$KEPT_DIR/offline-key-changed"
HELDD="$KEPT_DIR/held"
reach_of() { jq -r '"\(.offline) \(.pendingKeys) \(.offlineKey)"' <<< "$OUT" 2>/dev/null; }
probe_args() { sed -n 's/^argv: //p' "$CURL_LOG" | tail -n1; }
vault_count() { find "$VAULT" -name '*.json' | wc -l; }

step "offline: the probe, and what status says of it"
rm -f "${SESSION:?}"
: > "$CURL_LOG"
BW_STATUS='{"status":"locked","serverUrl":null}' run "" status
check "online: offline false, nothing held, no offline key" "false 0 none" "$(reach_of)"
check "  the cloud's API asked, with no curlrc, bounded, http or https alone, no redirect, and nothing sent of the vault's" \
    "-q --silent --output /dev/null --write-out %{http_code} --connect-timeout 2 --max-time 3 --proto =http,https --max-redirs 0 --user-agent jayos-bitwarden -- https://api.bitwarden.com/alive" \
    "$(probe_args)"
CURL_SAYS=offline BW_STATUS='{"status":"locked","lastSync":"2026-12-20T00:00:00.000Z","serverUrl":"https://vault.example.org"}' run "" status
check "offline: offline true, the vault's age still said, and a self-hosted server's /api/alive asked" \
    "true 0 none|2026-12-20T00:00:00.000Z|https://vault.example.org/api/alive" \
    "$(reach_of)|$(jq -r .lastSync <<< "$OUT")|$(probe_args | awk '{ print $NF }')"
CURL_SAYS=notfound BW_STATUS='{"status":"locked","serverUrl":"https://vault.bitwarden.eu"}' run "" status
check "any answer of the server's is online, a 404 among them, and the EU cloud's API is asked" \
    "false|https://api.bitwarden.eu/alive" "$(jq -r .offline <<< "$OUT")|$(probe_args | awk '{ print $NF }')"
CURL_SAYS=refused BW_STATUS='{"status":"locked","serverUrl":"https://vault.example.org"}' run "" status
check "a proxy that refuses the tunnel is offline" "true" "$(jq -r .offline <<< "$OUT")"
BW_STATUS='{"status":"locked","serverUrl":"https://me:secret@vault.example.org"}' run "" status
check "an address's user and password are never sent" "https://vault.example.org/api/alive|0" \
    "$(probe_args | awk '{ print $NF }')|$(grep -c secret "$CURL_LOG")"
https_proxy=http://proxy.example.org:3128 BW_STATUS='{"status":"locked"}' run "" status
check "the proxy in the environment reaches curl, which goes the way bw's own requests go" \
    "https_proxy=http://proxy.example.org:3128" "$(sed -n 's/^env: //p' "$CURL_LOG" | tail -n1)"
RUN_PATH="$(fake_without curl):$SYS" BW_STATUS='{"status":"locked"}' run "" status
check "with no curl: null, nobody can tell" "null" "$(jq -r .offline <<< "$OUT")"
T0=$(date +%s)
CURL_SAYS=hang BW_STATUS='{"status":"locked","serverUrl":"https://vault.example.org"}' run "" status
T1=$(date +%s)
check "a server that never answers: offline, in no more than the probe's bound and a second" \
    "true|yes" "$(jq -r .offline <<< "$OUT")|$( (( T1 - T0 <= 5 )) && echo yes || echo "no, $(( T1 - T0 ))s")"
check "  one probe a run, and status asks bw nothing more for it" "status" "$(argv_all)"

step "offline: every verb that needs the server, refused at once with nothing changed"
session_for 3600
mkdir -p "$WORK/offline-attach"
printf 'x' > "$WORK/offline-attach/f.txt"
for line in "archive i-1" "unarchive i-1" "delete i-1" "restore i-1" "edit i-1" "create" "move i-1 fold-1" \
            "folder-create Work" "folder-rename f-1 Work" "folder-delete f-1" "share i-1 org-1 col-1" \
            "collections-set i-1 col-1" "attachment-add i-1 $WORK/offline-attach/f.txt" \
            "attachment-save i-1 att-1 $WORK/offline-attach/new.txt" "attachment-delete i-1 att-1" \
            "send-create" "send-edit s-1" "send-delete s-1" "send-remove-password s-1" \
            "send-receive https://send.example.org/#a/b" "sync" "offline-upload" "offline-key-forget" "offline-key-rotate"; do
    read -ra words <<< "$line"
    : > "$STDIN_LOG"
    CURL_SAYS=offline run '{"name":"x","type":"text","text":"t","deletionDays":1}' "${words[@]}"
    check "${words[0]}: the reason, 1, and bw asked nothing but where the server is" \
        "1|$OFFLINE_SAYS||" "$ST|$ERRS|$(argv_of)|$(cat "$STDIN_LOG")"
done
check "  and nothing saved where attachment-save was asked to" "absent" "$(is_there "$WORK/offline-attach/new.txt")"
CURL_SAYS=offline run $'me@example.org\nhunter2\n\n\n' login
check "login: unauthenticated with the reason, and bw never asked to sign in" \
    "unauthenticated|$OFFLINE_SAYS|" "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(argv_of)"
CURL_SAYS=offline run $'id\nsecret\nhunter2\n' apikey
check "apikey: the same" "unauthenticated|$OFFLINE_SAYS|" "$(jq -r .state <<< "$OUT")|$(jq -r .message <<< "$OUT")|$(argv_of)"
printf '0.good-token' > "$KEYRING"
: > "$BWS_LOG"
CURL_SAYS=offline run "" sm-projects
check "an sm- verb: the Secrets Manager's own reason, and bws not run" \
    "1|The Secrets Manager server cannot be reached from this computer, so nothing was done. Try again once it is online.|" \
    "$ST|$ERRS|$(cat "$BWS_LOG")"
rm -f "${KEYRING:?}"
RUN_PATH="$(fake_without curl):$SYS" BW_RC=0 run "" archive i-1
check "with no curl, nobody can tell, so the verb runs as it did" "0|archived" "$ST|$OUT"

step "offline: the reading verbs read on"
READ_ITEM='{"id":"i-1","type":1,"name":"Mail","login":{"username":"me","password":"pw","totp":"JBSWY3DPEHPK3PXP"}}'
: > "$CURL_LOG"
CURL_SAYS=offline BW_LIST='[{"id":"i-1","type":1,"name":"Mail"}]' run "" list
check "list" "i-1|false" "$(jq -r '.[0] | "\(.id)|\(.pending)"' <<< "$OUT" 2>&1)"
CURL_SAYS=offline BW_ITEM="$READ_ITEM" run "" item i-1
check "item" "0|Mail" "$ST|$(jq -r .name <<< "$OUT" 2>&1)"
CURL_SAYS=offline BW_ITEM="$READ_ITEM" run "" reveal i-1 password
check "reveal" "0|pw" "$ST|$OUT"
CURL_SAYS=offline BW_ITEM="$READ_ITEM" BW_VALUE=123456 run "" totp i-1
check "totp" "0|123456" "$ST|$OUT"
check "  and no probe was asked for any of them" "" "$(cat "$CURL_LOG")"
CURL_SAYS=offline BW_KEY=KEY2 run $'hunter2\n' unlock
check "unlock with the master password, from bw's cache" "unlocked" "$(jq -r .state <<< "$OUT")"

step "offline: with no offline key, a new SSH key is refused and nothing is made"
if [[ -z "$REAL_SSH_KEYGEN" ]]; then
    skip "ssh-create offline with no key not exercised: no ssh-keygen (openssh)"
else
    session_for 3600
    rm -rf "${HELDD:?}" "${OFFKEY:?}"
    : > "$KEYGEN_LOG"
    CURL_SAYS=offline run '{"name":"Deploy"}' ssh-create
    check "refused in plain words, ssh-keygen never run, nothing held" \
        "1|This computer cannot reach the Bitwarden server, and it has no offline key to hold a new SSH key with, so nothing was made. Turn on adding SSH keys offline and unlock once while online, or try again once it is online.||absent" \
        "$ST|$ERRS|$(cat "$KEYGEN_LOG")|$(is_there "$HELDD")"
fi

step "offline, with the real jayos-bitwarden-unlock: the offline key and the keys held under it"
if [[ -z "$REAL_UNLOCK" || -z "$REAL_SSH_KEYGEN" ]]; then
    skip "the offline key and held keys not exercised: no unlock helper built under sm/target, or no ssh-keygen"
else
    VAULT="$WORK/vault"
    rm -rf "${VAULT:?}"
    mkdir -p "$VAULT"
    LAID_CLI=$CLI
    CLI="$REAL/bin/jayos-bitwarden"
    export BW_VAULT="$VAULT"
    clean_unlocks
    rm -rf "${HELDD:?}" "${OFFKEY:?}" "${OFFCHANGED:?}"
    : > "$ARGV_LOG"; : > "$STDIN_LOG"
    BW_KEY=KEY run $'hunter2\n' unlock
    check "an unlock with the setting off makes no offline key" "unlocked|absent|0" \
        "$(jq -r .state <<< "$OUT")|$(is_there "$OFFKEY")|$(vault_count)"
    CURL_SAYS=offline BW_OFFLINE_KEYS=1 BW_KEY=KEY run $'hunter2\n' unlock
    check "  nor one offline with it on" "unlocked|absent|0" \
        "$(jq -r .state <<< "$OUT")|$(is_there "$OFFKEY")|$(vault_count)"
    BW_OFFLINE_KEYS=1 BW_KEY=KEY run $'hunter2\n' unlock
    NOTE="$VAULT/made-1.json"
    check "an unlock online with it on: a secure note, named for this computer, marked as this package's" \
        "unlocked|2|JayOS offline key ($(uname -n))|offline-key 1" \
        "$(jq -r .state <<< "$OUT")|$(jq -r .type "$NOTE" 2>&1)|$(jq -r .name "$NOTE" 2>&1)|$(jq -r '.fields[] | select(.name == "jayos-bitwarden") | .value' "$NOTE" 2>&1)"
    OFF_PRIV=$(jq -r '.fields[] | select(.name == "privateKey") | .value' "$NOTE")
    OFF_PUB=$(jq -r '.fields[] | select(.name == "publicKey") | .value' "$NOTE")
    check "  its private half a hidden field, and the key file the public half and the item's id alone, 0600" \
        "1|made-1|$OFF_PUB|600|0" \
        "$(jq -r '.fields[] | select(.name == "privateKey") | .type' "$NOTE")|$(jq -r .id "$OFFKEY")|$(jq -r .publicKey "$OFFKEY")|$(mode_of "$OFFKEY")|$(grep -cF "$OFF_PRIV" "$OFFKEY")"
    check "  the private half in no argv, and none of the template's examples kept" "0|null" \
        "$(grep -cF "$OFF_PRIV" "$ARGV_LOG")|$(jq -c .login "$NOTE")"
    BW_OFFLINE_KEYS=1 BW_KEY=KEY run $'hunter2\n' unlock
    check "  a second unlock makes no second" "1" "$(vault_count)"
    # The note is looked for only once the vault has been fetched: over one
    # that lists nothing yet, the key file would be let go of and a second made.
    mkdir -p "$WORK/bwdata-signed"
    printf '{"global_account_activeAccountId":"u-1"}' > "$WORK/bwdata-signed/data.json"
    BITWARDENCLI_APPDATA_DIR="$WORK/bwdata-signed" BW_OFFLINE_KEYS=1 BW_KEY=KEY run $'a@b.c\nhunter2\n\n\n' login
    check "  a sign-in bw left without the vault: synced before the note is read" "sync|get item made-1|1" \
        "$(sed -n 's/^argv: //p' "$BW_LOG" | grep -x 'sync\|get item made-1' | head -n 2 | paste -sd '|' -)|$(vault_count)"
    BW_STATUS='{"status":"locked"}' run "" status
    check "status: ready" "false 0 ready" "$(reach_of)"

    : > "$ARGV_LOG"; : > "$KEYGEN_LOG"; : > "$STDIN_LOG"
    CURL_SAYS=offline run '{"name":"Laptop","comment":"held@example.org","notes":"made on the train"}' ssh-create
    HID=$(jq -r .id <<< "$OUT" 2>/dev/null)
    HFILE="$HELDD/$HID.sealed"
    HPUB=$(jq -r .publicKey <<< "$OUT" 2>/dev/null)
    check "ssh-create offline: held, a held id, pending, its public half and fingerprint" \
        "0|yes|true|ssh-ed25519|held@example.org|SHA256" \
        "$ST|$([[ "$HID" =~ ^held-[0-9a-f]{16}$ ]] && echo yes || echo "$HID")|$(jq -r .pending <<< "$OUT")|$(cut -d' ' -f1 <<< "$HPUB")|$(cut -d' ' -f3 <<< "$HPUB")|$(jq -r .fingerprint <<< "$OUT" | cut -d: -f1)"
    check "  no item made, the file 0600 in a directory of 0700, sealed for a held key" \
        "0|600|700|JBH1" "$(grep -c '^create' "$STDIN_LOG")|$(mode_of "$HFILE")|$(mode_of "$HELDD")|$(head -c4 "$HFILE")"
    check "  nothing of the key readable in it: not its private half, its name or its public half" "0|0|0" \
        "$(grep -c 'PRIVATE KEY' "$HFILE")|$(grep -c Laptop "$HFILE")|$(grep -cF "$(cut -d' ' -f2 <<< "$HPUB")" "$HFILE")"
    check "  the vault's private half and the key in no argv, and nothing left in the state directory" "0|0|" \
        "$(grep -cF "$OFF_PRIV" "$ARGV_LOG")|$(grep -c 'PRIVATE KEY' "$ARGV_LOG")|$(left_behind)"
    BW_STATUS='{"status":"locked"}' CURL_SAYS=offline run "" status
    check "status: offline, one held" "true 1 ready" "$(reach_of)"
    CURL_SAYS=offline run "" list
    check "list: the held key, pending, with its name, public half and kind, and no private half" \
        "$HID|true|Laptop|$HPUB|5|0" \
        "$(jq -r --arg id "$HID" '.[] | select(.id == $id) | "\(.id)|\(.pending)|\(.name)|\(.publicKey)|\(.type)"' <<< "$OUT" 2>&1)|$(grep -c 'PRIVATE KEY' <<< "$OUT")"
    check "  the vault's own rows pending false" "false" \
        "$(jq -r '[.[] | select(.id | startswith("held-") | not) | .pending] | unique | map(tostring) | join(" ")' <<< "$OUT")"
    reset_clip
    CURL_SAYS=offline run "" copy "$HID" publickey
    check "its public half copies" "publickey copied|$HPUB" "$OUT|$(cat "$CLIP/text__plain" 2>/dev/null)"
    CURL_SAYS=offline run "" copy "$HID" password
    check "  and nothing else of it" "1|A held SSH key gives its publickey or fingerprint until it is uploaded." "$ST|$ERRS"
    if [[ -n "$REAL_SSH_ADD" && -n "$REAL_SSH_AGENT" ]]; then
        AGENT="$WORK/agent-offline.sock"
        AGENT_PID=$("$REAL_SSH_AGENT" -a "$AGENT" -s | sed -n 's/^SSH_AGENT_PID=\([0-9]*\);.*/\1/p')
        SSH_AUTH_SOCK="$AGENT" CURL_SAYS=offline run "" ssh-add "$HID"
        check "ssh-add: a held key into the agent at once, as an uploaded one goes" "added|held@example.org" \
            "$OUT|$(SSH_AUTH_SOCK="$AGENT" "$REAL_SSH_ADD" -L 2>/dev/null | awk '{ print $3 }' | paste -sd' ' -)"
        SSH_AUTH_SOCK="$AGENT" CURL_SAYS=offline run "" list
        check "  and listed as loaded" "true" "$(jq -r --arg id "$HID" '.[] | select(.id == $id) | .loaded' <<< "$OUT")"
    else
        skip "a held key into the agent not exercised: no ssh-agent or ssh-add (openssh)"
    fi
    rm -f "${SESSION:?}"
    CURL_SAYS=offline run "" ssh-add "$HID"
    check "a locked vault opens no held key" "1|$LOCKED_SAYS" "$ST|$ERRS"
    session_for 3600

    # Somebody's own public half put in the key file.
    THEIRS=$("$REAL_UNLOCK" offline-make | jq -r .publicKey)
    jq -c --arg p "$THEIRS" '.publicKey = $p' "$OFFKEY" > "$OFFKEY.x" && mv "$OFFKEY.x" "$OFFKEY"
    CURL_SAYS=offline run '{"name":"Second"}' ssh-create
    check "a key file changed on the disk: nothing sealed to it, said, and still one held" \
        "1|The offline key's public half on this computer is not the one the vault holds, so nothing was held. Unlock while online to set it right.|1" \
        "$ST|$ERRS|$(find "$HELDD" -name '*.sealed' | wc -l)"
    CURL_SAYS=offline BW_KEY=KEY run $'hunter2\n' unlock
    check "  the next unlock, offline too, writes it again from the vault and leaves the mark" \
        "unlocked|$OFF_PUB|present" "$(jq -r .state <<< "$OUT")|$(jq -r .publicKey "$OFFKEY")|$(is_there "$OFFCHANGED")"
    BW_STATUS='{"status":"unlocked"}' CURL_SAYS=offline run "" status
    check "  status: changed" "true 1 changed" "$(reach_of)"
    CURL_SAYS=offline run '{"name":"Second"}' ssh-create
    check "  and until the key is made new, nothing more is held" "1|1" "$ST|$(find "$HELDD" -name '*.sealed' | wc -l)"
    rm -f "${OFFCHANGED:?}"
    # A key file naming another item of the person's, one without the mark.
    jq -nc --arg p "$OFF_PRIV" '{id: "note-9", type: 2, name: "Mine", fields: [{name: "privateKey", value: $p, type: 1}]}' \
        > "$VAULT/note-9.json"
    jq -c '.id = "note-9"' "$OFFKEY" > "$OFFKEY.x" && mv "$OFFKEY.x" "$OFFKEY"
    CURL_SAYS=offline run '{"name":"Second"}' ssh-create
    check "a key file naming an item without the mark: nothing read from it, nothing held" \
        "1|The vault's offline key could not be read, so nothing was held.|1" \
        "$ST|$ERRS|$(find "$HELDD" -name '*.sealed' | wc -l)"
    jq -c '.id = "made-1"' "$OFFKEY" > "$OFFKEY.x" && mv "$OFFKEY.x" "$OFFKEY"
    rm -f "${VAULT:?}/note-9.json"

    run "" offline-key-rotate
    check "rotate, while a key is held: refused" \
        "1|SSH keys made offline are held here, sealed to this offline key, so upload or discard them first." "$ST|$ERRS"
    run "" logout
    check "logout, while a key is held: refused, saying so, reason held, nothing forgotten" \
        "unlocked|held|present|present" \
        "$(jq -r .state <<< "$OUT")|$(jq -r .reason <<< "$OUT")|$(is_there "$SESSION")|$(is_there "$HFILE")"

    # A held file that does not open: somebody's, or sealed to a key gone.
    printf 'JBH1%0100d' 0 > "$HELDD/held-00000000000000ff.sealed"
    CURL_SAYS=offline run "" list
    check "a held key that does not open: listed, pending, with no name, so it can be discarded" \
        "held-00000000000000ff|true||" \
        "$(jq -r '.[] | select(.id == "held-00000000000000ff") | "\(.id)|\(.pending)|\(.name)|\(.publicKey)"' <<< "$OUT")"
    run "" ssh-discard held-00000000000000ff
    check "  ssh-discard wipes it" "0|discarded|absent" "$ST|$OUT|$(is_there "$HELDD/held-00000000000000ff.sealed")"
    run "" ssh-discard ../pin
    check "  and takes nothing but a held id" "1|usage: jayos-bitwarden ssh-discard <held id>" "$ST|$ERRS"

    BW_ERR="Something went wrong on the server." run "" offline-upload
    check "an upload the server refuses: its reason, 1, and the key still held" \
        "1|A held SSH key did not upload: Something went wrong on the server.|present" "$ST|$ERRS|$(is_there "$HFILE")"
    BW_VAULT_UNREAD=1 run "" offline-upload
    check "an upload made but not read back: said, 1, and the key still held" \
        "1|A held SSH key was sent, but could not be read back from the vault, so it stays held until the next upload finds it.|present|1" \
        "$ST|$ERRS|$(is_there "$HFILE")|$(grep -l '"type":5' "$VAULT"/*.json | wc -l)"
    run "" offline-upload
    MADE_SSH=$(grep -l '"type":5' "$VAULT"/*.json | head -n1)
    check "  the next upload finds it by its public half, wipes the held copy, and makes no second" \
        "1|absent" "$(grep -l '"type":5' "$VAULT"/*.json | wc -l)|$(is_there "$HFILE")"
    check "offline-upload: the item as it was held, and the answer" \
        '0|{"uploaded":1,"held":0}|absent|Laptop|made on the train' \
        "$ST|$OUT|$(is_there "$HFILE")|$(jq -r .name "$MADE_SSH" 2>&1)|$(jq -r .notes "$MADE_SSH" 2>&1)"
    check "  the item its whole key, as a key made online is" "$HPUB|-----BEGIN OPENSSH PRIVATE KEY-----" \
        "$(jq -r .sshKey.publicKey "$MADE_SSH")|$(jq -r .sshKey.privateKey "$MADE_SSH" | head -n1)"
    if [[ -n "${AGENT_PID:-}" ]]; then
        MADE_ID=$(jq -r .id "$MADE_SSH")
        check "  and the agent's copy now the new item's" "absent|present" \
            "$(is_there "$RT/quickshell/bitwarden/ssh/$HID.pub")|$(is_there "$RT/quickshell/bitwarden/ssh/$MADE_ID.pub")"
    fi

    # A key held, and found in the vault already by its public half: a run
    # that made it and stopped before it wiped the file.
    CURL_SAYS=offline run '{"name":"Again"}' ssh-create
    HID2=$(jq -r .id <<< "$OUT")
    AGAIN_PUB=$(jq -r .publicKey <<< "$OUT")
    jq -nc --arg p "$AGAIN_PUB" '{id: "ssh-already", type: 5, name: "Again", sshKey: {publicKey: $p}}' > "$VAULT/ssh-already.json"
    COUNT_BEFORE=$(vault_count)
    run "" sync
    check "sync uploads too, and a key the vault has by its public half is not made twice" \
        "0|synced|absent|$COUNT_BEFORE" "$ST|$OUT|$(is_there "$HELDD/$HID2.sealed")|$(vault_count)"

    CURL_SAYS=offline run '{"name":"Gone"}' ssh-create
    HID3=$(jq -r .id <<< "$OUT")
    run "" logout --discard-held
    check "logout --discard-held: the held key wiped, and signed out" "unauthenticated|absent" \
        "$(jq -r .state <<< "$OUT")|$(is_there "$HELDD/$HID3.sealed")"
    check "  the offline key's file kept, for the account's next sign-in here" "present" "$(is_there "$OFFKEY")"
    run "" logout --everything
    check "  and logout takes no other word" "logout takes --discard-held, or nothing." "$(jq -r .message <<< "$OUT")"

    session_for 3600
    run "" offline-key-rotate
    NEW_ID=$(jq -r .id "$OFFKEY")
    check "rotate: a new note, the key file its, and the old one put in the trash" \
        "0|rotated|yes|absent" "$ST|$OUT|$([[ "$NEW_ID" != made-1 && -f "$VAULT/$NEW_ID.json" ]] && echo yes || echo "$NEW_ID")|$(is_there "$NOTE")"
    run "" offline-key-forget
    check "forget: the note in the trash and the key file gone" "0|forgotten|absent|absent" \
        "$ST|$OUT|$(is_there "$VAULT/$NEW_ID.json")|$(is_there "$OFFKEY")"
    BW_STATUS='{"status":"unlocked"}' run "" status
    check "  status: none" "false 0 none" "$(reach_of)"

    # The key file's note deleted in the vault with no key held: let go of.
    BW_OFFLINE_KEYS=1 BW_KEY=KEY run $'hunter2\n' unlock
    GONE_ID=$(jq -r .id "$OFFKEY" 2>/dev/null)
    [[ -n "$GONE_ID" ]] && rm -f "${VAULT:?}/${GONE_ID:?}.json"
    BW_KEY=KEY run $'hunter2\n' unlock
    check "a key file whose note is gone, nothing held: let go of" "absent" "$(is_there "$OFFKEY")"

    [[ -n "${AGENT_PID:-}" ]] && kill "$AGENT_PID" 2>/dev/null
    AGENT_PID=""
    unset BW_VAULT
    CLI=$LAID_CLI
    clean_unlocks
    rm -rf "${HELDD:?}" "${OFFKEY:?}" "${OFFCHANGED:?}"
fi
# Whether those cases ran or not, the ones below start with no mark that bw
# holds a copy of the vault's key: one an earlier case left has the first run
# over a locked vault run bw lock, which the cases that count bw's runs fail on.
rm -f "${MARK:?}"

# ── folders, organisations, the trash and attachments ───────────────────────
#
# Each verb over the recording bw: the bw command it runs, what reached bw's
# stdin, and its answer; an id held to id_ok before bw runs; a locked vault
# said; and bw's own reason where it refuses.
step "folders"
session_for 3600
BW_FOLDERS='[{"object":"folder","id":"fold-1","name":"Work"},{"object":"folder","id":"fold-2","name":"Home \"sweet\""},{"object":"folder","id":null,"name":"No Folder"}]' \
    run "" folders
check "folders: bw list folders, each id and name, and no No Folder" \
    '0|list folders|[{"id":"fold-1","name":"Work"},{"id":"fold-2","name":"Home \"sweet\""}]' "$ST|$(argv_of)|$OUT"
: > "$STDIN_LOG"
run "" folder-create 'Tax "2026"'
check "folder-create: the name as encoded JSON on bw create folder's stdin, and the folder's id" \
    '0|create folder|encode|{"id":"fold-new"}|{"name":"Tax \"2026\""}' \
    "$ST|$(argv_sorted)|$OUT|$(sed -n 's/^create folder: //p' "$STDIN_LOG")"
run "" folder-rename fold-1 "Work things"
check "folder-rename: bw edit folder with its id" '0|edit folder fold-1|encode|{"id":"fold-1"}' "$ST|$(argv_sorted)|$OUT"
run "" folder-rename ../x "Work"
check "  an id that is not one: the usage, and bw not run" "1|usage: $(basename "$CLI") folder-rename <id> <name>|" "$ST|$ERRS|$(argv_of)"
run "" folder-create ""
check "  no name: the usage" "1|usage: $(basename "$CLI") folder-create <name>" "$ST|$ERRS"
BW_ERR="Folder name is too long." run "" folder-create "x"
check "  bw refusing: its reason, and 1" "1|Folder name is too long." "$ST|$ERRS"
run "" folder-delete fold-1
check "folder-delete: bw delete folder, deleted" "0|delete folder fold-1|deleted" "$ST|$(argv_of)|$OUT"
BW_ITEM="$LOGIN" run "" move i-1 fold-2
check "move: the item from bw, its folderId changed, through bw encode to bw edit item" \
    "0|edit item i-1|encode|get item i-1|moved|fold-2" \
    "$ST|$(argv_sorted)|$OUT|$(jq -r .folderId "$EDITED")"
check "  the item's secrets on the pipes alone" "0" "$(grep -c 'Old-pa55word' "$ARGV_LOG")"
BW_ITEM="$LOGIN" run "" move i-1 ""
check "  \"\" for no folder: folderId null" "moved|null" "$OUT|$(jq -r .folderId "$EDITED")"
run "" move i-1
check "  no folder named, not even \"\": the usage, and bw not run" "1|" "$ST|$(argv_of)"
rm -f "$SESSION"
run "" folders
check "a locked vault: said, and bw not run" "1|$LOCKED_SAYS|" "$ST|$ERRS|$(argv_of)"
session_for 3600

step "organisations and collections"
BW_ORGS='[{"object":"organization","id":"org-1","name":"Acme","status":2,"type":2,"enabled":true}]' run "" organizations
check "organizations: bw list organizations, each id and name" '0|list organizations|[{"id":"org-1","name":"Acme"}]' \
    "$ST|$(argv_of)|$OUT"
BW_COLLECTIONS='[{"object":"shared-folder","id":"col-1","organizationId":"org-1","name":"Ops","externalId":null}]' run "" collections
check "collections: bw list collections, each id, name and organisation" \
    '0|list collections|[{"id":"col-1","name":"Ops","organizationId":"org-1"}]' "$ST|$(argv_of)|$OUT"
BW_COLLECTIONS='[]' run "" collections org-1
check "  one organisation's: --organizationid" "list collections --organizationid org-1|[]" "$(argv_of)|$OUT"
run "" collections -x
check "  an id that is not one: the usage" "1|" "$ST|$(argv_of)"
: > "$STDIN_LOG"
BW_ITEM="$LOGIN" run "" share i-1 org-1 col-1 col-2
check "share: the item read for its mark, then bw move, the collections an encoded array on its stdin, shared" \
    '0|encode|get item i-1|move i-1 org-1|shared|["col-1","col-2"]' "$ST|$(argv_sorted)|$OUT|$(sed -n 's/^move i-1: //p' "$STDIN_LOG")"
run "" share i-1 org-1
check "  with no collection: the usage, and bw not run" "1|usage: $(basename "$CLI") share <id> <organization id> <collection id>...|" \
    "$ST|$ERRS|$(argv_of)"
BW_ERR="This item already belongs to an organization." run "" share i-1 org-1 col-1
check "  bw refusing: its reason" "1|This item already belongs to an organization." "$ST|$ERRS"
: > "$STDIN_LOG"
BW_ITEM="$LOGIN" run "" collections-set i-1 col-3
check "collections-set: the same, then bw edit item-collections, the array on its stdin, and the item's id" \
    '0|edit item-collections i-1|encode|get item i-1|{"id":"i-1"}|["col-3"]' \
    "$ST|$(argv_sorted)|$OUT|$(sed -n 's/^edit item-collections: //p' "$STDIN_LOG")"
run "" collections-set i-1 col-3 '../col'
check "  a collection id that is not one: the usage" "1|" "$ST|$(argv_of)"

step "the trash"
BW_TRASH='[{"id":"t-1","type":1,"name":"Old","login":{"username":"me","password":"gone-pa55"},"deletedDate":"2026-12-01T00:00:00.000Z","organizationId":"org-1","collectionIds":["col-1"]}]' \
    run "" trash
check "trash: bw list items --trash, each as list's, with its deletedDate, and no secret" \
    '0|list items --trash|{"id":"t-1","name":"Old","username":"me","uri":"","totp":false,"type":1,"favorite":false,"archived":false,"folderId":"","publicKey":"","fingerprint":"","loaded":false,"allowed":false,"organizationId":"org-1","collectionIds":["col-1"],"attachments":0,"pending":false,"uris":[],"reprompt":false,"deletedDate":"2026-12-01T00:00:00.000Z"}|0' \
    "$ST|$(argv_of)|$(jq -c '.[0]' <<< "$OUT")|$(grep -c gone-pa55 <<< "$OUT")"
check "  contract/trash-keys.txt's keys, in its order: list's, and deletedDate after them" \
    "$(contract_list trash-keys.txt | paste -sd' ' -)|$(contract_list item-keys.txt | paste -sd' ' -) deletedDate" \
    "$(jq -r '.[0] | keys_unsorted | join(" ")' <<< "$OUT")|$(contract_list trash-keys.txt | paste -sd' ' -)"
BW_ERR="Not found." run "" trash
check "  bw refusing: its reason" "1|Not found." "$ST|$ERRS"
run "" restore t-1
check "restore: bw restore item, restored" "0|restore item t-1|restored" "$ST|$(argv_of)|$OUT"
run "" delete t-1 --permanent
check "delete --permanent: bw delete item --permanent, deleted" "0|delete item t-1 --permanent|deleted" "$ST|$(argv_of)|$OUT"
run "" delete t-1
check "  and delete without it still the trash" "delete item t-1" "$(argv_of)"
run "" delete t-1 --perm
check "  another word after the id: the usage, and bw not run" "1|usage: $(basename "$CLI") delete <id> [--permanent]|" \
    "$ST|$ERRS|$(argv_of)"

step "attachments"
printf 'hello' > "$WORK/new.txt"
BW_ITEM="$LOGIN_SHARED" run "" attachment-add i-1 "$WORK/new.txt"
check "attachment-add: the ids it had, bw create attachment with the file's absolute path, and the new one's id" \
    "0|get item i-1|create attachment --file $WORK/new.txt --itemid i-1|{\"id\":\"att-new\"}" "$ST|$(argv_of)|$OUT"
(cd "$WORK" && BW_ITEM="$LOGIN_SHARED" run "" attachment-add i-1 new.txt)
check "  a relative path made absolute, so that bw never takes it for an option" \
    "create attachment --file $WORK/new.txt --itemid i-1" "$(sed -n 's/^argv: //p' "$BW_LOG" | grep '^create')"
BW_ITEM="$LOGIN_SHARED" run "" attachment-add i-1 "$WORK/no-such"
check "  no file there: said, and bw not run" "1|There is no file to attach at $WORK/no-such.|" "$ST|$ERRS|$(argv_of)"
BW_ITEM="$LOGIN_SHARED" BW_ERR="Premium status is required to use this feature." run "" attachment-add i-1 "$WORK/new.txt"
check "  bw refusing: its reason" "1|Premium status is required to use this feature." "$ST|$ERRS"
mkdir -p "$WORK/saves"
BW_ITEM="$LOGIN" run "" attachment-save i-1 att-1 "$WORK/saves/scan.pdf"
check "attachment-save: bw get attachment into a directory of the run's own, then the file moved to the path" \
    "0|saved|ATTACHED-BYTES|600|" \
    "$ST|$OUT|$(cat "$WORK/saves/scan.pdf")|$(mode_of "$WORK/saves/scan.pdf")|$(find "$WORK/saves" -name '.jayos-bitwarden.*')"
check "  through --itemid and --output, once the item is read for its mark" \
    "get item i-1|get attachment att-1 --itemid i-1 --output" "$(argv_of | sed 's| /.*||')"
run "" attachment-save i-1 att-1 "$WORK/saves/scan.pdf"
check "  never over a file there: refused, the file as it was, and bw not run" \
    "1|There is a file at $WORK/saves/scan.pdf already, so nothing was saved.|ATTACHED-BYTES|" \
    "$ST|$ERRS|$(cat "$WORK/saves/scan.pdf")|$(argv_of)"
run "" attachment-save i-1 att-1 "$WORK/no-dir/scan.pdf"
check "  into a directory that is not there: refused" "1|There is no directory $WORK/no-dir to save into." "$ST|$ERRS"
BW_ITEM="$LOGIN" BW_ERR="Attachment \`att-9\` was not found." run "" attachment-save i-1 att-9 "$WORK/saves/other.pdf"
check "  bw refusing: its reason, nothing at the path, and no directory left behind" \
    "1|Attachment \`att-9\` was not found.|absent|" \
    "$ST|$ERRS|$(is_there "$WORK/saves/other.pdf")|$(find "$WORK/saves" -name '.jayos-bitwarden.*')"
run "" attachment-delete i-1 att-1
check "attachment-delete: bw delete attachment --itemid, deleted" "0|delete attachment att-1 --itemid i-1|deleted" \
    "$ST|$(argv_of)|$OUT"
run "" attachment-delete i-1 -att
check "  an attachment id that is not one: the usage" "1|" "$ST|$(argv_of)"

# ── Send ─────────────────────────────────────────────────────────────────────
step "Send"
SEND_TEXT='{"object":"send","id":"s-1","accessId":"acc1","accessUrl":"https://send.example.org/#acc1/KEY1","name":"Wifi","notes":null,"key":"c2VuZGtleQ==","type":0,"text":{"text":"the wifi pa55","hidden":true},"file":null,"maxAccessCount":3,"accessCount":1,"revisionDate":"2026-12-01T00:00:00.000Z","deletionDate":"2026-12-20T00:00:00.000Z","expirationDate":null,"passwordSet":true,"emails":[],"disabled":false,"hideEmail":false,"authType":1}'
SEND_FILE='{"object":"send","id":"s-2","accessId":"acc2","accessUrl":"https://send.example.org/#acc2/KEY2","name":"Scan","notes":null,"key":"c2VuZGtleQ==","type":1,"text":null,"file":{"id":"f","fileName":"scan.pdf","size":"10","sizeName":"10 Bytes"},"maxAccessCount":null,"accessCount":0,"revisionDate":"2026-12-01T00:00:00.000Z","deletionDate":"2026-12-20T00:00:00.000Z","expirationDate":"2026-12-19T00:00:00.000Z","passwordSet":false,"emails":[],"disabled":false,"hideEmail":true,"authType":2}'
BW_SENDS="[$SEND_TEXT,$SEND_FILE]" run "" sends
check "sends: bw send list, without the text" "0|send list|0" "$ST|$(argv_of)|$(grep -c 'wifi pa55' <<< "$OUT")"
check "  a text Send" '{"id":"s-1","name":"Wifi","type":"text","accessUrl":"https://send.example.org/#acc1/KEY1","deletionDate":"2026-12-20T00:00:00.000Z","expirationDate":null,"maxAccessCount":3,"accessCount":1,"disabled":false,"hasPassword":true,"hideEmail":false,"fileName":""}' \
    "$(jq -c '.[0]' <<< "$OUT")"
check "  and a file Send" '{"id":"s-2","name":"Scan","type":"file","accessUrl":"https://send.example.org/#acc2/KEY2","deletionDate":"2026-12-20T00:00:00.000Z","expirationDate":"2026-12-19T00:00:00.000Z","maxAccessCount":null,"accessCount":0,"disabled":false,"hasPassword":false,"hideEmail":true,"fileName":"scan.pdf"}' \
    "$(jq -c '.[1]' <<< "$OUT")"
: > "$STDIN_LOG"
BEFORE=$(date +%s)
run '{"type":"text","name":"Wifi","text":"the wifi pa55","hidden":true,"deletionDays":7,"expirationDays":2,"maxAccessCount":3,"password":"s3nd-pw","notes":"for guests"}' send-create
AFTER=$(date +%s)
check "send-create: bw encode, then bw send create, and the Send's id and address" \
    '0|encode|send create|{"id":"send-new","accessUrl":"https://send.example.org/#acc/KEYPART"}' "$ST|$(argv_sorted)|$OUT"
check "  bw's own shape on its stdin: type 0, the text and the password in it" \
    '0|"the wifi pa55"|true|"s3nd-pw"|3|"Wifi"|"for guests"|false' \
    "$(jq -c '.type, .text.text, .text.hidden, .password, .maxAccessCount, .name, .notes, .hideEmail' "$MADE" | paste -sd'|' -)"
check "  and in no argv" "0|0" "$(grep -c 'wifi pa55' "$ARGV_LOG")|$(grep -c 's3nd-pw' "$ARGV_LOG")"
check "  its deletion seven days from now, and its expiry two" "yes|yes" \
    "$(jq -r --argjson b "$BEFORE" --argjson a "$AFTER" '(.deletionDate | fromdate) as $d | if $d >= $b + 604800 and $d <= $a + 604800 then "yes" else "no" end' "$MADE")|$(jq -r --argjson b "$BEFORE" --argjson a "$AFTER" '(.expirationDate | fromdate) as $d | if $d >= $b + 172800 and $d <= $a + 172800 then "yes" else "no" end' "$MADE")"
(cd "$WORK" && run '{"type":"file","name":"Scan","file":"new.txt","deletionDays":1}' send-create)
check "a file Send: type 1, the file's absolute path, no text, no password" \
    "0|1|$WORK/new.txt|null|null|null" \
    "$ST|$(jq -r '.type, .file.fileName, .text, .password, .expirationDate' "$MADE" | paste -sd'|' -)"
for bad in '{"type":"text","name":"x","text":"t"}|A new Send needs deletionDays.' \
           '{"type":"note","name":"x","deletionDays":1}|The type must be text or file.' \
           '{"name":"x","text":"t","deletionDays":1}|A new Send needs a type, text or file.' \
           '{"type":"text","name":"x","text":"t","deletionDays":40}|deletionDays must be a whole number of days from 1 to 31.' \
           '{"type":"text","name":"x","text":"t","deletionDays":1.5}|deletionDays must be a whole number of days from 1 to 31.' \
           '{"type":"text","name":"","text":"t","deletionDays":1}|A Send needs a name.' \
           '{"type":"text","name":"x","deletionDays":1}|A text Send needs its text.' \
           '{"type":"text","name":"x","text":"t","file":"/etc/hosts","deletionDays":1}|A text Send has no file.' \
           '{"type":"file","name":"x","file":"/etc/hosts","hidden":true,"deletionDays":1}|A file Send has no text.' \
           '{"type":"text","name":"x","text":"t","deletionDays":1,"emails":["a@b.c"]}|A Send has no emails to set.' \
           '{"type":"text","name":"x","text":"t","deletionDays":1,"password":""}|A password cannot be empty: send-remove-password takes one off.' \
           '{"type":"text","name":"x","text":"t","deletionDays":1,"maxAccessCount":0}|maxAccessCount must be a whole number from 1, or null.' \
           '{"type":"file","name":"x","file":"/no/such/file","deletionDays":1}|There is no file to send at /no/such/file.' \
           '[1]|The Send must come as one JSON object.' \
           'not json|The Send must come on stdin as one JSON object.'; do
    run "${bad%|*}" send-create
    check "  refused before bw: ${bad#*|}" "1|${bad#*|}|" "$ST|$ERRS|$(argv_of)"
done
: > "$STDIN_LOG"
BW_SEND="$SEND_TEXT" run '{"text":"new wifi","deletionDays":3}' send-edit s-1
check "send-edit: bw send get, then bw send edit with what was given over it, and the id and address" \
    '0|encode|send edit|send get s-1|{"id":"s-1","accessUrl":"https://send.example.org/#acc/KEYPART"}' "$ST|$(argv_sorted)|$OUT"
check "  the text changed, and the key, the auth type, the name and the limits kept, and no password, so bw keeps it" \
    '"new wifi"|"c2VuZGtleQ=="|1|"Wifi"|3|true|false' \
    "$(jq -c '.text.text, .key, .authType, .name, .maxAccessCount, .text.hidden, has("password")' "$EDITED" | paste -sd'|' -)"
BW_SEND="$SEND_TEXT" run '{"expirationDays":null,"maxAccessCount":null,"password":"n3w"}' send-edit s-1
check "  null clears an expiry and a limit, and a password given is set" 'null|null|"n3w"' \
    "$(jq -c '.expirationDate, .maxAccessCount, .password' "$EDITED" | paste -sd'|' -)"
BW_SEND="$SEND_FILE" run '{"type":"text"}' send-edit s-2
check "  a type changed: refused" "1|A Send keeps its type: delete it and make another of the other." "$ST|$ERRS"
BW_SEND="$SEND_FILE" run '{"text":"x"}' send-edit s-2
check "  text for a file Send: refused" "1|That Send is a file, so it has no text." "$ST|$ERRS"
BW_SEND="$SEND_FILE" run '{"file":"/etc/hosts"}' send-edit s-2
check "  a file: refused before bw" "1|A file Send keeps its file: delete it and make another for a new one.|" "$ST|$ERRS|$(argv_of)"
BW_SEND="$SEND_FILE" run '{"name":"Scan 2"}' send-edit s-2
check "  a file Send's name changed, its file kept" '0|"Scan 2"|{"id":"f","fileName":"scan.pdf","size":"10","sizeName":"10 Bytes"}' \
    "$ST|$(jq -c '.name, .file' "$EDITED" | paste -sd'|' -)"
run '{"name":"x"}' send-edit s-9
check "  a Send bw does not have: its reason" "1|Not found." "$ST|$ERRS"
BW_SEND="$SEND_TEXT" run "" send-text s-1
check "send-text: the text, and one newline after it" "0|send get s-1|t h e w i f i p a 5 5 \\n" "$ST|$(argv_of)|$(out_chars)"
BW_SEND="$SEND_FILE" run "" send-text s-2
check "  a file Send: refused" "1|That Send is a file, so it has no text.|" "$ST|$ERRS|$OUT"
run "" send-text s-9
check "  no such Send: bw's reason" "1|Not found." "$ST|$ERRS"
run "" send-delete s-1
check "send-delete: bw send delete, deleted" "0|send delete s-1|deleted" "$ST|$(argv_of)|$OUT"
BW_SEND="$SEND_TEXT" run "" send-remove-password s-1
check "send-remove-password: bw send remove-password, the id and address" \
    '0|send remove-password s-1|{"id":"s-1","accessUrl":"https://send.example.org/#acc1/KEY1"}' "$ST|$(argv_of)|$OUT"
run "" send-delete '-s'
check "  an id that is not one: the usage, and bw not run" "1|usage: $(basename "$CLI") send-delete <id>|" "$ST|$ERRS|$(argv_of)"

step "send-receive"
rm -f "$SESSION"
RECEIVED_TEXT='{"object":"send-access","id":"acc1","name":"Wifi","type":0,"text":{"text":"the wifi pa55","hidden":true},"file":null}'
RECEIVED_FILE='{"object":"send-access","id":"acc2","name":"Scan","type":1,"text":null,"file":{"id":"f","fileName":"../scan.pdf","size":"10","sizeName":"10 Bytes"}}'
URL='https://send.example.org/#acc1/KEY1'
BW_SEND_ACCESS="$RECEIVED_TEXT" run "" send-receive "$URL"
check "a text Send, with the vault locked: bw send receive --obj, its text" \
    "0|send receive $URL --obj|{\"type\":\"text\",\"text\":\"the wifi pa55\"}" "$ST|$(argv_of)|$OUT"
BW_SEND_ACCESS="$RECEIVED_TEXT" BW_SEND_PASSWORD_IS=pw-123 run "" send-receive "$URL"
check "a Send with a password, given none: needsPassword" '0|{"needsPassword":true}' "$ST|$OUT"
BW_SEND_ACCESS="$RECEIVED_TEXT" BW_SEND_PASSWORD_IS=pw-123 run $'pw-123\n' send-receive "$URL"
check "  given it on stdin: through --passwordenv, in bw's environment and no argv" \
    "0|the wifi pa55|send receive $URL --passwordenv BW_SEND_PASSWORD --obj|sendpw=pw-123 nointeraction=true|0" \
    "$ST|$(jq -r .text <<< "$OUT")|$(argv_of)|$(sed -n 's/^receive env: //p' "$BW_LOG")|$(grep -c pw-123 "$ARGV_LOG")"
BW_SEND_ACCESS="$RECEIVED_TEXT" BW_SEND_PASSWORD_IS=pw-123 run $'wrong\n' send-receive "$URL"
check "  a wrong one: said, and 1" "1|That is not the Send's password." "$ST|$ERRS"
DL="$WORK/downloads"
BW_SEND_ACCESS="$RECEIVED_FILE" XDG_DOWNLOAD_DIR="$DL" run "" send-receive "$URL"
check "a file Send: received again without --obj into XDG_DOWNLOAD_DIR, under its own name and no directory of the Send's" \
    "0|{\"type\":\"file\",\"fileName\":\"scan.pdf\",\"path\":\"$DL/scan.pdf\"}|SENT-FILE-BYTES|" \
    "$ST|$OUT|$(cat "$DL/scan.pdf")|$(find "$DL" -name '.jayos-bitwarden.*')"
BW_SEND_ACCESS="$RECEIVED_FILE" XDG_DOWNLOAD_DIR="$DL" run "" send-receive "$URL"
check "  and again: never over it, but beside it, as a browser names a second download" \
    "0|$DL/scan (1).pdf|SENT-FILE-BYTES" "$ST|$(jq -r .path <<< "$OUT")|$(cat "$DL/scan (1).pdf")"
BW_SEND_ACCESS="$RECEIVED_FILE" XDG_DOWNLOAD_DIR=relative run "" send-receive "$URL"
check "  an XDG_DOWNLOAD_DIR that is not absolute: ~/Downloads" "$H/Downloads/scan.pdf" "$(jq -r .path <<< "$OUT")"
run "" send-receive "not a url"
check "an address that is not one: the usage, and bw not run" "1|usage: $(basename "$CLI") send-receive <url>|" "$ST|$ERRS|$(argv_of)"
run "" send-receive "$URL"
check "no such Send: bw's reason" "1|Not found." "$ST|$ERRS"

# ── bw ends once it has answered ─────────────────────────────────────────────
#
# BW ENDS in the command, run: a bw that is a script for node, as
# bitwarden-cli's is, which answers, sets the status it will exit with, and
# then has something left, as BW_NODE says:
#
#   timer     two intervals nothing will clear, one from before the answer and
#             one from after it, which is what bw's own code leaves
#   late      something still to write, 1300 ms after the answer, on a
#             setTimeout, as a write that waits for the lock on bw's data file
#   reply     a request whose answer comes 500 ms after bw's own, written down
#   silent    a request to a server that never says a thing
#   slow      its answer still to give: three parts of it, on an interval,
#             and the status only after the last
#
# It writes down the NODE_OPTIONS it was started with, and that it was held up
# where it is still there after six seconds, which is when it gives up: a real
# one would be there for as long as what it waits on.
step "bw ends once it has answered"
if ! PATH="$SYS" command -v node >/dev/null 2>&1; then
    skip "a bw that ends once it has answered not exercised: node is not installed"
else
    NODE_BW="$WORK/node-bw"
    mkdir -p "$NODE_BW"
    cat > "$NODE_BW/bw" <<'STUB'
#!/usr/bin/env node
const { appendFileSync, writeFileSync } = require("node:fs");
const net = require("node:net");
const mode = process.env.BW_NODE ?? "";
const said = JSON.stringify({ status: "unauthenticated", userEmail: "a@example.org", serverUrl: "https://vault.example.org" });
const log = (line) => appendFileSync(process.env.BW_LOG, `${line}\n`);
log(`argv: ${process.argv.slice(2).join(" ")}`);
log(`options: ${process.env.NODE_OPTIONS ?? "none"}`);
if (process.argv[2] === "config") {
  process.exit(0);
}
if (process.argv[2] === "get") {
  process.stdout.write(JSON.stringify({ id: "i-1", type: 1, login: { password: "Old-pa55word" }, reprompt: 1 }));
  process.exit(0);
}
if (process.argv[2] === "unlock") {
  // Every way bw has out, tried, and what came of each written down in one
  // line. An address nobody listens on would refuse with a word of its own,
  // so the word says that nothing was tried.
  const word = (why) => why?.code ?? why?.cause?.code ?? String(why);
  const asked = (get, at) => new Promise((done) => get(at, () => done("answered")).on("error", (why) => done(word(why))));
  Promise.all([
    new Promise((done) => net.connect(4999, "127.0.0.1", () => done("answered")).on("error", (why) => done(word(why)))),
    asked(require("node:http").get, "http://127.0.0.1:4999/"),
    asked(require("node:https").get, "https://127.0.0.1:4999/"),
    fetch("http://127.0.0.1:4999/").then(() => "answered", word),
    new Promise((done) => net.connect(4999, "a.name.example", () => done("answered")).on("error", (why) => done(word(why)))),
  ]).then((came) => {
    const ways = ["socket", "http", "https", "fetch", "name"];
    writeFileSync(process.env.BW_LEFT, came.map((what, at) => `${ways[at]} ${what}`).join(", "));
    process.stdout.write("A-NEW-KEY");
    process.exitCode = 0;
  });
  return;
}
setTimeout(() => {
  log("held up");
  process.exit(9);
}, 6000).unref();
const answer = () => {
  if (process.env.BW_RC) {
    process.stderr.write("The server says no.\n");
  } else {
    process.stdout.write(said);
  }
  process.exitCode = Number(process.env.BW_RC ?? 0);
};
if (mode === "timer") {
  setInterval(() => {}, 1000);
  setTimeout(answer, 50);
  setTimeout(() => setInterval(() => {}, 1000), 100);
} else if (mode === "late") {
  answer();
  setTimeout(() => writeFileSync(process.env.BW_LEFT, "written"), 1300);
} else if (mode === "reply" || mode === "silent") {
  // Both ends of the request are in this one process. The server's own timer
  // is let go of, so that what is left is the request, as a real one's is.
  const server = net.createServer((peer) => {
    if (mode === "reply") {
      setTimeout(() => peer.end("replied"), 500).unref();
    }
  });
  server.listen(0, "127.0.0.1", () => {
    const socket = net.connect(server.address().port, "127.0.0.1");
    server.unref();
    socket.on("data", (what) => writeFileSync(process.env.BW_LEFT, what));
    socket.on("connect", answer);
  });
} else if (mode === "slow") {
  const parts = [said.slice(0, 20), said.slice(20, 40), said.slice(40)];
  const next = setInterval(() => {
    process.stdout.write(parts.shift());
    if (parts.length === 0) {
      clearInterval(next);
      process.exitCode = 0;
    }
  }, 100);
} else {
  answer();
}
STUB
    chmod +x "$NODE_BW/bw"
    # node_run <verb> [<arg>...]: the command, over that bw.
    LEFT_FILE="$WORK/left"
    node_run() { rm -f "$LEFT_FILE"; BW_LEFT="$LEFT_FILE" RUN_PATH="$NODE_BW:$FAKE:$SYS" run "" "$@"; }
    held_up() { grep -c '^held up$' "$BW_LOG"; }
    options_of() { sed -n 's/^options: //p' "$BW_LOG" | sort -u | paste -sd'|' -; }
    REQUIRED="--require=\"$LAID/lib/jayos-bitwarden/bw-ends.cjs\" "

    node_run status
    check "the answer comes through, from a bw started with bw-ends.cjs" "unauthenticated|a@example.org|$REQUIRED" \
        "$(jq -r '"\(.state)|\(.email)"' <<< "$OUT")|$(options_of)"
    BW_NODE=timer node_run status
    check "a bw with its own timers left: gone with its answer, and not held up by them" "unauthenticated|0" \
        "$(jq -r .state <<< "$OUT")|$(held_up)"
    BW_NODE=late node_run status
    check "one with something still to write: let write it, however long it waits" "unauthenticated|0|written" \
        "$(jq -r .state <<< "$OUT")|$(held_up)|$(cat "$LEFT_FILE" 2>/dev/null)"
    BW_NODE=reply node_run status
    check "one with a request under way: let have its answer, for a second" "unauthenticated|0|replied" \
        "$(jq -r .state <<< "$OUT")|$(held_up)|$(cat "$LEFT_FILE" 2>/dev/null)"
    BW_NODE=silent node_run status
    check "one whose request is never answered: ended once that second is over, not kept for ever" "unauthenticated|0" \
        "$(jq -r .state <<< "$OUT")|$(held_up)"
    BW_NODE=slow node_run status
    check "one that has not answered yet is let finish: every part of it" "unauthenticated|a@example.org|0" \
        "$(jq -r '"\(.state)|\(.email)"' <<< "$OUT")|$(held_up)"
    session_for 3600
    BW_NODE=silent BW_RC=1 node_run sync
    check "and one that failed fails still, with its reason, when it is ended so" "1|The server did not answer the sync: The server says no.|0" "$ST|$ERRS|$(held_up)"
    rm -f "$SESSION"
    # THE MASTER PASSWORD, ASKED FOR AGAIN: the bw that checks one has
    # bw-alone.cjs ahead of bw-ends.cjs, and no other does.
    session_for 3600
    mkdir -p "$WORK/bwdata"
    printf '{"user_u_token_accessToken":"t"}' > "$WORK/bwdata/data.json"
    ALONE="--require=\"$LAID/lib/jayos-bitwarden/bw-alone.cjs\" "
    rm -f "$LEFT_FILE"
    printf 'hunter2\n' > "$WORK/typed"
    BW_LEFT="$LEFT_FILE" BITWARDENCLI_APPDATA_DIR="$WORK/bwdata" RUN_PATH="$NODE_BW:$FAKE:$SYS" run $'hunter2\n' reveal i-1 password --master
    check "a bw that checks a master password reaches nobody: not a socket, a request, a fetch or a name" \
        "0|Old-pa55word|socket ENETUNREACH, http ENETUNREACH, https ENETUNREACH, fetch ENETUNREACH, name ENETUNREACH|0" \
        "$ST|$OUT|$(cat "$LEFT_FILE" 2>/dev/null)|$(held_up)"
    check "  and the one that gives the item is as any other" "unlock: $ALONE$REQUIRED|get: $REQUIRED" \
        "$(awk '/^argv: / { verb = $2 } /^options: / { sub(/^options: /, ""); print verb ": " $0 }' "$BW_LOG" | paste -sd'|' -)"
    rm -f "$SESSION"
    NODE_OPTIONS="--max-old-space-size=512" node_run status
    check "a NODE_OPTIONS the caller had is kept, after it" "unauthenticated|$REQUIRED--max-old-space-size=512" \
        "$(jq -r .state <<< "$OUT")|$(options_of)"
    # A place with a space, a quote and a backslash in its name, each of which
    # NODE_OPTIONS would take for something else.
    ODD="$WORK/a \"quoted\" \\ place/usr"
    install -Dm755 "$CLI" "$ODD/bin/jayos-bitwarden"
    install -Dm644 "$ROOT/src/bw-ends.cjs" "$ODD/lib/jayos-bitwarden/bw-ends.cjs"
    LAID_CLI=$CLI
    CLI="$ODD/bin/jayos-bitwarden"
    BW_NODE=timer node_run status
    check "found by its whole path, whatever is in the path" "unauthenticated|0" "$(jq -r .state <<< "$OUT")|$(held_up)"
    rm -f "$ODD/lib/jayos-bitwarden/bw-ends.cjs"
    node_run status
    check "not there: bw is started as it always was, and answers" "unauthenticated|none" "$(jq -r .state <<< "$OUT")|$(options_of)"
    CLI=$LAID_CLI
fi
# A bw built as one program, with its own node in it, is no script: it is told
# nothing, since it need not know the option.
PLAIN_BW="$WORK/plain-bw"
mkdir -p "$PLAIN_BW"
printf '#!/usr/bin/env bash\nprintf "options: %%s\\n" "${NODE_OPTIONS-none}" >> "$BW_LOG"\nprintf "%%s" "{\\"status\\":\\"unauthenticated\\"}"\n' > "$PLAIN_BW/bw"
chmod +x "$PLAIN_BW/bw"
RUN_PATH="$PLAIN_BW:$FAKE:$SYS" run "" status
check "a bw that is no script for node: started as it always was" "unauthenticated|none" \
    "$(jq -r .state <<< "$OUT")|$(sed -n 's/^options: //p' "$BW_LOG")"

# ── suggestions ──────────────────────────────────────────────────────────────
#
# SUGGESTIONS: the verb hands what it is given to the package's helper and
# prints what that says. What the helper says of a window, a browser's files,
# an address and a title is held by its own cases, in sm/suggest/src, over a
# /proc, a profile and a bus made for them. Here it is run once for real, over
# a process of this suite's.
step "suggest: which items belong to the window in front"
ASKED='{"window":{"pid":1,"title":"Bank: sign in"},"items":[{"id":"a-1","uris":[{"uri":"https://bank.example","match":null}]}],"learned":{}}'
said_of() { sed -n "s/^$1: //p" "$SUGGEST_LOG"; }
# A runtime directory with nothing in it: whatever the verb made would show.
FRESH="$WORK/fresh-run"
mkdir -m 700 "$FRESH"
RUNTIME_DIR="$FRESH" run "$ASKED" suggest
check "what is on stdin goes to the helper as it came, and its answer comes back" "0||bank.example title a-1:address" \
    "$ST|$ERRS|$(jq -r '"\(.name) \(.source) \(.items[0].id):\(.items[0].why)"' <<< "$OUT")"
check "  byte for byte, with bw's data file its one argument, and no session" \
    "$ASKED|1|$H/.config/Bitwarden CLI/data.json|none" "$(said_of stdin)|$(said_of argv)|$(said_of session)"
check "  no bw is run, no jq and no file made" "||" \
    "$(argv_all)|$(grep '^jq ' "$ARGV_LOG" | tail -n1 | grep -F suggest)|$(find "$FRESH" -mindepth 1 | head -n1)"
check "  and nothing asked of it is in an argument" "0" "$(grep -c 'bank.example' "$ARGV_LOG")"
XDG_CONFIG_HOME="$WORK/config" run "$ASKED" suggest
check "bw's data file is under XDG_CONFIG_HOME where there is one" "1|$WORK/config/Bitwarden CLI/data.json" "$(said_of argv)"
XDG_CONFIG_HOME="$WORK/config" BITWARDENCLI_APPDATA_DIR="$WORK/a place" run "$ASKED" suggest
check "  and where bw's own variable says, before it" "1|$WORK/a place/data.json" "$(said_of argv)"
# Every other verb wipes a session past its time as it starts, and moves one
# to where the setting keeps it: this one has no business with either.
session_for -10
BW_LOCK_ON=never run "$ASKED" suggest
check "a session is neither read, wiped nor moved" "0|present|absent" "$ST|$(is_there "$SESSION")|$(is_there "$KEPT_DIR/session")"
rm -f "$SESSION"
SUGGEST_RC=2 run '{"window"' suggest
check "a helper that refuses is a refusal, with its own reason" \
    "2||What came on stdin is not a window and its items: line 1, column 2." "$ST|$OUT|$ERRS"
mv "$LAID/lib/jayos-bitwarden/jayos-bitwarden-suggest" "$WORK/suggest.away"
SUGGEST_GONE="1||This package's suggestion helper, jayos-bitwarden-suggest, is missing, so install jayos-bitwarden again."
run "$ASKED" suggest
check "with no helper: a sentence on stderr, and 1" "$SUGGEST_GONE" "$ST|$OUT|$ERRS"
mv "$WORK/suggest.away" "$LAID/lib/jayos-bitwarden/jayos-bitwarden-suggest"
chmod 644 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-suggest"
run "$ASKED" suggest
check "  and with one that is no program" "$SUGGEST_GONE" "$ST|$OUT|$ERRS"
chmod 755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-suggest"
printf '#!/bin/sh\necho somebody else\n' > "$FAKE/jayos-bitwarden-suggest"
chmod 755 "$FAKE/jayos-bitwarden-suggest"
run "$ASKED" suggest
check "  and one of its name on PATH is never run" "bank.example" "$(jq -r .name <<< "$OUT")"
rm -f "$FAKE/jayos-bitwarden-suggest"

step "suggest, with the real jayos-bitwarden-suggest"
REAL_SUGGEST=""
for b in "$ROOT/sm/target/release/jayos-bitwarden-suggest" "$ROOT/sm/target/debug/jayos-bitwarden-suggest"; do
    [[ -x "$b" ]] && { REAL_SUGGEST=$b; break; }
done
if [[ -z "$REAL_SUGGEST" ]]; then
    skip "the real suggestion helper not exercised: none is built under sm/target (cargo build --manifest-path sm/Cargo.toml)"
else
    KNOWS="$WORK/knows/usr"
    install -Dm755 "$CLI" "$KNOWS/bin/jayos-bitwarden"
    install -Dm755 "$REAL_SUGGEST" "$KNOWS/lib/jayos-bitwarden/jayos-bitwarden-suggest"
    LAID_CLI=$CLI
    CLI="$KNOWS/bin/jayos-bitwarden"
    # A program of the machine's, whose window this could be: this shell's own
    # sleep, named by the file it runs.
    sleep 60 &
    SLEEPER=$!
    for _ in $(seq 100); do [[ "$(readlink "/proc/$SLEEPER/exe" 2>/dev/null)" == */sleep || "$(readlink "/proc/$SLEEPER/exe" 2>/dev/null)" == */coreutils ]] && break; sleep 0.05; done
    THE_EXE=$(readlink "/proc/$SLEEPER/exe")
    asked_of() { jq -nc --argjson pid "$1" --arg title "$2" --arg key "$3" \
        '{window: {pid: $pid, title: $title}, items: [{id: "a-1", uris: []}, {id: "b-2", uris: [{uri: "https://bank.example", match: null}]}], learned: {($key): "b-2"}}'; }
    run "$(asked_of "$SLEEPER" "bank.example: sign in" "exe:$THE_EXE")" suggest
    if [[ "$(jq -r .for <<< "$OUT" 2>/dev/null)" == "" && "$(jq -r .learn <<< "$OUT" 2>/dev/null)" == "" && "$ST" == 0 ]]; then
        # A machine whose sleep is a script's or a shell's, as busybox's is:
        # a program that runs others is nobody's.
        skip "a program's own window not exercised: ${THE_EXE:-sleep} is not a program with a name of its own here"
    else
        check "a program's window: the item last copied over that program, by the file it runs" \
            "0||app|program|true|b-2:copied|exe:$THE_EXE" \
            "$ST|$ERRS|$(jq -r '"\(.for)|\(.source)|\(.sure)|\(.items | map("\(.id):\(.why)") | join(" "))|\(.learn)"' <<< "$OUT")"
        run "$(asked_of "$SLEEPER" "bank.example: sign in" "exe:/usr/bin/another")" suggest
        check "  and what its title says of a site is nothing: nothing copied, nothing suggested" "app||" \
            "$(jq -r '"\(.for)|\(.titleNames)|\(.items | map(.id) | join(" "))"' <<< "$OUT")"
    fi
    kill "$SLEEPER" 2>/dev/null; wait "$SLEEPER" 2>/dev/null
    run "$(asked_of 4194399 "bank.example" "exe:/x")" suggest
    check "a window whose process is gone: nothing said of it" \
        '0|{"for":"","name":"","source":"","sure":false,"insecure":false,"titleNames":"","items":[],"learn":""}' "$ST|$OUT"
    run '{"window":{"pid":1},"items":[{"id":7,"note":"https://secret-site.example"}]}' suggest
    check "what is no such object: refused, where it went wrong said, and never what was there" "2||0" \
        "$ST|$OUT|$(grep -c 'secret-site' <<< "$ERRS")"
    check "  as a line and a column" "What came on stdin is not a window and its items: line 1, column 36." "$ERRS"
    CLI=$LAID_CLI
fi

# ── filling ──────────────────────────────────────────────────────────────────
#
# FILLING: the verb that gives way to the package's helper, the one that asks
# whether it answers, and the one the helper runs at a press. What the helper
# does with a browser, a page and a press is held by its own cases, in
# sm/fill, over a browser made for them; one of those runs this command.
step "fill-helper: the helper, in the command's own place"
filled_of() { sed -n "s/^$1: //p" "$FILL_LOG"; }
RAN="$RT/quickshell/bitwarden/fill"
THIS=$(realpath "$CLI")
session_for 3600
: > "$ARGV_LOG"
run '{"locked":true}' fill-helper
check "it is run with where to listen, this command and bw's data file" \
    "<run> <$RAN> <$THIS> <$H/.config/Bitwarden CLI/data.json>" "$(filled_of words)"
check "  in the command's place, with its stdin, its stdout and its status, and no session" \
    "$$|{\"locked\":true}|{\"listening\":true}|7|none" \
    "$(filled_of 'started by')|$(filled_of stdin)|$OUT|$ST|$(filled_of session)"
check "  with no bw run, and nothing said of the key in an argument" "|0" "$(argv_all)|$(grep -cw KEY "$ARGV_LOG")"
rm -f "$SESSION"
FRESH="$WORK/fresh-fill"
mkdir -m 700 "$FRESH"
RUNTIME_DIR="$FRESH" run "" fill-helper
check "the directory it is to listen in is made for it, and nobody else's to look into" "700 700" \
    "$(mode_of "$FRESH/quickshell/bitwarden") $(mode_of "$FRESH")"
FILL_SOCKET=/tmp/elsewhere FILL_HELPER=/bin/true run "" fill-helper
check "  whatever the environment says of either" "$RAN" "$(filled_of words | sed -E 's/^<run> <([^>]*)>.*/\1/')"
# It is started with none of the person's settings, since it would hold them
# for as long as it runs, and a run that settles the vault does it by the
# default's where it was given none: status, after it, is one.
clean_unlocks
mkdir -p "$KEPT_DIR"
printf '0\nNEVERKEY\n' > "$KEPT"
printf 'sealed:NEVERKEY' > "$SEALED_DISK"
printf 'NEVERKEY' > "$FACE_RING"
: > "$ARGV_LOG"
run "" fill-helper
check "a start of it leaves the vault as it is: a session under never, one sealed for after a restart, a face's key" \
    "7|present|absent|present|absent|present|0|" \
    "$ST|$(is_there "$KEPT")|$(is_there "$SESSION")|$(is_there "$SEALED_DISK")|$(is_there "$SEALED_T")|$(is_there "$FACE_RING")|$(grep -c 'face-drop' "$ARGV_LOG")|$(argv_all)"
BW_STATUS='{"status":"locked"}' run "" status
check "  where a verb that reads the session settles each by the settings it has" "absent|absent|present|absent" \
    "$(is_there "$KEPT")|$(is_there "$SEALED_DISK")|$(is_there "$SEALED_T")|$(is_there "$FACE_RING")"
clean_unlocks
: > "$MARK"
run "" fill-helper
check "  and locks nothing where bw may still hold a key and nothing is left to open it with" "7||present" \
    "$ST|$(argv_all)|$(is_there "$MARK")"
clean_unlocks
printf '#!/bin/sh\n' > "$WORK/a command"
chmod 755 "$WORK/a command"
run "" fill-helper "$WORK/a command"
check "a command named is the one it is given, for a caller that sets this one's environment" "<$WORK/a command>" \
    "$(filled_of words | grep -oF "<$WORK/a command>")"
printf 'no program\n' > "$WORK/nothing"
# One that is there and would run, named from where this is run.
NEAR=$(realpath --relative-to="$PWD" "$WORK/a command")
for words in "bitwarden.sh" "$NEAR" "$WORK/nothing" "$WORK/none" "$WORK"; do
    : > "$FILL_LOG"
    run "" fill-helper "$words"
    check "  but not ${words##*/}, which is no whole path of a command" "1|usage: |" "$ST|${ERRS:0:7}|$(cat "$FILL_LOG")"
done
printf '#!/bin/sh\necho somebody else\n' > "$FAKE/jayos-bitwarden-fill"
chmod 755 "$FAKE/jayos-bitwarden-fill"
run "" fill-helper
check "one of its name on PATH is never run" '{"listening":true}' "$OUT"

step "fill-greeting: where a browser finds it"
FILL_GREETS="unix:path=/x" RUNTIME_DIR="$FRESH" run "" fill-greeting
check "what the helper says is the answer" "0|unix:path=/x||<greet> <$FRESH/quickshell/bitwarden/fill>" "$ST|$OUT|$ERRS|$(filled_of words)"
run "" fill-greeting
check "  and so is nothing, and 1, where none answers" "1||" "$ST|$OUT|$ERRS"
rm -f "$FAKE/jayos-bitwarden-fill"
EMPTY="$WORK/empty-run"
mkdir -m 700 "$EMPTY"
FILL_GREETS="unix:path=/x" RUNTIME_DIR="$EMPTY" run "" fill-greeting
check "it makes nothing, and asks nobody anything" "|" "$(find "$EMPTY" -mindepth 1 | head -n1)|$(argv_all)"
session_for -10
FILL_GREETS="unix:path=/x" BW_LOCK_ON=never run "" fill-greeting
check "  and neither reads, wipes nor moves a session" "present|absent" "$(is_there "$SESSION")|$(is_there "$KEPT_DIR/session")"
rm -f "$SESSION"
FILL_GONE="1||This package's helper that fills, jayos-bitwarden-fill, is missing, so install jayos-bitwarden again."
mv "$LAID/lib/jayos-bitwarden/jayos-bitwarden-fill" "$WORK/fill.away"
for verb in fill-helper fill-greeting; do
    run "" "$verb"
    check "$verb with no helper there: a sentence on stderr, and 1" "$FILL_GONE" "$ST|$OUT|$ERRS"
done
mv "$WORK/fill.away" "$LAID/lib/jayos-bitwarden/jayos-bitwarden-fill"
chmod 644 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-fill"
run "" fill-greeting
check "  and with one that is no program" "$FILL_GONE" "$ST|$OUT|$ERRS"
chmod 755 "$LAID/lib/jayos-bitwarden/jayos-bitwarden-fill"

step "fill-login: one login, for the helper"
session_for 3600
# A password with what a shell, a line and a JSON reader each trip over.
ODD=$'  p"a\\s\'s $HOME %s\tw\xc3\xb6rd\n'
FOR_FILL=$(jq -nc --arg p "$ODD" '{id: "i-1", type: 1, name: "Bank", login: {username: "me \"x\"", password: $p, uris: [
    {uri: "https://me:pw@bank.example/login", match: null}, {uri: "", match: 1}, {uri: "https://b.example", match: 3},
    {uri: "^https://.*@x$", match: 4}]}}')
: > "$ARGV_LOG"
BW_ITEM="$FOR_FILL" run "" fill-login i-1
printf '%s\n%s' '{"uris":[{"uri":"https://bank.example/login","match":null},{"uri":"https://b.example","match":3},{"uri":"^https://.*@x$","match":4}],"username":"me \"x\""}' "$ODD" > "$WORK/wanted"
check "a line of its addresses and its name, and then its password to the byte, with nothing after it" "0||same" \
    "$ST|$ERRS|$(cmp -s "$WORK/out" "$WORK/wanted" && echo same || od -c "$WORK/out" | tail -5)"
check "  the item asked for once, with the session, and nothing of it in an argument" "get item i-1|KEY|0" \
    "$(argv_of)|$(session_of)|$(grep -cF $'w\xc3\xb6rd' "$ARGV_LOG")"
BW_LIST="[$FOR_FILL]" run "" list
check "  the addresses are the list's, so that an offer made of the one is not turned down by the other" \
    "$(head -n1 "$WORK/wanted" | jq -c .uris)" "$(jq -c '.[0].uris' <<< "$OUT")"
BW_ITEM=$(jq -c 'del(.login.username, .login.uris)' <<< "$FOR_FILL") run "" fill-login i-1
check "a login with no name and no address is a login" '0|{"uris":[],"username":""}' "$ST|$(head -n1 "$WORK/out")"
for none in 'del(.login.password)' '.login.password = ""' '{id, type: 2, notes: "x"}'; do
    BW_ITEM=$(jq -c "$none" <<< "$FOR_FILL") run "" fill-login i-1
    check "with no password there is nothing to give, not even a name: $none" "1||That login has no password saved." "$ST|$OUT|$ERRS"
done
BW_ITEM="" BW_ERR="Not found." run "" fill-login i-9
check "an item bw does not have: bw's reason, and 1" "1||Not found." "$ST|$OUT|$ERRS"
for words in "" "../i-1" "i-1 --sideways" "i-1 --pin --face" "i-1 --pin --master" "i-1 pin"; do
    read -ra words <<< "$words"
    BW_ITEM="$FOR_FILL" run "" fill-login "${words[@]}"
    check "fill-login ${words[*]}: the usage, and bw not run" "1||usage: $(basename "$CLI") fill-login <id> [--pin|--face|--master]|" \
        "$ST|$OUT|$ERRS|$(argv_of)"
done
session_for 60
BW_ITEM="$FOR_FILL" run "" fill-login i-1
check "it is a use of the vault, which stays open for as long again" "yes" \
    "$( (( $(head -n1 "$SESSION") > $(date +%s) + 800 )) && echo yes || echo no)"
rm -f "$SESSION"
BW_ITEM="$FOR_FILL" run "" fill-login i-1
check "a locked vault gives nothing, and says so" "1||$LOCKED_SAYS|" "$ST|$OUT|$ERRS|$(argv_of)"

step "fill-login --pin and --face, where every fill asks"
clean_unlocks
session_for 3600
run $'2468\n' pin-set
: > "$ARGV_LOG"; : > "$UNLOCK_LOG"
BW_ITEM="$FOR_FILL" run $'2468\n' fill-login i-1 --pin
check "the right PIN: the login, and nothing of the session the PIN opened" "0||same|open $PIN_REC $SEALED_T $PIN_COUNT 5: 2468" \
    "$ST|$ERRS|$(cmp -s "$WORK/out" "$WORK/wanted" && echo same || echo other)|$(grep '^open ' "$UNLOCK_LOG")"
check "  the PIN in no argument, the session as it was and no unlock made" "0|KEY|get item i-1" \
    "$(grep -c 2468 "$ARGV_LOG")|$(sed -n 2p "$SESSION")|$(argv_of)"
for left in 4 3 2 1; do
    BW_ITEM="$FOR_FILL" run $'1111\n' fill-login i-1 --pin
    check "a wrong one: 4, in words, the login not asked for, and $left left of the five" "4||That is not the PIN.||$((5 - left))" \
        "$ST|$OUT|$ERRS|$(argv_of)|$(cat "$PIN_COUNT")"
done
BW_ITEM="$FOR_FILL" run $'1111\n' fill-login i-1 --pin
check "  the fifth wipes what a PIN opens, as at an unlock, and leaves the vault open" \
    "4||That was the last wrong PIN allowed, so the master password is needed once.|absent|present|0" \
    "$ST|$OUT|$ERRS|$(is_there "$SEALED_T")|$(is_there "$SESSION")|$(bw_locks)"
: > "$UNLOCK_LOG"
BW_ITEM="$FOR_FILL" run $'2468\n' fill-login i-1 --pin
check "  after which not even the right one is one, and nobody is asked" "1||The PIN cannot unlock until the master password has been typed once.||" \
    "$ST|$OUT|$ERRS|$(argv_of)|$(grep '^open ' "$UNLOCK_LOG")"
mkdir -p "$WORK/bwdata"
printf '{"user_u_token_accessToken":"t"}' > "$WORK/bwdata/data.json"
export BITWARDENCLI_APPDATA_DIR="$WORK/bwdata"
BW_ITEM="$FOR_FILL" BW_MASTER_IS=hunter2 run $'wrong\n' fill-login i-1 --master
check "  nor a wrong master password: 4, and the PIN still opens nothing" "4||$WRONG_SAYS|absent" "$ST|$OUT|$ERRS|$(is_there "$SEALED_T")"
BW_ITEM="$FOR_FILL" BW_MASTER_IS=hunter2 run $'hunter2\n' fill-login i-1 --master
check "the master password is asked for of a login with no mark, where the caller asks" "0||same|$UNLOCKS" \
    "$ST|$ERRS|$(cmp -s "$WORK/out" "$WORK/wanted" && echo same || echo other)|$(argv_of | cut -d'|' -f1)"
BW_ITEM="$FOR_FILL" run $'2468\n' fill-login i-1 --pin
check "  and is what the wiped PIN waited for: it opens the same session again, with its five tries" "0||KEY|absent" \
    "$ST|$ERRS|$(sed -n 's/^sealed://p' "$SEALED_T")|$(is_there "$PIN_COUNT")"
FILL_ASKS=$(jq -c '. + {reprompt: 1}' <<< "$FOR_FILL")
BW_ITEM="$FILL_ASKS" run $'2468\n' fill-login i-1 --pin
check "an item's own mark asks for the master password, and a PIN is no answer to it" "3||$ASKS_SAYS" "$ST|$OUT|$ERRS"
BW_ITEM="$FILL_ASKS" BW_MASTER_IS=hunter2 run $'hunter2\n' fill-login i-1 --master
check "  which the master password is" "0||same" "$ST|$ERRS|$(cmp -s "$WORK/out" "$WORK/wanted" && echo same || echo other)"
unset BITWARDENCLI_APPDATA_DIR
rm -f "$PIN_REC"
BW_ITEM="$FOR_FILL" run $'2468\n' fill-login i-1 --pin
check "with no PIN set: said, and nothing asked" "1||There is no PIN set, so type the master password.|" "$ST|$OUT|$ERRS|$(argv_of)"

printf 'KEY\n900\n' > "$FACE_RING"
: > "$ARGV_LOG"
BW_FACE=1 BW_FACE_SERVICE=my-face BW_ITEM="$FOR_FILL" run "" fill-login i-1 --face
check "a face: the login, once the service has known it, and nothing of the key held for it" "0||same|face-get my-face" \
    "$ST|$ERRS|$(cmp -s "$WORK/out" "$WORK/wanted" && echo same || echo other)|$(sed -n 's/^jayos-bitwarden-unlock //p' "$ARGV_LOG" | grep '^face-get')"
BW_FACE=1 FACE_SAYS=no BW_ITEM="$FOR_FILL" run "" fill-login i-1 --face
check "  one that is not known: 4, in the helper's words, and the login not asked for" "4||The face was not recognised.|" "$ST|$OUT|$ERRS|$(argv_of)"
BW_FACE=1 FACE_SAYS=noservice BW_ITEM="$FOR_FILL" run "" fill-login i-1 --face
check "  no service to ask is no wrong face: 1, in its words" "1||/etc/pam.d/quickshell-lock-howdy is not there" "$ST|$OUT|${ERRS%%,*}"
BW_FACE=1 BW_ITEM="$FILL_ASKS" run "" fill-login i-1 --face
check "  and an item's own mark is not answered by one" "3||$ASKS_SAYS" "$ST|$OUT|$ERRS"
BW_ITEM="$FOR_FILL" run "" fill-login i-1 --face
check "  with a face off, nothing" "1||Face unlock is off, so turn it on in the vault's settings first.|" "$ST|$OUT|$ERRS|$(argv_of)"
mv "$LAID/lib/jayos-bitwarden/jayos-bitwarden-unlock" "$WORK/unlock.away"
BW_ITEM="$FOR_FILL" run $'2468\n' fill-login i-1 --pin
check "with the helper that knows a PIN missing: said, and nothing given" \
    "1||This package's unlock helper, jayos-bitwarden-unlock, is missing, so install jayos-bitwarden again.|" "$ST|$OUT|$ERRS|$(argv_of)"
mv "$WORK/unlock.away" "$LAID/lib/jayos-bitwarden/jayos-bitwarden-unlock"
clean_unlocks

step "fill-greeting, with the real jayos-bitwarden-fill"
REAL_FILL=""
for b in "$ROOT/sm/target/release/jayos-bitwarden-fill" "$ROOT/sm/target/debug/jayos-bitwarden-fill"; do
    [[ -x "$b" ]] && { REAL_FILL=$b; break; }
done
if [[ -z "$REAL_FILL" ]]; then
    skip "the real helper that fills not exercised: none is built under sm/target (cargo build --manifest-path sm/Cargo.toml)"
else
    FILLS="$WORK/fills/usr"
    install -Dm755 "$CLI" "$FILLS/bin/jayos-bitwarden"
    install -Dm755 "$REAL_FILL" "$FILLS/lib/jayos-bitwarden/jayos-bitwarden-fill"
    LAID_CLI=$CLI
    CLI="$FILLS/bin/jayos-bitwarden"
    run "" fill-greeting
    check "with nobody listening: nothing, and 1" "1||" "$ST|$OUT|$ERRS"
    run "" fill-helper
    check "with no Hyprland to say which window is in front, it does not begin, and says why" "1||yes" \
        "$ST|$OUT|$([[ "$ERRS" == "Hyprland is not running here, and says which window is in front." \
            || "$ERRS" == "The public suffix list is not installed, and nothing is filled without it." ]] && echo yes || echo "$ERRS")"
    CLI=$LAID_CLI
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
check "lock still answers locked, and the session is gone" '{"installed":true,"state":"locked"'"$HELD"'}|absent' \
    "$OUT|$(is_there "$SESSION")"
session_for 3600
RUN_PATH="$SYS" run "" list
check "list answers an empty list" "[]|0" "$OUT|$ST"
for verb in item copy reveal totp totp-now sync archive unarchive delete edit create ssh-add ssh-create ssh-import generate \
            trash restore move folders folder-create folder-rename folder-delete organizations collections share \
            collections-set attachment-add attachment-save attachment-delete sends send-create send-edit send-text \
            send-delete send-remove-password send-receive fill-login; do
    RUN_PATH="$SYS" run "" "$verb" id-1 password
    check "$verb exits 1 and says nothing" "1||" "$ST|$OUT|$ERRS"
done
for verb in pin-set face-on; do
    RUN_PATH="$SYS" run $'2468\n' "$verb"
    check "$verb answers that bw is missing" "$MISSING|0" "$OUT|$ST"
done
for verb in pin-clear face-off; do
    RUN_PATH="$SYS" run "" "$verb"
    check "$verb needs no bw, and answers the state" "unlocked|0" "$(jq -r .state <<< "$OUT")|$ST"
done
RUN_PATH="$SYS" run "" agent
check "agent needs no bw" '{"agent":false}' "$OUT"
RUN_PATH="$SYS" run "" ssh-remove id-1
check "nor does ssh-remove" "1|The vault did not add that key." "$ST|$ERRS"
RUN_PATH="$SYS" run "" version
check "nor version" "0|$(sed -n 's/^VERSION_TEXT=//p' "$CLI")" "$ST|$OUT"
RUN_PATH="$SYS" run "$ASKED" suggest
check "nor suggest" "0|bank.example" "$ST|$(jq -r .name <<< "$OUT")"
RUN_PATH="$SYS" run "" fill-helper
check "nor fill-helper" '{"listening":true}' "$OUT"
FILL_GREETS="unix:path=/x" RUN_PATH="$SYS" run "" fill-greeting
check "nor fill-greeting" "0|unix:path=/x" "$ST|$OUT"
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
check "every answer of status, login, apikey, server, logout, unlock, lock, pin-set, pin-clear, face-on, face-off, list and agent above was one JSON document" "" \
    "$(cut -f2- "$WORK/corpus" | while IFS= read -r line; do
           [[ "$(jq -s length <<< "$line" 2>/dev/null)" == 1 ]] || printf '%s ' "$line"
       done)"
check "  and there were answers of every one of them to read" \
    "agent apikey face-off face-on list lock login logout pin-clear pin-set server status unlock" \
    "$(cut -f1 "$WORK/corpus" | sort -u | paste -sd' ' -)"
check "every answer of item, totp-now, edit, create, ssh-create, ssh-import, generate --copy and the sm- verbs' JSON was one JSON document" "" \
    "$(cut -f2- "$WORK/corpus-new" | while IFS= read -r line; do
           [[ "$(jq -s length <<< "$line" 2>/dev/null)" == 1 ]] || printf '%s ' "$line"
       done)"
# ssh-create and ssh-import ran only with an ssh-keygen.
WANT_NEW="create edit generate item sm-copy sm-create sm-delete sm-edit sm-forget sm-list sm-projects sm-status sm-token totp-now"
WANT_NEW+=" attachment-add collections collections-set folder-create folder-rename folders organizations"
WANT_NEW+=" send-create send-edit send-receive send-remove-password sends trash suggest"
[[ -n "$REAL_SSH_KEYGEN" ]] && WANT_NEW+=" ssh-create ssh-import"
check "  and there were answers of every one of them to read" "$(tr ' ' '\n' <<< "$WANT_NEW" | sort | paste -sd' ' -)" \
    "$(cut -f1 "$WORK/corpus-new" | sort -u | paste -sd' ' -)"

# ── the contract, as run ─────────────────────────────────────────────────────
#
# tools/contract.sh reads the code for contract/'s lists; this reads what the
# command printed in every case above, so that a key the code prints from a
# place the generator does not read is found too.
step "what JayOS may read, as run"
check "the keys of status's and the other JSON verbs' objects are status-keys.txt's, every one of them" \
    "$(contract_list status-keys.txt | sort | paste -sd' ' -)" \
    "$(grep -vE $'^(list|agent)\t' "$WORK/corpus" | cut -f2- | jq -r 'keys_unsorted[]' 2>/dev/null | sort -u | paste -sd' ' -)"
check "every item list printed has item-keys.txt's keys, in its order" \
    "$(contract_list item-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^list\t' "$WORK/corpus" | cut -f2- | jq -c '.[] | keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
check "agent's object has agent-keys.txt's" "$(contract_list agent-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^agent\t' "$WORK/corpus" | cut -f2- | jq -r 'keys_unsorted[]' 2>/dev/null | sort -u | paste -sd' ' -)"
check "state is one of contract/README.md's words, or bw's own passed through, in every answer but status --early's first line" \
    "locked migrating missing oddstate unauthenticated unknown unlocked" \
    "$(grep -vE $'^(list|agent)\t' "$WORK/corpus" | cut -f2- | jq -r 'select(.early != true) | .state' 2>/dev/null | sort -u | paste -sd' ' -)"
# Only a key held offline has logout say held, and only the real helper holds one.
WANT_REASONS="login choose|login twofactor"
[[ -n "$REAL_UNLOCK" && -n "$REAL_SSH_KEYGEN" ]] && WANT_REASONS+="|logout held"
check "and reason is choose or twofactor, from login, or held, from logout" "$WANT_REASONS" \
    "$(while IFS=$'\t' read -r verb line; do
           r=$(jq -r '.reason // empty' <<< "$line" 2>/dev/null)
           [[ -n "$r" ]] && printf '%s %s\n' "$verb" "$r"
       done < "$WORK/corpus" | sort -u | paste -sd'|' -)"
# path_keys: the keys of every JSON object on stdin, as paths -- login.username,
# fields[].name -- each once, in the order first met.
path_keys() { jq -r '[paths | select(.[-1] | type == "string") | map(if type == "number" then "[]" else . end) | join(".")] | .[]' 2>/dev/null \
    | sed 's/\.\[\]/[]/g' | awk '!seen[$0]++'; }
check "every key item printed is one contract/item-detail-keys.txt lists, and every one it lists was printed" \
    "$(contract_list item-detail-keys.txt | LC_ALL=C sort | paste -sd' ' -)" \
    "$(grep -E $'^item\t' "$WORK/corpus-new" | cut -f2- | path_keys | LC_ALL=C sort -u | paste -sd' ' -)"
check "  and in its order, for the login the cases read" \
    "$(contract_list item-detail-keys.txt | grep -vE '^(card|identity|sshKey)' | paste -sd' ' -)" \
    "$(grep -E $'^item\t' "$WORK/corpus-new" | cut -f2- | grep -m1 '"login"' | path_keys | paste -sd' ' -)"
check "totp-now's object has contract/totp-keys.txt's keys, in its order" "$(contract_list totp-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^totp-now\t' "$WORK/corpus-new" | cut -f2- | jq -c 'keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
check "sm-status's, sm-token's and sm-forget's have contract/sm-status-keys.txt's, in its order" \
    "$(contract_list sm-status-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^sm-(status|token|forget)\t' "$WORK/corpus-new" | cut -f2- | jq -c 'keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
check "every secret sm-list printed has contract/sm-item-keys.txt's keys, in its order, and no value" \
    "$(contract_list sm-item-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^sm-list\t' "$WORK/corpus-new" | cut -f2- | jq -c '.[] | keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
for pair in folders:folder-keys organizations:organization-keys collections:collection-keys sends:send-keys; do
    check "every element ${pair%%:*} printed has contract/${pair#*:}.txt's keys, in its order" \
        "$(contract_list "${pair#*:}.txt" | paste -sd' ' -)" \
        "$(grep -E "^${pair%%:*}"$'\t' "$WORK/corpus-new" | cut -f2- | jq -c '.[] | keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
done
# trash, send-create and send-receive, held by file: a key any of them
# printed above that its file lacks, or one its file names that none of them
# printed, fails here.
check "every item trash printed has contract/trash-keys.txt's keys, in its order" \
    "$(contract_list trash-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^trash\t' "$WORK/corpus-new" | cut -f2- | jq -c '.[] | keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
check "send-create's, send-edit's and send-remove-password's objects have contract/send-made-keys.txt's keys, in its order" \
    "$(contract_list send-made-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^send-(create|edit|remove-password)\t' "$WORK/corpus-new" | cut -f2- | jq -c 'keys_unsorted' 2>/dev/null | sort -u | jq -r 'join(" ")')"
check "every key send-receive printed is one contract/send-received-keys.txt lists, and every one it lists was printed" \
    "$(contract_list send-received-keys.txt | LC_ALL=C sort | paste -sd' ' -)" \
    "$(grep -E $'^send-receive\t' "$WORK/corpus-new" | cut -f2- | jq -r 'keys_unsorted[]' 2>/dev/null | LC_ALL=C sort -u | paste -sd' ' -)"
check "  its three answers, each with its own keys" '["needsPassword"]|["type","fileName","path"]|["type","text"]' \
    "$(grep -E $'^send-receive\t' "$WORK/corpus-new" | cut -f2- | jq -c 'keys_unsorted' 2>/dev/null | sort -u | paste -sd'|' -)"
check "suggest's object has contract/suggest-keys.txt's, in its order" "$(contract_list suggest-keys.txt | paste -sd' ' -)" \
    "$(grep -E $'^suggest\t' "$WORK/corpus-new" | cut -f2- | grep -m1 '"items":\[{' | path_keys | grep -vx items | paste -sd' ' -)"
check "  and every word in it is one of contract/suggest-words.txt's, or empty" "" \
    "$(grep -E $'^suggest\t' "$WORK/corpus-new" | cut -f2- \
        | jq -r '"for \(.for)", "source \(.source)", (.items[] | "why \(.why)")' | grep -vE ' $' | sort -u \
        | grep -vxF -f <(contract_list suggest-words.txt))"
check "what these cases asked it has contract/suggest-ask-keys.txt's keys" "$(contract_list suggest-ask-keys.txt | paste -sd' ' -)" \
    "$(path_keys <<< "$ASKED" | grep -vxE 'window|items|items\[\]\.uris' | paste -sd' ' -)"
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
