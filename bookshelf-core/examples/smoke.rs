//! Talks to real servers over plain HTTP, for checking the core by hand:
//!
//!     cargo run -p bookshelf-core --example smoke -- komga http://127.0.0.1:25600 user password
//!
//! The apps use OkHttp or URLSession instead; this transport has no TLS.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use bookshelf_core::*;

struct PlainHttp;

impl HttpTransport for PlainHttp {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, CoreError> {
        let net = |e: std::io::Error| CoreError::Network {
            detail: e.to_string(),
        };
        let url = url::Url::parse(&request.url).map_err(|e| CoreError::Invalid {
            detail: e.to_string(),
        })?;
        let host = url.host_str().unwrap_or_default();
        let port = url.port_or_known_default().unwrap_or(80);
        let mut stream = TcpStream::connect((host, port)).map_err(net)?;
        let target = match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_string(),
        };
        let mut head = format!(
            "{} {target} HTTP/1.0\r\nHost: {host}:{port}\r\nConnection: close\r\n",
            request.method
        );
        for h in &request.headers {
            head.push_str(&format!("{}: {}\r\n", h.name, h.value));
        }
        let body = request.body.clone().unwrap_or_default();
        head.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
        stream.write_all(head.as_bytes()).map_err(net)?;
        stream.write_all(&body).map_err(net)?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(net)?;
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .unwrap_or(raw.len());
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(n, v)| HttpHeader {
                name: n.trim().into(),
                value: v.trim().into(),
            })
            .collect();
        let response = HttpResponse {
            status,
            url: request.url.clone(),
            headers,
            body: raw[(split + 4).min(raw.len())..].to_vec(),
        };
        if request.follow_redirects
            && (300..400).contains(&status)
            && let Some(location) = response
                .headers
                .iter()
                .find(|h| h.name.eq_ignore_ascii_case("location"))
        {
            let next = url.join(&location.value).map_err(|e| CoreError::Invalid {
                detail: e.to_string(),
            })?;
            return self.send(HttpRequest {
                url: next.to_string(),
                method: "GET".into(),
                body: None,
                ..request
            });
        }
        Ok(response)
    }
}

fn main() -> Result<(), CoreError> {
    let args: Vec<String> = std::env::args().collect();
    let kind = match args.get(1).map(String::as_str) {
        Some("komga") => ServerKind::Komga,
        Some("calibre") => ServerKind::CalibreWeb,
        _ => ServerKind::Opds,
    };
    let server = ServerConfig {
        id: new_server_id(),
        kind,
        name: String::new(),
        base_url: args.get(2).cloned().unwrap_or_default(),
        username: args.get(3).cloned().unwrap_or_default(),
        uses_api_key: false,
        kosync_url: None,
        kosync_user: None,
    };
    let device = DeviceInfo {
        id: "smoke".into(),
        name: "BookShelf (smoke test)".into(),
    };
    let client = ServerClient::new(
        server,
        args.get(4).cloned().unwrap_or_default(),
        None,
        device,
        Arc::new(PlainHttp),
    );
    client.validate()?;
    for shelf in client.home_shelves()? {
        println!(
            "shelf {:?}: {}",
            shelf.label,
            shelf
                .books
                .iter()
                .map(|b| b.title.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let root = client.catalog(None)?;
    println!(
        "catalog {}: {} folders, {} books",
        root.title,
        root.folders.len(),
        root.books.len()
    );
    if let Some(folder) = root.folders.iter().find(|f| f.reference.label.is_none()) {
        let page = client.catalog(Some(folder.reference.clone()))?;
        println!(
            "  {} → {} folders, {} books",
            folder.reference.title,
            page.folders.len(),
            page.books.len()
        );
    }
    let hits = client.search("Faust".into())?;
    println!(
        "search Faust: {}",
        hits.iter()
            .map(|b| format!("{} [{:?}]", b.title, book_format(b)))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if let Some(book) = client
        .home_shelves()?
        .first()
        .and_then(|s| s.books.first().cloned())
    {
        let book = client.reload(book)?;
        println!("reload {}: finished={:?}", book.title, book.server_finished);
        println!(
            "progress {:?}",
            client
                .remote_progress(book.clone(), None)?
                .map(|p| p.position.progress)
        );
        if kind == ServerKind::CalibreWeb {
            client.set_finished(true, book)?;
            println!("set finished: ok");
        }
    }
    Ok(())
}
