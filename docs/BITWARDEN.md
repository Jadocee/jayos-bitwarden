# How jayos-bitwarden works

`jayos-bitwarden` is the one command between the JayOS shell and a Bitwarden
vault. The shell never runs `bw` itself: its `bitwarden.sh` hands every verb
but `browser-passwords` to `/usr/bin/jayos-bitwarden`, with `BW_IDLE_LOCK`,
`BW_CLIPBOARD_SECONDS` and `BW_LOCK_ON` exported from the shell's settings,
and from 1.4.0 `BW_PIN_AFTER_RESTART`, `BW_FACE` and `BW_FACE_SERVICE`, and its vault popup,
its control room's Bitwarden page, its setup wizard, its lock screen, its
install and its doctor read what this prints. `browser-passwords` stays in
JayOS, since it writes a block into each browser profile's `user.js` through
JayOS's `browser-lib.sh`, as a JayOS setting says.

These verbs were JayOS's `config/common/scripts/hypr/bitwarden.sh`, and they
moved here with every JSON shape, message, exit status and file they had
there. The one change is where the settings come from (below, *The settings*).
`contract/README.md` says what JayOS may rely on.

Each claim below says what it stands on: **run** where a case in
`tests/shell/test-cli.sh` runs it, unless another suite is named; **read**
where it stands on Bitwarden's, Mozilla's, wl-clipboard's or another
program's code or documentation, read and not run. No real `bw`, Bitwarden
server, Wayland clipboard or `cliphist` has run any of it: the suites run the
command against stand-ins for those, and against a real `ssh-agent`. The
unlock helper's PIN steps have run for real, its cryptography among them;
PAM, howdy and a camera have not (below, *A PIN or a face*). A real `bw` has
run against a stand-in for a server only where a claim says so: timed (below,
*A bw that ends once it has answered*), and signed in and unlocked (below,
*Signing in*).

## The verbs

| Verb | Reads | Prints |
|---|---|---|
| `status` | `bw status` | `{installed, state, email, lastSync, server}`, or `{installed, state, message}` where bw's answer cannot be read; from 1.5.0 `offline`, `pendingKeys` and `offlineKey` after `server` (below, *Offline*); from 1.4.0 each with `pinSet`, `pin`, `pinTries` and `face` after |
| `status --early` | the session, then `bw status` | from 1.6.0, `{installed, early, open}` and the same four, before `bw` is asked anything, then `status`'s own answer on a line after it (below, *Whether the vault is open, before bw*) |
| `login` | email, master password, two-step method and code on stdin, a line each | `{installed, state}`, or with `message`, and `reason` where the next step is a method or a code |
| `apikey` | client id, client secret and master password on stdin | `{installed, state}`, or with `message` |
| `server <url>` | the address | `{installed, state, server}` |
| `logout [--discard-held]` | | `{installed, state}`; from 1.5.0, while an SSH key made offline is held, `{installed, state, message, reason: "held"}` and nothing forgotten, unless `--discard-held` |
| `unlock` | master password on stdin | `{installed, state}`, or with `message` |
| `unlock --pin` | the PIN on stdin | as `unlock`'s |
| `unlock --face` | | as `unlock`'s |
| `lock [--screen\|--master]` | | `{installed, state}`, `locked`; with `--screen` under `BW_LOCK_ON=restart` or `never`, the state as it is |
| `pin-set` | the PIN on stdin | `{installed, state}`, or with `message` |
| `pin-clear`, `face-on`, `face-off` | | `{installed, state}`, or with `message` |
| `list` | | an array of `{id, name, username, uri, totp, type, favorite, archived, folderId, publicKey, fingerprint, loaded, allowed, organizationId, collectionIds, attachments, pending, uris, reprompt}`, `pending` from 1.5.0, `uris`, every address with how it is matched, from 1.6.0, and `reprompt`, whether it asks for the master password again, from 1.7.0 |
| `suggest` | the window in front, the items' addresses and what was copied where as JSON on stdin | from 1.6.0, `{for, name, source, sure, insecure, titleNames, items, learn}` (below, *Suggestions*) |
| `fill-helper [<command>]` | `contract/fill-ask-keys.txt`'s keys as JSON on stdin, a line at a time, until it ends | from 1.7.0, `contract/fill-keys.txt`'s, a line at a time (below, *Filling a sign-in*) |
| `fill-greeting` | | from 1.7.0, the address a browser is given for that helper, where it answers |
| `fill-login <id> [--pin\|--face]` | the PIN on stdin, for `--pin` | from 1.7.0, `{uris, username}`, a newline, and the login's password with nothing after it |
| `trash` | | an array of `contract/trash-keys.txt`'s objects: `list`'s for the items in the trash, each with `deletedDate` |
| `item`, `copy`, `reveal`, `totp`, `totp-now`, `share`, `collections-set`, `attachment-save`, `ssh-add` and `fill-login`, each with `--master` last | the master password on stdin | from 1.7.0, what the verb prints without it, for an item that asks for it again (below, *An item that asks for the master password again*) |
| `item <id>` | | the item without its secrets, `contract/item-detail-keys.txt`'s keys |
| `copy <id> <field>` | | `<field> copied` |
| `reveal <id> <field>` | | the one secret, then a newline |
| `totp <id>` | | the code |
| `totp-now <id>` | | `{code, period, remaining, digits}` |
| `sync` | | `synced`; from 1.5.0 after uploading the SSH keys held offline |
| `archive <id>`, `unarchive <id>` | | `archived`, `unarchived` |
| `delete <id> [--permanent]` | | `deleted` |
| `restore <id>` | | `restored` |
| `edit <id>` | the changes as JSON on stdin | `{id}` |
| `create` | the new item as JSON on stdin | `{id}` |
| `move <id> <folder>` | | `moved` |
| `folders` | | an array of `{id, name}` |
| `folder-create <name>`, `folder-rename <id> <name>` | | `{id}` |
| `folder-delete <id>` | | `deleted` |
| `organizations` | | an array of `{id, name}` |
| `collections [<org>]` | | an array of `{id, name, organizationId}` |
| `share <id> <org> <collection>...` | | `shared` |
| `collections-set <id> <collection>...` | | `{id}` |
| `attachment-add <id> <path>` | | `{id}`, the attachment's |
| `attachment-save <id> <attachment> <path>` | | `saved` |
| `attachment-delete <id> <attachment>` | | `deleted` |
| `ssh-add <id>`, `ssh-remove <id>` | | `added`, `removed` |
| `ssh-create` | a name, notes and a comment as JSON on stdin | `{id, publicKey, fingerprint, pending}`, `pending` from 1.5.0: `true`, and a held id, where the key is held offline |
| `ssh-import` | a name, notes and a private key as JSON on stdin | as `ssh-create`'s |
| `ssh-discard <held id>` | | from 1.5.0: `discarded` |
| `offline-upload` | | from 1.5.0: `{uploaded, held}` |
| `offline-key-forget`, `offline-key-rotate` | | from 1.5.0: `forgotten`, `rotated` |
| `generate [<flag>...]` | | a password or passphrase, or `{"copied":true}` with `--copy` |
| `sends` | | an array of `contract/send-keys.txt`'s objects, never the text |
| `send-create`, `send-edit <id>` | the Send as JSON on stdin | `{id, accessUrl}` |
| `send-text <id>` | | the text, then a newline |
| `send-delete <id>` | | `deleted` |
| `send-remove-password <id>` | | `{id, accessUrl}` |
| `send-receive <url>` | the Send's password on stdin, where it has one | `{type, text}`, `{type, fileName, path}` or `{"needsPassword":true}` |
| `sm-status` | | `{installed, token, server}` |
| `sm-token` | the access token on stdin | `{installed, token, server}` |
| `sm-forget` | | `{installed, token, server}` |
| `sm-projects` | | an array of `{id, name}` |
| `sm-list` | | an array of `{id, key, note, projectId, projectName, revisionDate}` |
| `sm-copy <id>` | | `{"copied":true}` |
| `sm-reveal <id>` | | the secret's value, then a newline |
| `sm-create` | a key, value, note and project as JSON on stdin | `{id}` |
| `sm-edit <id>` | a key, value, note or project as JSON on stdin | `{id}` |
| `sm-delete <id>` | | `{"deleted":true}` |
| `agent` | | `{"agent":true}` or `{"agent":false}` |
| `extension-server [<url>]` | the address, or `bw status`'s | one line of what was done |
| `version` | | the package's version |

With no verb it answers `status`. The verbs 1.2.0 had that answer in JSON
exit 0 whatever they say, and so do 1.4.0's `pin-set`, `pin-clear`,
`face-on` and `face-off`; the others, and every verb 1.3.0 added, and 1.4.0's
from `trash` to `send-receive`, `sm-status` apart, exit 0 having done what
they say and 1 with the reason on stderr, but
for `totp`, which exits with bw's own status, and `extension-server`, whose
one line on stdout is its answer either way. `suggest` exits 0 with its
answer, and 2 where what it was handed is no such object. A verb that hands
out something of an item exits 3 where the item asks for the master password
again and none was given, and 4 where a wrong one was, as `fill-login` does for a
wrong PIN or face. `fill-helper` exits 0 once its stdin has ended, and
`fill-greeting` 0 with the address, or 1 saying nothing. An unknown verb is the
usage on stderr, and 1. **Run**: every verb, each answer and status named here.
`contract/verbs.txt`, `status-keys.txt`, `item-keys.txt`, `agent-keys.txt`,
`item-detail-keys.txt`, `folder-keys.txt`, `organization-keys.txt`,
`collection-keys.txt`, `send-keys.txt`, `trash-keys.txt`,
`send-made-keys.txt`, `send-received-keys.txt`, `totp-keys.txt`,
`suggest-ask-keys.txt`, `suggest-keys.txt`, `suggest-words.txt`,
`fill-ask-keys.txt`, `fill-keys.txt`, `fill-words.txt`, `sm-status-keys.txt`
and `sm-item-keys.txt` list the verbs and keys, made from the code by
`tools/contract.sh`, and the suite holds what the command printed in every
case to the same lists, but for the three of the helper that fills, which its own
tests hold.

**No secret goes in an argument**, this command's or any program's it runs:
`/proc` shows every process's argv to every account on the machine. A secret
comes in on stdin, goes to `bw`, `secret-tool`, `jayos-bitwarden-sm` and
`jayos-bitwarden-unlock` on their stdin and to `bw`, `bws` and
`jayos-bitwarden-sm` in their own environment, reaches `jq` through a
pipe or a file of the runtime directory's, and comes to `jayos-bitwarden-fill`
down the pipe that `fill-login` answers it on. **Run**: every secret the cases
use -- a master password, a session key, a new password, a hidden field's
value, a TOTP key, a private key, a generated password, an access token, a
Secrets Manager value, a PIN, a Send's text and its password -- looked for in
what every stand-in was handed as its argv, and found in none. One argument
carries a key all the same: `send-receive`'s address, whose part after `#`
opens that one Send, since `bw send receive` takes it no other way and JayOS
hands it as one. It is a link made to be passed on, and opens nothing else.

With no `bw` installed, `status`, `login`, `apikey`, `server`, `logout` and
`unlock` answer
`{"installed":false,"state":"missing","message":"The Bitwarden CLI (bw) is not installed."}`,
`lock` still answers locked, `list` answers `[]`, and `item`, `copy`,
`reveal`, `totp`, `totp-now`, `sync`, `archive`, `unarchive`, `delete`,
`edit`, `create`, `ssh-add`, `ssh-create`, `ssh-import`, `generate`,
`fill-login` and every verb 1.4.0 added from `trash` to `send-receive` exit 1
and say nothing. `fill-helper` and `fill-greeting` need no `bw`.
`pin-set` and `face-on` answer that `bw` is missing, and `pin-clear` and
`face-off`, which need no `bw`, do what they say. The `sm-` verbs need `bws`
instead (below, *Secrets Manager*). **Run**.

## The settings

**From the environment alone.** `BW_IDLE_LOCK` is the seconds a session
lasts unused, 900 where it is not given, and `BW_CLIPBOARD_SECONDS` the
seconds a copied secret stays on the clipboard, 30 where it is not given. A
value that is not a whole number of seconds, `^[0-9]+$`, is the default, and
one with a leading zero is read in base 10, where bash's arithmetic would have
taken `08` for octal and refused it. JayOS's script read both from the
shell's `settings.json`, with the variables winning; its `bitwarden.sh` now
reads the settings and exports the two before it hands a verb on, so nothing
here reads `settings.json`, whose shape is the shell's to change. **Run**: the
idle lock read off the expiry an unlock writes, the clipboard's off what the
timed clear asks `sleep` for, for no value, numbers, a leading zero, and
`soon`, `-5`, `1.5`, ` 120`, `9e3` and an empty value; and both with a
`settings.json` beside them that says otherwise, which is not read.

**`bw`'s own switches are taken out of the environment**, by every run, before
any `bw` is started. `bw` reads them there as well as from its words, and each
changes an answer that a verb here goes by: `BW_CLEANEXIT` has it end with 0
whatever it refused, `BW_QUIET` say nothing, `BW_RESPONSE`, `BW_PRETTY` and
`BW_RAW` answer in another shape, `BW_SERVE` read no stdin, and
`BITWARDENCLI_DEBUG` print its log among its answers. `BW_SESSION` goes with
them: the session is this command's own, handed to one `bw` at a time, and one
that was left in a terminal's environment made a vault look open that was locked
here. **Run**: twelve verbs with all eight set and with none, each answered
alike by a stand-in for `bw` that was handed none of them.

**When the vault locks by itself, `BW_LOCK_ON`**: `idle`, after
`BW_IDLE_LOCK` seconds unused and when the screen locks, as it always did;
`screen`, when the screen locks and never for idle time; `restart`, at
neither, so the session lasts until its runtime directory goes, at a restart
or the last sign-out; `never`, at none of them, so the session is kept on the
disk and lasts until the vault's own Lock or `logout` (below, *Under never,
the key on the disk*). Any other value is `idle`, the one that locks soonest,
so a mistyped setting never keeps a vault open longer than asked. The
words are `LOCK_ON_WORDS` in the command, which `tools/contract.sh` writes
into `contract/lock-on.txt`. The vault's own Lock and its logout lock it
under every one. `lock --screen` is the screen's lock, JayOS's `lock.sh`,
and changes nothing under `restart` and `never`; plain `lock` is the
popup's. An unlock and every use still write the idle time's expiry under
all four, and it is read under `idle` alone, so a session moved back to
`idle` locks once it has gone unused that long. **Run**: a session past its
idle time unlocked under `screen`, `restart` and `never` and locked under
`idle`, no value and six others; a use under `screen` writing the idle
expiry; `lock --screen` locking under `idle` and `screen` and keeping the
session and skipping `bw lock` under `restart` and `never`, and saying
locked with no session; plain `lock` locking under `restart`, `screen` and
`never`; and `lock-on.txt` the four words.

**A PIN and a face, from 1.4.0.** `BW_PIN_AFTER_RESTART=1` keeps the session
sealed to the PIN on the disk, so that the PIN still unlocks after a
restart; anything else keeps it in the runtime directory, gone at a restart,
as Bitwarden's own "lock with master password on restart" does. `BW_FACE=1`
puts every unlock's key in the kernel's keyring for a face; anything else
lets go of one held, at the next run. `BW_FACE_SERVICE` is the PAM service a
face is asked of, `quickshell-lock-howdy` where it names none. Below, *A PIN
or a face*. **Run**: each, both ways.

## The runtime directory

**Found in the three steps of JayOS's `paths.sh`**, in its order and on its
conditions, since the session has to be where the shell's doctor looks for it:
`$XDG_RUNTIME_DIR`; else logind's `/run/user/$EUID`, where it is a real
directory and this user's, which `QS_LOGIND_RUNTIME` stands in for so that a
suite reaches the second step on a machine with no such directory; else
`~/.local/state/quickshell-runtime`, made 0700. Never `/tmp`, which is
world-writable and shared: another account could make the directory first,
and a key read back from under it would be that account's to choose. The state
is `<runtime>/quickshell/bitwarden`, its directories 0700. Recomputed on every
run: an inherited `QS_RUNTIME` is not believed. **Run**: each step, a link and
someone else's directory refused at the second, the stand-in made 0700 and
made so again when opened up, a session in logind's directory found there and
not where the variable names another, a stand-in that cannot be made with the
command still answering, and `version`, `suggest` and `fill-greeting`, which make
nothing.

## The session key

**The key decrypts the whole vault, so it lives in the session's runtime
directory**, `$XDG_RUNTIME_DIR` -- tmpfs, 0700, per user, gone at logout -- in
`$RUN/bitwarden/session`, 0600, two lines: when it expires, in seconds since
the epoch, then the key. Not in
the environment, where every child process would inherit it: each `bw` call is
given it as `BW_SESSION` in that call's environment alone, never in its argv.
A new session is written beside the old and renamed over it. **Run**: the
path, the modes and the lines; the key in `bw`'s environment, and in the argv
of none of the programs the suite stands in for. **Read**, in the code: the
rename. JayOS's doctor checks the path and the mode, and its
`bitwarden.sh` wipes a session left there when this package is not installed
(**read**, JayOS's).

**The idle lock is checked when the session is read, not by a timer**: a timer
dies with the shell, and would leave the session valid for good after a
crash. Every use refreshes the expiry, so an active session does not lock
under the person using it, and a session found past it is wiped there and
then. Its SSH keys stay in the agent (below). **Run**: an expiry an unlock
writes, one a sync refreshes, and one past its time answered locked, the
session gone.

**`bw status` says locked even when this command holds a live session**,
since bw does not see the stored key, so `status` answers `unlocked` where it
holds one and bw is signed in. **Run**.

**Forgotten, the key is overwritten before it is unlinked**: unlinked alone it
stays recoverable until the page is reused, and the overwrite costs nothing on
tmpfs. **Read**, in the code: a test sees only that the file is gone. Every
lock somebody or the screen makes reaches the same place -- `lock`, the
screen's lock through JayOS's `lock.sh`, and `logout` -- and the SSH keys the
vault loaded go with it (below); an idle expiry wipes the key alone. `lock` wipes the key before it runs `bw lock`,
since JayOS's `lock.sh` gives it a deadline and `bw` is the slow half. **Run**:
`bw lock` finds the session gone.

**The key goes to the session's tmpfs or nowhere.** With no
`XDG_RUNTIME_DIR` -- cron, sudo, a system unit -- the runtime directory's third
step is on disk, where the key would outlive the machine, so `unlock`,
`apikey` and `login` refuse with no variable, before `bw` is asked anything;
logind's directory found by the second step is not enough. `login` asked no
such question in JayOS's script, and a sign-in run from cron or sudo kept its
key under `~/.local/state`; it asks now, as the other two do. **Run**:
locked, `bw` never asked for a key, and no session written anywhere,
`unlock` with logind's directory beside it too, and `apikey` and `login`
signed out; and the control, with the variable, unlocked and the key kept.
Under `never` too, where the key does go on the disk (below): that is the
person's choice, made in their session, whose popup is what unlocks, and a
run with no session may be somebody else's, under sudo with another `HOME`.

**Under never, the key on the disk.** `never` keeps the vault open across
the screen's lock, a restart and the next sign-in, until its own Lock or a
logout, as Bitwarden's own apps offer a timeout of "Never", so its session
has to outlive the runtime directory. It is kept in
`<state>/quickshell/bitwarden/session`, `<state>` being `$XDG_STATE_HOME`
where that is an absolute path, else `~/.local/state`: the same two lines and
the same modes as the runtime directory's, 0600 in directories of 0700, on
the root file system, which both of JayOS's profiles encrypt with LUKS2.
Three places were weighed:

| Place | Kept across a restart | Refused or taken, and why |
|---|---|---|
| the desktop's Secret Service, through `secret-tool` | yes | refused: JayOS's keyring is gnome-keyring's plain-text kind, which no PAM stack there unlocks, so the key would be written out unencrypted all the same, beside every other application's secrets, and handed by D-Bus to any process of the person's that asks; it would put libsecret, a session bus and gnome-keyring's activation in front of every verb; and a keyring of the person's own, encrypted, would bring up gnome-keyring's own password dialog at the vault's first use after a restart, since nothing unlocks it at a login with no password |
| the kernel's persistent keyring, `keyctl get_persistent` | no | refused: never on a disk, but gone at a restart, which is half of what `never` is for; it expires after three days unused by default; and keyutils is not a JayOS package |
| a file under the state directory | yes | taken: nothing but the file system, read by any process of the person's as the runtime directory's file and the plain-text keyring are, and kept ciphertext at rest by the disk's encryption where there is some |

What the file costs is the disk's. The overwrite before the unlink reaches
the file's blocks on a file system that writes in place, and not on btrfs,
whose copy-on-write writes the zeros elsewhere and leaves the old blocks
until they are used again; a snapshot or a backup of the home directory
copies the file with the rest; and removing the package leaves it, so a
person who leaves Bitwarden locks the vault first. JayOS's *Vault locks* row
says plainly what `never` costs.

**Every verb that may read the key settles where it is first**
(`settle_session`), so every one but `version`, `suggest`, `fill-greeting` and
`fill-helper`: under `never` a session the runtime directory holds is
moved to the disk, unless the disk holds one already, and wiped where it was,
so a vault unlocked before the change stays open, its expiry not read, as a
move to `restart` reads none; under any other word a session on the disk is
wiped, so leaving `never` locks the vault rather than leave its key where a
restart would find it under a setting that no longer keeps it. JayOS runs
`status` as its setting changes, so either is done then. `lock` and `logout`
wipe both places. An unlock whose key cannot be kept -- a state directory that
cannot be made, a full disk -- answers that the vault stays locked, where it
said unlocked with nothing kept. **Run**: the key, its modes and its lines
under `never`, and none in the runtime directory; unlocked after a new
runtime directory, the key handed to `bw` in its environment alone; unlocked
past its idle time; the screen's lock leaving it, `lock` wiping it before `bw
lock` runs, with no `bw` too, and `logout`; a runtime session moved in, one
the disk already holds kept over the runtime's, and a runtime file with no key
wiped; the key on the disk wiped by a change to each other word, no value and
another, through `status` where `bw` says signed out and through `agent` with
no `bw`, and left by `version`; `$XDG_STATE_HOME` taken where absolute and not
where relative; an unlock with nowhere to keep its key; and the SSH keys left
by the screen's lock under `never` and taken out by its Lock. **Read**: that
"session keys are valid until invalidated using `bw lock` or `bw logout`",
Bitwarden's CLI help page, which says nothing of a restart; that `bw` still
takes the key after one is neither read nor run, since no real `bw` has run
here.

## Signing in

**Nothing secret goes in an argv**, where `/proc` makes it readable by every
process on the machine. `login` reads the email, the master password, the
two-step method and its code on stdin, a line each, and hands `bw login` the
password on a pipe, with `--passwordfile /dev/stdin`, as `unlock` and `apikey`
hand it to `bw unlock`. It went as `BW_MASTER` with `--passwordenv` until
1.7.0, and a program's environment can be read from `/proc` by every other
program running as the person, for the three seconds an unlock takes. Of all
this command handles it is the one secret that a new session or a new key does
not replace, so it is in no environment now, and on no disk, since a pipe is
the file `bw` reads. The two-step code alone goes as
`--code`, which `bw` takes no other way, and which is good for thirty seconds
and once. **Run**: the argv, the environment and the pipe a recording `bw` was
handed, and a sign-in and an unlock through the real `bw` 2026.2.0 against a
stand-in server in a box with no network, its environment and argv looked at
all the while and the password in neither.
**Read**: that `bw` takes a code only as `--code`, from bitwarden/clients.

**A wrong master password is said to be one.** `bw` 2026.2.0 no longer says
"Invalid master password.": it says what its cryptography said of the key it
could not open, "The decryption operation failed", and `unlock` showed the
person that line. `wrong_master` knows both. **Run**: the real `bw`'s words for
one, and each of them through `unlock`.

**A sign-in brings the vault with it.** `bw login` syncs as it signs in, but
now and then `bw` 2026.2.0 does not: its sync first asks whether the account is
signed in, does not find the token it kept a moment before, and leaves the vault
unfetched, with no word and no status for it. `login` and `apikey` answered
`unlocked` all the same, over a vault that listed nothing until somebody
synced. From 1.7.0 each looks in `bw`'s data file for when the account last
synced, which takes 8 ms over 600 items, and syncs where it never has, before
the offline key's note is looked for (below). That sign-in takes about three
seconds longer. A sync that fails leaves it as it is. **Run**, in a box with no
network, against a stand-in server: the real `bw` 2026.2.0 by itself, where one
sign-in of fourteen was left without the vault; and `login` from 1.7.0 over it,
two at a time on four cores, where `bw` left nine of forty-two so, and every one
of the forty-two listed the vault's items straight after. And over a recording
`bw`, `apikey` among them, each way the data file can say it, and say nothing.
**Read**: `fullSync` in `default-sync.service.ts`, in the program
`bitwarden-cli` 2026.2.0 installs.

**Under `BW_NOINTERACTION`**, so that `bw` never waits on a prompt nobody can
see: a choice of method, a code or a new device's check each answer at once
with what was missing, where without it `bw` could sit on its prompt with the
popup's spinner turning. **Run**: the variable set. **Read**: what `bw` does
under it, from `login.command.ts` in bitwarden/clients.

**Two-step is a next step, not a failure.** `reason` is `choose` where `bw`
says no provider was selected -- an account with several methods and none
named -- and `twofactor` where it asks for a code, which is also the new-device
check's word; the message is otherwise `bw`'s own last two lines, joined.
Methods 0, an authenticator app, 1, email, and 3, a YubiKey OTP, are the ones
the CLI takes a code for without a browser (TwoFactorProviderType); any other
is refused before `bw` runs, and an email method named with no code has its
code sent. **Run**: against a recording `bw` that answers in `bw`'s words:
each reason, `--method 1` with no `--code`, and a method refused before `bw`.
**Read**: the words, the method numbers, and that `bw` sends an email's code,
from bitwarden/clients.

**`bw`'s words reach the popup as JSON it can read**: a message's backslashes
and quotes are escaped and its control characters dropped, since a server's
"Username or password is incorrect" in quotes once printed JSON the popup's
`JSON.parse` refused, so that it said nothing at all; and the account's email
and server come out of `jq` already encoded. **Run**: quotes, a backslash, a
tab and a bell in `bw`'s words, and a quote and a backslash in the email.

**The personal API key** signs in past two-step login and the new-device
check -- the way in for a Duo or passkey account, which the CLI has no code
for -- with the client id and secret as `BW_CLIENTID` and `BW_CLIENTSECRET`;
`bw status` then says whether it was taken, and the vault is unlocked with the
master password. **Run**: the calls, the environment, a key refused and a
password that does not unlock. **Read**: what the key is for, from
Bitwarden's documentation of the CLI.

**The server** is changed with `bw config server`, which `bw` does only
signed out ("Logout required before server config update."), the one state the
popup offers it in; an address that is not `http://` or `https://` is refused
before `bw` runs. **Run**.

**`unlock` says why it would not.** `bw`'s reason is kept apart from the key,
in the state directory for as long as it takes to read its first line: "That
is not the master password for this account." for `bw`'s "Invalid master
password.", "This computer is signed out of the vault, so sign in again." for
"You are not logged in.", which moves the popup to its sign-in, and otherwise
`bw`'s own first line, or that it gave none. **Run**: each, and nothing left
beside the session. **Read**: `bw`'s words, from `unlock.command.ts`.

## Listing without secrets

**Only what the popup needs to search, label and suggest by**: an item's id,
name, username, first address, whether it has a TOTP, its kind, star, folder
and whether it is archived, and from 1.6.0 each of its addresses with how it
is to be matched, less a name and password written into one before its host.
Passwords, TOTP seeds and notes are not there: they
would live in the shell's memory for as long as the popup is open. An SSH
key's public half and fingerprint are, being meant to be handed out, with
`loaded`, whether the session's agent holds it, and `allowed`, whether
`authorized_keys` lets it log in to this machine -- each read by the key's
type and base64 alone, since a comment is free to differ, and in
`authorized_keys` wherever the key sits on its line, options in front of it or
not. `SSHD_AUTHORIZED_KEYS` names another file. **Run**: every field, none of
the secrets, against a real agent and `authorized_keys` files written here.

**Archived items** are listed beside the rest. `bw list items` leaves them out,
and `--archived` lists those alone where the account has Premium and the CLI
the feature; without either it lists the others again, and a `bw` from before
it refuses the flag. So both are asked, joined by id, and each item's
`archivedDate` says which it is; a refused second list is no archive, never a
failed list. The two are joined on stdin, since a vault of a few hundred items
is past the 128 KiB Linux allows one argument. **The two are asked at once**,
where each waited for the other: a `bw` takes about half a second to start
before it reads anything, and every list -- JayOS's popup at each open, after
an unlock, a sign-in and a sync -- paid it twice in turn. `bw` locks its data
file for each read and write (`LowdbStorageService`, through proper-lockfile),
so two at once take turns at the file and start, read and decrypt side by
side. The archive's list comes back through a pipe, never a file, since what
`bw` lists is the vault decrypted. With a stand-in `bw` that takes half a
second, a list took about 1,080 ms and takes 560; two runs of a real `bw`
2026.11.2's `status`, signed out, took 1,000 ms in turn and 570 at once, on
four cores. **Run**: both lists, each
started while the other ran and no file of the archive's left, a refusal, the
vault's own items answered twice, a list that does not parse, and 1200 items.
From 1.6.0 one `jq` reads both, apart by a control character no JSON holds as
itself, where four read the vault in turn: with a `bw` that answers at once,
3,000 items took this command 241 ms and take 179.
**Read**: the archive, from bitwarden/clients#16502, and `bw`'s lock on its
data file, from `apps/cli/src/platform/services/lowdb-storage.service.ts` and
the CLI's service container, which turns the lock on, at bitwarden/clients'
`main`.

## A bw that ends once it has answered

**bw stays for one or two seconds after its answer**, and every verb here
reads it to its end. Its streams each leave a timer of a second behind when
they are done with, and Node ends a program only when nothing is left to wait
for: `bw status` over a vault of 600 made-up items answered in 1.8 s and ended
at 3.7, and `bw get password` in 1.7 and 3.6. The process that stayed held
the vault's key and whatever it had decrypted. And once an hour `bw` asks its
server for its configuration again, answers without it after 800 ms, and
leaves the request running, so on a network that swallows packets it printed
its answer and never ended, and the verb hung with it.

From 1.6.0 each `bw` this command runs ends with its answer. `src/bw-ends.cjs`,
installed at `/usr/lib/jayos-bitwarden/bw-ends.cjs`, is loaded into it with
`--require`, in `NODE_OPTIONS`, ahead of whatever the caller had there. `bw`
has answered once it has set the status it will exit with; from then on the
timers its streams left hold nothing up, a write still waiting is let finish
however long it takes, a request under way is given a second, and one that is
still unanswered then goes with the process. Its header says what each of
those stands on. Nothing is loaded into a `bw` that is not a script for node,
nor where the file is not there.

The same calls end 1.5 to 2.3 s sooner each, whatever the machine, since the
time saved is a wait and not work. Measured with `bw` 2026.2.0 on Node 22
against a stand-in for a server, with a made-up account, in a container with
no network on four busy cores, in milliseconds to the end of each call:

| Items | `status` before | after | `list items` before | after | `get password` before | after |
|---|---|---|---|---|---|---|
| 50 | 3,720 | 1,552 | 3,643 | 2,134 | 3,823 | 1,792 |
| 600 | 3,739 | 1,422 | 3,541 | 2,023 | 3,577 | 1,367 |
| 3,000 | 3,898 | 1,711 | 5,175 | 3,426 | 3,719 | 1,929 |

With the server's configuration never answered, `status` ended in 2.9 s and
`list items` in 3.5, where each hung for as long as it was let. A sync, an
item made, changed and moved to the trash, a folder made, a lock, an unlock, a
sign-in and a sign-out were each ended so against that server and left on the
disk what a plain `bw` then read back. **Run**, over a stand-in that is a
script for node: its timers, a write that waits longer than a second, a
request answered late and one never answered, an answer given in parts, a
failure's status and reason, the caller's own options, and a path with a
space, a quote and a backslash in it. **Read**: where `bw`'s timers come from
(RxJS's `share` with `resetOnRefCountZero`) and that it sets its status after
its last write, in the program `bitwarden-cli` 2026.2.0 installs.

**Two more ways were measured and not taken**, since each would hold a secret
longer or open a way to one:

- **`bw serve`**, kept running, would answer a copy in 8 ms rather than 1,350
  here. It holds the vault's key and the vault decrypted for as long as it
  runs, where today each `bw` holds them for its own call, and it answers
  whoever reaches its address: it gave a password to a caller that sent no
  session key.
- **Node's compile cache** would save 0.2 to 0.3 s of processor time a call. It
  loads compiled code from a directory anything running as the person can
  write to, into the process that opens the vault.

## Whether the vault is open, before bw

`status` waits for `bw` to say whose vault it is, a second or two, and a popup
opened over a locked vault drew nothing to unlock it with until then, though
the account had not changed since it last asked. What it could not know is
whether the vault was still open: the idle time passes with nothing said to
anyone, and this command, which counts it, is the only one that knows.

`status --early`, from 1.6.0, says so first. Its first line is printed before
`bw` is started:

    {"installed":true,"early":true,"open":false,"pinSet":true,"pin":true,"pinTries":5,"face":false}

`open` is whether a session is held, read as every verb reads it, so one past
its idle time is wiped then and is not open. The answer proper follows on a
line of its own, the same as `status`'s, and is the one to go by: a vault
signed out by `bw` in a terminal can leave a session here that opens nothing,
and only `bw` says that. Neither line holds a secret. With no `bw`, or no
`jq`, there is no early line, and the one that comes says why. **Run**: with
no session, a live one and one past its time, each read while `bw` still
waited; and without the word, or with another, the one line `status` prints.

## Suggestions

**`suggest` says which items belong to the window a person came from**, from
1.6.0, so that the popup can put them first. It is handed the window, its
process and its title as the compositor has them, the items' ids and addresses
as `list` printed them, and which item was copied where before; and it answers
with ids, a reason for each, and how far the whole of it can be trusted. The
rule is a program of the package's own, `jayos-bitwarden-suggest`
(`sm/suggest/`, Rust), so that it can be tested alone. The command hands it
stdin as it came and names it `bw`'s data file, for the domains Bitwarden holds
equal.

**A suggestion orders a list and does nothing else.** Nothing is copied,
opened or filled because of one. No secret comes to it: an address is all it
is told of a login, on stdin and never in an argument, since the addresses are
the list of a person's accounts. It needs no `bw`, no session and no unlock,
and makes, moves and wipes nothing. **Run**: its argument and its stdin, no
`bw`, no directory made, and a session past its time left where it was.

### Which site a tab is on

A window's title is the page's own words, so it is never proof of anything.
The best source there is, is asked first:

| `source` | Who says it | What it needs | `sure` |
|---|---|---|---|
| `accessibility` | the browser, now, of the document in the window in front | accessibility on already | where every window it has is on that site |
| `browser` | the browser's own files, Firefox's and its relatives' | nothing | no |
| `title` | the page | nothing | no |

**`accessibility`** is AT-SPI, the bus a screen reader asks. The browser gives
the address of the document a window shows, and the bus gives the process at the
other end of the browser's connection, which has to be the process of the
window in front, so no other program can answer for it. Which of the browser's
windows that is, is another matter: with a list up over them none has the
focus, and nothing else on the bus says. So **it is sure where every window the
browser has is on the one site**, and otherwise they are told apart by their
titles and it is not. Chromium calls a window more there than its title,
`(Incognito)` or `Audio playing` in it, so every window whose name begins as
the title does could be the one, and they have to be on one site between them.
It is asked only where something has turned accessibility on. This never does,
and never starts the service: a browser with it on keeps a second tree of every
page, and any program on that bus can read it. **Run**, over Firefox 161, Zen
1.28 and Chromium 158 in a container with no network, 9 to 76 ms an answer: a
page, one that calls itself another, one with another's in a frame, one over
`http`, a blank one, a second window on another site, with a title of its own
and with the same, and a private window.

**`browser`** is two files of the profile that the window's own process holds
open: the record Firefox keeps of its tabs so as to bring them back after a
crash, and its history. The browser writes both and no page does. But neither
says which tab is in front, so the page is found by the window's title, which
a page chose, and one page that has the title proves nothing. So **every page
it could be has to be on one site**: each that any tab is at or can go back
to, and each gone to since two minutes before the record was written. A page
that has the title of another is found beside the one it copies, and nothing
is said of either. A browser that keeps no history is not asked, nor is a
private window's page looked for, which is in neither file. The two are read as
they stand, the history's own pages of the file and not through SQLite, since
Firefox holds it for itself alone and a copy would be a copy of everything a
person has read. **Run**, over Firefox and Zen as each moved by links between
three sites and was asked ten times a second. Each site under its own title:
the site it was on in 382 of 389 answers, nothing in 3, and in 4 the next
site, a moment before its own script had said it was there. All three under one
title: nothing in 332, and in the 42 while only one of them had been there,
that one. A bank's page: the bank in 40 of 40, and nothing of either in 454
once its double was in another tab.

It is still never `sure`. A page that had been open for more than two minutes
when the record was last written, and then takes the title of a page in
another tab, is not known by that title until the record is written again, at
most 15 seconds later in Firefox and 60 in Zen, and until then the answer is
the other page's site. That was not seen: a page that turned after three
minutes had nothing said of it from that moment, in 2,031 answers over the two
browsers, since with nothing else changing no record had been written since it
opened.

**`title`** is an address written in the title, `Sign in - github.com`, and
only where an item is for that site and the title names no other. It is said in
as many words by the popup, and nothing is learned from it. It is not asked
where one of the first two has the title for pages of more than one site, or
for one that is on none: such a page can have taken the title, and the address
in it, from the other.

**Weighed and not taken.** An extension of our own would know the tab's address
always, and would be one more program that sees every page, and a way in to it.
Firefox's remote control, and Chromium's debugging port, are open to any
program that asks. Bitwarden's own extension says nothing outward.
Chromium's record of its tabs is not a written-down format, so Chromium has
only the first and the last of these. Having Firefox write its record oftener
would be another program's setting, at the price of its disk.

### Which items belong to it

**By Bitwarden's own rules**, never by a word in a name: each address an item
has, matched the way the item says, or by the site's registrable domain where it
says none, with the domains Bitwarden holds equal. The public suffix list is
the `publicsuffix-list` package's, so that `a.github.io` and `b.github.io` are
two people's. **Run** against `bw list items --url` itself, 2026.2.0 over a
made-up vault: 82 addresses, each with its way, on 33 pages, 2,691 of the
2,706 the same. The other 15 are two things meant so. **An address saved as
`https` belongs to no page that came over `http`** (13): Bitwarden's extension
matches the two and asks before it fills, and such a page is what somebody on
the way can answer with. And a host written in its own script is the same host
as its ASCII form (2). The default way of matching is each Bitwarden client's own
setting, and an organisation can choose one: neither is read here.

The page's very host comes before the rest of its site, and the item last
copied there before the others. An item with no address at all is suggested
where it was copied before, its reason `copied`, and one whose addresses are
for other sites is not, however often it was copied: that is what somebody
does on a page dressed as the one they meant.

**A title that names a site the tab is not on** is just that page. Where no
item is for the site the tab is on, and the title names one an item is for, by
its address or by its name as a word of its own, `items` is empty and
`titleNames` says which, for the popup to say so.

### A program's window

**An application is the file its window's process runs**, not the class the
window gives itself, which any window may. The compositor has the process from
the window's own connection, or an X11 window's from the X server's record of
its client (Hyprland's `XSurface.cpp` at 0.57.2, read), the kernel says what it
runs, and that file has to be the one at its path here. A Flatpak is known by the name Flatpak wrote at
the root of its files. Nothing in a vault names a program, so what is first
there is the item last copied over it, and `why` is `copied`. A program that
runs others, Python, Electron or Wine among them, says nothing of which
application a window is, so nothing is said of one, and nor is anything of a
file under `/tmp`. A browser is only one where the system's own root put its
file there. **Run**: over a process of the suite's, and in
`sm/suggest/src/program.rs` over a made-up `/proc`, another program that takes
a browser's name, a class or a path among them.

## Copying, the clipboard and its history

**One `wl-copy`, marked as a password.** `wl-copy --sensitive` offers
`x-kde-passwordManagerHint`, answering "secret", on the same offer as the
secret, so that JayOS's `hypr/clipboard-store.sh` keeps it out of clipboard
history and wl-clip-persist never takes it. A second `wl-copy` to add the mark
would replace the offer -- `wl-copy` makes a new data source each time -- which
is how the secret once became six bytes reading "secret". Where `wl-copy` is
too old for the flag, a plain `wl-copy`: a password manager that copies
nothing is worse than one that copies without the mark. **Run**: against a
clipboard made of files, one per type on offer. **Read**: the flag, from
wl-clipboard 2.3.0 on, and what JayOS's history and wl-clip-persist do with
the mark.

**The exit status is the answer**: the popup says "password copied" from it
alone, so a copy the clipboard did not take is 1, with "The clipboard did not
take it. Is wl-clipboard installed?". **Run**.

**Cleared `BW_CLIPBOARD_SECONDS` later, but only if the clipboard still
holds the secret**: a clear that fired regardless would wipe whatever was
copied in the meantime. **Run**: the secret gone a second after a copy with a
second's clear, and a later copy left alone.

**Scrubbed from `cliphist`, where the mark was not there to keep it out.** A
copy made with no mark is written to clipboard history in plaintext, so five
times in the second and a half after it the newest entry is read, and deleted
only if it is the secret: the scrub once deleted the newest entry three times
without looking, taking two things copied before the password with it. The
newest line is read through a redirect rather than `cliphist list | head -n1`,
which under `pipefail` gave up whenever the history ran past a pipe buffer --
750 entries, `cliphist`'s default, do -- as `cliphist` died of SIGPIPE. The
secret is compared in the shell and never handed to a process in its argv; the
entry's id goes to `cliphist` on stdin. **Run**: the secret taken and nothing else, a
history with no secret untouched, two scrubs at once, a history past 64 KiB,
and no secret in any stand-in's argv. **Read**: that Go leaves SIGPIPE at its
default, so a real `cliphist` dies of it.

**Everything but a user name is read out of the item**, `bw get item` through
`jq` on a pipe, a password and a note's text among them from 1.7.0, so that
what is copied and whether the item asks for the master password again come
from one answer (below); a code is `bw get totp`'s, let out once the item is
read. **An SSH key's public half and fingerprint** are copied
plainly -- no mark, and no clear -- since they are meant to be pasted
somewhere, a slow paste among them. **Run**: each field, and a public half
still on the clipboard after a clear that would have taken a secret at once.

## One item: viewing, revealing and editing

**`item` is what JayOS's edit form draws**: every field of an item but its
secrets, which `list` leaves out for its reason, with whether each is saved in
their place -- `login.hasPassword` and `hasTotp`, `card.hasNumber` and
`hasCode` -- so that the form can say a password is saved beside a box that
does not show it. A kind's keys are there for an item of that kind alone:
`login` for a login, `card`, `identity` and `sshKey` likewise, none for a
note. An identity's ssn, passport and licence numbers are not shown, and a
hidden custom field's value is `null`, never its value. A note's text is:
the list already says an item is a note, and the popup copies it. The item
goes from `bw get item` through `jq` on a pipe, so its secrets reach no
variable. **Run**: a login, a card, an identity, an SSH key and an archived
note, each answer whole, and none of their secrets in it.

**`reveal` is the one verb that prints a secret**, for a person who asked the
edit form to show it: a login's password or TOTP key -- the key, not a code
-- a card's number or code, an SSH key's private half, or a custom field by
its name. The value goes from `bw` through `jq` to stdout, reaching no
variable, with one newline after it, so a reader takes the value back by
taking the last newline off. **Run**: each, counted byte by byte, a private
key whose own last newline is kept, and the item in no argv.

**`copy <id> field:<name>`** puts a custom field on the clipboard, a text or a
hidden one, the first of that name, as a password goes: marked, and cleared
`BW_CLIPBOARD_SECONDS` later. **Run**: the value copied, marked and cleared,
a boolean field and a missing one refused.

**`totp-now` is a code with what a countdown needs**: the code from `bw get
totp`, as `totp` has it, the period and digits from the item's key as Bitwarden's SDK reads
them -- an otpauth URI's `period`, at least 1, and `digits`, at most 10, 30
and 5 for a Steam key, 30 and 6 otherwise -- and the seconds left in this
period. The key stays in `jq`, and only the two numbers come out. The item
and the code are asked at once, each a `bw` that takes half a second to
start. **Run**: each kind of key, the seconds left, and the key in no argv
and not in the answer. **Read**: `Totp::from_str` in `totp.rs` of the
`bitwarden-vault` crate, 1.0.0 as crates.io has it, which `bw`'s TOTP service
calls through Bitwarden's SDK (`totp.service.ts` in bitwarden/clients'
`libs/common`).

**`edit` takes the changes as one JSON object on stdin** and merges them with
the item `bw` has: a key given is set, `""` among the values, which clears it,
and a key not given is left as it is, so a form that sends only what changed
changes only that, and `bw` keeps what the form never shows -- an identity's
ssn, a login's passkeys, an address's match rule. A kind's keys are refused on
an item of another kind, and so is a key the form has no box for, so a typo
is said rather than dropped. `fields`, where given, replaces the item's
fields whole; a hidden field sent with a `null` value keeps the value it has,
the nth of a name the nth's, since `item` sends none to send back, and a
linked field, which `item` shows and nothing here makes, is kept with its
link. The merged item goes to `bw encode` and `bw edit item` on their stdin,
`bw`'s own way, under `BW_NOINTERACTION` so that `bw`'s question about an
archived item on an account whose Premium has ended is answered rather than
waited on. **Run**: against a recording `bw`, the item handed to `bw edit
item`, key by key; the new password on `bw encode`'s stdin and in no argv; a
refused patch handing `bw edit item` nothing. **Read**: that `bw edit item`
and `bw create item` read the encoded JSON from stdin where no argument gives
it, and that `bw`'s own edit keeps a `null` hidden value only for an account
that may not see it, in `edit.command.ts` and `vault/create.command.ts` at
bitwarden/clients' `main`.

**`create` makes a login, a note, a card or an identity** from `bw get
template item` and the kind's template, with every example value in them
taken out -- a template's login carries `myp@ssword123` and a TOTP key, and
an item made of it as it comes would have them -- then the request merged in
as `edit` merges, and `bw encode | bw create item`. What was given is checked
before `bw` is asked anything. `bw create item` answers with the whole item
decrypted, of which only its id leaves `jq`. **Run**: each kind, none of the
templates' examples in what `bw` was handed, the password in no argv and not
in the answer. **Read**: the templates, `CipherExport.template()` and its
kinds', in bitwarden/clients' `libs/common`.

## An item that asks for the master password again

Any of Bitwarden's apps can mark an item *Master password re-prompt*, and then
ask for the master password before they show, copy or fill anything of it,
though the vault is open. `bw` keeps the mark, as the item's `reprompt`, and
heeds it nowhere: `bw get password` gives such an item's password as it gives
any other's, and until 1.7.0 so did every verb here.

**Heeded by the command, and not by what draws the button**, so that a popup, a
launcher and whatever comes next are held to it by one text. The verbs that
hand out something of an item are in `REPROMPT_VERBS`, and in
`contract/reprompt.txt`: `item`, `copy`, `reveal`, `totp`, `totp-now`, `share`,
`collections-set`, `attachment-save`, `ssh-add` and `fill-login`. Each refuses an
item so marked with "This item asks for your master password again." and the status 3,
and nothing on stdout. Run again with `--master` as its last word and the
master password on stdin, it answers as it does for any other item. A wrong one
is "That is not the master password for this account." and 4. `list`, `trash`
and `item` say which items ask, in `reprompt`, so that a caller can ask first.
Any kind of the mark but none is heeded, one this command does not know among
them, and a verb that cannot read the item, and so cannot tell, gives nothing.

**Asked for every time.** Nothing remembers that it was right a moment ago,
since the mark is for whoever comes to a keyboard its owner has left.

**What is not asked for.** `list` and `trash` say of an item what Bitwarden's
own lists show. `copy` gives a user name, as Bitwarden's apps have it, and an
SSH key's public half and fingerprint, which are made to be given away. The
verbs that change an item hand nothing of it out: `edit`, `delete`, `archive`,
`unarchive`, `restore`, `move`, `attachment-add` and `attachment-delete`, though
Bitwarden's apps ask before some of those too. And an SSH key already in the
agent signs without asking, as it does for every item.

**How it is checked.** `bw` unlocks a copy of its data file with it, in a
directory of the run's own beside the session, 0700 with the file 0600, and the
copy goes before the run answers. The file itself is not unlocked again: that
would make a new session key, and leave every other run with one that opens
nothing. The copy has none of the vault's items, folders, collections and
Sends, nor the vault's key as the session seals it, nor the account's refresh
token, none of which an unlock needs. What the unlock makes goes nowhere. And
it reaches no server: an unlock may move an account to a stronger way of making
its key, which is a change on the server, and one made from a copy would leave
the account's own file behind it. `src/bw-alone.cjs`, loaded into that one `bw`,
fails every connection it tries to make. The check is `bw`'s and not worked out
here, since how an account's key is made and kept is Bitwarden's to change.

**A password is right where `bw` ended with 0 and gave the key it made**, and
never by the one alone. With `BW_CLEANEXIT` in its environment `bw` ends with 0
over a wrong password too, and gives no key.

**It takes about three seconds**, and the item is asked for only after it.
Asking for both at once would save a second or so, and hold the secret for all
the time the password was being checked.

**What it is for.** It guards an open vault from somebody at the keyboard, as a
PIN and a face do. A program running as the person can ask `bw` itself, with the
session, and is not stopped by it, as nothing here stops it.

**Run**: each verb without the password, with a wrong one and with the right
one, over a login, a card, an identity and an SSH key, and what each let out;
that the password reaches `bw` down a pipe, in no argv and no environment; what
the copy holds, and that it, and one a killed run left, are gone; every kind of
the mark; and an item `bw` will not give. And a real `bw`, 2026.2.0, in a box
with no network, over a copy of its data file: the right password and a wrong
one, each told as such, with the vault's session and its own file as they were
after both; and the same with each of its switches in the environment and with
all of them, `BW_CLEANEXIT` among them, by which a check of the status alone
gave the password for a wrong one. **Read**: the mark, what Bitwarden's apps ask
before, and that `bw`'s own commands never name it, in bitwarden/clients at
`cli-v2026.2.0` (`cipher-reprompt-type.ts`, `copy-cipher-field.service.ts`,
`apps/cli/src`).

## Filling a sign-in

**A login of the vault written into the one sign-in a person pressed for**, in
Firefox or Zen, from 1.7.0. The shell draws the offer beside the field and
takes the press. Everything else is the package's fourth helper's,
`jayos-bitwarden-fill` (`sm/fill/`, Rust): it asks the browser what is on show
and Hyprland which window is in front, says whose login the page is for, gets
that login for the press and writes it. The shell starts it with `fill-helper`
where the person has turned filling on, and it goes when the shell's pipe to
it does. With filling off nothing of this runs. It is started with none of the
settings, since it would hand each press the ones of the day it was started,
and so it settles nothing by them either: by the default's, every start would
lock a vault left open under `never`. **Run**.

**Nothing types, and nothing is armed.** Keys that a program makes go to
whatever has the focus when they land. This writes into one object of one
document of one process, and looks at all three again in the breath before.
Until a press nothing has been asked of the vault, and after it nothing is
kept, so there is never a login lying ready for another program to set off.

**No page loading fills anything, and no verb does.** A fill is a `press` on
the pipe the shell opened as it started the helper. There is no verb, file,
argument, signal or bus call that is one. A site that has been broken into
asks for its own password, and gets it from whoever presses, as it would by a
paste. That is what the press is for.

### In the accessibility bus's place

**The browser talks to the helper and to nobody else.** A browser finds the
accessibility bus by `AT_SPI_BUS_ADDRESS`. A chosen one is started with the
helper's own socket there, `$RUN/bitwarden/fill`, 0600, and
`GNOME_ACCESSIBILITY=1`, so the desktop's accessibility stays off, no other
program is on that connection to read the page or watch what is written, and
nothing else on the desktop changes. `fill-greeting` prints the address, and
only where the helper answers.

**Who is let in, the kernel says**: the same user, and a process that runs
Firefox's or Zen's own file, one the person chose. The file has to be root's, in
`/usr` or `/opt`, with every directory on the way there root's and nobody else's
to write. That it is root's would not do alone: a file system of a person's own
making can say that of any file, one in user space as well as an image that a
file manager mounts for them. The process is held by a handle of the kernel's
from the moment it came, not by its number, which could be another process's by
then. And a browser that was upgraded while it ran still has its old file, which
is at no path any more, so the kernel is asked which mount that file was opened
through, and it has to be the one that the browser is on now. A program can have
mounts of its own, put a file of root's, an interpreter for one, at the
browser's path there, and hand it out to a process that has none. Its path, its
owner and its mode are then a browser's, and its device can be. Whatever else
comes is let go at once, and goes on as if there were no accessibility bus: a
program that the browser starts itself inherits the address, and is one of
those.

**It listens for nothing. It asks.** To listen for the focus alone makes
Firefox and Zen send every key that is pressed in them, and a listener that
dies takes them with it at the next key, by a fault in at-spi2-core. So a
browser that asks who listens is told that nobody does. The helper asks what it
needs: which window shows which document, and for a sign-in in that one, when the
window in front or its title changes and every two seconds after; and of a
sign-in it found, those few objects alone, four times a second. It never goes
through a page sooner than a hundred times as long as it last took, so on no
page has it more than a hundredth of the browser's time for that. It asks
nothing while another program is in front, while the vault holds nothing for the
page's domain, or while the shell has said that nothing is to be offered: with
the screen locked, shared or recorded. An answer of more than a mebibyte is let
go as it comes and counts as none, since a page can make its title as long as it
likes, and the browser stays.

**A browser opens no window until its accessibility bus has answered it**, so a
helper that hung would be a browser that does not start. The thread that answers
does nothing else and waits for nothing. `fill-greeting` signs in at the socket
as a browser does, and has a fifth of a second for it; and the shell asks the
same thread for a sign of life, and kills a helper that has given none for three
seconds. A browser that is running notices neither a helper that stops nor one
that dies, and has no offers until it is started again.

### When there is an offer

All of these, and each is asked of the browser's own process, of the kernel or
of Hyprland, never of the page:

- The session is not locked, and the window in front is a Wayland window of a
  process at the other end of one of the helper's connections.
- It is an ordinary window, not a private one (below).
- The document it shows, and every document around the field, are at `https`, on
  hosts with no `xn--` label, at addresses with no name in them, and all of one
  site. So another site's frame in a page gets none, and nor does a page in
  another site's frame.
- One password field is on show in the tab, and no more: two are a new account
  or a new password. It is empty, enabled, editable, at least 40 by 12, and
  whole within the window.
- The focus is in it, or in the text field before it in the same document, which
  has to be beside it or over it to be taken for the name's.
- A login is for that page, by the rule below.
- And all of it has stood so for half a second.

A field made invisible by the page's own style can still say that it is on show.
That is the site's own page asking for the site's own password.

**While the vault is locked** its addresses are sealed too, so nobody can say
whose page it is, and an offer to unlock comes for any field that passes the
rest, unless the shell was told to leave that out. It is never a fill in
waiting: the fill is a second press, once there is an offer with a login in it.

**An offer says as much as is drawn**: a number, the browser, the page's host,
which logins and whether each has saved that very host, and where the field and
its window are. A browser counts a field's place from the corner of what it
draws on, which begins before its window does by the margin it keeps around that
one, so its window is asked for its own place by the same count and the field's
is taken from there. **Run**, in Firefox and Zen: a margin of 20 by 20 tiled, 26
by 23 floating and none in full screen, the same at a scale of 1, 1.5 and 2.

### Whose page it is

**Stricter than a suggestion**, which only orders a list, and a rule with tests
of its own (`sm/fill/src/site.rs`). Two things have to hold.

**The domain.** The page's registrable domain, by the public suffix list with
its private part, or its whole host where it has none, has to be that of one of
the login's own saved addresses, or one Bitwarden holds equal to it.

**The address.** One saved address has to let the page in by its own way of
being matched, and that way can only say no to a page the domain let through.
Host, exact, "starts with" and never are honoured. But "starts with" compares
letters, so `https://bank.example` also starts
`https://bank.example.evil.example`, and a regular expression says whatever it
says: so the first is held to its own address's domain, and the second, which has
none of its own, to that of another address of the same login. A login whose
only address is a regular expression is never offered.

**An address with no way of its own is matched by its domain**, which is what
Bitwarden does until somebody chooses otherwise. Who did, under *Default URI
match detection* in the browser's extension or another of its apps, is not known
here: each keeps that on its own disk, and neither the server nor `bw` has it.
An organisation can set the same for its members, which `bw` does keep, and that
is not read either. So a person who chose *Host* or *Exact* there is offered a
login on more of its own domain's pages here than there. What an item says for
itself is honoured, so an address that has to be held narrower can say so.

**Both sides are read by the same code**, so that a name before an `@`, a dot at
the end, a capital or a port cannot mean one thing in a page's address and
another in a saved one. No page on `script.google.com` is Google's, as Bitwarden
has it. And the login that comes for a press is matched again by the addresses
the vault gave with it, not by those the shell gave before.

### A press

A press names an offer and one of its logins. One on the pill is refused in the
half second after the pill came up or moved, so that a page cannot slide a field
under a click that was on its way. One in the popup comes while the popup still
has the keyboard: Firefox and Zen leave their focus where it is meanwhile, and a
browser that did not has two seconds to have it back. Then:

1. Everything above is asked again, and is the same as it was.
2. The command's `fill-login` asks `bw` for that one login, and hands it down a
   pipe of the helper's own. This takes as long as a copy does. What the offer
   was made for is looked at four times a second meanwhile, and the first thing
   that is not as it was calls the press off, and kills the command.
3. In one message, the browser is asked everything once more: that the field is
   the only one of its kind on show, whose child each object is, up to the
   window, the window's title, every document's address, and the two fields'
   kind, state, place and length. Then Hyprland, whether that window is in front
   and the session is unlocked. Then the helper takes in whatever the shell has
   said by then, a share that has begun or a vault that was locked among it, though
   it came in the same moment as the vault's answer.
4. The name goes into its field, where that is empty. One that is there already
   is left, whosever it is.
5. All of step 3 again, since a page may build its form anew as the name lands.
6. The password goes into its field, and the helper reads how many characters it
   holds. It fills and does no more: the page's own button is for the person.

**What the last look cannot close.** Between the browser's answer and the write
a page may still change. The write names an object, and an object belongs to one
document for as long as it lives, so one to a page that has gone reaches nobody,
though the browser says that it did. What is left is the same page of the same
site making its field something else in those few milliseconds, and that page's
own script can read the field as it is.

**An item marked *Master password re-prompt*** answers a press with `asks`, and
is filled only by one that has the master password with it, checked as for every
verb (above). *Ask before each fill*, the shell's setting, has every press answered
so until a PIN, a face or the master password comes with it. The two are for
somebody at the keyboard, not for a program, which could turn the second off.

### Private windows

**None gets an offer, and nothing turns that on.** Firefox and Zen tell a
private window by the end of its title alone, in the browser's own language, so
the rule is the other way round: an ordinary window's title is the brand's name,
or ends in a dash and that, and every other window is let be. A page writes the
rest of its title and not its end.

**The limit is in that word.** The words are the translators'. In the 103
languages Firefox had them in, 76 had their own for a private window and none of
those ends as an ordinary window's does; the other 27 say it in English. One that
came to end so would be taken for an ordinary window. And a browser that was told
never to remember history has titles like any other's, and is not known here for
what it is.

### What is held, and where

- **A password, a PIN and a master password** are held by the helper in pages of
  their own, locked so that they are never written to swap, left out of a core
  file and of any child, and wiped before they are given back. What a person types
  for a press comes down the shell's pipe on the line after it, as what they type
  to unlock goes down a pipe to `unlock`, and from there to the command's stdin.
- **The addresses of the logins**, and their ids, are in the helper's memory from
  the shell's list until the vault locks. That memory is not locked, so it may
  reach swap. They are the list of somebody's accounts, and this is one more place
  that has it while the vault is open. No name, username or secret is with them.
- **No other program of the person's can read either**: the helper cannot be
  attached to, nor its memory opened, and it leaves no core file.
- **Nothing is written down**: no site, login or fill in a file, a log, the
  journal or on stderr, not even where the program ends in a fault.

`fill-login` prints a login, its password last, for whoever runs it, as `reveal`
prints a password. It fills nothing.

### What a program running as you can do

With the vault open, such a program can already read the session key in the
runtime directory and have the whole vault from `bw`; run `reveal`; read the
clipboard after a copy; type into any window and press with a pointer of its own;
and start a browser with a debugging port, with a library of its own loaded into
it, or with accessibility turned on. **None of that changes, in either
direction. This is no guard against such a program**, and nothing here that runs
as you could be.

What it can do with this:

- **Press the pill**, with a made-up pointer, or open the popup and type its key.
  Nothing can tell that from a finger. The right login goes into the right site's
  field, and the program can then press the page's button. It is signed in as you,
  in your browser.
- **Start a helper of its own.** `fill-helper` is a verb like any other, and
  whoever runs it holds that one's pipe, so can press on it. A browser started
  after that finds the new helper at the socket.
- **Be the browser.** A process that runs Firefox's own file can be one that the
  program started, with its own library or extension in it; or one that connected
  first, and became the browser's file while another process of the program's kept
  the connection. It answers every question itself, so it can say that it is any
  site. With its window in front it is handed the login for that site at a press,
  and the program can make the press. It gets one login at a time of a vault that
  it can have whole from `bw`.
- **Take the socket's place.** A browser that is started then is the program's to
  ask: every page it shows, and every key, if the program says that it listens.
  Accessibility turned on gives it the same of every program at once.
- **Stop the helper.** Then nothing is offered.

With the vault locked the helper has no login to give, and no address.

**What this adds that was not there**: one process that can read the pages of a
chosen browser while that browser runs. It asks what is listed above and nothing
else, keeps none of it, and is the package's own.

### When it goes wrong

| | What happens |
|---|---|
| The helper stops, or dies, while a browser runs | The browser does not notice, and has no offers until it is started again |
| The shell starts again, as after an update | The same, since the helper goes with it |
| Nothing answers at the socket | `fill-greeting` says nothing within a fifth of a second, and the browser starts as if this were not here |
| The helper hangs between the greeting and the browser's start | The browser opens no window until the shell has killed the helper, three seconds after its last sign of life |
| A chosen browser is started another way, from a terminal among them | It is not at the socket, so has no offers |
| A screen reader is on | It could not read a browser that talks to the helper, so the shell hands no browser the address then |

### What is not here yet

Programs that are no browser, though GTK's and Qt's can be written into in the
same way; the code after a password; a name on a page of its own, whose field
does not say what it wants; and a login for a new account. Chromium, and every
browser built on it, cannot be written into like this at all. Passkeys are the
extension's: they are signed for the page inside the browser.

### What of this has run

**Run**, the helper against stand-ins that the tests own, a program at its
socket for a browser, one at Hyprland's and one for the vault's command
(`sm/fill/tests/`): each thing asked before there is an offer, wrong on its own;
each thing asked after a press, made wrong while the vault is asked, at the last
look before the write, and as the name lands, with nothing written after it; a
lock and a share that come beside the vault's answer; each way the vault can
fail to answer; a page's title too long to take in; who is let in at the socket
and who is not, as root and as somebody else; a helper that is stopped as a
browser greets it; that its memory cannot be read, that no core file comes of
it, and that what it started goes with it; and that no site, name, password or
number of a login is on stderr or in a file it made.

**Run**, the question of who may be let in, by itself, over processes of a user
who is not root, in an Arch container. A file of root's put at Firefox's path in
mounts of the program's own, once by an overlay it was then deleted from and
once by an interpreter bound over Firefox's file and upgraded since, and run by
a process with no such mounts: neither is a browser, where by its path, its
owner and its mode each was Firefox. Root's file run from Firefox's own path is,
before an upgrade and after it.

**Run**, the helper as it is released with Firefox 161.0.1 and Zen 1.28, each in
an Arch container with no network, under sway, with a program answering in
Hyprland's place, and `bw` 2026.2.0 signed in with a made-up account to a
stand-in for a server. The same in both, but where one is named:

- The bank's page is offered its login and filled in 1.2 to 2.1 seconds, nearly
  all of it `bw`'s. The page hears `beforeinput` and `input` for both fields,
  trusted, as for a paste, and a React form has what was written in its state.
- No offer for another site with the bank's title, for the bank's page at
  `http`, for another site's frame in the bank's page, for the bank's frame in
  another site's page though both sites have a login, or in a private window.
  The bank's own frame in its own page is offered and filled.
- A page that, after the press, made the field a text field, put another
  password field in its place or a second one beside it, changed its own
  address, took the focus away, had something typed in it, made it read-only,
  hid it, or went to another site: nothing was written, and no page heard an
  input. One that only changed its title was filled.
- With the vault locked the offer has no login and a press of it does nothing.
  Opened, the page is offered its login.
- An item that asks for the master password again: with none and with a wrong one
  nothing is written, with the right one it is filled, in about three and a half
  seconds.
- A share that began half a second after a press: nothing was written, and
  nothing was offered until it was over.
- Two windows with one title, of two sites: the offer is for the one in front,
  and goes as the other comes to the front.
- A layer that took the whole keyboard six times over an offer: the field stayed
  focused for the browser, and the offer stood. Another window in front after a
  press in such a popup: nothing was written.
- The helper stopped, and then killed, while the browser ran: keys, a new tab and
  closing were as quick as before. `fill-greeting` said nothing after a fifth of a
  second, and a browser started without the address had its window in 1.2 and 1.4
  seconds. One given the address of the stopped helper all the same had no window
  in eight seconds, and one within an eighth of a second of the helper's being
  killed.
- After two fills: neither password, nor the master password, nor a name in the
  argv or the environment of any process in some nine hundred thousand looks, and
  no password in any file written since.

**Read**, and not run: Hyprland itself, in its source at 0.57.2, which its
stand-ins answer as, and which goes on naming the browser as the window in front
while a layer has the keyboard. The words for a private window in all but English,
in Mozilla's translations. And that a file system of a person's own making can
say of a file that it is root's.

## A new SSH key

**`ssh-create` makes an Ed25519 key with `ssh-keygen`**, with no passphrase
and the comment given, and **`ssh-import` reads a pasted private key** -- laid
out first as `ssh-add`'s pasted key is (below) -- with `ssh-keygen -y -P ""`,
an empty passphrase, so that a key with one is refused, saying how to take it
off, rather than asked about. Each makes an SSH key item of the three parts,
the public half and fingerprint being `ssh-keygen`'s, through `bw encode |
bw create item`, and answers with the new id, the public half and the
fingerprint. The key's files are in a directory of the runtime directory's,
made private, and shredded and removed at the end or whatever stops the run
before it; a run whose runtime directory is the on-disk stand-in makes none.
The private half goes from the file to `jq`, which reads it by its name, and
on to `bw` on pipes. A `bw` from bitwarden/clients' `main` reads the key again
and keeps its own public half and fingerprint, which for an Ed25519 key are
these, and refuses ECDSA keys unless a flag of Bitwarden's is on. **Run**,
with the real `ssh-keygen`: a key made, its fingerprint `ssh-keygen`'s, the
private half in no argv and nothing of it left behind, a refusal from `bw`
leaving nothing either; a key pasted with carriage returns, indented and with
no last newline, read whole; a key with a passphrase refused; something that
is no key said in `ssh-keygen`'s words without the file's path; and no
`ssh-keygen`, or the runtime directory on the disk, refused before anything
is made. **Read**: `SshKeyImporter` in bitwarden/clients' `libs/common`.

## Generating

**`generate` asks `bw generate`**, which checks neither an unlock nor a
sign-in, so it works whatever the vault's state, and signed in holds what it
makes to the account's organisation's generator policies. Each flag is
checked and handed on as `bw`'s own: `--length` 5 to 128, `--upper`,
`--lower`, `--digits` and `--special` as `--uppercase`, `--lowercase`,
`--number` and `--special`, all four where none is given, since `bw`'s own
default leaves the special characters out; `--passphrase` with `--words` 3 to
20, `--separator` one printable character and not a quote, `--capitalize`,
and `--number` as `--includeNumber`. A password's flag with `--passphrase`,
or a passphrase's without it, is refused, so that no flag goes quietly
unused. A value goes as `--name=value`, so a separator that is a dash is not
read as an option. The password is printed with a newline, or with `--copy`
put on the clipboard as a copied secret goes, marked and cleared, and
`{"copied":true}` printed. **Run**: each mapping, both ends of each range and
past them, each refusal, `--copy`, a locked vault, no session handed to `bw`,
and the password in no argv. **Read**: `program.ts` and
`tools/generate.command.ts` in bitwarden/clients' `apps/cli`.

## A PIN or a face

**Not the session key wrapped once.** `bw unlock` makes a new session key every
time and the one before it stops working (`unlock`'s help in
`apps/cli/src/program.ts`, read), so a key wrapped under the PIN at `pin-set`
would be useless after the next master-password unlock, and wrapping the new
one would need the PIN, which that unlock does not ask for. So the PIN wraps
a key pair instead, which this package's second helper,
`jayos-bitwarden-unlock`, keeps, beside `jayos-bitwarden-sm` in
`/usr/lib/jayos-bitwarden/` and found the same way, never on PATH:

- `pin-set` makes an X25519 key pair and writes the PIN record,
  `$STATE/quickshell/bitwarden/pin`, 0600 in a directory of 0700: the private
  half encrypted with XChaCha20-Poly1305 under the 32 bytes Argon2id makes
  of the PIN and a random 16-byte salt, the public half, the salt, the nonce
  and Argon2's cost, JSON. The cost, the salt and the public half are the
  cipher's associated data, so a record with any of them changed does not
  open.
- Every unlock after it -- the master password, the PIN or a face, `login`
  and `apikey` too -- seals the new session key to the public half and writes
  it to `$RUN/bitwarden/sealed`, 0600: a key pair made for that one sealing,
  its X25519 with the PIN's public half, HKDF-SHA256 over that with both
  public halves as salt, and XChaCha20-Poly1305 under the result. No PIN is
  needed to seal, so a master-password unlock re-arms the PIN without asking
  for it.
- `unlock --pin` hands the PIN to the helper's `open`, which opens the
  private half with it and the sealed session with that, and gives the key
  back on its stdout; the command checks with `bw unlock --check` under that
  key that bw still takes it, which bw answers from its own data, and keeps
  it as `unlock` keeps a key, sealing it again.

**Argon2id at 192 MiB, three passes, one lane**, which took 0.46 to 0.56 s a
`pin-set`, the program's start included, over five runs on a 2.3 GHz Xeon;
128 MiB took 0.31 to 0.38 s and 256 MiB 0.61 to 0.66 s. RFC 9106's second
recommended option is 64 MiB and three passes, and the helper will not build
with a cost under it. The cost is in every record, so that it can be raised:
a record made below the helper's cost is made again at it, under the same key
pair, the next time its PIN opens it. **Run**: the timings, in the release
build; the record and its re-making, in the helper's tests.

**Five wrong PINs in a row wipe the sealed session**, not the record: the
master password is then needed once, which seals the next session to the
same record. The count is `pin-tries` beside the record, written before the
PIN is tried and cleared after it opened, so that a run killed while Argon2
works has spent its try; a count file that holds no number reads as every
try spent. Any unlock clears it. `pinTries` is the tries left. **Run**: five
wrong PINs through the command against the real helper, and the count's
every edge in its tests.

**A soft lock.** `lock`, and `lock --screen` where the screen's lock locks,
wipe the session as always, but where the PIN or a face can open the vault
again they run no `bw lock`: bw keeps its own copy of the vault's key,
protected by the session key, which is what a sealed key opens. `lock
--master` -- the popup's "Lock and require the master password" -- forgets
the sealed session and the face's key as well and runs `bw lock`; the PIN's
record stays. `logout` wipes the record too. `bw-unlocked`, an empty file
beside the record, marks that bw may hold such a copy, made at every unlock
and taken away at every `bw lock`, so that a run finding nothing left that
could open the vault -- no session, no sealed session, no face's key, as after
a restart under the default -- runs `bw lock` once rather than leave the copy
lying about. An idle expiry is a soft lock too. **Run**: each, and `bw lock`
run or not run as said.

**After a restart.** The sealed session is in the runtime directory, so a
restart takes it: the PIN is set, `pinSet` true, but cannot unlock, `pin`
false, until the master password has been typed once. With
`BW_PIN_AFTER_RESTART=1` it is kept at `$STATE/quickshell/bitwarden/sealed`
instead, and every run moves it to where the setting keeps it. **Run**.

**A face.** With `BW_FACE=1`, every unlock also puts the session key in the
kernel's user keyring, never a file: a `user` key named
`jayos-bitwarden:session`, view, read and search for its possessor and its
user and nothing for anyone else, its timeout the idle lock under `idle`,
made new at each use, and none otherwise. View and search are what finding
it by name takes, and it has no write or setattr, so it is changed only by
being replaced. `unlock --face` runs the helper's `face-get`, which, a key
held, checks the service -- a plain name, `/etc/pam.d/<name>` root's and
writable by nobody else in a directory that is the same, its auth lines
naming `pam_howdy.so`, as JayOS's lock screen checks it before opening it,
with the last added so that no stack that says yes without a face opens a
vault -- then runs a PAM conversation for the account the process runs as,
against `quickshell-lock-howdy`, jayos-hello's face-only service, or the one
`BW_FACE_SERVICE` names, and only on `PAM_SUCCESS`, the account phase's
included, reads the key back. The conversation answers no question, so a
stack that asks for a password fails rather than being given anything. The
keyring goes with the person's last process, at a sign-out or a restart, so
a face never unlocks after one; where the user's systemd lingers, the keyring
outlives a sign-out, and the idle timeout is then what bounds it. The user
keyring has to be reachable from the process's session keyring for the
helper to set the key's timeout and read it back, as Linux-PAM's
`pam_keyinit` and systemd's services both make it (`pam_keyinit.c`, and
`exec-invoke.c` in systemd, read); where it is not, as in a container that
gives a process a keyring of its own, `face-on` says the keyring refused
the key. `face-on`
puts the session there now; `face-off` lets it go. `face` is whether a face
can unlock now. **Run**: the command's side against a stand-in helper; the
keyring's put, read, timeout and permissions against the kernel's own, in
the helper's tests, under a name of their own; the face's order -- no key,
no camera -- and every refusal of a service, against a stand-in PAM; and
Linux-PAM itself, 1.7.3 in an Arch container, asked by the helper built
here with `pam_howdy.so` stood in by `pam_permit.so`, `pam_deny.so` and a
stack that then asks for a password: the key given back for the first and
refused for the others, an account phase that refuses refused too, and a
service that is missing, writable by its group or names no `pam_howdy.so`
never asked. **Read**: howdy and a camera, neither of which has run.

**What this guards, and what it does not.** A PIN and a face guard the vault
against somebody at the keyboard of a locked session: five wrong PINs and
the sealed session is gone, and a face is howdy's to recognise. They do not
guard it against code already running as the person, which can read the PIN
record and the sealed session and try every short PIN offline, at Argon2's
cost each, or read the keyring's key -- exactly as it can read the session
file of a vault left unlocked, which it always could. With
`BW_PIN_AFTER_RESTART=1` the record and the sealed session are both on the
disk, where the disk's encryption, and a PIN longer than four digits, are
what stand between them and somebody with the disk. Face recognition is
weaker than a password, as howdy says of itself.

**Secrets on stdin alone.** The helper takes the PIN and the session key on
its stdin and gives the key on its stdout, with no newline; every buffer that
holds one is zeroed as it goes, Argon2's memory among them, and it makes
itself undumpable as it starts, so that no core file is written of it and no
other process of the person's but root's attaches with ptrace. Its statuses
say what happened: 2 input it does not take, 3 no record, 4 no sealed
session, 5 the last wrong PIN, 6 a wrong PIN, 7 a right PIN whose sealed
session did not open, 8 no face's key held, 9 a face not recognised, 10 no
face service. **Run**: the PIN and the key in no argv, through the command.

**Its crates.** RustCrypto's argon2, chacha20poly1305, x25519-dalek, hkdf
and sha2, zeroize and getrandom, and libc; PAM declared and linked by its
soname, libpam.so.0, and the keyring reached through its syscalls, so that
the package depends on pam and not on keyutils. argon2 is
0.6.0-rc.8 exactly, the release candidate Bitwarden's SDK crates pin, since
one lockfile holds one release of a crate's 0.6 line; 0.6.0 was diffed
against it and adds doc comments, `#[must_use]`, a test and lint settings.
`sm/unlock/Cargo.toml` says why each.

## Offline

From 1.5.0. **What works with no server.** bw keeps the vault in a local
cache and reads it there. A master password unlocks by decrypting what the
cache holds (`unlockWithMasterPassword` in libs/unlock's
`default-unlock.service.ts`, the unlock data read from state), and `bw list`,
`bw get` and `bw get totp` read the cache too (`list.command.ts` and
`get.command.ts` in apps/cli). A PIN and a face open the session bw already
holds. So unlock, by any of the three, `list`, `item`, `copy`, `reveal`,
`totp`, `totp-now`, `trash`, `folders`, `organizations`, `collections`,
`sends`, `send-text`, `generate`, `ssh-add` and `ssh-remove` work offline as
they do online, from the vault as the cache last had it, which `status`'s
`lastSync` dates. **Read**, in bitwarden/clients' main; no real `bw` has run
offline here. Where an unlock is due one of bw's key migrations, bw runs it
and then syncs (`runMigrations` in `default-encrypted-migrator.ts`, read),
which needs the server, and such an unlock fails offline with bw's reason.

**What needs the server.** Every change goes to the server first and only
then into the cache (`cipherService.createWithServer` in
`vault/create.command.ts`, and the edit, delete, move and share commands
beside it, read), and a sync, a sign-in, an attachment's download and a Send
received are requests to it. So `login`, `apikey`, `sync`, `archive`,
`unarchive`, `delete`, `restore`, `edit`, `create`, `move`, `folder-create`,
`folder-rename`, `folder-delete`, `share`, `collections-set`,
`attachment-add`, `attachment-save`, `attachment-delete`, `send-create`,
`send-edit`, `send-delete`, `send-remove-password`, `send-receive`,
`offline-upload`, `offline-key-forget` and `offline-key-rotate` ask first
whether the server can be reached, and where it cannot, answer at once,
before bw is asked to change anything: "The Bitwarden server cannot be
reached from this computer, so nothing was changed. Try again once it is
online." on stderr and 1, or for `login` and `apikey` that as the message of
`{installed, state: "unauthenticated"}`. The `sm-` verbs that run `bws` or
the Secrets Manager's helper ask the same of the Secrets Manager's server,
since bws keeps no cache. **Run**, each against the stand-in.

**The probe.** `curl` asks the server's API whether it is there:
`<server>/api/alive`, or for Bitwarden's clouds `https://api.bitwarden.com/alive`
and `https://api.bitwarden.eu/alive` (`InfoController` in bitwarden/server,
and the regions' addresses in `default-environment.service.ts`, read). Any
HTTP answer, whatever its status, is a server reached; no answer within three
seconds -- no route, no name, a refused or dropped connection, a TLS
handshake that fails, a proxy that refuses the tunnel -- is offline. Bounded
twice, by curl's `--max-time` and by `timeout` a second past it. It sends
nothing of the vault's: `-q`, so no `~/.curlrc` adds a header or a
credential, no cookie, no redirect followed, `http` and `https` alone, the
server address's own user and password taken off, and a user agent naming
this package. curl reads the proxy from the environment as it always does,
so the probe goes the way bw's own requests go. One probe a run, and only
where a verb needs the server, and `status`. Without curl nobody can tell:
`status` says `offline: null` and nothing is refused for it. **Run**: each
answer, the arguments, the bound against a server that never answers, and
the proxy reaching curl, against a stand-in curl.

`status` says `offline`, `true`, `false` or `null`; `pendingKeys`, how many
SSH keys are held; and `offlineKey`, `none`, `ready`, or `changed` where the
last unlock found the offline key's file changed (below).

### SSH keys made offline

**Held, sealed so that only the vault opens it.** `ssh-create` and
`ssh-import` offline make or read the key as they do online, and then hold
it on this computer rather than make it into an item: the item `bw create
item` would have been handed, sealed and written to
`$STATE/quickshell/bitwarden/held/<held id>.sealed`, 0600 in a directory of
0700, under `$STATE` and not the runtime directory, since it has to outlast
a restart. The answer is `{id, publicKey, fingerprint, pending: true}`, the
id `held-` and 16 hex digits.

**Sealed to the offline key, whose private half is in the vault.** With
`BW_OFFLINE_KEYS=1`, the shell's setting, the first unlock that can reach the
server makes an X25519 key pair in the unlock helper and puts its private
half into the vault as a secure note of this package's: "JayOS offline key
(<host>)", with a hidden field `privateKey`, a text field `publicKey` and a
text field `jayos-bitwarden` of `offline-key 1`, the mark that says it is this
package's. Its public half and the note's id are kept in
`$STATE/quickshell/bitwarden/offline-key`, 0600. A held key is sealed for
that pair: a key pair made for the one sealing, its X25519 with the offline
key's public half, HKDF-SHA256 over that under the context string
`jayos-bitwarden held SSH key 1` with both public halves as salt, and
XChaCha20-Poly1305 under the result, the file's magic and the sealing's
public half as associated data. XChaCha20-Poly1305 rather than
ChaCha20-Poly1305's 12-byte nonce: the key is new at every sealing, so either
nonce is safe, and the PIN's sealing already uses the 24-byte one, so one
routine and its tests serve both. A file sealed for the PIN never opens as a
held key, nor one held as a sealed session: each has its own magic and its
own context string. With the setting off, no note is made; a key already made
is still checked and used.

**The binding: sealed to what the vault says, never to the file.** The file's
public half is a copy somebody with the disk can change, and a key sealed to
a public half of theirs would be theirs to open. A key is made only from an
unlocked vault, offline from bw's cache, so when one is held the command reads
the note from the cache, hands its private half to the helper on a pipe, and
the helper works the public half out of it and seals to that. The file has to
match it or nothing is held, and that is said. A file naming another item,
one without the mark, gives no private half and holds nothing. The note
itself is encrypted under the vault's key in bw's cache, which somebody with
the disk alone cannot make say another key. Every unlock, offline ones too,
checks the file against the note again and writes it back from the note where
it was changed, leaving `offline-key-changed` behind, which `status` says as
`offlineKey: "changed"` and which stops any key being held until the offline
key is made new or forgotten: somebody was able to write the person's files.

**Using a held key.** `list` lists each held key after the vault's items,
opened, as a row with its name, public half, fingerprint and `pending: true`;
the vault's own rows say `pending: false`. One that does not open is listed
with no name, so that it can be discarded. `ssh-add` loads a held key into
the agent from the opened item, as it loads one of the vault's, and `copy`
copies its public half or fingerprint. Each needs the vault unlocked, since
each opens it. `ssh-discard` wipes one.

**Uploading.** `offline-upload`, and `sync` after it syncs, open each held
key, look for one of its public half in the vault -- an upload stopped after
bw made the item and before the file went -- and where there is none, make
it with `bw create item`, read it back, and only when its public half is
there wipe the held file; the agent's record of it follows to the new id.
One that fails stays held, and is said. Nothing uploads by itself at an
unlock: JayOS's popup offers the upload.

**Rotating and forgetting.** `offline-key-rotate` makes a new note and key
file first, then puts the old note in the vault's trash; `offline-key-forget`
puts the note in the trash and wipes the file. Each needs the server, and is
refused while any key is held, since a held key is sealed to the key it would
replace: upload or discard it first.

**Logout** refuses while any key is held, with `reason: "held"` and nothing
forgotten, and with `--discard-held` wipes them first. The next account
signed in here has no vault to open them with, so leaving them would leave a
key nobody could upload; and losing one quietly is worse than asking. The
offline key's file stays: the same account's next sign-in checks it against
its note, and another account's finds no note of that id and lets it go.

**What each side can get.**

- *Somebody with the disk*, the machine off or the vault locked: the held
  files, ciphertext under a key that is in the vault and nowhere else on the
  disk; the offline key's public half and note id, which open nothing; and
  bw's own cache, which the master password protects as it always has. They
  can delete held files, which loses those keys, or change the key file,
  which the next unlock finds and says. They cannot make a held key open, nor
  have a new one sealed to a key of theirs.
- *Somebody with the running session while the vault is unlocked*: what they
  could get before, the whole vault, the offline key's private half among it,
  and so every held key. Holding a key offline adds nothing to that.
- *Somebody with the running session while the vault is locked*: the held
  files and the key file, as with the disk. A PIN or a face opens the vault
  as before; five wrong PINs wipe the sealed session, not the held keys.
- *Weaker than online*: until it is uploaded, a held key's only copy is the
  file on this computer, so a disk that fails, or a logout with
  `--discard-held`, loses it, where a key made online is on the server at
  once. It is also in the agent, if loaded, as an uploaded key is. And a key
  made offline is in no other device's vault until it is uploaded.

**Run**: the sealing, its every byte changed, another key, the two contexts
kept apart, the file changed, the input wiped, in the helper's tests and its
program's; and through the command against the real helper, the note made,
a key held, listed, loaded into a real `ssh-agent`, refused over a changed
key file and over a note without the mark, uploaded, found already uploaded,
discarded, logout refused and with `--discard-held`, and the key rotated and
forgotten. **Read**: that bw's cache encrypts a note's hidden field under the
vault's key, and that `bw create item` takes the item back as it was handed.

## Folders, organisations, the trash and attachments

**Each verb is the `bw` command of its name**, under the session, with
`BW_NOINTERACTION` and stdin from nothing where nothing is handed on it
(`vault.program.ts`, `list.command.ts`, `edit.command.ts`,
`vault/create.command.ts`, `vault/delete.command.ts` and
`admin-console/commands/share.command.ts` in bitwarden/clients' `apps/cli`,
read): `folders` is `bw list folders`, without its "No Folder", whose id is
null; `folder-create` and `folder-rename` are `bw create folder` and `bw edit
folder`, the name through `jq` into encoded JSON on bw's stdin, as an item
goes; `folder-delete` is `bw delete folder`, after which bw leaves its items
in no folder; `move` is the item from `bw get item` with its `folderId` set
in `jq`, null for `""`, through `bw encode` to `bw edit item`;
`organizations` and `collections` are `bw list organizations` and `bw list
collections`, `--organizationid` where one is named; `share` is `bw move`,
which moves a personal item into an organisation and one collection at
least; `collections-set` is `bw edit item-collections`, for an item already
an organisation's; each takes an encoded JSON array of collection ids on
its stdin, and one at least, since an organisation's item in none is seen
by its administrators alone. The object names are the ones every bw release
takes: main also calls them `my-folder` and `shared-folders`, and takes the
old names as aliases. Every id is held to `id_ok` before bw runs. bw answers
each change with the whole item or folder, decrypted, of which only an id
leaves `jq`. **Run**: each against a recording `bw`, what reached its stdin,
a locked vault, an id refused, and bw's reason. **Read**: the commands and
their JSON, in bitwarden/clients' source.

**The trash.** `trash` is `bw list items --trash`, each item as `list` makes
it, with the date it was deleted. `restore` is `bw restore item`, and
`delete <id> --permanent` `bw delete item --permanent`, which takes an item
for good from the vault or the trash; plain `delete` stays the trash's, and
any other word after the id is refused, so that a mistyped flag neither
deletes for good nor merely trashes. **Run**.

**Attachments.** `attachment-add` hands `bw create attachment` the file's
absolute path, so that bw never reads one with a dash in front as an
option, and finds the new attachment as the one the item did not have
before, asked first. `attachment-save` has `bw get attachment` write the
file, 0600, into a directory of the run's own beside the path asked for, and
moves it there with `mv -n`, whose rename refuses a name taken: never over a
file, and never half a file at the name. `attachment-delete` is `bw delete
attachment --itemid`. `item` shows each attachment's id, name, size in bytes
and bw's `sizeName`, and `list` how many there are. **Run**.

## Send

**Each verb is `bw send`'s own** (`send.program.ts` and `commands/` under
`apps/cli/src/tools/send` in bitwarden/clients, read). `sends` is `bw send
list`, each Send without its text: whether it has a password, never the
password, its address, its dates and limits, and a file Send's file's name.
`send-create` takes a simpler JSON than bw's, checked before bw runs --
`type`, `text` or `file`, `name`, `text` or `file`, `hidden`, `deletionDays`
from 1 to 31, `expirationDays`, `maxAccessCount`, `password`, `hideEmail`
and `notes` -- and makes bw's of it, the days counted from now, a file's
path made absolute, and hands it to `bw send create`, encoded, on its
stdin, so that the text and a password reach bw on a pipe. `send-edit` puts
what it is given over the Send as `bw send get` gives it and hands that to
`bw send edit` the same way, since bw sets every field from what it is
handed and would otherwise lose the Send's key, its file and its auth type;
a password not given is kept, as bw keeps one it is not handed, `null`
clears an expiry or a limit, and a type changed, or a file Send's file, is
refused. Each answers the Send's id and address. `send-text` prints a text
Send's text, from bw through `jq`, reaching no variable. `send-delete` and
`send-remove-password` are bw's. **Run**: each against a recording `bw`,
the JSON bw was handed, every refusal, and the text and password in no argv.

**`send-receive` needs no unlock**, as `bw send receive` needs no account.
It runs `bw send receive <url> --obj` with `BW_NOINTERACTION`, the Send's
password, where one comes on stdin, in bw's environment through
`--passwordenv`; a Send that has one and was given none answers
`{"needsPassword":true}`, and a wrong one is said. A text Send's answer is
its text; a file Send is received again without `--obj` into a directory of
the run's own under `$XDG_DOWNLOAD_DIR`, where that is an absolute path, or
`~/Downloads`, and moved to its own name there, without any directory the
Send's name carries, or to "name (1).ext" and on to 99 where that is taken,
never over a file. **Run**: each, against a stand-in that answers as
`receive.command.ts` reads, under `BW_NOINTERACTION`.

## Secrets Manager

**Through `bws`, Bitwarden's Secrets Manager CLI**, which is optional and
looked for on `PATH`. No Arch repository carries it: the AUR's `bws` builds
it from Bitwarden's `bitwarden/sdk-sm`, and its `bws-bin` packages
Bitwarden's own build and provides `bws`, both at 2.1.0. `bws` takes its
access token from `BWS_ACCESS_TOKEN` and its server from `BWS_SERVER_URL`,
in its environment, as well as from its `-t` and `-u` arguments, signs in on
every run, and keeps what it signed in with, encrypted with the token, in
`~/.config/bws/state`. Each run here is `bws --color no --output json`, stdin
from nothing. **Read**: `cli.rs`, `main.rs`, `config.rs`, `state.rs`,
`render.rs` and `command/secret.rs` of `crates/bws` at `bws-v2.1.0`, the
`bitwarden-sm` and `bitwarden-cli` crates it builds on, and the AUR's two
recipes.

**The access token is kept in the session's Secret Service, through
`secret-tool`**, libsecret's, under the attributes `service jayos-bitwarden`
and `kind bws-token`, never in a file of this command's: it is given once and
has to outlast a restart, which the vault's session key does only under
`never`, and the keyring is where a desktop keeps such a thing for the person.
What the table under *Under never* says of JayOS's keyring holds of it: it is
written there unencrypted, read by any process of the person's that asks, and
a keyring of the person's own, encrypted, asks for its password at the first
`sm-` verb after a restart. `secret-tool store` reads the token from its stdin
to its end, and `lookup` writes it to its stdout; the token reaches `bws` in
`bws`'s environment alone, read from the keyring for each run. **Read**:
`tool/secret-tool.c` in libsecret.

**The server** is `BW_SM_SERVER` where it is an `http` or `https` address,
which JayOS hands from its settings, else the vault's own as `bw config
server` says it, without its trailing slash, else none, and Bitwarden's US
cloud is none too: `bws` goes there by itself, and `bw` names it
`https://bitwarden.com`, whose `/api` is no API. A server goes to `bws` as
`BWS_SERVER_URL`, and where there is none the caller's `BWS_SERVER_URL` is
taken out of `bws`'s environment. **Run**: each, and none of the caller's
`BWS_SERVER_URL`, `BWS_ACCESS_TOKEN`, or this command's own names for the
token and server, reaching `bws`. **Read**: `getOrSetServer` in
`config.command.ts`, and `Profile`'s `api_url` in `bws`'s `config.rs`.

**`sm-status`** says whether `bws` is installed, whether a token is kept, and
the server, and needs neither to answer. **`sm-token`** reads the token, a
line, from stdin, checks it with `bws project list` -- what every token can
do -- and keeps it only where `bws` took it, answering as `sm-status` does; a
token `bws` refuses, or one it logs as having no organisation while it exits
0, is said in `bws`'s words. **`sm-forget`** takes the token out of the
keyring, and needs no `bws`, so a person who has taken `bws` off can still
forget it. **`sm-projects`** and **`sm-list`** list the projects and the
secrets, and `sm-list` never a value: `bws secret list` answers every secret
with its value, so the list goes through `jq` on a pipe and only the id, key,
note, project and its name and when it last changed come out.
**`sm-copy`** puts a secret's value on the clipboard as a vault secret goes,
and **`sm-reveal`** prints it with a newline, as `reveal` does.
**`sm-delete`** deletes a secret. Every one but `sm-status`, `sm-forget`,
`sm-create` and `sm-edit` needs `bws`, and every one but `sm-status`,
`sm-forget` and `sm-token` a token kept, each said before anything runs:
`bws is not installed.`, and `There is no Secrets Manager access token kept
here, so give one first.` **Run**: against a `bws`
and a `secret-tool` that write down their argv, their stdin and `bws`'s
environment: each verb without `bws`, without a token and with both; the
token on `secret-tool`'s stdin and in `bws`'s environment, kept exactly, in no
argv; and no value in `sm-list`'s answer or in any argv.

**A secret is made and changed by this package's own helper,
`jayos-bitwarden-sm`, so its value is never handed to `bws`.** `bws` 2.1.0
takes a value only as an argument, `bws secret create <KEY> <VALUE>
<PROJECT_ID>` and `bws secret edit <ID> --value <VALUE>`, with no stdin and no
variable for it, and its `main` branch is the same; an argument is where every
account on the machine can read it. `sm-create` and `sm-edit` check what they
were given, then hand it whole to the helper on its stdin, the token in its
environment as `bws` has it, `BWS_ACCESS_TOKEN`, and the server as
`BWS_SERVER_URL`; the helper's `{id}` is checked and said again. The helper is
installed at `/usr/lib/jayos-bitwarden/` and found at `../lib/jayos-bitwarden/`
from wherever the command really is, never on `PATH`, so a program of its name
earlier on `PATH` is never handed the token. An edit goes through it whatever
it changes, the key, the note and the project as well as the value, so a
secret is changed one way. Neither needs `bws`. **Run**: against a stand-in
helper beside a laid-out copy of the command that writes down its argv, its
environment and its stdin: the request on its stdin and in no argv, the token
and server in its environment and none of the caller's, its refusal said, an
answer that is not its JSON or names no id refused, and a helper missing,
not executable, or only on `PATH`, said as missing.

**The helper is Rust, in `sm/`, built on Bitwarden's own SDK crates, and only
their GPL ones.** `bitwarden-core`, `bitwarden-auth`, `bitwarden-crypto` and
`bitwarden-api-api` at 4.0.0, from `bitwarden/sdk-internal`, are licensed
`GPL-3.0-only OR LicenseRef-Bitwarden-SDK`, as is every `bitwarden-*` crate
they bring, and the helper takes them under the GPL. The `bitwarden` and
`bitwarden-sm` crates that `bws` is built on are under the Bitwarden SDK
License Agreement alone, whose grant is for an application offered to nobody
else, and are not used. It signs in with the access token through
`bitwarden-core`'s `login_access_token`, holding the session in
`bitwarden-auth`'s `SecretsManagerTokenHandler`, keeps no state file, seals the
key, the value and the note under the organisation's key with
`bitwarden-crypto`, as the web app sends them, and sends them through
`bitwarden-api-api`: `POST organizations/<org>/secrets` for a new secret, after
`GET projects/<id>` says the project is the token's organisation's, and `GET`
then `PUT secrets/<id>` for a change, what is not changed sent back sealed as
the server holds it, never decrypted, and `valueChanged` saying whether the
value is new. It refuses a request that is not one JSON object of strings, a
server that is not `https` in a release build -- the SDK's client takes no
other outside a debug build -- and over 1 MiB on stdin, and says a missing
trust store, a refused token, a secret it cannot see or may not change, and a
server it cannot reach, each in one sentence. It is not dumpable, so the
account's other processes cannot read its memory or its environment through
`/proc`. **Run**: its checks of a request, and the program whole, built for
debug, against a server of the tests' own on `127.0.0.1` that answers as
Bitwarden's identity and API servers do: an access token signed in with, the
organisation's key handed over sealed under the token's, and what is sent
read back and decrypted with that key, for a new secret, a new value, and a
new key and project; a project of another organisation, a secret it cannot
see or may not change, a refused token, no token, a token that is not one, a
request too long, a server that is not there and no certificate authorities.
In a release build, an `http` server refused before anything is sent. Mutated,
those failed on each of ten changes. `makepkg` built the package in an Arch
container, its check passing, and `tools/check.sh` reads the crates' licences
from `cargo metadata` and the libraries the program links with `readelf`:
glibc's and gcc-libs' alone. **Read, not run**: a real Bitwarden server, and
whether `PR_SET_DUMPABLE` makes `/proc/<pid>/environ` root's, since the tests
run as root.

## SSH keys in the session's agent

**Through the CLI the popup already uses**, not the desktop application's
agent. The private half goes from `bw get item` through `jq` into `ssh-add -`
on a pipe, never a variable, an argument or a file; what is kept is the public
half, `$RUN/bitwarden/ssh/<id>.pub`, so that the lock can name the key to the
agent when it takes it out, and leave alone a key somebody added by other
means. An id is a UUID's letters, digits and dashes, and nothing that climbs
out of that directory. **Run**: against a real `ssh-agent`, with a stand-in
`ssh-add` that writes down its argv and runs the real one: the key in the
agent, the private half in no argv, the public half kept, an id with `../`
refused.

**No lifetime, and no idle expiry, for a key in the agent.** It was loaded
with `ssh-add -t` the idle lock's seconds, counted from the load, which
nothing could extend: using the vault later kept the vault open while the key
still left at that time, and signing with the key -- `ssh`, a `git push`, a
signed commit -- goes to the agent and never reaches the vault, so a person
working through the agent read as idle and lost the key mid-work, ahead of the
lock JayOS's popup said it lasted until. Now `lock`, the screen's lock and
`logout` take the vault's keys out of the agent, and only those, and an idle
expiry leaves them signing: the screen's own idle lock is what reaches them
when nobody is there, and under `BW_LOCK_ON=restart` or `never` only the
vault's Lock or a sign-out does, or the agent's end with the session. **Run**:
no lifetime under three idle locks and three settings, against a real
`ssh-agent`; a key still in the agent after an idle expiry, and out of it at
the lock after; the screen's lock leaving it under `restart` and `never` and
taking it out under `screen`; and the vault's Lock under `never` taking it
out.

**A key pasted into the vault is laid out as `ssh-keygen` writes one** before
`ssh-add` reads it, and before `ssh-import` hands it to `ssh-keygen`. A key copied through the clipboard -- from a file or a
terminal, or into Bitwarden's import from the clipboard -- keeps what the paste
gave it: most selections end on the armour's last line with no newline after
it, a Windows copy ends each line with a carriage return, and a paste can bring
blank lines around it or indent it. OpenSSH loads none of these from stdin,
and *Add to agent* failed on each with `ssh-add`'s "invalid format" (OpenSSH
10.6p2; "error in libcrypto" under 9.6), where the same key from its file
loaded. So `jq` takes each line's carriage return and the blanks at either end
off, drops the blank lines at the key's two ends, and ends it in one newline,
on the pipe, so the private half still reaches no variable. A blank line inside
the key, which an encrypted PEM key's headers end with, is kept. **Run**: each
form, after a copy of the key's public half, into a real `ssh-agent`, and each
step of the layout taken out in turn failing its own case; and an Ed25519 key
and a PEM RSA key in each form, with spaces after each line besides, against
OpenSSH 9.6 and 10.6p2: the Ed25519 key refused in every form before and
loaded after, the PEM key, which OpenSSL reads more leniently, refused only
indented before and loaded in every form after.

**The agent the session's terminals use**: `SSH_AUTH_SOCK` where this process
has it, else the one systemd's user manager holds, since the shell is not
always started with the environment a terminal gets, else gcr's socket in the
runtime directory. `agent` finds it the same way, so JayOS's setup wizard
cannot say there is an agent where *Add to agent* would then say there is
none. With none, `ssh-add` says to start one with
`systemctl --user enable --now gcr-ssh-agent.socket`. A key the agent refuses
is said in `ssh-add`'s own words, which carry none of the key. **Run**: each
place, against a stand-in `systemctl` and a link to the real agent's socket;
a key the real `ssh-add` refuses. **Read**: where systemd's user manager and
gcr keep the agent.

## The archive

**Archiving keeps an item out of search and autofill and in the vault**:
`bw archive item`, and `bw restore item`, which brings one back from the
archive as from the trash, each under `BW_NOINTERACTION` with stdin from
nothing, since a question put to the popup's process would wait for ever.
It is Premium's, and not an organisation's item: `bw`'s own reason is said
where it refuses. **Run**: against a recording `bw`, the two commands, under
`BW_NOINTERACTION`, and `bw`'s reason, or that it gave none. **Read**, in the
code: stdin from nothing; and from bitwarden/clients#16502, the commands and
what they need.

**Deleting moves an item to the vault's trash**: `bw delete item`, without
`--permanent`, under `BW_NOINTERACTION` with stdin from nothing, as the
archive's two are. Bitwarden keeps a trashed item 30 days, and `restore`,
`bw restore item`, brings it back; from 1.4.0, `delete <id> --permanent`
deletes for good, for the trash's own Delete forever, where the trash is in
sight (above, *Folders, organisations, the trash and attachments*). `bw`'s own reason is said where it refuses, as for an item an
organisation's policy keeps. **Run**: against a recording `bw`, the command
with no `--permanent` among its words, under `BW_NOINTERACTION`, `bw`'s reason,
an id that is not one refused before `bw` runs, and a locked vault deleting
nothing. **Read**: `bw delete`'s trash and its `--permanent`, from the CLI's
help and Bitwarden's help centre.

## The browser extension's first server

**Bitwarden's extension reads a server once**, from the browser's managed
storage as it is first installed in a profile, and signs in to bitwarden.com
unless it is told otherwise there. Firefox, and Zen with it, read an
extension's managed storage from `~/.mozilla/managed-storage/<id>.json`
wherever no enterprise policy names the extension. So a self-hosted or EU
server chosen in the popup is written there, under the extension's id, 0644,
and the next profile the extension is installed in starts on the same vault.
`server` does it as it sets the popup's; `extension-server` does it with the
address given, or `bw status`'s where none is, which is how JayOS's install
reaches it. `BW_MANAGED_STORAGE` names another directory. **Run**: the file,
its mode, its id, the same server again unwritten, the EU cloud, and bw's own
server read with no address. **Read**: `checkOnInstalled` in bitwarden/clients'
`apps/browser/src/background/runtime.background.ts`, and Firefox's
`lookupManagedStorage` in `ext-storage.js` and `nsXREDirProvider.cpp`.

**Only where it is needed.** bitwarden.com is the extension's own default, so
it writes nothing and takes back the file this wrote: a new Firefox that finds
`~/.mozilla` keeps its profile there rather than in `~/.config/mozilla`, so
`~/.mozilla` is never made for nothing. The file carries a mark, "Written by
JayOS: the server of the Bitwarden popup, which the extension reads as it is
first installed", the one JayOS's script wrote, word for word, so a file an
earlier install wrote is still this command's to take back; a file of that
name without it, a person's or an administrator's, is never written over.
**Run**: each. **Read**: `LegacyHomeExists`, in Firefox's source.

## What has run, and what has only been read

Run here, on Ubuntu 24.04 with bash 5.2.21, jq 1.7, GNU sed 4.9 and grep
3.11, coreutils 9.4, mawk 1.3.4 as `awk` and OpenSSH 9.6p1, and for 1.3.0
again in an Arch container with bash 5.3.20, jq 1.8.2, gawk as `awk`,
OpenSSH 10.6p2 and ShellCheck 0.12.0:

- `tests/shell/test-cli.sh`, every verb above, against stand-ins for `bw`,
  `bws`, `secret-tool`, `wl-copy`, `wl-paste`, `cliphist`, `systemctl` and
  `jayos-bitwarden-unlock`, a real `ssh-agent` and the real `ssh-add` and
  `ssh-keygen`, under a PATH made of the machine's own with the real ones of
  those left out; and the PIN's verbs again against the real
  `jayos-bitwarden-unlock` where it is built, its face's verbs left to the
  stand-in, so that no case reaches the person's keyring;
- `cargo test` over `sm/`, `jayos-bitwarden-unlock`'s among it: the sealing
  and the record, every byte of each changed, the count, the record's cost
  raised, the program's statuses, the face's order and its service's checks
  against a stand-in PAM, and the kernel's keyring itself, under a key name
  of the tests' own; and from 1.6.0 `jayos-bitwarden-suggest`'s, over a
  `/proc`, a profile's files and a bus made for them; and from 1.7.0
  `jayos-bitwarden-fill`'s (*Filling a sign-in*);
- `tests/shell/test-packaging.sh`, the package installed into a scratch
  directory and held to `contract/files.txt`, the steps and the recipe's
  functions, and every verb run with nothing on PATH but the commands of the
  packages the recipe's depends and optdepends name;
- `tests/shell/test-release.sh`, the release scripts in scratch repositories
  with keys made and thrown away;
- `tests/shell/test-check.sh`, the files `tools/check.sh` reads as scripts
  and what its ShellCheck step answers, against stand-ins and the real one;
- `tools/contract.sh`, and ShellCheck 0.11.0, 0.12.0 for 1.7.0, over every
  script.

For 1.4.0, on Ubuntu 24.04 again, with Rust 1.100.1, and the helpers built
and their PAM's FFI run against Arch's libpam in the Arch container (below).

For 1.5.0, on Ubuntu 24.04 again: `cargo test`, `cargo fmt --check` and
`cargo clippy -D warnings` over `sm/`, `tests/shell/test-cli.sh` with its
offline cases against a stand-in curl and the real unlock helper, and the
other suites; ShellCheck in an Arch container.

For 1.6.0, a real `bw`, 2026.2.0 on Node 22.23.5, in an Arch container with no
network, signed in with a made-up account to a stand-in for a server: how long
each call took to answer and to end, with `bw-ends.cjs` and without it, what
each left on the disk (*A bw that ends once it has answered*), and which items
it lists for an address, against `suggest`'s rule. And `suggest`'s helper over
Firefox 161, Zen 1.28 and Chromium 158 in such a container, under a headless
compositor, on pages made up for it (*Suggestions*).

For 1.7.0, the same `bw` in the same kind of container: signed in and unlocked
with the master password down a pipe, and refused with a wrong one (*Signing
in*), and a master password checked over a copy of its data file (*An item that
asks for the master password again*). And the helper that fills, over Firefox and
Zen with that `bw` behind it (*Filling a sign-in*).

Read, not run: Hyprland, whose place a program of the tests' own took; a real
`bw` offline and Bitwarden's servers, the probe against a real server or proxy,
`bw`'s folders, organisations, collections, trash, attachments and Send among
them; PAM asked for a face, howdy and a camera, and JayOS's face-only service;
a real `bws`, Bitwarden's Secrets Manager and its server; `secret-tool` and a
Secret Service holding the token; a Wayland clipboard, `cliphist`, JayOS's
clipboard history and wl-clip-persist; systemd's user manager and gcr's agent;
the browser extension and Firefox reading the managed-storage file; makepkg
over either recipe, and pacman installing what it makes; and the release
workflow on GitHub's runners.
