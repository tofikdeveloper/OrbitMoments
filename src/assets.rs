//! UI files embedded in the executable, served on moments://app/.
use std::borrow::Cow;
use wry::http::{Request, Response};

const FILES: &[(&str, &str, &[u8])] = &[
    ("index.html", "text/html; charset=utf-8", include_bytes!("../ui/index.html")),
    ("app.css", "text/css; charset=utf-8", include_bytes!("../ui/app.css")),
    ("app.js", "text/javascript; charset=utf-8", include_bytes!("../ui/app.js")),
    ("i18n.js", "text/javascript; charset=utf-8", include_bytes!("../ui/i18n.js")),
    ("icon.png", "image/png", include_bytes!("../ui/icon.png")),
    ("icon.svg", "image/svg+xml", include_bytes!("../ui/icon.svg")),
];

pub fn lookup(path: &str) -> Option<(&'static str, &'static [u8])> {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    FILES.iter().find(|(p, _, _)| *p == path).map(|(_, t, b)| (*t, *b))
}

pub fn response(_id: wry::WebViewId, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    match lookup(request.uri().path()) {
        Some((mime, body)) => Response::builder()
            .header("Content-Type", mime)
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .header(
                "Content-Security-Policy",
                "default-src 'self'; img-src 'self' https://thumbs.moments https://clips.moments data:; media-src https://clips.moments; style-src 'self' 'unsafe-inline'; script-src 'self'",
            )
            .body(Cow::Borrowed(body))
            .unwrap(),
        None => Response::builder().status(404).body(Cow::Borrowed(&b""[..])).unwrap(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn serves_index_by_default() {
        assert_eq!(super::lookup("/").unwrap().0, "text/html; charset=utf-8");
        assert!(super::lookup("/app.js").is_some());
        assert!(super::lookup("/../Cargo.toml").is_none());
    }
}
