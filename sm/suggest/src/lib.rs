//! Which of a vault's items belong to the window a person came from.
//!
//! A SUGGESTION ORDERS A LIST AND DOES NOTHING ELSE. This says which items
//! come first and why, and how far the reason can be trusted; it copies,
//! opens and fills nothing, and it is given no secret: an item is an id and
//! its addresses.
//!
//! WHICH SITE A BROWSER'S TAB IS ON, FROM THE BEST SOURCE THERE IS:
//!
//!   accessibility  the browser's own answer now, over the accessibility bus,
//!                  of the document in the window in front (atspi.rs). Only
//!                  where something has turned accessibility on already: this
//!                  never does, and never starts it. The one source that can
//!                  be *sure*: it is where every window the browser has is on
//!                  one site, and where they are on more they are told apart
//!                  by their titles, so it is not.
//!   browser        the browser's own files, Firefox's and its relatives'
//!                  (firefox.rs): the record of its tabs and its history. The
//!                  browser writes them, not the page, but they do not say
//!                  which page is in front, so it is found by the window's
//!                  title. So it is believed only where every page it could be
//!                  is on one site; and it is still not sure.
//!   title          an address the window's title says (title.rs). The page
//!                  writes its title, so this is its own word for itself: said
//!                  in as many words, and never learned from. Not asked where
//!                  a better one knows the title for more than one site's, or
//!                  for a page's that is on none.
//!
//! ONLY A SURE ONE MAY LEAVE A ROW CHOSEN. The caller draws the others with
//! their reason and chooses nothing, so that no key pressed out of habit
//! copies a password because of what a page called itself.
//!
//! AN ITEM BELONGS TO A SITE BY BITWARDEN'S OWN RULES (uri.rs): its addresses,
//! each with the way it is to be matched, the site's registrable domain by the
//! public suffix list, and the domains Bitwarden holds equal. Never by a word
//! in a name. One rule is stricter than Bitwarden's: an address saved as
//! `https` is not matched by a page that came over `http`.
//!
//! AN APPLICATION IS THE PROGRAM ITS WINDOW'S PROCESS RUNS (program.rs), not
//! the class the window gives itself, which any window may give. Nothing in a
//! vault names a program, so what is first there is the item last copied over
//! it.
//!
//! A TITLE THAT NAMES A SITE THE TAB IS NOT ON is what a page dressed as
//! another's sign-in has. No item is suggested for it, and the answer names
//! both, `name` the site the tab is on and `titleNames` the one its title
//! does, for the caller to say so.

pub mod atspi;
pub mod dbus;
pub mod equal;
pub mod firefox;
pub mod history;
#[cfg(test)]
mod made;
pub mod program;
pub mod record;
pub mod rule;
pub mod suffix;
pub mod title;
pub mod uri;
