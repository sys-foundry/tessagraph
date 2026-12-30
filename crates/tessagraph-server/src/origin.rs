//! Who may talk to the server from a browser.
//!
//! The API has no authentication, and listening on the local machine does not
//! keep the browser out: any web page can send it requests. Two rules stop
//! them. The `Host` must name this server, or a page could reach it under a
//! name of its own (DNS rebinding) and read the answers. A write that carries
//! an `Origin` must come from the page this server sent: same scheme, same
//! name, same port.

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

/// The public address given with `--allow-host`, as a browser writes it in
/// `Origin`: `alm.example.org` → `https://alm.example.org`. A proxy that
/// authenticates provides HTTPS, so another scheme must be asked for.
pub fn public_origin(given: &str) -> Result<String, String> {
    let given = given.trim().to_ascii_lowercase();
    let (scheme, authority) = given.split_once("://").unwrap_or(("https", &given));
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    // Browsers write the port as a plain number: `:08443` is `:8443`.
    let (authority, port_ok) = match authority.rsplit_once(':') {
        Some((name, port)) if !port.ends_with(']') => match port.parse::<u16>() {
            Ok(port) => (format!("{name}:{port}"), true),
            Err(_) => (authority.to_string(), false),
        },
        _ => (authority.to_string(), true),
    };
    let odd = |c: char| c.is_whitespace() || "/?#@*,\\".contains(c);
    if !matches!(scheme, "http" | "https")
        || host_name(&authority).is_empty()
        || authority.contains(odd)
        || !port_ok
    {
        return Err("expected a name, or `https://name[:port]`".to_string());
    }
    // Browsers leave the usual port out.
    let usual = if scheme == "https" { ":443" } else { ":80" };
    let authority = authority.strip_suffix(usual).unwrap_or(&authority);
    Ok(format!("{scheme}://{authority}"))
}

/// `allowed` holds the origins made by `public_origin`.
fn check(
    method: &Method,
    host: Option<&str>,
    origin: Option<&str>,
    allowed: &[String],
) -> Option<&'static str> {
    let listed = |authority: &str| {
        allowed
            .iter()
            .filter_map(|a| a.split_once("://"))
            .any(|(_, a)| host_name(a).eq_ignore_ascii_case(host_name(authority)))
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
        if allowed.iter().any(|a| a.eq_ignore_ascii_case(origin)) {
            return true;
        }
        // Reached directly, without a proxy. This server speaks plain HTTP; a
        // name on the usual port, or on the port given with --allow-host, is
        // that of a proxy, whose origin is in the list, and its unprotected
        // twin is not the same site.
        let proxied = |h: &str| public_origin(h).is_ok_and(|o| allowed.contains(&o));
        origin.split_once("://").is_some_and(|(scheme, authority)| {
            host.is_some_and(|h| {
                h.eq_ignore_ascii_case(authority)
                    && if scheme.eq_ignore_ascii_case("http") {
                        (own(h) || h.contains(':')) && !proxied(h)
                    } else {
                        own(h)
                    }
            })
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
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn only_the_server_s_own_pages_and_names_are_accepted() {
        let allowed = vec![public_origin("ALM.example.org").unwrap()];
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
            // Behind a proxy that keeps the host, or rewrites it.
            (
                Method::Post,
                Some("alm.example.org"),
                Some("https://alm.example.org"),
                true,
            ),
            // The same name, but not the same site.
            (
                Method::Post,
                Some("alm.example.org"),
                Some("http://alm.example.org"),
                false,
            ),
            (
                Method::Post,
                Some("127.0.0.1:7801"),
                Some("https://alm.example.org:8443"),
                false,
            ),
            // Without a proxy, under the name of the machine.
            (
                Method::Post,
                Some("alm.example.org:7801"),
                Some("http://alm.example.org:7801"),
                true,
            ),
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

    #[test]
    fn the_unprotected_twin_of_a_proxy_is_another_site_on_any_port() {
        let allowed = vec![public_origin("https://alm.example.org:8443").unwrap()];
        for (host, origin, accepted) in [
            ("alm.example.org:8443", "https://alm.example.org:8443", true),
            ("alm.example.org:8443", "http://alm.example.org:8443", false),
            ("alm.example.org:7801", "http://alm.example.org:7801", true),
        ] {
            let refused = check(&Method::Post, Some(host), Some(origin), &allowed);
            assert_eq!(refused.is_none(), accepted, "{host} {origin}");
        }
        // An address and the local machine follow the same rule.
        for name in ["127.0.0.1", "localhost", "[::1]"] {
            let allowed = vec![public_origin(&format!("https://{name}:8443")).unwrap()];
            for (port, scheme, accepted) in
                [(8443, "https", true), (8443, "http", false), (7801, "http", true)]
            {
                let host = format!("{name}:{port}");
                let origin = format!("{scheme}://{host}");
                let refused = check(&Method::Post, Some(&host), Some(&origin), &allowed);
                assert_eq!(refused.is_none(), accepted, "{origin}");
            }
        }
        let usual = vec![public_origin("alm.example.org").unwrap()];
        let twin = Some("http://alm.example.org:443");
        assert!(check(&Method::Post, Some("alm.example.org:443"), twin, &usual).is_some());
    }

    #[test]
    fn a_public_address_is_written_as_a_browser_does() {
        for (given, origin) in [
            ("alm.example.org", "https://alm.example.org"),
            ("alm.example.org:8443", "https://alm.example.org:8443"),
            ("https://ALM.example.org:443/", "https://alm.example.org"),
            ("http://alm.lan:80", "http://alm.lan"),
            ("alm.example.org:08443", "https://alm.example.org:8443"),
            ("alm.example.org:0443", "https://alm.example.org"),
            ("[2001:db8::1]:08443", "https://[2001:db8::1]:8443"),
            ("https://[2001:db8::1]", "https://[2001:db8::1]"),
        ] {
            assert_eq!(public_origin(given).as_deref(), Ok(origin));
        }
        for given in [
            "",
            "https://",
            "ftp://alm.lan",
            "alm.lan/app",
            "alm.lan:port",
            "*.lan",
            "a b",
        ] {
            assert!(public_origin(given).is_err(), "{given}");
        }
    }
}
