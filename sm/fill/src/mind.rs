//! What there is to offer, and a press seen through to its end.
//!
//! IT ASKS, AND ONLY WHERE A CHOSEN BROWSER IS IN FRONT. When the window in
//! front or its title changes, it looks for a sign-in in the tab on show;
//! once there is one, those few objects alone are asked how they are, four
//! times a second. Going through a page is done again every two seconds at
//! most, and never sooner than a hundred times as long as it last took, so
//! that it has a hundredth of the browser's time and no more on any page.
//! Nothing is asked while another program is in front, or the shell says that
//! nothing is to be offered.
//!
//! AN OFFER IS A NUMBER, a place and which logins, and holds no secret. It
//! stands while everything it was made for does, and ends with the first
//! thing that does not.
//!
//! A PRESS is of one offer and one login of it. Everything is looked at again;
//! the vault is asked for that login; everything is looked at again while it
//! is waited for, and once more in the breath before each thing is written.
//! There is no other way to a fill: nothing that a line, a signal or the time
//! does gets to `write` but through `press`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use jayos_bitwarden_suggest::equal;
use jayos_bitwarden_suggest::suffix::Suffixes;
use jayos_bitwarden_suggest::uri::Near;

use crate::browser::{Browser, Kind};
use crate::desktop::{Front, Hyprland};
use crate::fetch::{Fetch, Login as Given, Not};
use crate::look::{self, Leave, Made, NOTHING, Seen, SignIn, Wrong};
use crate::secret::Secret;
use crate::site::{Page, Site};
use crate::talk::{Ended, From, Line, Login, Offer, Offered, Press, Say, Why};

const WRITES: &str = "org.a11y.atspi.EditableText";

/// How often a sign-in that was found is looked at.
const OFTEN: Duration = Duration::from_millis(250);
/// How often a page is gone through, once it has settled.
const SELDOM: Duration = Duration::from_secs(2);
/// How many times it is gone through sooner than that, as a page is built.
const SETTLING: u32 = 8;
/// What part of a browser's time going through its pages may take.
const SHARE: u32 = 100;
/// How many pages it is remembered of when they were gone through.
const REMEMBERED: usize = 16;
/// The soonest one look follows another, whatever happens on the desktop.
const SOONEST: Duration = Duration::from_millis(50);
/// How long everything has been as it is before there is an offer, and how
/// long an offer has been where it is before it can be pressed.
const STEADY: Duration = Duration::from_millis(500);
/// How long a browser has to answer, as it is looked at and at a press.
const ANSWERING: Duration = Duration::from_secs(1);
/// How long the vault has to give a login.
const GIVING: Duration = Duration::from_secs(30);
/// How long the focus has to be back in the field for a press in the popup,
/// and a field to show what was written.
const COMING_BACK: Duration = Duration::from_secs(2);
const LANDING: Duration = Duration::from_secs(1);
const MOMENT: Duration = Duration::from_millis(20);

pub enum Event {
    Said(Line, Option<Secret>),
    /// Something happened on the desktop.
    Moved,
    Came(Arc<Browser>),
    /// What came of a press's fetch, by its number.
    Fetched(u64, Result<Given, Not>),
}

/// Which browsers the person chose. The door asks it of each that comes, and
/// it is set as the shell's line is read, before any of the rest is seen to.
#[derive(Clone, Default)]
pub struct Chosen(Arc<Mutex<Vec<Kind>>>);

impl Chosen {
    pub fn has(&self, kind: Kind) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).contains(&kind)
    }

    pub fn set(&self, kinds: Vec<Kind>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = kinds;
    }
}

/// What the shell said of the vault.
enum Vault {
    /// Nothing yet.
    Unsaid,
    Locked,
    Open(Vec<Login>),
}

/// The window in front, of a browser that was chosen.
struct Watch {
    browser: Arc<Browser>,
    front: Front,
    /// The sign-in in it, and its documents' addresses.
    found: Option<(SignIn, Vec<String>)>,
    /// When it is to be looked through again, and how often it was.
    next: Instant,
    times: u32,
    /// How the sign-in was at the last look, and since when it has been so.
    since: Option<(Where, Instant)>,
}

/// A page that was gone through, and the soonest it is to be again, whatever
/// its window has been called since.
struct Through {
    browser: u32,
    document: String,
    not_before: Instant,
}

/// Where a sign-in is, down to the pixel.
#[derive(PartialEq, Eq)]
struct Where {
    signin: SignIn,
    pages: Vec<String>,
    window: ([i32; 2], [i32; 2]),
    fields: ([i32; 4], Option<[i32; 4]>),
}

impl Through {
    fn is_of(&self, browser: &Browser, document: &str) -> bool {
        self.browser == browser.number && self.document == document
    }
}

struct Standing {
    offer: Offer,
    made: Made,
    /// Since when the shell has had it with the focus in it, where it is now.
    shown: Option<Instant>,
}

/// A press that is being seen through.
struct Job {
    number: u64,
    offer: u64,
    from: From,
    made: Made,
    browser: Arc<Browser>,
    by: Instant,
    /// Called off with this.
    fetch: Fetch,
}

pub struct Mind {
    pub desktop: Hyprland,
    pub suffixes: Suffixes,
    /// Bitwarden's own data file, for the domains it holds equal.
    pub data: Option<PathBuf>,
    pub command: PathBuf,
    pub chosen: Chosen,
    pub say: Sender<Say>,
    pub tell: Sender<Event>,
    /// Set while a word that something happened is on its way.
    pub moved: Arc<AtomicBool>,
    pub now: Now,
}

/// Everything that changes.
pub struct Now {
    quiet: bool,
    offer_unlock: bool,
    ask_first: bool,
    vault: Vault,
    equal: Vec<Vec<String>>,
    /// The page the vault was opened from, where it is to be said that no
    /// login is for it.
    tell_of: Option<String>,
    browsers: Vec<Arc<Browser>>,
    told_browsers: Vec<Kind>,
    watch: Option<Watch>,
    /// The last few, each once.
    through: VecDeque<Through>,
    standing: Option<Standing>,
    offers: u64,
    jobs: u64,
    job: Option<Job>,
    /// Whether something is being written.
    writing: bool,
    looked: Option<Instant>,
}

impl Default for Now {
    fn default() -> Self {
        Self {
            quiet: true,
            offer_unlock: false,
            ask_first: true,
            vault: Vault::Unsaid,
            equal: Vec::new(),
            tell_of: None,
            browsers: Vec::new(),
            told_browsers: Vec::new(),
            watch: None,
            through: VecDeque::new(),
            standing: None,
            offers: 0,
            jobs: 0,
            job: None,
            writing: false,
            looked: None,
        }
    }
}

impl Mind {
    /// Minds what comes until the program ends.
    pub fn mind(mut self, events: &Receiver<Event>) {
        let mut next = None;
        loop {
            let event = match next {
                None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(when) => {
                    events.recv_timeout(Instant::saturating_duration_since(&when, Instant::now()))
                }
            };
            match event {
                Ok(event) => {
                    self.take(event, events);
                    // And all that waits behind it before another look, which
                    // can be a long one; but each taken from the channel only
                    // as its turn comes. The vault's answer is written from
                    // inside this, after `ready` has taken in everything else
                    // there: a lock that came with that answer and was held
                    // here would be heard once the password was in the page.
                    for event in events.try_iter() {
                        self.take(event, events);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            next = self.look();
        }
    }

    fn tell(&self, what: Say) {
        // The shell's end has gone, and this is about to.
        let _ = self.say.send(what);
    }

    fn end(&self, offer: u64, why: Why, says: String) {
        self.tell(Say::Fill(Ended { offer, why, says }));
    }

    fn take(&mut self, event: Event, events: &Receiver<Event>) {
        match event {
            Event::Said(line, typed) => self.said(line, typed),
            Event::Moved => self.moved.store(false, Ordering::SeqCst),
            Event::Came(browser) => self.now.browsers.push(browser),
            Event::Fetched(number, came) => {
                if self.now.job.as_ref().is_some_and(|job| job.number == number)
                    && let Some(job) = self.now.job.take()
                {
                    self.finish(job, came, events);
                }
            }
        }
    }

    fn said(&mut self, line: Line, typed: Option<Secret>) {
        self.now.offer_unlock = line.offer_unlock.unwrap_or(self.now.offer_unlock);
        self.now.ask_first = line.ask_first.unwrap_or(self.now.ask_first);
        self.now.quiet = line.quiet.unwrap_or(self.now.quiet);
        if line.locked {
            // The addresses go with the lock, as they do in the shell.
            self.now.vault = Vault::Locked;
            self.now.equal = Vec::new();
            self.now.tell_of = None;
        } else if let Some(logins) = line.logins {
            self.now.vault = Vault::Open(logins);
            self.now.equal = self.data.as_deref().map(equal::read).unwrap_or_default();
            if line.tell {
                self.now.tell_of =
                    self.now.standing.as_ref().and_then(|s| s.made.pages.first().cloned());
            }
        }
        if let Some(press) = line.press {
            self.press(press, typed);
        }
    }

    /// Looks at the window in front, says what there is to offer or no
    /// longer, and says when to look again, or not until something happens.
    fn look(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if let Some(looked) = self.now.looked
            && now < looked + SOONEST
        {
            return Some(looked + SOONEST);
        }
        self.now.looked = Some(now);
        self.tell_browsers();
        let next = self.watch();
        if next.is_none() {
            self.now.watch = None;
            self.drop_offer();
        }
        self.see_to_the_job();
        // A press waits for the vault, whatever else there is to look at.
        let job = self.now.job.as_ref().map(|job| job.by.min(now + OFTEN));
        next.into_iter().chain(job).min()
    }

    fn tell_browsers(&mut self) {
        self.now.browsers.retain(|browser| !browser.is_gone());
        let kinds: Vec<Kind> = [Kind::Firefox, Kind::Zen]
            .into_iter()
            .filter(|kind| self.now.browsers.iter().any(|b| b.kind == *kind))
            .collect();
        if kinds != self.now.told_browsers {
            self.now.told_browsers.clone_from(&kinds);
            self.tell(Say::Browsers(kinds));
        }
    }

    /// The chosen browser that is in front, with its window.
    fn in_front(&self) -> Option<(Arc<Browser>, Front)> {
        let front = self.desktop.front()?;
        let browser = self.now.browsers.iter().find(|browser| {
            browser.pid == front.pid && browser.has_joined() && self.chosen.has(browser.kind)
        })?;
        browser.kind.has_ordinary(&front.title).then(|| (browser.clone(), front))
    }

    fn watch(&mut self) -> Option<Instant> {
        let nothing_to_offer = match &self.now.vault {
            Vault::Unsaid => true,
            Vault::Locked => !self.now.offer_unlock,
            Vault::Open(_) => false,
        };
        if self.now.quiet || nothing_to_offer {
            return None;
        }
        // Not one more question where there is no browser to ask it for.
        if self.now.browsers.is_empty() {
            return None;
        }
        let (browser, front) = self.in_front()?;
        let now = Instant::now();
        let watch = match self.now.watch.take() {
            Some(watch)
                if Arc::ptr_eq(&watch.browser, &browser)
                    && watch.front.address == front.address
                    && watch.front.title == front.title =>
            {
                Watch { front, ..watch }
            }
            _ => {
                let (found, since) = (None, None);
                Watch { browser, front, found, next: now, times: 0, since }
            }
        };
        let next = self.look_at(watch);
        Some(next.max(Instant::now() + SOONEST))
    }

    fn look_at(&mut self, mut watch: Watch) -> Instant {
        let whole = Instant::now() >= watch.next;
        let mut seen = self.as_found(&mut watch, whole);
        if watch.found.is_none() && whole {
            watch.found = self.find(&watch);
            seen = self.as_found(&mut watch, false);
        }
        if whole {
            watch.times = watch.times.saturating_add(1);
            let settled = watch.found.is_some() || watch.times > SETTLING;
            watch.next = Instant::now() + if settled { SELDOM } else { OFTEN };
        }
        self.offer(&mut watch, seen);
        // Between two times it is looked through, only what was found is asked.
        let next = if watch.found.is_some() { Instant::now() + OFTEN } else { watch.next };
        self.now.watch = Some(watch);
        next
    }

    /// How the sign-in that was found is now, where there is nothing against
    /// an offer. Where it is another by now it is not the one that was found,
    /// and is looked for again.
    fn as_found(&mut self, watch: &mut Watch, whole: bool) -> Option<Seen> {
        let (signin, pages) = watch.found.as_ref()?;
        let tab = signin.documents.last().cloned().unwrap_or_default();
        let leave = Leave { focus: true, page: !whole || !self.is_due(&watch.browser, &tab) };
        let made = watch.made(signin, pages);
        let began = Instant::now();
        let seen = look::breath(&watch.browser, signin, leave, began + ANSWERING);
        if !leave.page {
            self.went_through(&watch.browser, tab, began);
        }
        let wrong =
            seen.as_ref().map(|seen| seen.wrong(&made, &watch.browser, Some(&watch.front), leave));
        match wrong {
            Some(None) if seen.as_ref().is_some_and(|seen| !seen.has_its_name()) => {
                if let Some((signin, _)) = &mut watch.found {
                    signin.name = None;
                }
                None
            }
            Some(None) => seen,
            Some(Some(wrong)) if wrong.is_for_now() => {
                watch.since = None;
                None
            }
            _ => {
                (watch.found, watch.since, watch.times) = (None, None, 0);
                watch.next = began;
                None
            }
        }
    }

    /// Whether a page may be gone through now, or was too lately.
    fn is_due(&self, browser: &Browser, document: &str) -> bool {
        let last = self.now.through.iter().find(|one| one.is_of(browser, document));
        last.is_none_or(|last| Instant::now() >= last.not_before)
    }

    fn went_through(&mut self, browser: &Browser, document: String, began: Instant) {
        self.now.through.retain(|one| !one.is_of(browser, &document));
        self.now.through.truncate(REMEMBERED - 1);
        let not_before = Instant::now() + began.elapsed() * SHARE;
        self.now.through.push_front(Through { browser: browser.number, document, not_before });
    }

    /// The sign-in in the window in front. Where more than one window has its
    /// title, it is the one with the focus in it.
    fn find(&mut self, watch: &Watch) -> Option<(SignIn, Vec<String>)> {
        let browser = &watch.browser;
        let by = Instant::now() + ANSWERING;
        let tabs = look::tabs(browser, &watch.front.title, by)?;
        let several = tabs.len() > 1;
        for tab in tabs {
            let may = Page::at(&tab.address).is_some_and(|page| self.may_be_for(&page));
            if !may || !self.is_due(browser, &tab.document) {
                continue;
            }
            let began = Instant::now();
            let found = look::find(browser, &tab, by);
            self.went_through(browser, tab.document, began);
            let Some((signin, pages)) = found else { continue };
            let leave = Leave { focus: true, page: true };
            let has_focus =
                || look::breath(browser, &signin, leave, by).is_some_and(|s| s.focused().is_some());
            if !several || has_focus() {
                return Some((signin, pages));
            }
        }
        None
    }

    /// Whether going through a page can come to anything: not where the vault
    /// is open and holds nothing for its domain.
    fn may_be_for(&self, page: &Page) -> bool {
        let Vault::Open(logins) = &self.now.vault else { return true };
        if self.now.tell_of.is_some() {
            return true;
        }
        Site::of(page, &self.suffixes, &self.now.equal)
            .is_some_and(|site| logins.iter().any(|login| site.is_home_to(&login.uris)))
    }

    /// The logins for the page at `address`, those that have its very host
    /// before the rest.
    fn logins_for(&self, address: &str) -> Vec<Offered> {
        let Vault::Open(logins) = &self.now.vault else { return Vec::new() };
        let Some(page) = Page::at(address) else { return Vec::new() };
        let Some(site) = Site::of(&page, &self.suffixes, &self.now.equal) else {
            return Vec::new();
        };
        let mut offered: Vec<Offered> = logins
            .iter()
            .filter_map(|login| {
                let own = site.takes(&login.uris)? == Near::Host;
                Some(Offered { id: login.id.clone(), own })
            })
            .collect();
        offered.sort_by_key(|one| !one.own);
        offered
    }

    /// Whether every page around a field is one that may be filled into, and
    /// all of them are on one site.
    fn is_one_site(&self, pages: &[String]) -> bool {
        let pages: Option<Vec<Page>> = pages.iter().map(|at| Page::at(at)).collect();
        pages.is_some_and(|pages| {
            pages
                .first()
                .is_some_and(|own| pages.iter().all(|page| page.shares_a_site(own, &self.suffixes)))
        })
    }

    /// Makes an offer of what was seen, keeps the one there is, or ends it.
    fn offer(&mut self, watch: &mut Watch, seen: Option<Seen>) {
        let (Some((signin, pages)), Some(seen)) = (&watch.found, seen) else {
            return self.drop_offer();
        };
        let place = Where {
            signin: signin.clone(),
            pages: pages.clone(),
            window: (watch.front.at, watch.front.size),
            fields: (seen.password.place, seen.name.as_ref().map(|name| name.place)),
        };
        let since = match watch.since.take() {
            Some((was, since)) if was == place => since,
            _ => Instant::now(),
        };
        watch.since = Some((place, since));
        let made = watch.made(signin, pages);
        let focused = seen.focused();
        let standing = self.now.standing.as_ref().filter(|s| s.made == made);
        // Out of both fields, the offer stands for when it comes back. Firefox
        // and Zen leave it where it is while the popup has the keyboard.
        let field = match (focused, standing) {
            (Some(field), _) => field,
            (None, Some(standing)) => standing.offer.field,
            (None, None) => return self.drop_offer(),
        };
        let (at, size) = (watch.front.at, watch.front.size);
        let field = if focused.is_some() {
            [field[0] + at[0], field[1] + at[1], field[2], field[3]]
        } else {
            field
        };
        let window = [at[0], at[1], size[0], size[1]];
        let inside = field[0] >= window[0]
            && field[1] >= window[1]
            && field[0] + field[2] <= window[0] + window[2]
            && field[1] + field[3] <= window[1] + window[3];
        if since.elapsed() < STEADY || !inside || !self.is_one_site(pages) {
            return self.drop_offer();
        }
        let address = pages.first().cloned().unwrap_or_default();
        if self.now.tell_of.as_ref() != Some(&address) {
            self.now.tell_of = None;
        }
        let locked = matches!(self.now.vault, Vault::Locked);
        let logins = self.logins_for(&address);
        if logins.is_empty() && !locked && self.now.tell_of.is_none() {
            return self.drop_offer();
        }
        let offer = Offer {
            number: 0,
            browser: watch.browser.kind,
            site: Page::at(&address).map(|page| page.site()).unwrap_or_default(),
            logins,
            locked,
            focus: focused.is_some(),
            field,
            window,
        };
        self.stand(offer, made);
    }

    fn stand(&mut self, mut offer: Offer, made: Made) {
        let was = self.now.standing.as_ref().filter(|was| {
            // Its number is the page's, the logins' and the lock's; where the
            // focus is in it, and which of the two fields, comes and goes.
            was.made == made && was.offer.logins == offer.logins && was.offer.locked == offer.locked
        });
        offer.number = was.map_or(self.now.offers + 1, |was| was.offer.number);
        if was.is_some_and(|was| was.offer == offer) {
            return;
        }
        let shown = offer.focus.then(Instant::now);
        self.now.offers = self.now.offers.max(offer.number);
        self.tell(Say::Offer(Some(offer.clone())));
        self.now.standing = Some(Standing { offer, made, shown });
    }

    fn drop_offer(&mut self) {
        if self.now.standing.take().is_some() {
            self.tell(Say::Offer(None));
        }
    }

    fn press(&mut self, press: Press, typed: Option<Secret>) {
        let Press { offer, id, from, with, .. } = press;
        if self.now.job.is_some() || self.now.writing {
            return self.end(offer, Why::Busy, String::new());
        }
        let standing = self.now.standing.as_ref().filter(|standing| {
            standing.offer.number == offer && standing.offer.logins.iter().any(|one| one.id == id)
        });
        let (Some(standing), Some(watch)) = (standing, &self.now.watch) else {
            return self.end(offer, Why::Stale, String::new());
        };
        let from_pill = from == From::Pill;
        if from_pill && standing.shown.is_none_or(|shown| shown.elapsed() < STEADY) {
            return self.end(offer, Why::Soon, String::new());
        }
        if self.now.ask_first && with.is_none() {
            return self.end(offer, Why::Asks, String::new());
        }
        let (made, browser) = (standing.made.clone(), watch.browser.clone());
        let leave = Leave { focus: !from_pill, page: false };
        if let Err(why) = self.is_as_it_was(&made, &browser, leave) {
            return self.end(offer, why, String::new());
        }
        self.now.jobs += 1;
        let (number, tell) = (self.now.jobs, self.tell.clone());
        let told = move |came| drop(tell.send(Event::Fetched(number, came)));
        let Ok(fetch) = Fetch::start(&self.command, &id, with, typed, told) else {
            return self.end(offer, Why::Failed, String::new());
        };
        let by = Instant::now() + GIVING;
        self.now.job = Some(Job { number, offer, from, made, browser, by, fetch });
    }

    /// Calls a press off as soon as what it was for is not as it was, or the
    /// vault has taken too long.
    fn see_to_the_job(&mut self) {
        let Some(job) = self.now.job.take() else { return };
        let leave = Leave { focus: job.from == From::Popup, page: true };
        let why = if Instant::now() >= job.by {
            Some(Why::Failed)
        } else {
            self.is_as_it_was(&job.made, &job.browser, leave).err()
        };
        match why {
            None => self.now.job = Some(job),
            Some(why) => {
                self.end(job.offer, why, String::new());
                drop(job.fetch);
            }
        }
    }

    /// One look at everything: that the process is the browser still, that
    /// nothing has been said against it, that its window is in front, and the
    /// sign-in itself. The compositor is asked after the browser, which takes
    /// the longer of the two.
    fn is_as_it_was(&self, made: &Made, browser: &Browser, leave: Leave) -> Result<Seen, Why> {
        if !self.may_fill(browser) {
            return Err(Why::Left);
        }
        if !browser.is_itself() {
            return Err(Why::Changed);
        }
        let seen = look::breath(browser, &made.signin, leave, Instant::now() + ANSWERING);
        let front = self.desktop.front();
        let seen = seen.ok_or(Why::Changed)?;
        match seen.wrong(made, browser, front.as_ref(), leave) {
            None => Ok(seen),
            Some(Wrong::Front | Wrong::Window) => Err(Why::Left),
            Some(_) => Err(Why::Changed),
        }
    }

    /// Whether the shell has said nothing against a fill in this browser.
    fn may_fill(&self, browser: &Browser) -> bool {
        let open = matches!(self.now.vault, Vault::Open(_));
        open && !self.now.quiet && self.chosen.has(browser.kind)
    }

    /// The same with nothing left out, and everything the shell has said
    /// meanwhile taken in: the last thing before something is written.
    fn ready(&mut self, job: &Job, given: &Given, events: &Receiver<Event>) -> Result<Seen, Why> {
        let seen = self.is_as_it_was(&job.made, &job.browser, NOTHING);
        for event in events.try_iter().collect::<Vec<_>>() {
            self.take(event, events);
        }
        if !self.may_fill(&job.browser) {
            return Err(Why::Left);
        }
        let seen = seen?;
        // By the addresses the vault gave with the login itself, not those the
        // shell gave before: a mistake in either then fills nothing.
        let page = seen.pages.first().and_then(|at| Page::at(at)).ok_or(Why::Changed)?;
        let site = Site::of(&page, &self.suffixes, &self.now.equal).ok_or(Why::Changed)?;
        site.takes(&given.uris).ok_or(Why::Other)?;
        Ok(seen)
    }

    fn finish(&mut self, job: Job, came: Result<Given, Not>, events: &Receiver<Event>) {
        let offer = job.offer;
        self.now.writing = true;
        let (why, says) = match came {
            Err(Not::Asked(says)) => (Why::Asks, says),
            Err(Not::Wrong(says)) => (Why::Wrong, says),
            Err(Not::Given(says)) => (Why::Failed, says),
            Ok(given) => {
                let why = self.write(&job, &given, events).unwrap_or_else(|why| why);
                (why, String::new())
            }
        };
        self.now.writing = false;
        self.end(offer, why, says);
    }

    /// The name, where there is a field for it with nothing in it, and then
    /// the password. Each is written after a look at everything of its own,
    /// since a page may change as the first of them lands.
    fn write(&mut self, job: &Job, given: &Given, events: &Receiver<Event>) -> Result<Why, Why> {
        self.wait_for_the_focus(job)?;
        let seen = self.ready(job, given, events)?;
        let (browser, signin) = (&job.browser, &job.made.signin);
        let username = given.username.trim();
        let mut filled = Why::Filled;
        if let Some(name) = &signin.name
            && !username.is_empty()
        {
            if seen.named.trim().is_empty() {
                self.hand(browser, name, given.username.as_bytes()).ok_or(Why::Unwritten)?;
                self.wait_for(browser, name, 1);
                self.ready(job, given, events)?;
            } else if !seen.named.trim().eq_ignore_ascii_case(username) {
                // Another name is the person's, or the site's, and is left.
                filled = Why::Named;
            }
        }
        self.hand(browser, &signin.password, given.password()).ok_or(Why::Unwritten)?;
        // In place, as it was as it was written.
        let long = std::str::from_utf8(given.password()).map_or(0, |text| text.chars().count());
        Ok(match self.wait_for(browser, &signin.password, long) {
            Some(0) => Why::Unwritten,
            Some(n) if n < long => Why::Short,
            // Or its page has gone on with it already.
            _ => filled,
        })
    }

    fn hand(&self, browser: &Browser, path: &str, text: &[u8]) -> Option<()> {
        let by = Instant::now() + ANSWERING;
        browser.hand(path, WRITES, "SetTextContents", text, by)?.then_some(())
    }

    /// Waits until a field holds as many characters as were written, for as
    /// long as a page may take to have them, and says how many it holds. None
    /// where the field has gone.
    fn wait_for(&self, browser: &Browser, path: &str, long: usize) -> Option<usize> {
        let by = Instant::now() + LANDING;
        loop {
            let holds = look::long(browser, path, Instant::now() + ANSWERING)?;
            let holds = usize::try_from(holds).unwrap_or(0);
            if holds >= long || Instant::now() >= by {
                return Some(holds);
            }
            std::thread::sleep(MOMENT);
        }
    }

    /// A press in the popup comes while the popup still has the keyboard. A
    /// browser that let go of its focus for that has it back once the popup has
    /// gone, and is waited for, everything else being as it was.
    fn wait_for_the_focus(&self, job: &Job) -> Result<(), Why> {
        if job.from == From::Pill {
            return Ok(());
        }
        let by = Instant::now() + COMING_BACK;
        loop {
            let leave = Leave { focus: true, page: true };
            let seen = self.is_as_it_was(&job.made, &job.browser, leave)?;
            if seen.focused().is_some() {
                return Ok(());
            }
            if Instant::now() >= by {
                return Err(Why::Changed);
            }
            std::thread::sleep(MOMENT);
        }
    }
}

impl Watch {
    fn made(&self, signin: &SignIn, pages: &[String]) -> Made {
        Made { signin: signin.clone(), pages: pages.to_vec(), window: self.front.address.clone() }
    }
}
