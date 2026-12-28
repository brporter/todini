use super::{OidcResult, Provider, VerifiedIdentity, microsoft_issuer, microsoft_keys, valid_guid};
use jsonwebtoken::{
    Algorithm, DecodingKey, Validation, decode, decode_header,
    jwk::{JwkSet, KeyAlgorithm, PublicKeyUse},
};
use serde_json::Value;

const SIGN_IN: &str = "Todini.SignIn";

// Microsoft assigns different subjects to the web client and the protected API.
// The verified tenant issuer and object ID identify one user across both.
pub(super) fn object_id(claims: &Value) -> OidcResult<String> {
    claims["oid"]
        .as_str()
        .filter(|id| valid_guid(id))
        .map(str::to_owned)
        .ok_or("missing Microsoft object ID")
}

impl Provider {
    pub(super) fn verify_microsoft_access(
        &self,
        proof: &str,
        keys: Option<Value>,
    ) -> OidcResult<VerifiedIdentity> {
        let api = self.api_id.as_ref().ok_or("missing Microsoft API")?;
        let client = self.ios_id.as_ref().ok_or("missing Microsoft client")?;
        let issuer = microsoft_issuer(proof, &self.issuer)?;
        if !self.tenant_template && issuer != self.issuer {
            return Err("unexpected Microsoft tenant");
        }

        let keys = microsoft_keys(&keys.ok_or("missing Microsoft keys")?, &issuer)?;
        let key = signing_key(proof, keys)?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[api]);
        validation.set_issuer(&[&issuer]);
        validation.set_required_spec_claims(&["iss", "aud", "sub", "exp", "nbf"]);
        validation.validate_nbf = true;
        validation.leeway = 0;
        let claims = decode::<Value>(proof, &key, &validation)
            .map_err(|_| "invalid Microsoft access token")?
            .claims;

        // Only a delegated user grant to this client can create a Todini session.
        if claims["ver"] != "2.0"
            || claims["aud"] != api.as_str()
            || claims["azp"] != client.as_str()
            || claims["idtyp"] == "app"
            || claims["sub"] == ""
            || !claims["scp"].as_str().is_some_and(|scopes| {
                scopes
                    .split_ascii_whitespace()
                    .any(|scope| scope == SIGN_IN)
            })
        {
            return Err("missing Microsoft delegated permission");
        }

        Ok(VerifiedIdentity {
            issuer,
            subject: object_id(&claims)?,
            email: None,
            verified: false,
            revocation_token: None,
        })
    }
}

fn signing_key(proof: &str, keys: Value) -> OidcResult<DecodingKey> {
    let kid = decode_header(proof)
        .map_err(|_| "invalid Microsoft header")?
        .kid
        .ok_or("missing Microsoft key ID")?;
    let set: JwkSet = serde_json::from_value(keys).map_err(|_| "invalid Microsoft keys")?;
    let key = set
        .find(&kid)
        .filter(|key| {
            key.common.public_key_use == Some(PublicKeyUse::Signature)
                && matches!(key.common.key_algorithm, None | Some(KeyAlgorithm::RS256))
        })
        .ok_or("unknown Microsoft key")?;
    DecodingKey::from_jwk(key).map_err(|_| "invalid Microsoft signing key")
}
