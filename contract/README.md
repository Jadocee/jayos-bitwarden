# The contract with JayOS

JayOS's shell runs this package's command from `/usr/bin`. Its `bitwarden.sh`
hands every verb but `browser-passwords` to `/usr/bin/jayos-bitwarden`, with
`BW_IDLE_LOCK`, `BW_CLIPBOARD_SECONDS` and `BW_LOCK_ON` exported from the
shell's settings, and from 1.3.0 `BW_SM_SERVER` where they name a Secrets
Manager server: its vault popup signs in, unlocks, lists, copies, archives,
deletes and loads SSH keys through it, and from 1.3.0 views, reveals, edits
and makes items, makes and imports SSH keys, generates passwords and reaches
Secrets Manager; its control room's Bitwarden page and its setup wizard ask
`status` and `agent`; its lock screen runs `lock --screen`; its install runs
`extension-server`; its doctor reads `status` and checks the session file's
path and mode; and its `bitwarden.sh lock-on` reads `lock-on.txt` of the
package installed, under `/usr/share/jayos-bitwarden/contract/`, to know
whether the setting the shell hands on is one that package keeps. It builds
this package with a recipe of its own, from another repository. These files
are what the two sides agree on, in a form each side can test against
without the other's code. JayOS vendors a copy of this directory, records the
release it came from and each file's sha256, and holds its side to the copy
-- a release's copy, since JayOS builds the release its recipe pins and
vendors the same one (`docs/RELEASES.md`).

| File | What it is | Made by |
|---|---|---|
| `VERSION` | The schema of the files below: 1. A reader refuses a newer one. | hand |
| `verbs.txt` | The verbs of `jayos-bitwarden`, in its dispatch's order. JayOS may run these and no others. | generated |
| `status-keys.txt` | The keys of the objects `status`, `login`, `apikey`, `server`, `logout`, `unlock` and `lock` print. JayOS may read these and no others. | generated |
| `item-keys.txt` | The keys of each item in the array `list` prints. JayOS may read these and no others. | generated |
| `agent-keys.txt` | The keys of the object `agent` prints. JayOS may read these and no others. | generated |
| `item-detail-keys.txt` | The keys of the object `item` prints, as paths -- `login.username`, `fields[].name` -- in its order: `login`, `card`, `identity` and `sshKey` and the keys under each only for an item of that kind. JayOS may read these and no others. | generated |
| `totp-keys.txt` | The keys of the object `totp-now` prints. JayOS may read these and no others. | generated |
| `sm-status-keys.txt` | The keys of the object `sm-status`, `sm-token` and `sm-forget` print. JayOS may read these and no others. | generated |
| `sm-item-keys.txt` | The keys of each secret in the array `sm-list` prints, never a value. JayOS may read these and no others. | generated |
| `runtime.txt` | What the command reads and writes: the variables it reads, `BW_SM_SERVER` among them from 1.3.0, the session and the SSH keys' public halves under the runtime directory, the session kept under the person's state directory under `never`, the browser extension's managed-storage file, `authorized_keys` and gcr's agent socket, with the keyring item the Secrets Manager's token is kept in said in its header. JayOS's doctor checks the session's path and mode there, and its `bitwarden.sh` wipes a session left there when this package is not installed. | generated |
| `lock-on.txt` | The words `BW_LOCK_ON` takes, the first the default, which any other word is read as. JayOS may hand these and no others, and reads the installed package's copy to know which it keeps: a package with no `lock-on.txt`, 1.0.0, keeps `idle`, `screen` and `restart`. | generated |
| `steps.txt` | The verbs of `packaging/steps.sh` and their arguments: everything JayOS's recipe calls. | generated |
| `files.txt` | Every path the package installs, relative to `/`. JayOS reads it for where the command is; `tests/shell/test-packaging.sh` holds `steps.sh package` to it exactly, both ways. | hand |

## What else JayOS may rely on

No list carries these, so they are said here, and `tests/shell/test-cli.sh`
runs each of them:

- `state` is `unlocked`, `locked`, `unauthenticated`, `missing` or `unknown`,
  or, from `status` alone, another word `bw status` says, passed through as
  bw said it. `installed` is `false` with `missing` alone.
- With no `bw`, `status`, `login`, `apikey`, `server`, `logout` and `unlock`
  answer
  `{"installed":false,"state":"missing","message":"The Bitwarden CLI (bw) is not installed."}`;
  `lock` still answers `{"installed":true,"state":"locked"}`; `list` answers
  `[]`; `item`, `copy`, `reveal`, `totp`, `totp-now`, `sync`, `archive`,
  `unarchive`, `delete`, `edit`, `create`, `ssh-add`, `ssh-create`,
  `ssh-import` and `generate` exit 1 and say nothing; and `ssh-remove`,
  `agent` and `version` need no `bw`, nor do the `sm-` verbs, which ask it
  only for the server where `BW_SM_SERVER` names none.
- `message` is there where something is to be said, and `reason` comes from
  `login` alone: `choose` where the account has several two-step methods and
  none was named, `twofactor` where a code is needed.
- The verbs that answer in JSON exit 0 whatever they say, and `list` answers
  `[]` with no session. The others print one line on stdout and exit 0 having
  done what they say -- `<field> copied`, a TOTP code, `synced`, `archived`,
  `unarchived`, `deleted`, `added`, `removed` -- and otherwise exit 1 with the reason on
  stderr, but for `totp`, which exits with bw's own status, saying nothing,
  where bw gives no code. `extension-server` says what it did in its one line
  on stdout either way, and exits 1 where it could do nothing. An unknown verb
  is the usage on stderr, and 1.
- The verbs 1.3.0 added answer as `copy` does, on stdout and 0 having done
  what they say, or with a sentence on stderr and 1, but for `sm-status`,
  which always answers, 0. Their answers: `item` one line of JSON, with
  `item-detail-keys.txt`'s keys, a hidden field's `value` `null` and no
  secret in it; `reveal` and `sm-reveal` the one value and a newline after
  it, which a reader takes off; `totp-now` `totp-keys.txt`'s object, the code
  a string of digits, or of Steam's letters, and `period`, `remaining` and
  `digits` numbers; `edit`, `create` and `sm-edit` `{"id":"<id>"}`;
  `ssh-create` and `ssh-import` `{"id","publicKey","fingerprint"}`;
  `generate` the password and a newline, or with `--copy` `{"copied":true}`,
  as `sm-copy` answers; `sm-status`, `sm-token` and `sm-forget`
  `sm-status-keys.txt`'s object; `sm-projects` an array of `{"id","name"}`;
  `sm-list` an array of `sm-item-keys.txt`'s objects; and `sm-delete`
  `{"deleted":true}`.
- An id is a UUID's letters, digits and dashes, starting with a letter or a
  digit, or the verb answers its usage, and 1, before `bw` or `bws` runs:
  every verb 1.3.0 added, and `archive`, `unarchive`, `delete`, `ssh-add` and
  `ssh-remove`, which from 1.3.0 refuse an id starting with a dash too. A
  locked vault is `The vault has locked, so unlock it to go on.` on stderr,
  and 1, with nothing run, for every verb that reads an item; `generate`
  needs no unlock.
- `edit` takes `name`, `notes`, `favorite`, `login`'s `username`,
  `password`, `totp` and `uris`, `card`'s `cardholderName`, `brand`,
  `expMonth`, `expYear`, `number` and `code`, `identity`'s keys as `item`
  shows them, and `fields`; a key given is set, `""` clearing it, and one not
  given kept. `fields`, where given, is the item's fields whole, each
  `{"name","type","value"}`: a hidden field, type 1, with a `null` value keeps
  its own, the nth of a name the nth's, and a linked field, type 3, is kept as
  it is. `create` takes the same, with `type`, `login`, `note`, `card` or
  `identity`, and `folderId`. A key a kind does not have, or any other key, is
  refused.
- Every `sm-` verb but `sm-status` and `sm-forget` answers
  `bws is not installed.` with no `bws`, and every one but those and
  `sm-token` answers
  `There is no Secrets Manager access token kept here, so give one first.`
  with none kept, or a sentence naming libsecret with no `secret-tool`, each
  on stderr, and 1. `sm-create` and `sm-edit` need no `bws`: they hand the
  request, value and all, to the package's own `jayos-bitwarden-sm` on its
  stdin (`docs/BITWARDEN.md`, *Secrets Manager*), and say
  `This package's Secrets Manager helper, jayos-bitwarden-sm, is missing, so
  install jayos-bitwarden again.` where it is not beside the command.
- The settings come from the environment alone: `BW_IDLE_LOCK`, 900, and
  `BW_CLIPBOARD_SECONDS`, 30, each in seconds, a value that is not `^[0-9]+$`
  meaning the default; and `BW_LOCK_ON`, when the vault locks by itself:
  `idle`, after `BW_IDLE_LOCK` unused and when the screen locks; `screen`,
  only when the screen locks; `restart`, only when the runtime directory
  goes; `never`, only at `lock` or `logout`, the session kept on the disk;
  any other value `idle`. From 1.3.0, `BW_SM_SERVER`, the server the `sm-`
  verbs hand `bws`, where it is an `http` or `https` address, else the
  vault's own as `bw config server` says it, Bitwarden's US cloud being none;
  `sm-status` says which. Nothing reads `settings.json`.
- `lock` locks under every setting: the session key wiped, wherever it is
  kept, and the SSH keys the vault loaded taken out of the agent. `lock
  --screen` is the screen locking, and does the same but under `restart` and
  `never`, where it changes nothing and answers `unlocked`, or `locked` where
  there was no session. An idle expiry wipes the key alone: the SSH keys stay
  in the agent until a lock or `logout`, and `ssh-add` loads them with no
  lifetime.
- `version` prints the package's version, `MAJOR.MINOR.PATCH`, and makes
  nothing.
- The session is `$RUN/bitwarden/session`, mode 0600, in directories of mode
  0700: two lines, the time it expires in seconds since the epoch, then the
  key. Under `never` it is `$STATE/quickshell/bitwarden/session` in its place,
  `$STATE` being `$XDG_STATE_HOME` or `~/.local/state`, with the same lines
  and modes. Every verb but `version` moves a session `$RUN` holds there under
  `never`, and wipes one kept there under any other setting, so a change of
  the setting takes effect at the next verb, `status` among them.

The generated files are made by `tools/contract.sh`, which reads the code
rather than describing it, and which fails when any of them differs from
what the code now says (`tools/check.sh` runs it). After an intended change:

    tools/contract.sh --write

then commit the result, make a release, and pin it in JayOS
(`tools/package-release.sh jayos-bitwarden <version>` there).

The `.txt` files carry a header of `#` lines; a reader skips them.
