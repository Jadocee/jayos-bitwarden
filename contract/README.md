# The contract with JayOS

JayOS's shell runs this package's command from `/usr/bin`. Its `bitwarden.sh`
hands every verb but `browser-passwords` to `/usr/bin/jayos-bitwarden`, with
`BW_IDLE_LOCK`, `BW_CLIPBOARD_SECONDS` and `BW_LOCK_ON` exported from the
shell's settings, from 1.3.0 `BW_SM_SERVER` where they name a Secrets
Manager server, from 1.4.0 `BW_PIN_AFTER_RESTART`, `BW_FACE` and
`BW_FACE_SERVICE`, and from 1.5.0 `BW_OFFLINE_KEYS`: its vault popup signs in, unlocks, lists, copies, archives,
deletes and loads SSH keys through it, from 1.3.0 views, reveals, edits
and makes items, makes and imports SSH keys, generates passwords and reaches
Secrets Manager, and from 1.4.0 unlocks with a PIN or a face, keeps folders,
organisations' collections, the trash and attachments, and makes, shares and
opens Sends, from 1.5.0 says when the server cannot be reached, holds
SSH keys made offline and uploads them, from 1.6.0 asks which items
belong to the window in front, and from 1.7.0 keeps the helper that fills a
sign-in running while the person has that turned on; its control room's
Bitwarden page and its setup wizard ask `status` and `agent`; its lock screen
runs `lock --screen`; what starts a browser asks `fill-greeting` first; its
install runs `extension-server`; its doctor reads `status` and checks the session file's
path and mode; and its `bitwarden.sh lock-on` reads `lock-on.txt` of the
package installed, under `/usr/share/jayos-bitwarden/contract/`, to know
whether the setting the shell hands on is one that package keeps, and its
`contract/verbs.txt`, to know which verbs it may offer, so that a 1.3.0
still installed hides 1.4.0's rather than failing them. It builds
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
| `status-keys.txt` | The keys of the objects `status`, `login`, `apikey`, `server`, `logout`, `unlock`, `lock`, and from 1.4.0 `pin-set`, `pin-clear`, `face-on` and `face-off`, print: `pinSet`, `pin`, `pinTries` and `face` last, from 1.4.0, `offline`, `pendingKeys` and `offlineKey` after status's `server`, from 1.5.0, and `early` and `open`, on the first line of `status --early` alone, from 1.6.0. JayOS may read these and no others. | generated |
| `item-keys.txt` | The keys of each item in the array `list` prints, `organizationId`, `collectionIds` and `attachments`, from 1.4.0, `pending`, from 1.5.0, `uris`, from 1.6.0, and `reprompt` last, from 1.7.0. JayOS may read these and no others. | generated |
| `trash-keys.txt` | From 1.4.0: the keys of each item in the array `trash` prints, `list`'s, `pending` among them from 1.5.0, `uris` from 1.6.0 and `reprompt` from 1.7.0, and then `deletedDate`. JayOS may read these and no others. | generated |
| `agent-keys.txt` | The keys of the object `agent` prints. JayOS may read these and no others. | generated |
| `item-detail-keys.txt` | The keys of the object `item` prints, as paths -- `login.username`, `fields[].name` -- in its order: `login`, `card`, `identity` and `sshKey` and the keys under each only for an item of that kind, and `reprompt` for every one from 1.7.0. JayOS may read these and no others. | generated |
| `totp-keys.txt` | The keys of the object `totp-now` prints. JayOS may read these and no others. | generated |
| `folder-keys.txt` | From 1.4.0: the keys of each folder in the array `folders` prints. JayOS may read these and no others. | generated |
| `organization-keys.txt` | From 1.4.0: the keys of each organisation in the array `organizations` prints. JayOS may read these and no others. | generated |
| `collection-keys.txt` | From 1.4.0: the keys of each collection in the array `collections` prints. JayOS may read these and no others. | generated |
| `send-keys.txt` | From 1.4.0: the keys of each Send in the array `sends` prints, never its text or its password. JayOS may read these and no others. | generated |
| `send-made-keys.txt` | From 1.4.0: the keys of the object `send-create` prints, which `send-edit` and `send-remove-password` print too. JayOS may read these and no others. | generated |
| `send-received-keys.txt` | From 1.4.0: every key of the objects `send-receive` prints, whichever it answers -- `{needsPassword}`, `{type, text}` or `{type, fileName, path}`. JayOS may read these and no others. | generated |
| `suggest-ask-keys.txt` | From 1.6.0: the keys of the object `suggest` reads on stdin, as paths. `window` and each item's `id` are needed, and the rest may be left out. JayOS may send these, and any other key is passed over. | generated |
| `suggest-keys.txt` | From 1.6.0: the keys of the object `suggest` prints, as paths, in its order. JayOS may read these and no others. | generated |
| `suggest-words.txt` | From 1.6.0: the words `for`, `source` and `why` hold in what `suggest` prints, one a line after its key; `for` and `source` are empty where nothing is known. JayOS words each, and reads one it does not know as nothing said. | generated |
| `fill-ask-keys.txt` | From 1.7.0: the keys of the lines `fill-helper` reads on stdin, a JSON object each, as paths. Any of the first level may be on one line, and each may be left out of any. JayOS may send these and no others: a line with another key, or that is no object, is the last the helper reads, and it ends. | generated |
| `fill-keys.txt` | From 1.7.0: the keys of the lines `fill-helper` prints, a JSON object of one key each, as paths. JayOS may read these and no others. | generated |
| `fill-words.txt` | From 1.7.0: the words in those lines, one a line after the key it is a value of: the browsers, where a press was and what came with it, and how it ended. JayOS words each `fill.why`, and reads one it does not know as a fill that did not come off. | generated |
| `sm-status-keys.txt` | The keys of the object `sm-status`, `sm-token` and `sm-forget` print. JayOS may read these and no others. | generated |
| `sm-item-keys.txt` | The keys of each secret in the array `sm-list` prints, never a value. JayOS may read these and no others. | generated |
| `runtime.txt` | What the command reads and writes: the variables it reads, `BW_SM_SERVER` among them from 1.3.0 and `BW_PIN_AFTER_RESTART`, `BW_FACE`, `BW_FACE_SERVICE` and `XDG_DOWNLOAD_DIR` from 1.4.0, and `NODE_OPTIONS`, handed on to `bw`, and `BITWARDENCLI_APPDATA_DIR` and `XDG_CONFIG_HOME`, where bw's data file is, from 1.6.0, what `suggest`'s helper reads, said in its header, the session and the SSH keys' public halves under the runtime directory, the session kept under the person's state directory under `never`, from 1.4.0 the PIN's record, its count, the sealed session in either place and the mark that bw may hold the vault's key, and Downloads, the browser extension's managed-storage file, `authorized_keys` and gcr's agent socket, with the keyring item the Secrets Manager's token is kept in, from 1.4.0 the kernel keyring's key a face's session is held in, and from 1.7.0 the socket a browser finds the helper that fills at and what that helper reads, said in its header. JayOS's doctor checks the session's path and mode there, and its `bitwarden.sh` wipes a session left there when this package is not installed. | generated |
| `lock-on.txt` | The words `BW_LOCK_ON` takes, the first the default, which any other word is read as. JayOS may hand these and no others, and reads the installed package's copy to know which it keeps: a package with no `lock-on.txt`, 1.0.0, keeps `idle`, `screen` and `restart`. | generated |
| `reprompt.txt` | From 1.7.0: the verbs that hand out something of an item, and refuse one that asks for the master password again unless `--master` is their last word. JayOS may give `--master` to these and no others, and only where the installed package has this file. | generated |
| `steps.txt` | The verbs of `packaging/steps.sh` and their arguments: everything JayOS's recipe calls. | generated |
| `files.txt` | Every path the package installs, relative to `/`, the unlock helper among them from 1.4.0, `bw-ends.cjs` and the suggestion helper from 1.6.0, and `bw-alone.cjs` and the helper that fills from 1.7.0. JayOS reads it for where the command is; `tests/shell/test-packaging.sh` holds `steps.sh package` to it exactly, both ways. | hand |

## What else JayOS may rely on

No list carries these, so they are said here, and `tests/shell/test-cli.sh`
runs each of them:

- `state` is `unlocked`, `locked`, `unauthenticated`, `missing` or `unknown`,
  or, from `status` alone, another word `bw status` says, passed through as
  bw said it. `installed` is `false` with `missing` alone.
- From 1.6.0 `status --early` prints two lines: `{"installed":true,
  "early":true,"open":...}` with the PIN's and the face's four keys, before
  `bw` is started, `open` being whether a session is held; then `status`'s
  own object. A release before it reads no such word and prints that object
  alone, as does a `status --early` with no `bw` or no `jq`, so a caller
  tells the two apart by `early` and needs to ask no version.
- With no `bw`, `status`, `login`, `apikey`, `server`, `logout` and `unlock`
  answer
  `{"installed":false,"state":"missing","message":"The Bitwarden CLI (bw) is not installed."}`;
  `lock` still answers `{"installed":true,"state":"locked"}`; `list` answers
  `[]`; `item`, `copy`, `reveal`, `totp`, `totp-now`, `sync`, `archive`,
  `unarchive`, `delete`, `edit`, `create`, `ssh-add`, `ssh-create`,
  `ssh-import` and `generate` exit 1 and say nothing; and `ssh-remove`,
  `agent`, `suggest`, `fill-helper`, `fill-greeting` and `version` need no
  `bw`, nor do the `sm-` verbs, which ask it only for the server where
  `BW_SM_SERVER` names none; and `fill-login` exits 1 and says nothing.
- `message` is there where something is to be said, and `reason` comes from
  `login`: `choose` where the account has several two-step methods and none
  was named, `twofactor` where a code is needed; and from 1.5.0 from
  `logout`: `held`, where an SSH key made offline is held and nothing was
  forgotten, which `logout --discard-held` wipes first.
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
  every verb 1.3.0 and 1.4.0 added, and `archive`, `unarchive`, `delete`,
  `ssh-add` and `ssh-remove`, which from 1.3.0 refuse an id starting with a
  dash too. A
  locked vault is `The vault has locked, so unlock it to go on.` on stderr,
  and 1, with nothing run, for every verb that reads an item; `generate`
  needs no unlock.
- From 1.4.0, `pinSet`, `pin`, `pinTries` and `face` end every object the
  JSON verbs print where `bw` is installed -- the answer that it is missing
  is the one it always was. `pinSet` is a PIN set; `pin` that it can unlock
  now, a session sealed to it; `pinTries` a number, the wrong PINs left
  before the sealed session is wiped, 5 with none spent; `face` that
  `BW_FACE` is 1 and a face's key is held, so a face can unlock now. A
  package without them, 1.3.0, answers none, read as no PIN and no face.
- `unlock --pin` takes the PIN on stdin and `unlock --face` nothing, and each
  answers as `unlock`: `unlocked`, or `locked` with `message`, and after a
  wrong PIN `pinTries` one fewer. `pin-set` takes a PIN of 4 to 64
  characters on stdin and needs the vault unlocked; `pin-clear`, `face-on`
  (which needs `BW_FACE=1` and the vault unlocked) and `face-off` take
  nothing. Each answers the state, `unlocked` or `locked`, with `message`
  where it did not do what it says. `pin-clear` and `face-off` need no `bw`.
- `lock` and `lock --screen`, where a PIN can unlock or a face's key is held,
  wipe the session and do not run `bw lock`, so that the PIN or the face can
  open the vault again; `lock --master` forgets the sealed session and the
  face's key as well and runs `bw lock`, the PIN's record kept; `logout`
  forgets the record too.
- `BW_PIN_AFTER_RESTART`, `1` or not, keeps the sealed session on the disk
  past a restart, or in the runtime directory, which a restart takes; any
  other value is 0. `BW_FACE`, `1` or not, holds every unlock's key for a
  face, or lets go of one; any other value is 0. `BW_FACE_SERVICE` names the
  PAM service a face is asked of, `quickshell-lock-howdy` where it names
  none. With them, every verb but `version`, `suggest` and `fill-greeting`
  runs `jayos-bitwarden-unlock`, the package's own, from
  `/usr/lib/jayos-bitwarden/`.
- The verbs 1.4.0 added from `trash` to `send-receive` answer as `copy`
  does, on stdout and 0 having done what they say, or with a sentence on
  stderr and 1, and with no `bw` exit 1 and say nothing; each needs the
  vault unlocked but `send-receive`. Their answers: `trash` an array of
  `trash-keys.txt`'s objects, list's with `deletedDate`; `restore` `restored`; `delete <id> --permanent`
  `deleted`, and `delete` with any other word after the id its usage, and 1;
  `move <id> <folder id>` `moved`, `""` for no folder; `folders`,
  `organizations`, `collections [<organization id>]` and `sends` arrays of
  `folder-keys.txt`'s, `organization-keys.txt`'s, `collection-keys.txt`'s and
  `send-keys.txt`'s objects; `folder-create <name>` and `folder-rename <id>
  <name>` `{"id"}`; `folder-delete` `deleted`; `share <id> <organization id>
  <collection id>...` `shared`, and `collections-set <id> <collection
  id>...` `{"id"}`, each with one collection at least; `attachment-add <id>
  <path>` the attachment's `{"id"}`; `attachment-save <id> <attachment id>
  <path>` `saved`, never over a file; `attachment-delete` `deleted`;
  `send-create` and `send-edit <id>`, the Send as JSON on stdin --
  `type` (`text` or `file`), `name`, `text` or `file`, `hidden`,
  `deletionDays` (1 to 31), `expirationDays` (or null), `maxAccessCount` (or
  null), `password`, `hideEmail`, `notes`; a new Send needs `type`, `name`,
  its text or file and `deletionDays`, and an edit keeps what it is not
  given, a file Send's file always -- and `send-remove-password`
  `send-made-keys.txt`'s object, `{"id","accessUrl"}`; `send-text` the text and a newline; `send-delete`
  `deleted`; and `send-receive <url>`, the Send's password on stdin where it
  has one, one of three objects whose keys are `send-received-keys.txt`'s,
  `{"type":"text","text"}`, `{"type":"file","fileName","path"}`
  with the file saved under `$XDG_DOWNLOAD_DIR` or `~/Downloads` and never
  over a file, or `{"needsPassword":true}` where it has a password and none
  was given. `item` also prints `organizationId`, `collectionIds`, and
  `attachments`, each `{"id","fileName","size","sizeName"}`, `size` a number
  of bytes.
- From 1.5.0, OFFLINE (`docs/BITWARDEN.md`, *Offline*). `status` puts
  three keys after its `server`: `offline`, `true` where the server bw is set
  to gave no answer to a probe within three seconds, `false` where it gave
  any, `null` where nobody can tell (no curl); `pendingKeys`, a number, the
  SSH keys held; and `offlineKey`, `none`, `ready` or `changed`. Every verb
  that needs the server -- `login`, `apikey`, `sync`, `archive`,
  `unarchive`, `delete`, `restore`, `edit`, `create`, `move`, the `folder-`
  verbs, `share`, `collections-set`, the `attachment-` verbs, `send-create`,
  `send-edit`, `send-delete`, `send-remove-password`, `send-receive`,
  `offline-upload`, `offline-key-forget` and `offline-key-rotate` -- answers
  offline at once, before bw changes anything, with `The Bitwarden server
  cannot be reached from this computer, so nothing was changed. Try again
  once it is online.` on stderr and 1, or for `login` and `apikey` as the
  message of an `unauthenticated` object; the `sm-` verbs that reach the
  Secrets Manager the same, with their own sentence. Offline, `ssh-create`
  and `ssh-import` hold the key and answer
  `{"id","publicKey","fingerprint","pending":true}`, the id `held-` and 16
  hex digits, and online they answer `"pending":false` after the three. With
  no offline key they refuse in a sentence, and make nothing. A held key is a
  row of `list`'s, after the vault's, with that id and `pending` true, the
  vault's own `pending` false, and `ssh-add`, `ssh-remove` and `copy <held
  id> publickey|fingerprint` take its id. `ssh-discard <held id>` answers
  `discarded`; `offline-upload` `{"uploaded","held"}`, numbers, or a
  sentence and 1 where any stays held; `offline-key-forget` and
  `offline-key-rotate` `forgotten` and `rotated`, each refused while any key
  is held. `sync` uploads the held keys after it syncs, and where one stays
  held says `Synced, but` and why, and 1. `BW_OFFLINE_KEYS`, `1` or not, has
  an unlock that reaches the server make the offline key where there is
  none; any other value is 0.
- From 1.6.0, `suggest` (`docs/BITWARDEN.md`, *Suggestions*). It takes one
  JSON object on stdin with `suggest-ask-keys.txt`'s keys, `window` the
  window in front as the compositor has it, `items` as `list` prints them,
  and `learned` an item's id under each key it was copied for, and answers
  one with `suggest-keys.txt`'s, 0. `for` says what the window is of, a
  `site` or an `app`, or nothing, and `name` its host or its program's name;
  `source` where that is known from. `items` are the ids of those that
  belong to it, the best first, at most 20, and `why` each does. `learn` is
  what a copy made now is to be remembered under, `site:<host[:port]>`,
  `exe:<path>` or `flatpak:<id>`, or empty where it is not to be. `insecure`
  is a page that came over `http`, and `titleNames` the site the window's
  title names and an item is for, while the page is on another that no item
  is for: `items` is empty then. `sure` is whether the window was told from
  the browser's others without its title, which a page writes, or is a
  program's. An answer only orders a list. Nothing may be
  copied, opened or filled because of one, and a row may be left chosen only
  where `sure` is true and `insecure` false. It exits 2, saying where on
  stderr and never what, for what is not that object, and 1 with a sentence
  where the package's `jayos-bitwarden-suggest` is not beside the command.
  It needs no `bw`, no session and no unlock, reads neither the session nor
  anything of a login but what it is handed, and makes, moves and wipes
  nothing. A package without it, 1.5.0, has no `suggest` in its `verbs.txt`.
- `uris`, the last of an item's keys from 1.6.0, is an array of every address
  the item has, each `{"uri","match"}`, `match` Bitwarden's number for how it
  is to be matched, 0 to 5, or `null` for the default; empty for an item with
  none. `uri` is the first of them, as it was.
- From 1.7.0, `reprompt` (`docs/BITWARDEN.md`, *An item that asks for the
  master password again*). It is `true` in `list`'s and `trash`'s rows and in
  `item`'s object for an item marked, in any of Bitwarden's apps, to ask for
  the master password before anything of it is handed out. Each verb of
  `reprompt.txt` refuses such an item with nothing on stdout, `This item asks
  for your master password again.` on stderr and the status 3; and with
  `--master` as its last word reads the master password from the first line of
  stdin, checks it before it asks for the item, and then answers as for any
  other. A wrong one is `That is not the master password for this account.`
  and 4, an empty one 3 as with none, and one that could not be checked a
  sentence and 1. Nothing is remembered, so it is asked for each time, and
  JayOS holds what was typed no longer than the call. `copy` of `username`,
  `publickey` and `fingerprint` never asks. A package without `reprompt.txt`,
  1.6.0, hands such an item out as any other and prints no `reprompt`.
- From 1.7.0, FILLING (`docs/BITWARDEN.md`, *Filling a sign-in*).
  `fill-helper [<command>]` gives way to the helper that fills, which runs
  until its stdin ends, a line of `fill-ask-keys.txt`'s object at a time, or it
  is told to with a signal, 0; it says why on stderr, and 1, where it cannot
  start. `<command>`, the whole path of a program, is what it runs `fill-login`
  of at each press, and this command itself where none is given, so that JayOS
  can name its own `bitwarden.sh` and the settings of the moment go with each.
  It goes by none of the settings below, and leaves a session and what a PIN or
  a face opens where they are, so JayOS starts it with none of them, which each
  `fill-login` would otherwise be given as they were at the start.
  Its socket is `$RUN/bitwarden/fill`, there from the first line with
  `browsers` on, and `{"listening":true}` says that it is. It answers `ping`
  with `pong` and the same number from the thread that greets a browser, so one
  that has said none for three seconds is to be killed: a browser started
  while it hangs would open no window. `offer` is what there is to offer now,
  or `null`, and stands until the next; `offer.focus` is false while the
  focus is in neither of its fields, and then it is drawn nowhere, since a
  press fills only once the focus is back. A popup that takes the keyboard
  does not make it false in Firefox or Zen. `fill` is how a press ended, one
  for each. A press is of the offer that stands, by its number, and one of its
  logins: with `from` `pill`, refused as `soon` in the half second after it
  came up or moved, or `popup`, refused as `changed` where the focus is not in
  a field of it within two seconds of the login's coming; and where `typed` is
  true the next line is the PIN or the master password as it was typed, and is
  nothing else.
- NOTHING BUT A PRESS ON THAT PIPE FILLS. No verb does, nor a file, a signal
  or anything at the socket, and JayOS sends a press for a pointer on its pill
  or a key in its popup and for nothing else, from no IPC call and no
  argument.
- `fill-greeting` prints the address a browser is to be given as
  `AT_SPI_BUS_ADDRESS`, with `GNOME_ACCESSIBILITY=1` beside it, and 0, where a
  helper answers at the socket within a fifth of a second as it would answer a
  browser; else nothing, and 1. It makes nothing. A browser is given that
  address and no other program is: whatever else comes to the socket is let go.
- `fill-login <id> [--pin|--face|--master]` is for that helper, and prints a
  line of JSON, `{"uris":[{"uri","match"}],"username"}`, and after its newline
  the login's password as it is, with nothing after it. What passes between the
  package's own halves is no more of JayOS's to read than that, so JayOS hands
  the verb on and reads none of it. It exits 3 where the item asks for the
  master password and none came with it, 4 where that, the PIN or the face was
  not right, and 1 with a sentence for the rest. A PIN or a face is for a
  person who has every fill ask, and is no answer to an item's own mark.
- A package whose `verbs.txt` has no `fill-helper`, 1.6.0, fills nothing, and
  there is no part of this that JayOS does in its place.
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
  nothing, nor do `suggest` and `fill-greeting`.
- The session is `$RUN/bitwarden/session`, mode 0600, in directories of mode
  0700: two lines, the time it expires in seconds since the epoch, then the
  key. Under `never` it is `$STATE/quickshell/bitwarden/session` in its place,
  `$STATE` being `$XDG_STATE_HOME` or `~/.local/state`, with the same lines
  and modes. Every verb but `version`, `suggest` and `fill-greeting` moves a
  session `$RUN` holds there under `never`, and wipes one kept there under any
  other setting, so a change of the setting takes effect at the next verb,
  `status` among them.

The generated files are made by `tools/contract.sh`, which reads the code
rather than describing it, and which fails when any of them differs from
what the code now says (`tools/check.sh` runs it). After an intended change:

    tools/contract.sh --write

then commit the result, make a release, and pin it in JayOS
(`tools/package-release.sh jayos-bitwarden <version>` there).

The `.txt` files carry a header of `#` lines; a reader skips them.
