//! The Dashboard's "From kinetra.live" card: the newest posts of the website's news feed
//! (`https://kinetra.live/news/rss.xml`).
//!
//! - **Only while shown:** nothing happens unless the Dashboard asks (`news_get`) and
//!   Preferences › General "Show news on Dashboard" is on (`Prefs.news.show`). No timer, no task
//!   at rest.
//! - **At most every 6 hours:** the last good list is cached in `<config>/news.json`; a request
//!   goes out only when that copy is older than [`MAX_AGE_MS`] (and not within [`RETRY_MS`] of a
//!   failed one). The Dashboard always gets the cached list at once; a fresh one arrives later as
//!   `news-changed`. Offline, the cached list stays; with nothing cached the card is hidden.
//! - **No identifiers:** a plain GET of the fixed URL, no query string, no cookies (reqwest keeps
//!   none), the User-Agent `Kinetra` without a version, a short timeout, ≤ 512 KB. The website
//!   doesn't count feed requests as page views.
//! - **Links stay on kinetra.live:** an item whose link isn't `https://kinetra.live/…` is dropped,
//!   so the card can only ever open the website.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use time::format_description::well_known::{Rfc2822, Rfc3339};
use time::OffsetDateTime;

use crate::core::events::names;
use crate::core::fsx;
use crate::core::state::AppState;

/// The feed. Fixed: nothing the user or a file sets can change where Kinetra fetches from.
pub const FEED_URL: &str = "https://kinetra.live/news/rss.xml";
/// Links the card may open (the feed's items and "All news").
pub const SITE: &str = "https://kinetra.live/";
/// Posts shown.
pub const ITEMS: usize = 3;
/// A cached list younger than this is used as is.
pub const MAX_AGE_MS: u64 = 6 * 60 * 60 * 1000;
/// After a failed request, the next one waits at least this long.
pub const RETRY_MS: u64 = 30 * 60 * 1000;
/// Largest feed accepted.
const MAX_BYTES: usize = 512 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);
const CACHE_FILE: &str = "news.json";
const SCHEMA: u32 = 1;

/// One post.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsItem {
    pub title: String,
    /// `https://kinetra.live/…`
    pub link: String,
    /// RFC 3339, from the item's `pubDate`.
    pub date: String,
    /// The post's category ("Release", "Guide"), when the feed has one.
    pub category: Option<String>,
}

/// What the Dashboard shows (`news_get`, `news-changed`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsView {
    /// Newest first, at most [`ITEMS`]; empty = hide the card.
    pub items: Vec<NewsItem>,
    /// When the list was fetched (epoch ms); `None` with nothing cached.
    pub fetched_at: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct NewsCache {
    schema_version: u32,
    fetched_at: u64,
    items: Vec<NewsItem>,
}

/// Per-AppState news state (in `AppState`).
#[derive(Default)]
pub struct News {
    /// The cached list once read from disk (`None` until the first `news_get`).
    cache: Mutex<Option<NewsCache>>,
    /// A request is in flight.
    fetching: AtomicBool,
    /// When the last request failed (epoch ms; 0 = none).
    failed_at: AtomicU64,
    /// Tests: another feed address (a local mock server).
    url: Mutex<Option<String>>,
}

impl News {
    fn view(cache: Option<&NewsCache>) -> NewsView {
        cache.map_or_else(NewsView::default, |c| NewsView {
            items: c.items.clone(),
            fetched_at: (!c.items.is_empty()).then_some(c.fetched_at),
        })
    }

    fn url(&self) -> String {
        self.url
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| FEED_URL.to_string())
    }
}

/// Whether a request is due: nothing cached or an old copy, and no failed one within [`RETRY_MS`].
pub fn due(fetched_at: Option<u64>, failed_at: u64, now: u64) -> bool {
    let stale = fetched_at.is_none_or(|at| now.saturating_sub(at) >= MAX_AGE_MS || at > now);
    stale && (failed_at == 0 || now.saturating_sub(failed_at) >= RETRY_MS)
}

/// The newest [`ITEMS`] posts of an RSS 2.0 document. Items without a title, a kinetra.live link
/// or a readable date are skipped; nothing in the document can make this fail.
pub fn parse(xml: &str) -> Vec<NewsItem> {
    let mut out: Vec<(OffsetDateTime, NewsItem)> = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<item") {
        let after = &rest[start + 5..];
        // `<item>` or `<item …>`, not `<items>`.
        if !after.starts_with('>') && !after.starts_with(char::is_whitespace) {
            rest = after;
            continue;
        }
        let Some(end) = after.find("</item>") else {
            break;
        };
        let body = &after[..end];
        rest = &after[end + 7..];
        let title = tag(body, "title").map(|t| clean(&t, 200));
        let link = tag(body, "link").map(|t| t.trim().to_string());
        let date =
            tag(body, "pubDate").and_then(|d| OffsetDateTime::parse(d.trim(), &Rfc2822).ok());
        let category = tag(body, "category")
            .map(|c| clean(&c, 40))
            .filter(|c| !c.is_empty());
        let (Some(title), Some(link), Some(date)) = (title, link, date) else {
            continue;
        };
        if title.is_empty() || !on_site(&link) {
            continue;
        }
        let Ok(stamp) = date.format(&Rfc3339) else {
            continue;
        };
        out.push((
            date,
            NewsItem {
                title,
                link,
                date: stamp,
                category,
            },
        ));
    }
    // Newest first; the feed's order breaks ties.
    out.sort_by_key(|a| std::cmp::Reverse(a.0));
    out.into_iter().take(ITEMS).map(|(_, i)| i).collect()
}

/// Whether a link may be opened from the card: `https://kinetra.live/…`, nothing else.
pub fn on_site(link: &str) -> bool {
    link.starts_with(SITE) && !link.contains(char::is_whitespace) && link.len() <= 500
}

/// The text of the first `<name>…</name>` (or `<name attr…>…</name>`), CDATA unwrapped and entities
/// decoded.
fn tag(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut from = 0;
    loop {
        let i = from + body[from..].find(&open)?;
        let after = &body[i + open.len()..];
        if after.starts_with('>') || after.starts_with(char::is_whitespace) {
            let gt = after.find('>')?;
            if after[..gt].ends_with('/') {
                return Some(String::new());
            }
            let inner = &after[gt + 1..];
            let end = inner.find(&close)?;
            let raw = inner[..end].trim();
            return Some(
                match raw
                    .strip_prefix("<![CDATA[")
                    .and_then(|r| r.strip_suffix("]]>"))
                {
                    Some(cdata) => cdata.to_string(),
                    None => decode(raw),
                },
            );
        }
        from = i + open.len();
    }
}

/// XML entities: the five named ones and numeric references; anything else stays as written.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(semi) = tail[..tail.len().min(12)].find(';') else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let name = &tail[1..semi];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                .ok()
                .and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// One line of plain text: no markup, whitespace collapsed, at most `max` characters.
fn clean(s: &str, max: usize) -> String {
    let mut text = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(max).collect()
}

/// Fetches and parses the feed. `Err` = keep what is cached.
pub async fn fetch(url: &str) -> Result<Vec<NewsItem>, String> {
    let client = reqwest::Client::builder()
        .user_agent("Kinetra")
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::limited(3))
        .build()
        .map_err(|e| format!("client: {e}"))?;
    let mut res = client
        .get(url)
        .header(
            reqwest::header::ACCEPT,
            "application/rss+xml, application/xml",
        )
        .send()
        .await
        .map_err(|e| format!("request: {}", e.without_url()))?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status().as_u16()));
    }
    if res.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return Err("too large".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|e| format!("body: {}", e.without_url()))?
    {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err("too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    let text = String::from_utf8_lossy(&body);
    let items = parse(&text);
    if items.is_empty() {
        return Err("no posts in the feed".into());
    }
    Ok(items)
}

fn read_cache(path: &Path) -> Option<NewsCache> {
    let text = std::fs::read_to_string(path).ok()?;
    let c: NewsCache = serde_json::from_str(&text).ok()?;
    // A newer schema or a hand-edited link: ignore the file (it is only a cache).
    (c.schema_version == SCHEMA && c.items.iter().all(|i| on_site(&i.link))).then_some(c)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl AppState {
    fn news(&self) -> &News {
        &self.dashboard().news
    }

    fn news_path(&self) -> PathBuf {
        self.config_dir().join(CACHE_FILE)
    }

    /// The cached posts (empty while "Show news on Dashboard" is off or nothing is cached), and,
    /// when a request is due, one background fetch whose result arrives as `news-changed`. Reads
    /// a small file the first time: call from the blocking pool.
    pub fn news_get(&self) -> NewsView {
        if !self.prefs().news.show {
            return NewsView::default();
        }
        let n = self.news();
        let view = {
            let mut cache = n.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if cache.is_none() {
                *cache = Some(read_cache(&self.news_path()).unwrap_or_default());
            }
            News::view(cache.as_ref())
        };
        if due(
            view.fetched_at,
            n.failed_at.load(Ordering::Relaxed),
            now_ms(),
        ) {
            self.news_refresh();
        }
        view
    }

    /// Starts the one background request unless one runs (no runtime = nothing).
    fn news_refresh(&self) {
        let n = self.news();
        if n.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(rt) = self.live().runtime_handle() else {
            n.fetching.store(false, Ordering::SeqCst);
            return;
        };
        let weak = self.downgrade();
        let url = n.url();
        rt.spawn(async move {
            let result = fetch(&url).await;
            let Some(st) = weak.upgrade() else {
                return;
            };
            let n = st.news();
            match result {
                Ok(items) => {
                    n.failed_at.store(0, Ordering::Relaxed);
                    let cache = NewsCache {
                        schema_version: SCHEMA,
                        fetched_at: now_ms(),
                        items,
                    };
                    let view = News::view(Some(&cache));
                    let changed = {
                        let mut c = n.cache.lock().unwrap_or_else(PoisonError::into_inner);
                        let changed = c.as_ref().is_none_or(|old| old.items != cache.items);
                        *c = Some(cache.clone());
                        changed
                    };
                    let path = st.news_path();
                    let st2 = st.clone();
                    // The file write on the blocking pool; the event only when the posts changed.
                    let _ = tokio::task::spawn_blocking(move || {
                        if let Err(e) = fsx::write_json_atomic(&path, &cache) {
                            tracing::warn!("news: couldn't save the list: {e}");
                        }
                        if changed && st2.prefs().news.show {
                            st2.emit_value(names::NEWS_CHANGED, &view);
                        }
                    })
                    .await;
                }
                Err(e) => {
                    n.failed_at.store(now_ms(), Ordering::Relaxed);
                    tracing::info!("news: not updated ({e})");
                }
            }
            n.fetching.store(false, Ordering::SeqCst);
        });
    }

    /// Tests: fetch from a local mock server instead of kinetra.live.
    #[doc(hidden)]
    pub fn set_news_url_for_tests(&self, url: &str) {
        *self
            .news()
            .url
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(url.to_string());
    }

    /// Tests: whether a request is in flight.
    #[doc(hidden)]
    pub fn news_fetching(&self) -> bool {
        self.news().fetching.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests;
