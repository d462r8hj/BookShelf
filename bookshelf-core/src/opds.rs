//! Minimal OPDS 1.x (Atom) feed parser.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::error::{CoreError, Result};
use crate::http::resolve;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Link {
    pub rel: String,
    pub href: String,
    pub kind: String,
    pub title: Option<String>,
    pub length: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub updated: Option<String>,
    pub published: Option<String>,
    pub publisher: Option<String>,
    pub categories: Vec<String>,
    pub links: Vec<Link>,
    pub series_name: Option<String>,
    pub series_index: Option<String>,
}

const ACQUISITION: &str = "http://opds-spec.org/acquisition";

impl Entry {
    pub fn acquisition_links(&self) -> Vec<&Link> {
        self.links
            .iter()
            .filter(|l| l.rel.starts_with(ACQUISITION))
            .collect()
    }

    pub fn image_link(&self) -> Option<&Link> {
        self.links
            .iter()
            .find(|l| l.rel == "http://opds-spec.org/image" || l.rel == "x-stanza-cover-image")
            .or_else(|| {
                self.links.iter().find(|l| {
                    l.rel == "http://opds-spec.org/image/thumbnail"
                        || l.rel == "x-stanza-cover-image-thumbnail"
                })
            })
    }

    pub fn navigation_link(&self) -> Option<&Link> {
        self.links
            .iter()
            .find(|l| l.kind.contains("atom+xml") && !l.rel.starts_with(ACQUISITION))
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Feed {
    pub title: String,
    pub entries: Vec<Entry>,
    pub links: Vec<Link>,
}

impl Feed {
    pub fn next_url(&self) -> Option<&str> {
        self.links
            .iter()
            .find(|l| l.rel == "next")
            .map(|l| l.href.as_str())
    }

    pub fn search_link(&self) -> Option<&Link> {
        self.links.iter().find(|l| l.rel == "search")
    }
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_string()
}

fn attributes(element: &BytesStart) -> Vec<(String, String)> {
    element
        .attributes()
        .flatten()
        .map(|a| {
            let value = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .unwrap_or_else(|_| a.value.to_string());
            (local(a.key.as_ref()), value)
        })
        .collect()
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn entity(name: &str) -> String {
    match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        "nbsp" => "\u{a0}".into(),
        _ => {
            let number = name.strip_prefix('#');
            number
                .and_then(
                    |n| match n.strip_prefix('x').or_else(|| n.strip_prefix('X')) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => n.parse().ok(),
                    },
                )
                .and_then(char::from_u32)
                .map(String::from)
                .unwrap_or_default()
        }
    }
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

struct Parser {
    base: String,
    feed: Feed,
    entry: Option<Entry>,
    text: String,
    in_author: bool,
    in_publisher: bool,
    content_depth: u32,
}

impl Parser {
    fn start(&mut self, name: &str, attrs: &[(String, String)]) {
        if self.content_depth > 0 {
            self.content_depth += 1;
            if name == "br" || name == "p" {
                self.text.push('\n');
            }
            return;
        }
        self.text.clear();
        match name {
            "entry" => self.entry = Some(Entry::default()),
            "author" => self.in_author = true,
            "publisher" => self.in_publisher = true,
            "content" | "summary" => {
                if self.entry.is_some() && attr(attrs, "type") == Some("xhtml") {
                    self.content_depth = 1;
                }
            }
            "link" => {
                let Some(href) = attr(attrs, "href").and_then(|h| resolve(&self.base, h)) else {
                    return;
                };
                let link = Link {
                    rel: attr(attrs, "rel").unwrap_or("").into(),
                    href,
                    kind: attr(attrs, "type").unwrap_or("").into(),
                    title: attr(attrs, "title").map(String::from),
                    length: attr(attrs, "length").and_then(|l| l.parse().ok()),
                };
                match &mut self.entry {
                    Some(entry) => entry.links.push(link),
                    None => self.feed.links.push(link),
                }
            }
            "category" => {
                if let (Some(entry), Some(label)) = (
                    &mut self.entry,
                    attr(attrs, "label").or(attr(attrs, "term")),
                ) {
                    entry.categories.push(label.into());
                }
            }
            "series" | "Series" => {
                if let Some(entry) = &mut self.entry {
                    if let Some(value) = attr(attrs, "name") {
                        entry.series_name = Some(value.into());
                    }
                    if let Some(index) = attr(attrs, "position").or(attr(attrs, "index")) {
                        entry.series_index = Some(index.into());
                    }
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &str) {
        if self.content_depth > 1 {
            self.content_depth -= 1;
            return;
        }
        if self.content_depth == 1 {
            self.content_depth = 0;
        }
        let value = self.text.trim().to_string();
        if let Some(entry) = &mut self.entry {
            match name {
                "title" if !self.in_author => entry.title = value,
                "id" => entry.id = value,
                "name" => {
                    if self.in_author && !value.is_empty() {
                        entry.authors.push(value.clone());
                    }
                    if self.in_publisher && !value.is_empty() {
                        entry.publisher = Some(value);
                    }
                }
                "author" => self.in_author = false,
                "publisher" => self.in_publisher = false,
                "summary" => {
                    if let Some(v) = non_empty(&value) {
                        entry.summary = Some(v);
                    }
                }
                "content" => entry.content = Some(self.text.clone()),
                "updated" => entry.updated = Some(value),
                "published" | "issued" | "date" => {
                    if let Some(v) = non_empty(&value) {
                        entry.published = Some(v);
                    }
                }
                "entry" => {
                    if let Some(entry) = self.entry.take() {
                        self.feed.entries.push(entry);
                    }
                }
                _ => {}
            }
        } else if name == "title" && self.feed.title.is_empty() {
            self.feed.title = value;
        }
        self.text.clear();
    }
}

pub fn parse(data: &[u8], base_url: &str) -> Result<Feed> {
    let mut reader = Reader::from_reader(data);
    let mut parser = Parser {
        base: base_url.into(),
        feed: Feed::default(),
        entry: None,
        text: String::new(),
        in_author: false,
        in_publisher: false,
        content_depth: 0,
    };
    let mut buf = Vec::new();
    let mut saw_root = false;
    loop {
        let event = reader
            .read_event_into(&mut buf)
            .map_err(|e| CoreError::Parse {
                detail: format!("OPDS: {e}"),
            })?;
        match event {
            Event::Start(e) => {
                saw_root = true;
                let attrs = attributes(&e);
                parser.start(&local(e.name().as_ref()), &attrs);
            }
            Event::Empty(e) => {
                saw_root = true;
                let name = local(e.name().as_ref());
                let attrs = attributes(&e);
                parser.start(&name, &attrs);
                parser.end(&name);
            }
            Event::End(e) => parser.end(&local(e.name().as_ref())),
            Event::Text(t) => parser.text.push_str(&t),
            Event::CData(t) => parser.text.push_str(&t),
            Event::GeneralRef(r) => parser.text.push_str(&entity(&r)),
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    if !saw_root {
        return Err(CoreError::Parse {
            detail: "OPDS: empty document".into(),
        });
    }
    Ok(parser.feed)
}

/// Reads the search template out of an OpenSearch description document.
pub fn open_search_template(data: &[u8]) -> Option<String> {
    let mut reader = Reader::from_reader(data);
    let mut buf = Vec::new();
    let mut template: Option<String> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                if local(e.name().as_ref()) == "Url" {
                    let attrs = attributes(&e);
                    if (template.is_none()
                        || attr(&attrs, "type").is_some_and(|t| t.contains("atom")))
                        && let Some(t) = attr(&attrs, "template")
                    {
                        template = Some(t.into());
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    template
}

/// Turns an HTML description into plain text.
pub fn plain_text(html: &str) -> String {
    use std::sync::OnceLock;
    static BR: OnceLock<regex::Regex> = OnceLock::new();
    static TAG: OnceLock<regex::Regex> = OnceLock::new();
    static BLANK: OnceLock<regex::Regex> = OnceLock::new();
    let br = BR.get_or_init(|| regex::Regex::new(r"<br\s*/?>").unwrap());
    let tag = TAG.get_or_init(|| regex::Regex::new(r"<[^>]+>").unwrap());
    let blank = BLANK.get_or_init(|| regex::Regex::new(r"\n{3,}").unwrap());
    let mut text = br.replace_all(html, "\n").into_owned();
    text = text.replace("</p>", "\n\n");
    text = tag.replace_all(&text, "").into_owned();
    for (entity, value) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ] {
        text = text.replace(entity, value);
    }
    blank.replace_all(&text, "\n\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:opds="http://opds-spec.org/2010/catalog">
  <title>Calibre &amp; Co</title>
  <link rel="search" href="/opds/osd" type="application/opensearchdescription+xml"/>
  <link rel="next" href="/opds/new?offset=30" type="application/atom+xml;profile=opds-catalog"/>
  <entry>
    <title>Faust</title>
    <id>urn:uuid:book-1</id>
    <author><name>Johann Wolfgang von Goethe</name></author>
    <published>1808-01-01T00:00:00+00:00</published>
    <category term="Drama" label="Drama"/>
    <content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml">TAGS: Drama<br/>SERIES: Klassiker [1.00]<p>Eine Trag&#246;die.</p></div></content>
    <link rel="http://opds-spec.org/image" href="/opds/cover/1" type="image/jpeg"/>
    <link rel="http://opds-spec.org/acquisition" href="/opds/download/1/mobi/" type="application/x-mobipocket-ebook" length="1234" title="MOBI"/>
  </entry>
  <entry>
    <title>Autoren</title>
    <id>tag:authors</id>
    <content type="text">Bücher nach Autor</content>
    <link rel="subsection" href="/opds/author" type="application/atom+xml;profile=opds-catalog"/>
  </entry>
</feed>"#;

    #[test]
    fn parses_feed() {
        let feed = parse(FEED.as_bytes(), "http://h:8083/opds").unwrap();
        assert_eq!(feed.title, "Calibre & Co");
        assert_eq!(feed.next_url(), Some("http://h:8083/opds/new?offset=30"));
        assert_eq!(feed.entries.len(), 2);
        let book = &feed.entries[0];
        assert_eq!(book.title, "Faust");
        assert_eq!(book.authors, vec!["Johann Wolfgang von Goethe"]);
        assert_eq!(book.categories, vec!["Drama"]);
        assert_eq!(book.acquisition_links()[0].length, Some(1234));
        assert_eq!(
            book.image_link().unwrap().href,
            "http://h:8083/opds/cover/1"
        );
        let content = book.content.as_deref().unwrap();
        assert!(
            content.contains("SERIES: Klassiker [1.00]\n"),
            "{content:?}"
        );
        assert!(content.contains("Eine Tragödie."));
        let folder = &feed.entries[1];
        assert!(folder.acquisition_links().is_empty());
        assert_eq!(
            folder.navigation_link().unwrap().href,
            "http://h:8083/opds/author"
        );
        assert_eq!(folder.content.as_deref(), Some("Bücher nach Autor"));
    }

    #[test]
    fn search_template() {
        let osd = r#"<OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/">
          <Url type="text/html" template="/search?q={searchTerms}"/>
          <Url type="application/atom+xml" template="/opds/search/{searchTerms}"/></OpenSearchDescription>"#;
        assert_eq!(
            open_search_template(osd.as_bytes()).as_deref(),
            Some("/opds/search/{searchTerms}")
        );
    }

    #[test]
    fn html_to_text() {
        assert_eq!(
            plain_text("<p>Eins &amp; zwei</p><p>drei<br/>vier</p>"),
            "Eins & zwei\n\ndrei\nvier"
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"", "http://h/").is_err());
    }
}
