//! Browser sources on an outdated browser engine.
//!
//! Kinetra's built-in looks need Chromium 105 or newer (container queries); OBS 30 and older ship
//! Chromium 103, and vMix offers an old engine (V103) next to the newest per Web Browser input.
//! The output server reads `Chrome/<major>` from each renderer's `User-Agent` on the `/ws`
//! upgrade ([`chromium_major`]); a connection below [`CHROMIUM_FLOOR`] registers here
//! ([`BrowserBook::attach`], dropped with the connection). Browsers without a `Chrome/` token
//! (Safari, Firefox) aren't judged; the app's own previews (WebView2, always current) aren't
//! registered. The list rides the server status (`ServerStatus::Running.outdatedRenderers`),
//! updated through one listener, only when it changes.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, Weak};

use crate::core::model::OutdatedRenderer;

/// Oldest Chromium major the built-in looks render right in (container queries, individual
/// transform properties).
pub const CHROMIUM_FLOOR: u32 = 105;

/// The Chromium major version in a `User-Agent` (`… Chrome/127.0.6533.120 Safari/537.36`), or
/// `None` when there is no `Chrome/<digits>` token (Safari, Firefox, garbage).
pub fn chromium_major(user_agent: &str) -> Option<u32> {
    let mut rest = user_agent;
    while let Some(i) = rest.find("Chrome/") {
        let after = &rest[i + "Chrome/".len()..];
        let digits: &str = &after[..after.bytes().take_while(u8::is_ascii_digit).count()];
        if let Ok(n) = digits.parse::<u32>() {
            if (1..=10_000).contains(&n) {
                return Some(n);
            }
        }
        rest = after;
    }
    None
}

/// `Some(major)` when the user agent is a Chromium older than [`CHROMIUM_FLOOR`].
pub fn outdated(user_agent: &str) -> Option<u32> {
    chromium_major(user_agent).filter(|&n| n < CHROMIUM_FLOOR)
}

type Listener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Book {
    next: u64,
    conns: BTreeMap<u64, OutdatedRenderer>,
}

/// Connections from outdated browsers, per connection (see the module docs).
#[derive(Default)]
pub struct BrowserBook {
    book: Arc<Mutex<Book>>,
    listener: Arc<RwLock<Option<Listener>>>,
}

/// One outdated connection's registration; dropping it removes it.
pub struct BrowserReg {
    book: Weak<Mutex<Book>>,
    listener: Weak<RwLock<Option<Listener>>>,
    id: u64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn call(listener: &RwLock<Option<Listener>>) {
    let l = listener
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some(l) = l {
        l();
    }
}

impl BrowserBook {
    /// Registers an outdated renderer of `screen` (Chromium `chromium`); logs it once.
    pub fn attach(&self, screen: &str, chromium: u32) -> BrowserReg {
        tracing::info!(
            "a browser source of screen {screen} uses Chromium {chromium} \
             (older than {CHROMIUM_FLOOR}: graphics may look wrong)"
        );
        let id = {
            let mut b = lock(&self.book);
            b.next += 1;
            let id = b.next;
            b.conns.insert(
                id,
                OutdatedRenderer {
                    screen: screen.to_string(),
                    chromium,
                },
            );
            id
        };
        call(&self.listener);
        BrowserReg {
            book: Arc::downgrade(&self.book),
            listener: Arc::downgrade(&self.listener),
            id,
        }
    }

    /// The outdated renderers connected now: one entry per (screen, version), sorted.
    pub fn list(&self) -> Vec<OutdatedRenderer> {
        let mut v: Vec<OutdatedRenderer> = lock(&self.book).conns.values().cloned().collect();
        v.sort_by(|a, b| a.screen.cmp(&b.screen).then(a.chromium.cmp(&b.chromium)));
        v.dedup();
        v
    }

    /// Called (no lock held) after every attach and drop.
    pub fn set_listener(&self, listener: Listener) {
        *self
            .listener
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }
}

impl Drop for BrowserReg {
    fn drop(&mut self) {
        if let Some(b) = self.book.upgrade() {
            lock(&b).conns.remove(&self.id);
        }
        if let Some(l) = self.listener.upgrade() {
            call(&l);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const OBS_30: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
        (KHTML, like Gecko) Chrome/103.0.5060.134 Safari/537.36";
    const OBS_31: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
        (KHTML, like Gecko) Chrome/127.0.6533.120 Safari/537.36 OBS/31.0.0";
    const OBS_33: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
        (KHTML, like Gecko) Chrome/150.0.7000.0 Safari/537.36";
    const VMIX_CEF_86: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 \
        (KHTML, like Gecko) Chrome/86.0.4240.198 Safari/537.36";
    const VMIX_115: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
        (KHTML, like Gecko) Chrome/115.0.5790.171 Safari/537.36";
    const EDGE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
        (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
    const SAFARI: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 \
        (KHTML, like Gecko) Version/17.4 Safari/605.1.15";
    const FIREFOX: &str =
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";

    #[test]
    fn user_agents_are_judged_by_their_chromium_version() {
        assert_eq!(chromium_major(OBS_30), Some(103));
        assert_eq!(outdated(OBS_30), Some(103));
        assert_eq!(outdated(OBS_31), None);
        assert_eq!(chromium_major(OBS_31), Some(127));
        assert_eq!(outdated(OBS_33), None);
        assert_eq!(outdated(VMIX_CEF_86), Some(86));
        assert_eq!(outdated(VMIX_115), None);
        assert_eq!(chromium_major(EDGE), Some(131));
        // No Chrome/ token: not judged.
        assert_eq!(chromium_major(SAFARI), None);
        assert_eq!(chromium_major(FIREFOX), None);
        for garbage in [
            "",
            "Chrome/",
            "Chrome/x",
            "Chrome/0",
            "Chrome/99999999999",
            "🦀Chrome",
        ] {
            assert_eq!(chromium_major(garbage), None, "{garbage}");
        }
        // A later valid token after a broken one still counts.
        assert_eq!(chromium_major("Chrome/abc Chrome/104.1"), Some(104));
        assert_eq!(outdated("HeadlessChrome/104.0.0.0"), Some(104));
        assert_eq!(outdated("Chrome/105.0"), None);
    }

    #[test]
    fn the_book_lists_connections_until_they_drop_and_tells_the_listener() {
        let book = BrowserBook::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        book.set_listener(Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }));
        let a = book.attach("main", 103);
        let b = book.attach("main", 103);
        let c2 = book.attach("lower", 86);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        let r = |s: &str, n| OutdatedRenderer {
            screen: s.into(),
            chromium: n,
        };
        // Two connections of one screen and version show once.
        assert_eq!(book.list(), vec![r("lower", 86), r("main", 103)]);
        drop(a);
        assert_eq!(book.list(), vec![r("lower", 86), r("main", 103)]);
        drop(b);
        drop(c2);
        assert!(book.list().is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 6);
    }
}
