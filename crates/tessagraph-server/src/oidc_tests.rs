//! Signing in through an identity provider, played here by a small server.

use std::sync::{Arc, Mutex};

use openidconnect::core::{
    CoreEdDsaPrivateSigningKey, CoreGenderClaim, CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm,
};
use openidconnect::{
    AdditionalClaims, Audience, EndUserUsername, IdToken, IdTokenClaims, IssuerUrl, JsonWebKeyId, Nonce,
    PrivateSigningKey, StandardClaims, SubjectIdentifier,
};
use serde_json::json;
use tessagraph_auth::oidc::{Provider, Settings};
use tessagraph_auth::{Role, SubjectKind};
use tiny_http::{Response, Server};

use crate::access_tests::{site_with, Reply, Site};
use crate::{param, urldecode};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Groups {
    groups: Vec<String>,
}
impl AdditionalClaims for Groups {}

/// What the provider says about the next person.
#[derive(Clone)]
struct Says {
    subject: String,
    login: String,
    nonce: String,
    audience: String,
    /// Another key than the one it publishes.
    forged: bool,
}

struct Idp {
    issuer: String,
    says: Arc<Mutex<Says>>,
    /// Body of the last request for tokens.
    asked: Arc<Mutex<String>>,
}

/// A key made of zeros, or nearly: it protects nothing.
fn key(last: char) -> CoreEdDsaPrivateSigningKey {
    let pem = format!(
        "-----BEGIN PRIVATE KEY-----\nMC4CAQAwBQYDK2VwBCIEI{}{last}\n-----END PRIVATE KEY-----\n",
        "A".repeat(42)
    );
    CoreEdDsaPrivateSigningKey::from_ed25519_pem(&pem, Some(JsonWebKeyId::new("k".into()))).unwrap()
}

fn id_token(issuer: &str, says: &Says) -> String {
    let now = std::time::SystemTime::now();
    let claims = IdTokenClaims::new(
        IssuerUrl::new(issuer.into()).unwrap(),
        vec![Audience::new(says.audience.clone())],
        (now + std::time::Duration::from_secs(60)).into(),
        now.into(),
        StandardClaims::new(SubjectIdentifier::new(says.subject.clone()))
            .set_preferred_username(Some(EndUserUsername::new(says.login.clone()))),
        Groups {
            groups: vec!["testers".into()],
        },
    )
    .set_nonce(Some(Nonce::new(says.nonce.clone())));
    let signer = key(if says.forged { 'B' } else { 'A' });
    IdToken::<Groups, CoreGenderClaim, CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm>::new(
        claims,
        &signer,
        CoreJwsSigningAlgorithm::EdDsa,
        None,
        None,
    )
    .unwrap()
    .to_string()
}

fn idp() -> Idp {
    let server = Server::http("127.0.0.1:0").unwrap();
    let issuer = format!("http://{}", server.server_addr().to_ip().unwrap());
    let says = Arc::new(Mutex::new(Says {
        subject: "42".into(),
        login: "anna".into(),
        nonce: String::new(),
        audience: "tessagraph".into(),
        forged: false,
    }));
    let asked = Arc::new(Mutex::new(String::new()));
    let (base, said, seen) = (issuer.clone(), Arc::clone(&says), Arc::clone(&asked));
    std::thread::spawn(move || {
        for mut request in server.incoming_requests() {
            let answer = match request.url() {
                "/.well-known/openid-configuration" => json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/authorize"),
                    "token_endpoint": format!("{base}/token"),
                    "jwks_uri": format!("{base}/keys"),
                    "response_types_supported": ["code"],
                    "subject_types_supported": ["public"],
                    "id_token_signing_alg_values_supported": ["EdDSA"],
                }),
                "/keys" => json!({ "keys": [key('A').as_verification_key()] }),
                _ => {
                    let mut body = String::new();
                    request.as_reader().read_to_string(&mut body).unwrap();
                    *seen.lock().unwrap() = body;
                    let token = id_token(&base, &said.lock().unwrap());
                    json!({ "access_token": "a", "token_type": "bearer", "id_token": token })
                }
            };
            let kind = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            let _ = request.respond(Response::from_string(answer.to_string()).with_header(kind));
        }
    });
    Idp { issuer, says, asked }
}

fn provider(issuer: &str) -> Provider {
    Provider::new(Settings {
        issuer: issuer.into(),
        client_id: "tessagraph".into(),
        client_secret: "shared".into(),
        redirect_uri: "http://localhost/api/auth/oidc/callback".into(),
        scopes: vec!["groups_name".into()],
        groups_claim: "groups".into(),
    })
    .unwrap()
}

fn location(reply: &Reply) -> String {
    assert_eq!(reply.status, 302, "{}", reply.body);
    let line = reply.head.lines().find(|l| l.starts_with("Location: ")).unwrap();
    line.trim_start_matches("Location: ").to_string()
}

/// The first half: the cookie of the browser, and the state the provider gives back.
fn start(site: &Site, idp: &Idp) -> (String, String) {
    let reply = site.get("", "/api/auth/oidc/start");
    let to = location(&reply);
    let (page, query) = to.split_once('?').unwrap();
    assert_eq!(page, format!("{}/authorize", idp.issuer));
    assert_eq!(param(query, "code_challenge_method").unwrap(), "S256");
    assert!(param(query, "scope")
        .unwrap()
        .replace('+', " ")
        .contains("groups_name"));
    idp.says.lock().unwrap().nonce = param(query, "nonce").unwrap();
    let line = reply.head.lines().find(|l| l.contains("tg_oidc=")).unwrap();
    for part in ["HttpOnly", "SameSite=Lax", "Path=/api/auth/oidc"] {
        assert!(line.contains(part), "{line}");
    }
    let kept = line.split_once(": ").unwrap().1.split(';').next().unwrap();
    (format!("Cookie: {kept}"), param(query, "state").unwrap())
}

fn finish(site: &Site, browser: &str, state: &str) -> Reply {
    site.get(
        browser,
        &format!("/api/auth/oidc/callback?code=c0de&state={state}"),
    )
}

/// What the sign-in page will show.
fn problem(reply: &Reply) -> String {
    assert!(!reply.head.contains("tg_session="), "nobody signs in");
    let to = location(reply);
    urldecode(
        to.strip_prefix("/#sign-in-error=")
            .unwrap_or_else(|| panic!("{to}")),
    )
}

#[test]
fn the_provider_brings_the_person_and_their_groups() {
    let idp = idp();
    let site = site_with(Some(provider(&idp.issuer)));
    site.accounts()
        .set_role(
            "test",
            SubjectKind::Group,
            "testers",
            "open",
            Some(Role::Reviewer),
        )
        .unwrap();
    assert_eq!(site.get("", "/api/auth/me").json()["provider"], true);
    let (browser, state) = start(&site, &idp);
    let reply = finish(&site, &browser, &state);
    assert_eq!(location(&reply), "/");
    let who = format!("Cookie: {}", reply.cookie());
    let me = site.get(&who, "/api/auth/me").json();
    assert_eq!(
        (&me["user"]["login"], &me["user"]["external"]),
        (&json!("anna"), &json!(true))
    );
    let list = site.get(&who, "/api/projects").json();
    assert_eq!(list["projects"][0]["role"], "reviewer", "{list}");
    let asked = idp.asked.lock().unwrap().clone();
    assert!(
        asked.contains("code_verifier=") && asked.contains("code=c0de"),
        "{asked}"
    );
}

#[test]
fn an_answer_that_is_not_ours_is_refused() {
    let idp = idp();
    let site = site_with(Some(provider(&idp.issuer)));
    // From another browser, or for another start.
    let (browser, state) = start(&site, &idp);
    assert!(problem(&finish(&site, "", &state)).contains("expired"));
    assert!(problem(&finish(&site, &browser, "other")).contains("expired"));
    let cancelled = site.get(&browser, "/api/auth/oidc/callback?error=access_denied");
    assert!(problem(&cancelled).contains("did not let you in"));
    let refused = site.journal();
    assert_eq!(refused.len(), 3);
    assert!(refused
        .iter()
        .all(|e| e.outcome == "refused" && e.target == "identity provider"));

    type Change = fn(&mut Says);
    let wrong: [(&str, Change); 3] = [
        ("nonce", |s| s.nonce = "replayed".into()),
        ("audience", |s| s.audience = "another server".into()),
        ("signature", |s| s.forged = true),
    ];
    for (what, change) in wrong {
        let honest = idp.says.lock().unwrap().clone();
        let (browser, state) = start(&site, &idp);
        change(&mut idp.says.lock().unwrap());
        let said = problem(&finish(&site, &browser, &state));
        assert!(said.contains("server log"), "{what}: {said}");
        *idp.says.lock().unwrap() = honest;
    }
    assert_eq!(site.accounts().users().unwrap().len(), 0);
}

#[test]
fn the_login_of_someone_else_opens_nothing() {
    let idp = idp();
    let site = site_with(Some(provider(&idp.issuer)));
    site.accounts().add_user("test", "anna", "", true).unwrap();
    let (browser, state) = start(&site, &idp);
    assert!(problem(&finish(&site, &browser, &state)).contains("already uses your login"));

    idp.says.lock().unwrap().login = "bob".into();
    let (browser, state) = start(&site, &idp);
    assert_eq!(location(&finish(&site, &browser, &state)), "/");
    site.accounts().set_active("test", "bob", false).unwrap();
    let (browser, state) = start(&site, &idp);
    assert!(problem(&finish(&site, &browser, &state)).contains("blocked"));
}

#[test]
fn a_provider_that_is_down_or_absent_is_explained() {
    let site = site_with(Some(provider("http://127.0.0.1:1")));
    assert!(problem(&site.get("", "/api/auth/oidc/start")).contains("server log"));
    let site = site_with(None);
    for path in ["start", "callback"] {
        assert_eq!(site.get("", &format!("/api/auth/oidc/{path}")).status, 404);
    }
}
