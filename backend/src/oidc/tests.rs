use super::*;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};

#[test]
fn restrict_common_issuers() {
    let tenant = "9188040d-6c67-4c5b-b112-36a304b66dad";
    let token = format!(
        "header.{}.signature",
        URL_SAFE_NO_PAD.encode(json!({"tid": tenant}).to_string())
    );
    let issuer = microsoft_issuer(&token, "https://login.microsoftonline.com/common/v2.0").unwrap();
    assert_eq!(issuer, format!("{MS_HOST}/{tenant}/v2.0"));
    assert!(
        microsoft_issuer(
            &token,
            "https://login.microsoftonline.com/organizations/v2.0"
        )
        .is_err()
    );
    let selected = microsoft_keys(
        &json!({"keys":[{"issuer":MS_TEMPLATE},{"issuer":"https://other"},{"kid":"unscoped"}]}),
        &issuer,
    )
    .unwrap();
    assert_eq!(selected["keys"].as_array().unwrap().len(), 1);
}

const API: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const CLIENT: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const TENANT: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";
const USER: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";

fn protected_provider(api: Option<&str>) -> OidcResult<Provider> {
    Provider::from_settings("microsoft", "https://todini.example", |name| {
        match name {
            "CLIENT_ID" | "IOS_CLIENT_ID" => Some(CLIENT),
            "CLIENT_SECRET" => Some("fixture"),
            "API_CLIENT_ID" => api,
            _ => None,
        }
        .map(str::to_owned)
    })
    .map(Option::unwrap)
}

#[test]
fn microsoft_requires_separate_api() {
    assert!(protected_provider(None).unwrap().ios_config().is_none());
    assert!(protected_provider(Some(CLIENT)).is_err());
    assert!(protected_provider(Some("invalid")).is_err());
    let config = protected_provider(Some(API)).unwrap().ios_config().unwrap();
    assert_eq!(config["client"], CLIENT);
    assert_eq!(config["server"], API);
}

fn microsoft_fixture() -> (Provider, Header, EncodingKey, Value) {
    use rsa::{
        RsaPrivateKey, pkcs1::EncodeRsaPrivateKey, rand_core::OsRng, traits::PublicKeyParts,
    };

    let key = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
    let signing = EncodingKey::from_rsa_der(key.to_pkcs1_der().unwrap().as_bytes());
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("fixture".into());
    let keys = json!({"keys":[{
        "kty":"RSA", "kid":"fixture", "use":"sig", "issuer":MS_TEMPLATE,
        "n":URL_SAFE_NO_PAD.encode(key.n().to_bytes_be()),
        "e":URL_SAFE_NO_PAD.encode(key.e().to_bytes_be())
    }]});
    let mut provider = protected_provider(Some(API)).unwrap();
    let metadata = serde_json::from_value(json!({
        "issuer":provider.issuer,"authorization_endpoint":"https://example.org/authorize",
        "jwks_uri":"https://example.org/keys","response_types_supported":["code"],
        "subject_types_supported":["pairwise"],"id_token_signing_alg_values_supported":["RS256"]
    }))
    .unwrap();
    *provider.metadata.get_mut() = Some(Metadata {
        provider: metadata,
        microsoft_keys: Some(keys),
        refreshed: Instant::now(),
    });
    let now = chrono::Utc::now().timestamp();
    let issuer = format!("{MS_HOST}/{TENANT}/v2.0");
    let claims = json!({
        "iss":issuer, "tid":TENANT, "oid":USER, "sub":"api-subject", "ver":"2.0",
        "aud":API, "azp":CLIENT, "scp":"other Todini.SignIn", "nbf":now-30, "iat":now-30, "exp":now+300
    });
    (provider, header, signing, claims)
}

#[tokio::test]
async fn microsoft_api_permission() {
    let (mut provider, header, signing, claims) = microsoft_fixture();
    let sign = |claims: &Value| encode(&header, claims, &signing).unwrap();
    let issuer = format!("{MS_HOST}/{TENANT}/v2.0");
    let now = chrono::Utc::now().timestamp();
    let identity = provider
        .verify_app(sign(&claims), "unrelated".into())
        .await
        .unwrap();
    assert_eq!(identity.issuer, issuer);
    assert_eq!(identity.subject, USER);

    // Web sign-in has a different subject but must resolve to the same account.
    let web_claims = json!({
        "iss":issuer, "tid":TENANT, "oid":USER, "sub":"web-subject",
        "aud":CLIENT, "nonce":"web", "iat":now-30, "exp":now+300
    });
    let web_token = sign(&web_claims);
    assert!(
        provider
            .verify_app(web_token.clone(), "web".into())
            .await
            .is_err()
    );
    let (metadata, keys) = provider.metadata().await.unwrap();
    let web = provider
        .validate_token(
            &web_token.parse().unwrap(),
            metadata,
            keys,
            "web".into(),
            LoginAudience::Browser,
            None,
        )
        .unwrap();
    assert_eq!(
        (web.issuer, web.subject),
        (identity.issuer, identity.subject)
    );
    for (name, value) in [
        ("aud", json!(CLIENT)),
        ("aud", json!([API, CLIENT])),
        ("sub", json!("")),
        ("idtyp", json!("app")),
        ("aud", json!("https://graph.microsoft.com")),
        ("azp", json!(API)),
        ("scp", json!("Todini.SignIn.Other")),
        ("scp", Value::Null),
        ("oid", json!("")),
        ("tid", json!(USER)),
        ("iss", json!("https://example.org")),
        ("ver", json!("1.0")),
        ("exp", json!(now - 1)),
        ("nbf", json!(now + 300)),
    ] {
        let mut wrong = claims.clone();
        wrong[name] = value;
        assert!(
            provider
                .verify_app(sign(&wrong), String::new())
                .await
                .is_err(),
            "{name}"
        );
    }
    let mut advertised = provider.metadata().await.unwrap().1.unwrap();
    advertised["keys"][0]["alg"] = json!("RS256");
    assert!(
        provider
            .verify_microsoft_access(&sign(&claims), Some(advertised.clone()))
            .is_ok()
    );
    advertised["keys"][0]["alg"] = json!("RS512");
    assert!(
        provider
            .verify_microsoft_access(&sign(&claims), Some(advertised))
            .is_err()
    );

    let mut wrong_key = header.clone();
    wrong_key.kid = Some("unknown".into());
    let unknown = encode(&wrong_key, &claims, &signing).unwrap();
    assert!(provider.verify_app(unknown, String::new()).await.is_err());
    let mut tampered = sign(&claims);
    tampered.push('x');
    assert!(provider.verify_app(tampered, String::new()).await.is_err());
    provider.issuer = format!("{MS_HOST}/{USER}/v2.0");
    provider.tenant_template = false;
    assert!(
        provider
            .verify_app(sign(&claims), String::new())
            .await
            .is_err()
    );
}

#[sqlx::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn microsoft_native_session(pool: sqlx::PgPool) {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;

    let (provider, header, signing, claims) = microsoft_fixture();
    let app = crate::auth::routes(crate::auth::Auth {
        pool,
        origin: "https://todini.example".into(),
        base_path: String::new(),
        development_login: false,
        providers: std::sync::Arc::new(vec![provider]),
    });
    let post = async |endpoint: &str, body: &Value| {
        app.clone()
            .oneshot(
                Request::post(format!("/api/v1/ios/microsoft/{endpoint}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
    };
    let verifier = crate::auth::new_session().unwrap();
    let challenge = URL_SAFE_NO_PAD.encode(crate::auth::digest(&verifier));
    let start = post("challenge", &json!({"challenge":challenge})).await;
    assert_eq!(start.status(), StatusCode::OK);
    let attempt: Value =
        serde_json::from_slice(&to_bytes(start.into_body(), 4096).await.unwrap()).unwrap();
    let proof = encode(&header, &claims, &signing).unwrap();
    let login = json!({"nonce":attempt["nonce"],"verifier":verifier,"proof":proof});
    let result = post("login", &login).await;
    assert_eq!(result.status(), StatusCode::OK);
    let session: Value =
        serde_json::from_slice(&to_bytes(result.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(session["account"]["provider"], "microsoft");
    assert_ne!(session["token"], proof);
    assert_eq!(
        post("login", &login).await.status(),
        StatusCode::UNAUTHORIZED
    );
}
