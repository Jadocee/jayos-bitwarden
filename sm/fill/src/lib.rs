//! jayos-bitwarden-fill: one login of a vault written into the one sign-in a
//! person pressed for, in Firefox or Zen.
//!
//! The shell starts it, through jayos-bitwarden's `fill-helper`, where the
//! person turned the feature on, and it lives as long as the shell's pipe to
//! it. A chosen browser is started with this program's socket in the place of
//! the accessibility bus, so that it talks to this and to nobody else
//! (door.rs, browser.rs). What is on show is asked of the browser and of
//! Hyprland, never of the page (look.rs, desktop.rs); whose login it is, the
//! vault's own addresses say (site.rs); and a press, which only a person
//! makes, is what writes one (mind.rs), got from the vault for it (fetch.rs)
//! and held in locked memory for as long as that takes (secret.rs).
//!
//! NOTHING OF A SITE, A LOGIN OR A FILL is written down: not in a file, not
//! on stderr, not where the program ends in a panic. It has nothing to say but
//! to the shell, on the one pipe (talk.rs).

pub mod browser;
pub mod desktop;
pub mod door;
pub mod fetch;
pub mod look;
pub mod mind;
pub mod secret;
pub mod site;
pub mod talk;
pub mod wire;

/// What a test has in the place of one thing of the system's, in a build made
/// for tests and in no other: a browser that is none, and the public suffix
/// list where there is none.
#[cfg(debug_assertions)]
pub fn in_place_of(what: &str) -> Option<String> {
    std::env::var(format!("JAYOS_FILL_{what}")).ok()
}

#[cfg(not(debug_assertions))]
pub fn in_place_of(_: &str) -> Option<String> {
    None
}
