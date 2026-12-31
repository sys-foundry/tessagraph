//! Sign-in through an OpenID Connect provider: authorization code with PKCE.
//!
//! Post-quantum state. The connection to the provider prefers the hybrid
//! P-384 + ML-KEM-1024 key exchange. The signature of the ID token is the choice
//! of the provider, and the library used here knows no post-quantum one yet. The
//! token comes straight from the provider over that connection, never through the
//! browser, so a forged signature is not enough to get in.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context as _, Result};
use openidconnect::core::{
    CoreAuthDisplay, CoreAuthPrompt, CoreAuthenticationFlow, CoreErrorResponseType, CoreGenderClaim,
    CoreJsonWebKey, CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm, CoreProviderMetadata,
    CoreRevocableToken, CoreRevocationErrorResponse, CoreTokenIntrospectionResponse, CoreTokenType,
};
use openidconnect::{
    AdditionalClaims, AuthorizationCode, Client, ClientId, ClientSecret, CsrfToken, EmptyExtraTokenFields,
    HttpRequest, HttpResponse, IdTokenFields, IssuerUrl, Nonce, OAuth2TokenResponse as _, PkceCodeChallenge,
    PkceCodeVerifier, RedirectUrl, Scope, StandardErrorResponse, StandardTokenResponse, TokenResponse as _,
    UserInfoClaims,
};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq as _;

use crate::{secret, Refused};

/// How this server is known to the provider.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Exactly as the provider announces it.
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
    /// Where the provider sends people back.
    pub redirect_uri: String,
    /// Asked on top of `openid` and `profile`.
    pub scopes: Vec<String>,
    /// Claim that lists the groups of the person.
    pub groups_claim: String,
}

/// Someone the provider vouches for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub issuer: String,
    pub subject: String,
    pub login: String,
    pub name: String,
    pub groups: Vec<String>,
}

/// The first half of a sign-in.
#[derive(Debug, Clone)]
pub struct Start {
    /// Page of the provider where the browser goes.
    pub url: String,
    /// Kept by the browser that started, in a cookie: it must come back with the
    /// answer, so nobody can finish the sign-in of someone else.
    pub keep: String,
}

pub struct Provider {
    settings: Settings,
    issuer: IssuerUrl,
    http: ureq::Agent,
}

/// Every claim, since the name of the one with the groups is a setting.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Claims(serde_json::Map<String, serde_json::Value>);
impl AdditionalClaims for Claims {}

type Tokens = StandardTokenResponse<
    IdTokenFields<
        Claims,
        EmptyExtraTokenFields,
        CoreGenderClaim,
        CoreJweContentEncryptionAlgorithm,
        CoreJwsSigningAlgorithm,
    >,
    CoreTokenType,
>;
type ProviderClient<A, D, I, R, T, U> = Client<
    Claims,
    CoreAuthDisplay,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJsonWebKey,
    CoreAuthPrompt,
    StandardErrorResponse<CoreErrorResponseType>,
    Tokens,
    CoreTokenIntrospectionResponse,
    CoreRevocableToken,
    CoreRevocationErrorResponse,
    A,
    D,
    I,
    R,
    T,
    U,
>;

/// Public-key signatures only: whoever verifies an `HS256` token could make one.
const SIGNATURES: [CoreJwsSigningAlgorithm; 9] = [
    CoreJwsSigningAlgorithm::EcdsaP384Sha384,
    CoreJwsSigningAlgorithm::EcdsaP256Sha256,
    CoreJwsSigningAlgorithm::EdDsa,
    CoreJwsSigningAlgorithm::RsaSsaPssSha512,
    CoreJwsSigningAlgorithm::RsaSsaPssSha384,
    CoreJwsSigningAlgorithm::RsaSsaPssSha256,
    CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha512,
    CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha384,
    CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
];

/// Largest answer read from the provider.
const MAX_ANSWER: u64 = 1024 * 1024;
const MAX_GROUPS: usize = 1000;

/// The secret and the tokens never travel in clear outside this machine.
fn is_protected(issuer: &IssuerUrl) -> bool {
    let url = issuer.url();
    url.scheme() == "https"
        || (url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
}

fn http_client() -> Result<ureq::Agent> {
    use rustls::crypto::aws_lc_rs::{self, kx_group};
    let mut crypto = aws_lc_rs::default_provider();
    crypto.kx_groups = vec![
        kx_group::SECP384R1MLKEM1024,
        kx_group::X25519MLKEM768,
        kx_group::SECP384R1,
        kx_group::X25519,
        kx_group::SECP256R1,
    ];
    let found = rustls_native_certs::load_native_certs();
    let roots: Vec<_> = found
        .certs
        .iter()
        .map(|c| ureq::tls::Certificate::from_der(c).to_owned())
        .collect();
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(Arc::new(crypto))
        .root_certs(ureq::tls::RootCerts::new_with_certs(&roots))
        .build();
    // A redirect could lead the server to an address of the internal network.
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    Ok(config.into())
}

impl Provider {
    /// Check the settings. The provider is not contacted yet: this server starts
    /// even when the other one is down.
    pub fn new(settings: Settings) -> Result<Provider> {
        let issuer = IssuerUrl::new(settings.issuer.clone()).context("invalid OpenID Connect issuer")?;
        if !is_protected(&issuer) {
            bail!("the OpenID Connect issuer must be an https:// address");
        }
        if settings.client_secret.trim().is_empty() {
            bail!("the OpenID Connect client secret is empty");
        }
        RedirectUrl::new(settings.redirect_uri.clone()).context("invalid address of this server")?;
        Ok(Provider {
            settings,
            issuer,
            http: http_client()?,
        })
    }

    fn call(&self, request: HttpRequest) -> Result<HttpResponse, ureq::Error> {
        let mut response = self.http.run(request)?;
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER)
            .read_to_vec()?;
        let (parts, _) = response.into_parts();
        Ok(HttpResponse::from_parts(parts, body))
    }

    /// Read again for each sign-in: a provider changes its keys without notice.
    fn metadata(&self) -> Result<CoreProviderMetadata> {
        CoreProviderMetadata::discover(&self.issuer, &|r| self.call(r))
            .map_err(anyhow::Error::from)
            .context("cannot reach the identity provider")
    }

    pub fn start(&self) -> Result<Start> {
        let (state, nonce) = (secret::random()?, secret::random()?);
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let keep = format!("{state}.{nonce}.{}", verifier.secret());
        let client = ProviderClient::from_provider_metadata(
            self.metadata()?,
            ClientId::new(self.settings.client_id.clone()),
            Some(ClientSecret::new(self.settings.client_secret.clone())),
        )
        .set_redirect_uri(RedirectUrl::new(self.settings.redirect_uri.clone())?);
        let mut request = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                move || CsrfToken::new(state),
                move || Nonce::new(nonce),
            )
            .add_scope(Scope::new("profile".into()))
            .set_pkce_challenge(challenge);
        for scope in &self.settings.scopes {
            request = request.add_scope(Scope::new(scope.clone()));
        }
        let (url, _, _) = request.url();
        Ok(Start {
            url: url.to_string(),
            keep,
        })
    }

    /// The second half: `state` and `code` come from the address the provider sent
    /// the browser to, `kept` from the cookie.
    pub fn finish(&self, kept: &str, state: &str, code: &str) -> Result<Person> {
        const EXPIRED: Refused = Refused("this sign-in expired: start again");
        let mut parts = kept.split('.');
        let (Some(expected), Some(nonce), Some(verifier), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(EXPIRED.into());
        };
        if expected.is_empty() || !bool::from(expected.as_bytes().ct_eq(state.as_bytes())) {
            return Err(EXPIRED.into());
        }
        let metadata = self.metadata()?;
        let announced = metadata.id_token_signing_alg_values_supported().clone();
        let accepted = SIGNATURES.into_iter().filter(|a| announced.contains(a));
        let client = ProviderClient::from_provider_metadata(
            metadata,
            ClientId::new(self.settings.client_id.clone()),
            Some(ClientSecret::new(self.settings.client_secret.clone())),
        )
        .set_redirect_uri(RedirectUrl::new(self.settings.redirect_uri.clone())?);
        let tokens = client
            .exchange_code(AuthorizationCode::new(code.to_string()))
            .context("the identity provider announces no token address")?
            .set_pkce_verifier(PkceCodeVerifier::new(verifier.to_string()))
            .request(&|r| self.call(r))
            .context("the identity provider refused the sign-in")?;
        let id_token = tokens
            .id_token()
            .context("the identity provider sent no ID token: is the `openid` scope allowed?")?;
        // Checks the signature, the issuer, the audience, the dates and the nonce.
        let claims = id_token
            .claims(
                &client.id_token_verifier().set_allowed_algs(accepted),
                &Nonce::new(nonce.to_string()),
            )
            .context("the ID token of the identity provider is not valid")?;
        let subject = claims.subject().clone();
        let mut login = claims.preferred_username().map(|u| u.to_string());
        let mut name = claims.name().and_then(|n| n.get(None)).map(|n| n.to_string());
        let mut groups = groups_of(claims.additional_claims(), &self.settings.groups_claim);

        // Some providers keep the ID token short, and tell the rest on request.
        if login.is_none() || groups.is_none() {
            if let Ok(request) = client.user_info(tokens.access_token().clone(), Some(subject.clone())) {
                let info: UserInfoClaims<Claims, CoreGenderClaim> = request
                    .request(&|r| self.call(r))
                    .context("cannot read the profile at the identity provider")?;
                login = login.or_else(|| info.preferred_username().map(|u| u.to_string()));
                name = name.or_else(|| info.name().and_then(|n| n.get(None)).map(|n| n.to_string()));
                groups = groups.or_else(|| groups_of(info.additional_claims(), &self.settings.groups_claim));
            }
        }
        Ok(Person {
            issuer: self.issuer.to_string(),
            login: login.context("the identity provider gave no `preferred_username`")?,
            name: name.unwrap_or_default(),
            subject: subject.to_string(),
            groups: groups.unwrap_or_default(),
        })
    }
}

fn groups_of(claims: &Claims, name: &str) -> Option<Vec<String>> {
    match claims.0.get(name)? {
        serde_json::Value::Array(all) => Some(
            all.iter()
                .filter_map(|g| g.as_str())
                .take(MAX_GROUPS)
                .map(String::from)
                .collect(),
        ),
        serde_json::Value::String(one) => Some(vec![one.clone()]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(issuer: &str) -> Settings {
        Settings {
            issuer: issuer.into(),
            client_id: "tessagraph".into(),
            client_secret: "s".into(),
            redirect_uri: "https://alm.example.org/api/auth/oidc/callback".into(),
            scopes: vec![],
            groups_claim: "groups".into(),
        }
    }

    #[test]
    fn clear_text_is_for_this_machine_only() {
        for ok in [
            "https://id.example.org",
            "http://localhost:9000/x",
            "http://127.0.0.1",
            "http://[::1]:1",
            "http://[::1]",
        ] {
            assert!(Provider::new(settings(ok)).is_ok(), "{ok}");
        }
        for bad in [
            "http://id.example.org",
            "http://localhost.evil.example",
            "ftp://x",
            "http://localhost:x@evil.example",
            "http://localhost@evil.example",
            "http://127.0.0.1.evil.example/",
        ] {
            assert!(Provider::new(settings(bad)).is_err(), "{bad}");
        }
    }

    /// Refused before any request to the provider, which does not exist here.
    #[test]
    fn an_answer_needs_the_cookie_of_its_start() {
        let provider = Provider::new(settings("http://127.0.0.1:1")).unwrap();
        for (kept, state) in [
            ("", ""),
            ("..", ""),
            ("a.n.v", "b"),
            ("a.n", "a"),
            ("a.n.v.x", "a"),
        ] {
            let err = provider.finish(kept, state, "code").unwrap_err();
            assert!(err.downcast_ref::<Refused>().is_some(), "{kept} {state}: {err}");
        }
        let err = provider.finish("a.n.v", "a", "code").unwrap_err();
        assert!(err.to_string().contains("cannot reach"), "{err}");
    }

    #[test]
    fn groups_are_a_list_or_one_name() {
        let claims: Claims = serde_json::from_str(r#"{"groups":["a",3,"b"],"team":"c","n":1}"#).unwrap();
        assert_eq!(groups_of(&claims, "groups").unwrap(), ["a", "b"]);
        assert_eq!(groups_of(&claims, "team").unwrap(), ["c"]);
        assert_eq!(groups_of(&claims, "n"), None);
        assert_eq!(groups_of(&claims, "absent"), None);
    }
}
