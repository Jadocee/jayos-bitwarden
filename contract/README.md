# The contract with JayOS

JayOS's shell runs this package's command from `/usr/bin`. Its `bitwarden.sh`
hands every verb but `browser-passwords` to `/usr/bin/jayos-bitwarden`, with
`BW_IDLE_LOCK`, `BW_CLIPBOARD_SECONDS` and `BW_LOCK_ON` exported from the
shell's settings:
its vault popup signs in, unlocks, lists, copies, archives, deletes and loads SSH keys
through it; its control room's Bitwarden page and its setup wizard ask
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
| `runtime.txt` | What the command reads and writes: the variables it reads, the session and the SSH keys' public halves under the runtime directory, the session kept under the person's state directory under `never`, the browser extension's managed-storage file, `authorized_keys` and gcr's agent socket. JayOS's doctor checks the session's path and mode there, and its `bitwarden.sh` wipes a session left there when this package is not installed. | generated |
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
  `[]`; `copy`, `totp`, `sync`, `archive`, `unarchive`, `delete` and `ssh-add` exit 1
  and say nothing; and `ssh-remove`, `agent` and `version` need no `bw`.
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
- The settings come from the environment alone: `BW_IDLE_LOCK`, 900, and
  `BW_CLIPBOARD_SECONDS`, 30, each in seconds, a value that is not `^[0-9]+$`
  meaning the default; and `BW_LOCK_ON`, when the vault locks by itself:
  `idle`, after `BW_IDLE_LOCK` unused and when the screen locks; `screen`,
  only when the screen locks; `restart`, only when the runtime directory
  goes; `never`, only at `lock` or `logout`, the session kept on the disk;
  any other value `idle`. Nothing reads `settings.json`.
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
