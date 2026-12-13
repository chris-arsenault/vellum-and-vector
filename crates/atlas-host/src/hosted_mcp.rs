//! Stateless Streamable HTTP MCP endpoint (`/mcp`) and RFC 9728 / OAuth 2.0 metadata
//! discovery (`/.well-known/*`) mounted on `atlas_api` with cryptographic Cognito JWKS
//! verification and per-subject isolation.
#![cfg(not(target_arch = "wasm32"))]

use crate::mcp::{tool_definitions, Backend, Endpoint, Server};
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::{Arc, RwLock};

pub const STREAMABLE_PROTOCOL_VERSION: &str = "2025-03-26";

/// OAuth discovery URLs published under `/.well-known/*` for remote MCP clients.
#[derive(Clone, Debug, Default)]
pub struct OAuthMetadataConfig {
    pub api_base_url: String,
    pub cognito_domain: String,
    pub jwt_issuer: String,
}

impl OAuthMetadataConfig {
    fn normalized_cognito_domain(&self) -> String {
        if self.cognito_domain.starts_with("https://") || self.cognito_domain.starts_with("http://")
        {
            self.cognito_domain.trim_end_matches('/').to_owned()
        } else {
            format!("https://{}", self.cognito_domain.trim_end_matches('/'))
        }
    }

    pub fn protected_resource(&self) -> Value {
        json!({
            "resource": self.api_base_url,
            "authorization_servers": [self.api_base_url],
            "bearer_methods_supported": ["header"],
            "scopes_supported": ["openid", "profile", "email"]
        })
    }

    pub fn authorization_server(&self) -> Value {
        let domain = self.normalized_cognito_domain();
        let issuer = self.jwt_issuer.trim_end_matches('/');
        json!({
            "issuer": self.jwt_issuer,
            "authorization_endpoint": format!("{domain}/oauth2/authorize"),
            "token_endpoint": format!("{domain}/oauth2/token"),
            "revocation_endpoint": format!("{domain}/oauth2/revoke"),
            "jwks_uri": format!("{issuer}/.well-known/jwks.json"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["S256"],
            "scopes_supported": ["openid", "profile", "email"]
        })
    }

    pub fn www_authenticate_header(&self) -> String {
        let base = self.api_base_url.trim_end_matches('/');
        format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource\"")
    }
}

/// Cryptographic JWT verifier used by unauthenticated-at-ALB `/mcp` requests.
pub trait JwtVerifier: Send + Sync {
    fn verify_subject(&self, token: &str) -> Result<String, String>;
}

#[derive(Clone, Debug, Deserialize)]
struct JwkSet {
    keys: Vec<Jwk>,
}

#[derive(Clone, Debug, Deserialize)]
struct Jwk {
    kid: String,
    n: String,
    e: String,
}

#[derive(Debug, Deserialize)]
struct VerifiedClaims {
    sub: String,
    client_id: Option<String>,
    aud: Option<Value>,
}

/// Verifies RS256 Cognito JWTs against `{issuer}/.well-known/jwks.json` with in-memory key caching.
pub struct JwksVerifier {
    issuer: String,
    allowed_client_ids: Vec<String>,
    keys: RwLock<Vec<Jwk>>,
}

impl JwksVerifier {
    pub fn new(issuer: String, allowed_client_ids: Vec<String>) -> Self {
        Self {
            issuer,
            allowed_client_ids,
            keys: RwLock::new(Vec::new()),
        }
    }

    fn jwks_url(&self) -> String {
        format!(
            "{}/.well-known/jwks.json",
            self.issuer.trim_end_matches('/')
        )
    }

    fn fetch_keys(&self) -> Result<Vec<Jwk>, String> {
        let mut resp = ureq::get(&self.jwks_url())
            .call()
            .map_err(|e| format!("JWKS fetch failed: {e}"))?;
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("JWKS body read failed: {e}"))?;
        let set: JwkSet =
            serde_json::from_str(&text).map_err(|e| format!("JWKS parse failed: {e}"))?;
        Ok(set.keys)
    }

    fn decoding_key(&self, kid: &str) -> Result<DecodingKey, String> {
        if let Ok(guard) = self.keys.read() {
            if let Some(jwk) = guard.iter().find(|k| k.kid == kid) {
                return DecodingKey::from_rsa_components(&jwk.n, &jwk.e)
                    .map_err(|e| format!("Invalid RSA JWK: {e}"));
            }
        }
        let fresh = self.fetch_keys()?;
        let found = fresh
            .iter()
            .find(|k| k.kid == kid)
            .ok_or_else(|| "Unknown JWT signing key".to_owned())
            .and_then(|jwk| {
                DecodingKey::from_rsa_components(&jwk.n, &jwk.e)
                    .map_err(|e| format!("Invalid RSA JWK: {e}"))
            })?;
        if let Ok(mut guard) = self.keys.write() {
            *guard = fresh;
        }
        Ok(found)
    }
}

impl JwtVerifier for JwksVerifier {
    fn verify_subject(&self, token: &str) -> Result<String, String> {
        let header = decode_header(token).map_err(|e| format!("Malformed JWT header: {e}"))?;
        let kid = header
            .kid
            .ok_or_else(|| "JWT header missing kid".to_owned())?;
        let key = self.decoding_key(&kid)?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[self.issuer.as_str()]);
        validation.validate_aud = false;
        let data = decode::<VerifiedClaims>(token, &key, &validation)
            .map_err(|e| format!("JWT verification failed: {e}"))?;
        if !self.allowed_client_ids.is_empty()
            && !claims_match_client(&data.claims, &self.allowed_client_ids)
        {
            return Err("JWT client mismatch".into());
        }
        if data.claims.sub.trim().is_empty() {
            return Err("JWT missing subject".into());
        }
        Ok(data.claims.sub)
    }
}

fn claims_match_client(claims: &VerifiedClaims, allowed: &[String]) -> bool {
    if let Some(cid) = &claims.client_id {
        if allowed.iter().any(|a| a == cid) {
            return true;
        }
    }
    match &claims.aud {
        Some(Value::String(s)) => allowed.iter().any(|a| a == s),
        Some(Value::Array(arr)) => arr
            .iter()
            .any(|v| v.as_str().is_some_and(|s| allowed.iter().any(|a| a == s))),
        _ => false,
    }
}

/// Sends each token to the verifier for its issuer: the Ahara pool for signed-in users and
/// chat agents, the `ahara-auth` key issuer for API keys. The chosen verifier checks the
/// signature and the issuer itself.
pub struct ByIssuer {
    verifiers: Vec<(String, Arc<dyn JwtVerifier>)>,
}

impl ByIssuer {
    pub fn new(verifiers: Vec<(String, Arc<dyn JwtVerifier>)>) -> Self {
        Self { verifiers }
    }
}

impl JwtVerifier for ByIssuer {
    fn verify_subject(&self, token: &str) -> Result<String, String> {
        let issuer = unverified_issuer(token).ok_or_else(|| "JWT missing issuer".to_owned())?;
        let (_, verifier) = self
            .verifiers
            .iter()
            .find(|(accepted, _)| *accepted == issuer)
            .ok_or_else(|| "JWT issuer not accepted".to_owned())?;
        verifier.verify_subject(token)
    }
}

fn unverified_issuer(token: &str) -> Option<String> {
    use base64::Engine;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let claims: Value = serde_json::from_slice(&bytes).ok()?;
    claims.get("iss")?.as_str().map(str::to_owned)
}

/// Static RSA PEM/DER key verifier for tests without network access.
pub struct StaticVerifier {
    key: DecodingKey,
    issuer: String,
    allowed_client_ids: Vec<String>,
}

impl StaticVerifier {
    pub fn from_rsa_pem(
        pem: &[u8],
        issuer: String,
        allowed_client_ids: Vec<String>,
    ) -> Result<Arc<Self>, String> {
        let key = DecodingKey::from_rsa_pem(pem).map_err(|e| e.to_string())?;
        Ok(Arc::new(Self {
            key,
            issuer,
            allowed_client_ids,
        }))
    }
}

impl JwtVerifier for StaticVerifier {
    fn verify_subject(&self, token: &str) -> Result<String, String> {
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[self.issuer.as_str()]);
        validation.validate_aud = false;
        let data = decode::<VerifiedClaims>(token, &self.key, &validation)
            .map_err(|e| format!("JWT verification failed: {e}"))?;
        if !self.allowed_client_ids.is_empty()
            && !claims_match_client(&data.claims, &self.allowed_client_ids)
        {
            return Err("JWT client mismatch".into());
        }
        Ok(data.claims.sub)
    }
}

/// Backend bridge used by [`handle_mcp_message`] to dispatch both existing map tools and
/// hosted async generation jobs directly on `HostedCore` for an authenticated subject.
pub trait HostedMcpOps: Backend {
    fn site_origin(&self) -> &str;
    fn start_generation(&self, args: &Value) -> Result<Value, String>;
    fn job_status(&self, args: &Value) -> Result<Value, String>;
    fn cancel_job(&self, args: &Value) -> Result<Value, String>;
}

/// Direct website link opening `map_id` in the Vellum & Vector editor.
pub fn map_editor_url(site_origin: &str, map_id: &str) -> String {
    format!("{}/?map={map_id}", site_origin.trim_end_matches('/'))
}

/// Full MCP tool list for hosted AWS: all existing authoring/read tools plus async generation jobs.
pub fn hosted_tool_definitions() -> Value {
    let mut tools = tool_definitions().to_vec();
    tools.extend([
        json!({
            "name": "start_generation",
            "description": "Start an asynchronous world or region generation job. Returns jobId and status; poll job_status until succeeded to get the published map reference and direct website URL.",
            "inputSchema": {
                "type": "object",
                "required": ["name"],
                "properties": {
                    "name": { "type": "string", "description": "Display name for the generated map." },
                    "seed": { "type": "integer" },
                    "quality": { "type": "string", "enum": ["draft", "standard", "fine"] },
                    "adaptive": { "type": "integer" },
                    "targetThrough": { "type": "integer", "description": "Optional stage group index to stop at (omit for all stages)." },
                    "selection": { "type": "object", "description": "Optional parent RegionSelection to refine a child region or city." },
                    "local": { "type": "object", "description": "Optional LocalScale for city or ground/street refinement." }
                }
            }
        }),
        json!({
            "name": "job_status",
            "description": "Read the current status, stage progress, published map reference, and direct editor URL of a generation job.",
            "inputSchema": {
                "type": "object",
                "required": ["jobId"],
                "properties": {
                    "jobId": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "cancel_job",
            "description": "Cancel an in-progress generation job so no further stages run or update the map head.",
            "inputSchema": {
                "type": "object",
                "required": ["jobId"],
                "properties": {
                    "jobId": { "type": "string" }
                }
            }
        }),
    ]);
    Value::Array(tools)
}

/// Process one Streamable HTTP MCP JSON-RPC message; returns `None` for notifications (HTTP 202).
pub fn handle_mcp_message<O: HostedMcpOps>(ops: &O, message: &Value) -> Option<Value> {
    let method = match message.get("method").and_then(Value::as_str) {
        Some(m) => m,
        None => {
            return message.get("id").map(|id| {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":"A request needs a method"}})
            });
        }
    };
    let id = message.get("id")?.clone();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": STREAMABLE_PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "vellum-and-vector-mcp", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": hosted_tool_definitions() })),
        "tools/call" => dispatch_hosted_tool(ops, &params),
        other => Err((-32601, format!("Method not found: {other}"))),
    };
    Some(match result {
        Ok(res) => json!({"jsonrpc":"2.0","id":id,"result":res}),
        Err((code, msg)) => json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}}),
    })
}

fn dispatch_hosted_tool<O: HostedMcpOps>(ops: &O, params: &Value) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call needs a tool name".to_owned()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    let raw = match name {
        "start_generation" => ops.start_generation(&args),
        "job_status" => ops.job_status(&args),
        "cancel_job" => ops.cancel_job(&args),
        _ => return forward_standard_tool(ops, name, &args),
    };
    Ok(match raw {
        Ok(mut val) => {
            attach_job_url(&mut val, ops.site_origin());
            mcp_text_result(&val, false)
        }
        Err(msg) => mcp_text_result(&Value::String(msg), true),
    })
}

fn forward_standard_tool<O: HostedMcpOps>(
    ops: &O,
    name: &str,
    args: &Value,
) -> Result<Value, (i64, String)> {
    let server = Server::new(RefBackend(ops));
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": name, "arguments": args }
    });
    let Some(mut reply) = server.handle(&req) else {
        return Err((-32603, "Empty MCP response".into()));
    };
    if let Some(err) = reply.get("error") {
        let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32603);
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Tool call error")
            .to_owned();
        return Err((code, msg));
    }
    let Some(result) = reply.get_mut("result") else {
        return Err((-32603, "Missing MCP result".into()));
    };
    if result.get("isError").and_then(Value::as_bool) != Some(true) && name == "create_map" {
        enrich_created_map_url(result, ops.site_origin());
    }
    Ok(result.take())
}

fn enrich_created_map_url(result: &mut Value, site_origin: &str) {
    let Some(text) = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return;
    };
    let Ok(mut parsed) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    if let Some(map_id) = parsed.pointer("/map/mapId").and_then(Value::as_str) {
        parsed["url"] = Value::String(map_editor_url(site_origin, map_id));
        if let Some(slot) = result.pointer_mut("/content/0/text") {
            *slot = Value::String(serde_json::to_string_pretty(&parsed).unwrap_or(text));
        }
    }
}

fn attach_job_url(val: &mut Value, site_origin: &str) {
    if let Some(map_id) = val.get("publishedMapId").and_then(Value::as_str) {
        val["url"] = Value::String(map_editor_url(site_origin, map_id));
    }
}

fn mcp_text_result(value: &Value, is_error: bool) -> Value {
    let text = match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    };
    let mut out = json!({ "content": [{ "type": "text", "text": text }] });
    if is_error {
        out["isError"] = Value::Bool(true);
    }
    out
}

struct RefBackend<'a, B: Backend>(&'a B);

impl<B: Backend> Backend for RefBackend<'_, B> {
    fn call(&self, endpoint: Endpoint, body: &Value) -> Result<Value, String> {
        self.0.call(endpoint, body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Named(&'static str);

    impl JwtVerifier for Named {
        fn verify_subject(&self, _token: &str) -> Result<String, String> {
            Ok(self.0.to_owned())
        }
    }

    fn token_from(issuer: &str) -> String {
        use base64::Engine;
        let encode =
            |v: &Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
        format!(
            "{}.{}.sig",
            encode(&json!({"alg": "RS256"})),
            encode(&json!({"iss": issuer, "sub": "s"}))
        )
    }

    #[test]
    fn by_issuer_sends_each_token_to_its_issuers_verifier() {
        let verifiers = ByIssuer::new(vec![
            (
                "https://pool".into(),
                Arc::new(Named("pool")) as Arc<dyn JwtVerifier>,
            ),
            (
                "https://keys".into(),
                Arc::new(Named("keys")) as Arc<dyn JwtVerifier>,
            ),
        ]);
        assert_eq!(
            verifiers.verify_subject(&token_from("https://pool")),
            Ok("pool".into())
        );
        assert_eq!(
            verifiers.verify_subject(&token_from("https://keys")),
            Ok("keys".into())
        );
        assert!(verifiers
            .verify_subject(&token_from("https://other"))
            .is_err());
        assert!(verifiers.verify_subject("not-a-jwt").is_err());
    }

    #[test]
    fn oauth_discovery_metadata_formats_cognito_and_resource_urls() {
        let meta = OAuthMetadataConfig {
            api_base_url: "https://api.maps.ahara.io".into(),
            cognito_domain: "auth.services.ahara.io".into(),
            jwt_issuer: "https://cognito-idp.us-east-1.amazonaws.com/us-east-1_abc".into(),
        };
        let pr = meta.protected_resource();
        assert_eq!(pr["resource"], "https://api.maps.ahara.io");
        assert_eq!(pr["authorization_servers"][0], "https://api.maps.ahara.io");

        let authz = meta.authorization_server();
        assert_eq!(
            authz["authorization_endpoint"],
            "https://auth.services.ahara.io/oauth2/authorize"
        );
        assert_eq!(
            authz["token_endpoint"],
            "https://auth.services.ahara.io/oauth2/token"
        );
        assert_eq!(
            authz["jwks_uri"],
            "https://cognito-idp.us-east-1.amazonaws.com/us-east-1_abc/.well-known/jwks.json"
        );
    }

    #[test]
    fn map_editor_url_builds_direct_query_link() {
        assert_eq!(
            map_editor_url("https://maps.ahara.io/", "abc-123"),
            "https://maps.ahara.io/?map=abc-123"
        );
    }
}
