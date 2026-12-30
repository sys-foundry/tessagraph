//! Who may talk to the server from a browser.
//!
//! The API has no authentication, and listening on the local machine does not
//! keep the browser out: any web page can send it requests. Two rules stop
//! them. The `Host` must name this server, or a page could reach it under a
//! name of its own (DNS rebinding) and read the answers. A write that carries
//! an `Origin` must come from the page this server sent.

use tiny_http::{Method, Request};

/// The reason to refuse a request, if there is one.
pub(crate) fn refusal(request: &Request, allowed: &[String]) -> Option<&'static str> {
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|h| h.field.equiv(name))
            .map(|h| h.value.as_str())
    };
    check(request.method(), header("Host"), header("Origin"), allowed)
}

fn check(
    method: &Method,
    host: Option<&str>,
    origin: Option<&str>,
    allowed: &[String],
) -> Option<&'static str> {
    let listed = |authority: &str| {
        allowed
            .iter()
            .any(|a| a.eq_ignore_ascii_case(host_name(authority)))
    };
    // No rebinding is possible with an address: only a name can be moved.
    let own = |authority: &str| {
        let name = host_name(authority);
        name.eq_ignore_ascii_case("localhost") || name.parse::<std::net::IpAddr>().is_ok()
    };
    if host.is_some_and(|h| !own(h) && !listed(h)) {
        return Some("unknown host name: start the server with --allow-host to accept it");
    }
    if matches!(method, Method::Get | Method::Head) {
        return None;
    }
    let same = |origin: &str| {
        origin.split_once("://").is_some_and(|(_, authority)| {
            listed(authority) || host.is_some_and(|h| h.eq_ignore_ascii_case(authority))
        })
    };
    if origin.is_some_and(|o| !same(o)) {
        return Some("this request comes from another site");
    }
    None
}

/// `[::1]:7801` → `::1`, `localhost:7801` → `localhost`.
fn host_name(authority: &str) -> &str {
    let authority = authority.trim();
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    authority.split(':').next().unwrap_or(authority)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_server_s_own_pages_and_names_are_accepted() {
        let allowed = vec!["alm.example.org".to_string()];
        let cases = [
            // method, host, origin, accepted
            (Method::Get, Some("localhost:7801"), None, true),
            (Method::Get, Some("127.0.0.1:7801"), None, true),
            (Method::Get, Some("[::1]:7801"), None, true),
            (Method::Get, Some("192.168.1.20:7801"), None, true),
            (Method::Get, Some("ALM.example.org"), None, true),
            (Method::Get, Some("evil.example"), None, false),
            (Method::Get, Some("localhost.evil.example"), None, false),
            (Method::Get, Some("127.0.0.1.evil.example"), None, false),
            // A script or the command line sends no origin.
            (Method::Post, Some("localhost:7801"), None, true),
            (Method::Post, None, None, true),
            (
                Method::Post,
                Some("localhost:7801"),
                Some("http://localhost:7801"),
                true,
            ),
            // Behind a proxy that rewrites the host.
            (
                Method::Post,
                Some("127.0.0.1:7801"),
                Some("https://alm.example.org"),
                true,
            ),
            (
                Method::Post,
                Some("localhost:7801"),
                Some("https://evil.example"),
                false,
            ),
            (
                Method::Patch,
                Some("localhost:7801"),
                Some("http://localhost:3000"),
                false,
            ),
            (Method::Delete, Some("localhost:7801"), Some("null"), false),
        ];
        for (method, host, origin, accepted) in cases {
            let refused = check(&method, host, origin, &allowed);
            assert_eq!(refused.is_none(), accepted, "{method} {host:?} {origin:?}");
        }
    }
}
