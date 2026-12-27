//! The news feed: parsing, when a request is due, the fetch (against a local mock server) and the
//! cache.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{header, HeaderMap, Uri};
use axum::routing::get;
use serde_json::Value;

use super::*;
use crate::core::events::EventSink;

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom">
  <channel>
    <title>Kinetra news</title>
    <link>https://kinetra.live</link>
    <item>
      <title>Feedback forum is here!</title>
      <link>https://kinetra.live/news/feedback-forum-is-here</link>
      <pubDate>Sat, 05 Dec 2026 12:00:00 GMT</pubDate>
      <category>Release</category>
    </item>
    <item>
      <title>Getting started with Kinetra</title>
      <link>https://kinetra.live/news/getting-started</link>
      <guid isPermaLink="false">kinetra-post-18</guid>
      <pubDate>Sat, 19 Dec 2026 12:00:00 GMT</pubDate>
      <category>Guide</category>
      <description>New to Kinetra? Here's how.</description>
    </item>
    <item>
      <title><![CDATA[New website & more]]></title>
      <link>https://kinetra.live/news/new-website</link>
      <pubDate>Thu, 03 Dec 2026 12:00:00 GMT</pubDate>
    </item>
    <item>
      <title>Older post</title>
      <link>https://kinetra.live/news/older</link>
      <pubDate>Mon, 30 Nov 2026 12:00:00 GMT</pubDate>
    </item>
  </channel>
</rss>"#;

#[test]
fn the_three_newest_posts_newest_first() {
    let items = parse(FEED);
    let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Getting started with Kinetra",
            "Feedback forum is here!",
            "New website & more"
        ]
    );
    assert_eq!(items[0].link, "https://kinetra.live/news/getting-started");
    assert_eq!(items[0].date, "2026-12-19T12:00:00Z");
    assert_eq!(items[0].category.as_deref(), Some("Guide"));
    assert_eq!(items[2].category, None);
}

#[test]
fn entities_markup_and_odd_items() {
    let xml = r#"<rss><channel>
      <items>not an item</items>
      <item><title>A &amp; B &#8211; &lt;b&gt;bold&lt;/b&gt;  &#x2764; &unknown;</title>
        <link>https://kinetra.live/news/a</link><pubDate>Tue, 01 Dec 2026 08:00:00 +0100</pubDate></item>
      <item><title>Off site</title><link>https://evil.example/x</link><pubDate>Tue, 01 Dec 2026 08:00:00 GMT</pubDate></item>
      <item><title>No date</title><link>https://kinetra.live/news/b</link></item>
      <item><title></title><link>https://kinetra.live/news/c</link><pubDate>Tue, 01 Dec 2026 08:00:00 GMT</pubDate></item>
      <item><title>Not closed</title>
    </channel></rss>"#;
    let items = parse(xml);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "A & B \u{2013} bold \u{2764} &unknown;");
    assert_eq!(items[0].date, "2026-12-01T08:00:00+01:00");
    assert!(parse("").is_empty());
    assert!(parse("<item><title>x").is_empty());
    assert!(parse(&"<item>".repeat(10_000)).is_empty());
}

#[test]
fn only_kinetra_live_links() {
    assert!(on_site("https://kinetra.live/news/x"));
    assert!(!on_site("http://kinetra.live/news/x"));
    assert!(!on_site("https://kinetra.live.evil.example/x"));
    assert!(!on_site("https://kinetra.live/ x"));
    assert!(!on_site("javascript:alert(1)"));
}

#[test]
fn a_request_is_due_only_for_an_old_list_and_not_right_after_a_failure() {
    let now = 10 * MAX_AGE_MS;
    assert!(due(None, 0, now));
    assert!(!due(Some(now - 1000), 0, now));
    assert!(due(Some(now - MAX_AGE_MS), 0, now));
    assert!(due(Some(now + 60_000), 0, now), "a clock that went back");
    assert!(!due(None, now - 1000, now), "failed a moment ago");
    assert!(due(None, now - RETRY_MS, now));
}

#[derive(Default)]
struct Rec(Mutex<Vec<(String, Value)>>);

impl EventSink for Rec {
    fn emit(&self, event: &str, payload: Value) {
        self.0.lock().unwrap().push((event.to_string(), payload));
    }
}

/// What the mock server saw.
#[derive(Default)]
struct Seen {
    hits: AtomicU32,
    requests: Mutex<Vec<(String, HeaderMap)>>,
}

struct Env {
    st: AppState,
    rec: Arc<Rec>,
    seen: Arc<Seen>,
    _rt: tokio::runtime::Runtime,
    tmp: tempfile::TempDir,
}

fn env(body: &'static str) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let rec = Arc::new(Rec::default());
    let st = AppState::load(tmp.path().join("config"), rec.clone()).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    st.live().set_runtime(rt.handle().clone());
    let seen = Arc::new(Seen::default());
    let s = seen.clone();
    let app = axum::Router::new().route(
        "/news/rss.xml",
        get(move |uri: Uri, headers: HeaderMap| {
            let s = s.clone();
            async move {
                s.hits.fetch_add(1, Ordering::SeqCst);
                s.requests.lock().unwrap().push((uri.to_string(), headers));
                ([(header::CONTENT_TYPE, "application/rss+xml")], body)
            }
        }),
    );
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}/news/rss.xml", listener.local_addr().unwrap());
    rt.spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    st.set_news_url_for_tests(&url);
    Env {
        st,
        rec,
        seen,
        _rt: rt,
        tmp,
    }
}

impl Env {
    fn settle(&self) {
        for _ in 0..200 {
            if !self.st.news_fetching() {
                // The file write and event run on the blocking pool just before the flag clears.
                std::thread::sleep(Duration::from_millis(20));
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the news request never finished");
    }

    fn events(&self) -> Vec<Value> {
        self.rec
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| e == names::NEWS_CHANGED)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

#[test]
fn fetched_once_cached_and_sent_without_identifiers() {
    let e = env(FEED);
    // Nothing cached: an empty list at once, then the request in the background.
    assert_eq!(e.st.news_get(), NewsView::default());
    e.settle();
    assert_eq!(e.seen.hits.load(Ordering::SeqCst), 1);
    let ev = e.events();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0]["items"][0]["title"], "Getting started with Kinetra");

    // The request: the fixed path, no query, no cookie, no version in the User-Agent.
    {
        let reqs = e.seen.requests.lock().unwrap();
        let (uri, headers) = &reqs[0];
        assert_eq!(uri, "/news/rss.xml");
        assert!(headers.get(header::COOKIE).is_none());
        assert_eq!(headers.get(header::USER_AGENT).unwrap(), "Kinetra");
        assert!(headers.get(header::REFERER).is_none());
    }

    // Fresh: served from memory, no new request.
    let view = e.st.news_get();
    assert_eq!(view.items.len(), 3);
    assert!(view.fetched_at.is_some());
    e.settle();
    assert_eq!(e.seen.hits.load(Ordering::SeqCst), 1);

    // The file survives a restart: shown at once, no request.
    let rec = Arc::new(Rec::default());
    let again = AppState::load(e.tmp.path().join("config"), rec).unwrap();
    again.live().set_runtime(e._rt.handle().clone());
    again.set_news_url_for_tests("http://127.0.0.1:9/news/rss.xml");
    assert_eq!(again.news_get().items.len(), 3);
    assert!(!again.news_fetching());
}

#[test]
fn switched_off_means_no_request_and_no_list() {
    let e = env(FEED);
    let mut p = e.st.prefs();
    p.news.show = false;
    e.st.set_prefs(p);
    assert_eq!(e.st.news_get(), NewsView::default());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(e.seen.hits.load(Ordering::SeqCst), 0);
}

#[test]
fn a_bad_feed_keeps_nothing_and_waits_before_asking_again() {
    let e = env("<html>not a feed</html>");
    e.st.news_get();
    e.settle();
    assert_eq!(e.seen.hits.load(Ordering::SeqCst), 1);
    assert!(e.events().is_empty());
    assert!(!e.tmp.path().join("config").join("news.json").exists());
    // Asked again right away: no second request (RETRY_MS).
    assert_eq!(e.st.news_get(), NewsView::default());
    e.settle();
    assert_eq!(e.seen.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn an_unreachable_feed_is_quiet() {
    let tmp = tempfile::tempdir().unwrap();
    let rec = Arc::new(Rec::default());
    let st = AppState::load(tmp.path().join("config"), rec.clone()).unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    st.live().set_runtime(rt.handle().clone());
    // Port 9 (discard) refuses at once on loopback.
    st.set_news_url_for_tests("http://127.0.0.1:9/news/rss.xml");
    assert_eq!(st.news_get(), NewsView::default());
    for _ in 0..300 {
        if !st.news_fetching() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!st.news_fetching());
    assert!(rec
        .0
        .lock()
        .unwrap()
        .iter()
        .all(|(e, _)| e != names::NEWS_CHANGED));
}
