# Releases

A jayos-bitwarden release is a signed tag, `vMAJOR.MINOR.PATCH`, on `main`,
whose `VERSION` file says `MAJOR.MINOR.PATCH` -- and the checkout recipe's
`pkgver` and the command's `VERSION_TEXT`, which `jayos-bitwarden version`
prints, say the same, which `tests/shell/test-packaging.sh` holds. JayOS
builds a release and nothing else: its recipe, `pkgbuilds/jayos-bitwarden/PKGBUILD`
there, pins one by tag and by commit, and its suites hold its `bitwarden.sh`,
its vault popup, its Bitwarden page, its lock screen and its doctor to the
same release's `contract/`, which it vendors. A recipe that built whatever
`main` held at the moment of the build would let two machines a day apart hold
two packages under one version, and JayOS's copy of the contract name a commit
`main` had moved past. The scripts here are jayos-todoist's with the name
changed, so one key and one habit sign every jayos-* release.

## Making one

On `main`, up to date with origin, with `VERSION`, `packaging/arch/PKGBUILD`
and the command's `VERSION_TEXT` raised to the version to release and that
commit pushed:

    tools/release.sh            # a dry run: the version, and every refusal
    tools/release.sh --apply    # the signed tag, checked and pushed

It refuses a branch other than `main`, a `main` that is not `origin/main`,
changes to tracked files, a `VERSION` that is not `MAJOR.MINOR.PATCH` or not
newer than the newest release, a commit already released, a commit whose
`tools/check.sh` does not pass -- run in a worktree of the commit itself,
since this repository has no CI and that check is the gate a release stands
on -- signing that is not SSH, no signing key, and a
`.github/allowed_signers` on `origin/main` with no key in it. The releases it
counts are origin's tags, not the clone's: a tag made in a clone and never
pushed is no release. After the tag is made it is verified against
`origin/main`'s `.github/allowed_signers`, as the workflow will verify it, and
a tag that fails is deleted before anything is pushed.

`.github/workflows/release.yml` runs on the pushed tag. It holds no key and
makes no tag: `tools/publish-release.sh verify` asks again that the tag is
annotated, signed by a key `origin/main`'s `.github/allowed_signers` lists --
`main`'s, never the tag's own tree's, so a tag cannot bring the key that
signs it -- on `main`, and that `VERSION` at the tag is its version;
`tools/check.sh` runs at the tag; `notes` writes the release's notes, the
commits since the release before it, counting only tags that verify as
releases; and `publish` makes the GitHub release with them.

It runs in two jobs. `check`, whose token can only read, verifies the tag
and runs `tools/check.sh`; then `publish`, which needs it and is the one job
that can write, checks the tag out afresh, verifies it again, and writes the
notes and the release. `tools/check.sh` runs every script the suites start,
and a job that held the write token would hand it to each of them: a hosted
runner's passwordless sudo can read a job's token out of the runner's memory.
`tests/shell/test-release.sh` holds each job's token and the order.

Before the check, the workflow installs jq and openssh-client from Ubuntu's
archive, which the command and its suites need, and ShellCheck, which
`tools/check.sh` holds every script to. ShellCheck takes
`--extended-analysis=false` from 0.10.0, and Ubuntu 24.04's archive carries
0.9.0, so the workflow takes ShellCheck's own archive from its GitHub release
instead, at its newest, 0.12.0, held to the sha256 that archive has there: a
different archive under that address stops the release there. 0.11.0 was
pinned before; the scripts were brought to what 0.12.0 newly warns of, a
`cp -r` and a `grep -q` at the end of a pipeline under pipefail, read from
its release. 0.12.0 ran over them in the release workflow for v1.0.0, and
over 1.1.0's and 1.3.0's in an Arch container, each clean.
Without ShellCheck at all, `tools/check.sh` lists it as not exercised; with
one too old for the option, the check could not run, and exits 2.

Then, in JayOS, `tools/package-release.sh jayos-bitwarden <version> --apply`
pins the release: it fetches the tag, verifies it against JayOS's own
`.github/allowed_signers`, writes its version and commit into the recipe, and
vendors its `contract/` into `tools/fixtures/jayos-bitwarden-contract/` there,
with their sums. That is a change to JayOS, made and committed there, and its
suites say whether the release still fits.

## The key

`.github/allowed_signers` holds the public half of the release key that
JayOS's and the other jayos-* packages' files hold, one line in ssh-keygen's
ALLOWED SIGNERS format with `namespaces="git"`. The clone that signs needs
`git config gpg.format ssh` and
`git config user.signingkey <the public key's file>`.

For each release: raise `VERSION` (and the checkout recipe's `pkgver` and the
command's `VERSION_TEXT` with it), merge to `main`, then `tools/release.sh`,
then `tools/release.sh --apply`, then JayOS's
`tools/package-release.sh jayos-bitwarden <version> --apply`.

The first was 1.0.0: the vault's verbs as they left JayOS, with the settings
taken from the environment and `version` added, which JayOS's recipe pins.
1.1.0 adds `BW_LOCK_ON=never`, with `contract/lock-on.txt` to say so, and
lays a pasted SSH key out as `ssh-keygen` writes one before the agent reads
it. A minor release: the contract's files keep their schema, `VERSION` 1, and
JayOS reads a package with no `lock-on.txt` as 1.0.0, which keeps `idle`,
`screen` and `restart`. 1.2.0 adds `delete`, an item into the vault's trash
through `bw delete item`, which JayOS's vault popup offers only where the
installed package's `contract/verbs.txt` names it, and asks `bw` for the
vault's and the archive's lists at once. A minor release again: a verb more,
the contract's schema the same. 1.3.0 adds what JayOS's item editor, its SSH
page and its Secrets Manager page run: `item`, an item without its secrets;
`reveal`, the one secret a person asked to see; `copy <id> field:<name>`;
`totp-now`, a code with its period and the seconds it has left; `edit` and
`create`, through `bw encode` and `bw edit item` or `bw create item` on their
stdin; `ssh-create` and `ssh-import`, a key made or read by `ssh-keygen`;
`generate`; and the `sm-` verbs, through Bitwarden's `bws`, the access token
kept by `secret-tool`. `contract/item-detail-keys.txt`, `totp-keys.txt`,
`sm-status-keys.txt` and `sm-item-keys.txt` list their answers' keys, and
`runtime.txt` names `BW_SM_SERVER`. `sm-create` and `sm-edit` go through the
package's own `jayos-bitwarden-sm`, Rust built on Bitwarden's GPL SDK crates,
which takes the value on its stdin where `bws` takes it only as an argument,
so the package is built for `x86_64` and `aarch64`, makes with cargo, and is
licensed MIT and GPL-3.0-only; and an
id that starts with a dash is refused by every verb that takes an id the way
`archive` does, theirs among them. `bws` and libsecret join optdepends, and
openssh's says ssh-keygen. A minor release once more: verbs and contract
files more, the schema the same, and 1.2.0's answers as they were but for
three: `copy`'s sentence for a field it does not know, which names
`field:<name>` too, the usage, which names the new verbs, and an id with a
dash in front, now refused. 1.4.0 adds a PIN and a face: `pin-set`,
`pin-clear`, `unlock --pin`, `unlock --face`, `face-on`, `face-off` and
`lock --master`, a soft lock where either can open the vault again, the four
keys `pinSet`, `pin`, `pinTries` and `face` after every status-shaped
answer's, and `BW_PIN_AFTER_RESTART`, `BW_FACE` and `BW_FACE_SERVICE`,
through a second helper of the package's own, `jayos-bitwarden-unlock`,
Rust in `sm/unlock/` beside the first, which links PAM, so that pam joins
depends; and folders, organisations' collections, the trash, attachments and
Send, from `folders` to `send-receive`, with `contract/folder-keys.txt`,
`organization-keys.txt`, `collection-keys.txt`, `send-keys.txt`,
`trash-keys.txt`, `send-made-keys.txt` and `send-received-keys.txt`, and
`organizationId`, `collectionIds` and `attachments` added to `list`'s and
`item`'s answers. A minor release again: the schema the same, and 1.3.0's
answers as they were but for the keys added at their ends, a lock that skips
`bw lock` where a PIN or a face is armed, and `delete` refusing a word after
the id other than `--permanent`. JayOS reads the installed package's
`contract/verbs.txt` to know what it may offer, so that a 1.3.0 still
installed hides the new verbs rather than failing them. 1.5.0 works
offline: a verb that needs the server says at once where it cannot be
reached, before `bw` changes anything, `status` says so in `offline`,
`pendingKeys` and `offlineKey` after its `server`, and an SSH key made
offline is held sealed until it is uploaded, through `ssh-discard`,
`offline-upload`, `offline-key-forget` and `offline-key-rotate`, with
`pending` at the end of `list`'s and `trash`'s rows, `BW_OFFLINE_KEYS`, and
curl in depends. A minor release, the schema the same.

1.6.0 adds `suggest`, which says which items belong to the window a person
came from: a site by what the browser says of its tab, or by the browser's
own files, or last by a title that is the page's own words, and an item by
Bitwarden's own rules for its addresses, or by where it was copied before.
It is a third helper of the package's own, `jayos-bitwarden-suggest`, Rust in
`sm/suggest/` beside the others, reached with everything it is told on its
stdin, with `contract/suggest-ask-keys.txt`, `suggest-keys.txt` and
`suggest-words.txt` for what it is asked and answers, and
`publicsuffix-list` joins depends for the list that says which part of a host
is a site of its own. `list`'s and `trash`'s rows end in `uris`, every address
an item has and how each is to be matched, with a name and password somebody
wrote into one left out. `status --early` prints a line before `bw` is
started, whether the vault is open and which ways in there are, told from
its answer by `early`. And every `bw` ends with its answer, which it waited
up to two seconds past, by `bw-ends.cjs`, one file handed to node in
`NODE_OPTIONS`. A minor release: a verb, a line that only `--early` prints,
a key at the end of a row, and the variables `runtime.txt` names, with the
schema the same and 1.5.0's answers as they were but for `uris`. JayOS asks
`suggest` only where the installed package's `contract/verbs.txt` names it,
and asks every package with `--early`, which an older one reads past.

1.7.0 fills a sign-in. `fill-helper` gives way to a fourth helper of the
package's own, `jayos-bitwarden-fill`, Rust in `sm/fill/` beside the others,
which writes a login into the one sign-in a person pressed for in Firefox or
Zen, over an accessibility bus of its own that those two alone are let on to.
`fill-greeting` is the address a browser is given for it, `fill-login` how it
is handed the login, and `contract/fill-ask-keys.txt`, `fill-keys.txt` and
`fill-words.txt` are what passes on its pipe. An item marked *Master password
re-prompt* in any of Bitwarden's apps asks here too: each verb
`contract/reprompt.txt` names refuses it with 3 until it is given `--master`
and the master password on stdin, and with 4 where that is wrong, and
`reprompt` ends `list`'s and `trash`'s rows and is among `item`'s keys.
`unlock` says that a master password is wrong where `bw` 2026.2.0 says only
which of its keys it could not open, and hands it to `bw` down a pipe and not
in its environment, and none of `bw`'s own switches there reaches it any more, a
`BW_SESSION` among them. And `login` and `apikey` fetch the vault where `bw`
signed in and left it empty, as it does now and then. A minor release: three
verbs, two statuses and a key at the end of a row, with the schema the same. The
one answer that changes is a marked item's, which 1.6.0 handed out as any
other's.

## What has run, and what has only been read

Run, on Ubuntu 24.04, a container that is not Arch:
`tests/shell/test-packaging.sh`, with `steps.sh package` into a scratch
directory, `build`, `fetch` and `check` over scratch trees, the checkout
recipe's functions against a stand-in `steps.sh`, and every verb with nothing
on PATH but the recipe's packages' commands; `tests/shell/test-cli.sh` over
the command; `tests/shell/test-release.sh`, which makes scratch repositories
with git and keys with ssh-keygen; `tests/shell/test-check.sh`, the check's
own list of scripts and its ShellCheck step; and `tools/check.sh` over the
whole, ShellCheck 0.11.0 among it, the archive the workflow pinned then.

Run on GitHub: the release workflow for v1.0.0 and for v1.1.0, each of which
verified the tag, passed `tools/check.sh` and published the release.

For 1.4.0, again on Ubuntu 24.04, `tools/check.sh` over the whole, with
ShellCheck at warning run from an Arch container, ShellCheck 0.12.0, and the
unlock helper's PAM conversation run against that container's Linux-PAM 1.7.3,
`pam_howdy.so` stood in by its `pam_permit.so` and `pam_deny.so`.

For 1.5.0, again on Ubuntu 24.04, with Rust 1.100.1: `cargo test`,
`cargo fmt --check` and `cargo clippy -D warnings` over `sm/`,
`tests/shell/test-cli.sh` with its offline cases against a stand-in curl and
the real unlock helper, `tests/shell/test-packaging.sh`,
`tests/shell/test-check.sh` and `tests/shell/test-release.sh`, and
`tools/contract.sh`; ShellCheck 0.11.0 at warning over every script, in an
Arch container.

For 1.6.0, again on Ubuntu 24.04, with Rust 1.100.1: `tools/check.sh` over the
whole, its helpers' tests in the debug and the release profile among it;
ShellCheck 0.11.0 at warning over every script, and
`tests/shell/test-check.sh` with it, in an Arch container. `suggest` was run
there too, over the accessibility bus and over the browsers' own files,
against Firefox 161.0.1, Zen 1.28 and Chromium 158 under a compositor with no
screen, on sites made up for it; and its rule for an address was held to
`bw list items --url` from bw 2026.2.0, over 2,706 pairs of a host and a saved
address, of which it answered 2,691 as `bw` did: thirteen are a saved `https`
address on an `http` page and two a host in its own script, both refused here
on purpose. `bw-ends.cjs` was run under that `bw` and node 22, signed in to a
server written for the test, on this machine and with no network. None of it
was sent to a Bitwarden server.

For 1.7.0, again on Ubuntu 24.04, with Rust 1.100.1: `tools/check.sh` over the
whole; ShellCheck 0.12.0 at warning over every script, and
`tests/shell/test-check.sh` with it, in an Arch container. The helper that
fills was run there over Firefox 161.0.1 and Zen 1.28, alone and then under
JayOS's shell, on sites made up for it and with `bw` 2026.2.0 signed in to the
server written for the test. That `bw` also checked the master password for an
item that asks for it, and refused a wrong one, with each of its own switches in
the environment as with none of them; and of forty-two sign-ins it left nine
without the vault, every one of which listed its items as `login` answered. None
of it was sent to a Bitwarden server. Not tagged: nothing has published it.

Read, not run: makepkg over either recipe; pacman installing what it makes;
and the workflow over any tag since v1.1.0.
