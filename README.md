# jayos-bitwarden

The Bitwarden vault for the JayOS shell. `jayos-bitwarden` is the command the
shell runs for everything its vault popup, its control room's Bitwarden page,
its setup wizard and its lock screen do with a vault, through the Bitwarden
CLI, `bw`: signing in, with the master password and a two-step code or with
the personal API key; unlocking and locking, the session key kept in the
session's runtime directory and locked again after a while unused, at the
screen's lock or at a restart as the shell's setting says, or kept on the disk
where the setting is never to lock it; unlocking again with a PIN, the session
sealed to a key pair the PIN opens, or with a face, the session held in the
kernel's keyring until PAM, through jayos-hello's face service, says it is the
person's, both through this package's second helper, `jayos-bitwarden-unlock`;
the items listed without their secrets, their folders, their organisations'
collections, the trash, and the files attached to them; which of them belong
to the window a person came from, by Bitwarden's own rules for an item's
addresses, through its third helper, `jayos-bitwarden-suggest`, which is told
no secret; a login written into the sign-in a person pressed for, in Firefox
or Zen, into those two fields and nowhere else, through its fourth,
`jayos-bitwarden-fill`, which runs only where the shell was told to have it; a
secret copied to the clipboard, marked so that clipboard history keeps it out,
cleared after a while and scrubbed from cliphist where the mark was not there;
one item shown without its secrets for an edit form, a secret the person asked
to see, and an item edited or made; TOTP codes, sync and the archive; Send, a
text or a file shared through a link, made, changed and opened; an SSH key
made, imported, and loaded into the session's agent until the vault locks; a
password or passphrase generated; Bitwarden Secrets Manager through its own
CLI, `bws`, and a secret made or changed through this package's Secrets
Manager helper, `jayos-bitwarden-sm`, the access token kept in the session's
keyring; and the browser extension's first server. It answers in JSON where
the shell parses the answer, takes its settings from the environment, and
never puts a secret in an argument, its own or another program's, but a Send's
own address, which `bw` takes no other way.

These verbs were JayOS's `bitwarden.sh`, which now hands them here.
`docs/BITWARDEN.md` is the account: each verb, what it asks `bw`, what it
prints, and which of those claims stand on a test and which only on reading
Bitwarden's or another program's code. `docs/RELEASES.md` is how a release is
made, and `contract/README.md` what JayOS may rely on.

## Building

    cd packaging/arch && makepkg -si     # the package, from this checkout
    tools/check.sh                       # everything this repository checks

JayOS builds a release instead, from its own recipe, which pins one by tag
and commit.

## What it needs

- The Bitwarden CLI, `bw`, and wl-clipboard, which the recipe depends on with
  bash, jq, coreutils, sed, grep and gawk, glibc, gcc-libs and ca-certificates
  for the helpers, pam, whose libpam the unlock helper asks for a face, and
  publicsuffix-list, by which the suggestion helper and the one that fills tell
  one site from another; cargo to build them.
- Optionally cliphist, to take a copied secret back out of clipboard history;
  openssh, for `ssh-add`, `ssh-create` and `ssh-import`; systemd, whose user
  manager holds the session's SSH agent where the shell was started without
  it; and for Secrets Manager, `bws`, the AUR's (`bws-bin` provides it too),
  and libsecret's `secret-tool`, which keeps its access token.
- A Bitwarden account, signed in to from the shell's vault popup.
- For a face, jayos-hello and its face-only PAM service, which JayOS's face
  unlock setup writes; for a PIN, nothing more.
- To fill a sign-in, Hyprland, which says which window is in front, a kernel of
  6.5 or later, and Firefox or Zen as the system's packages install them.

## Licence

MIT, as `LICENSE` says. The Secrets Manager's helper, `sm/`, is built with
Bitwarden's SDK crates, which it takes under the GNU GPL, version 3 alone, so
the package is MIT and GPL-3.0-only (`sm/Cargo.toml` says which crates). The
other three, `sm/unlock/`, `sm/suggest/` and `sm/fill/`, take none of them, and
are MIT alone.
