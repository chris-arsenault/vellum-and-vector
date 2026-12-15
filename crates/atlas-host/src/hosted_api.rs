//! Hosted AWS Lambda HTTP API handler (`lambda_http`) backed by TLS PostGIS,
//! S3 range-readable assets (`MapFiles` + `S3AssetStore`), account subject isolation
//! (`map.owners`), and persisted terrain undo (`map.terrain_history`).

use crate::{
    authored_maps::{self, AuthoredCall, AuthoredResult},
    authored_terrain::PostgresTerrainLog,
    hosted_jobs::{GenerationJobSpec, JobOrchestrator},
    hosted_mcp::{
        handle_mcp_message, HostedMcpOps, JwtVerifier, OAuthMetadataConfig,
        STREAMABLE_PROTOCOL_VERSION,
    },
    map_http::assets::byte_range,
    mcp::{Backend as McpBackend, Endpoint as McpEndpoint},
    store_s3::rds_tls_connector,
    structure_maps::StructureCall,
};
use atlas_gis::{
    map_files::{asset_path, MapFiles},
    map_protocol::{EditingCall, LibraryCall, NavigationCall, ReadCall},
    map_store::{codec, MapAccess},
    postgres_maps::{NewGenerationJob, PostgresMaps},
};
use atlas_map::{Id, MapRef};
use base64::Engine;
use lambda_http::{Body, Request, Response};
use serde_json::json;
use std::{
    collections::BTreeSet,
    io,
    sync::{mpsc, Arc, Mutex},
};

/// Inline S3 responses stay well under ALB's 1 MiB Lambda payload limit; larger ranges or
/// full-file downloads redirect to a short-lived S3 presigned URL.
const INLINE_ASSET_LIMIT: u64 = 512 * 1024;
const PRESIGN_TTL_SECS: u64 = 300;

/// Database connection mode for the hosted API.
#[derive(Clone)]
pub enum DbConfig {
    /// AWS RDS PostgreSQL over verified `rustls` TLS (`sslmode=require`).
    RdsTls { url: String },
    /// Plain TCP PostgreSQL for local/Docker integration tests.
    Plain { url: String },
}

impl DbConfig {
    pub fn connect(&self) -> io::Result<PostgresMaps> {
        match self {
            Self::RdsTls { url } => PostgresMaps::connect_tls(url, rds_tls_connector()?),
            Self::Plain { url } => PostgresMaps::connect(url),
        }
    }
}

/// Runtime configuration for [`HostedService`].
#[derive(Clone)]
pub struct HostedConfig {
    pub db: DbConfig,
    pub site_origin: String,
    pub jwt_issuer: Option<String>,
    pub allowed_client_ids: Vec<String>,
    /// Ahara API key tokens, which the edge swaps keys for and the ALB key rule checks.
    pub key_auth: Option<KeyAuth>,
}

/// Issuer and audience of the JWTs `ahara-auth` exchanges Ahara API keys for.
#[derive(Clone, Debug)]
pub struct KeyAuth {
    pub issuer: String,
    /// This API's base URL, as registered in the `ahara-auth` app registry.
    pub audience: String,
}

type WorkerJob = (
    DispatchRequest,
    tokio::sync::oneshot::Sender<Result<Response<Body>, ApiError>>,
);

/// Shared state across Lambda invocations on one warm execution environment.
///
/// Blocking GIS/PostGIS operations execute on a dedicated OS thread outside the Tokio
/// runtime so `postgres::Client` (which manages its own internal runtime) and
/// `S3AssetStore` (`Handle::block_on`) never nest Tokio runtimes.
pub struct HostedService {
    config: HostedConfig,
    oauth_meta: Option<OAuthMetadataConfig>,
    mcp_verifier: Option<Arc<dyn JwtVerifier>>,
    worker: Mutex<mpsc::Sender<WorkerJob>>,
}

struct HostedCore {
    config: HostedConfig,
    files: MapFiles,
    orchestrator: Option<Arc<dyn JobOrchestrator>>,
    db: Mutex<Option<PostgresMaps>>,
}

struct DispatchRequest {
    subject: String,
    method: String,
    path: String,
    content_type: Option<String>,
    range: Option<String>,
    body: Vec<u8>,
}

struct AssetTarget<'a> {
    map: &'a str,
    revision: &'a str,
    asset: &'a str,
}

#[derive(Debug)]
struct ApiError {
    status: u16,
    message: String,
}

impl ApiError {
    fn unauthorized(msg: impl Into<String>) -> Self {
        Self {
            status: 401,
            message: msg.into(),
        }
    }
    fn forbidden(msg: impl Into<String>) -> Self {
        Self {
            status: 403,
            message: msg.into(),
        }
    }
    fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: 400,
            message: msg.into(),
        }
    }
    fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: 404,
            message: msg.into(),
        }
    }
    fn not_implemented(msg: impl Into<String>) -> Self {
        Self {
            status: 501,
            message: msg.into(),
        }
    }
}

impl From<io::Error> for ApiError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::PermissionDenied {
            Self::forbidden(e.to_string())
        } else {
            Self::bad_request(e.to_string())
        }
    }
}

impl HostedService {
    pub fn new(config: HostedConfig, files: MapFiles) -> Self {
        Self::with_orchestrator(config, files, None)
    }

    pub fn with_orchestrator(
        config: HostedConfig,
        files: MapFiles,
        orchestrator: Option<Arc<dyn JobOrchestrator>>,
    ) -> Self {
        Self::with_components(config, files, orchestrator, None, None)
    }

    pub fn with_components(
        config: HostedConfig,
        files: MapFiles,
        orchestrator: Option<Arc<dyn JobOrchestrator>>,
        oauth_meta: Option<OAuthMetadataConfig>,
        mcp_verifier: Option<Arc<dyn JwtVerifier>>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<WorkerJob>();
        let core = HostedCore {
            config: config.clone(),
            files,
            orchestrator,
            db: Mutex::new(None),
        };
        std::thread::Builder::new()
            .name("hosted-api-worker".into())
            .spawn(move || {
                while let Ok((req, reply)) = rx.recv() {
                    let _ = reply.send(core.dispatch(&req));
                }
            })
            .expect("spawn hosted api worker thread");
        Self {
            config,
            oauth_meta,
            mcp_verifier,
            worker: Mutex::new(tx),
        }
    }

    /// Handle one `lambda_http::Request` asynchronously, dispatching blocking GIS/PostGIS work
    /// onto the dedicated non-Tokio worker thread.
    pub async fn handle(self: &Arc<Self>, request: Request) -> Response<Body> {
        let method = request.method().as_str().to_owned();
        let path = request.uri().path().to_owned();
        if let Some(public) = self.handle_public_route(&method, &path) {
            return public;
        }
        let subject = match self.authenticate(&path, request.headers()) {
            Ok(sub) => sub,
            Err(resp) => return *resp,
        };
        let content_type = header_str(request.headers(), "content-type").map(str::to_owned);
        let range = header_str(request.headers(), "range").map(str::to_owned);
        let body_bytes = request.into_body().to_vec();

        let req = DispatchRequest {
            subject,
            method,
            path,
            content_type,
            range,
            body: body_bytes,
        };
        self.run_on_worker(req).await
    }

    fn handle_public_route(&self, method: &str, path: &str) -> Option<Response<Body>> {
        if matches!(method, "GET" | "HEAD") && path == "/health" {
            return Some(text_response(&self.config.site_origin, 200, "ok"));
        }
        if method == "HEAD" && path == "/mcp" {
            return Some(
                base_response(&self.config.site_origin, 200)
                    .header("MCP-Protocol-Version", STREAMABLE_PROTOCOL_VERSION)
                    .body(Body::Empty)
                    .expect("valid HEAD /mcp response"),
            );
        }
        if method == "GET" && path == "/mcp" {
            return Some(
                base_response(&self.config.site_origin, 405)
                    .body(Body::Empty)
                    .expect("valid 405 response"),
            );
        }
        if method == "GET" {
            let meta = self.oauth_meta.as_ref()?;
            return match path {
                "/.well-known/oauth-protected-resource"
                | "/.well-known/oauth-protected-resource/mcp" => Some(json_response(
                    &self.config.site_origin,
                    200,
                    meta.protected_resource(),
                )),
                "/.well-known/oauth-authorization-server" => Some(json_response(
                    &self.config.site_origin,
                    200,
                    meta.authorization_server(),
                )),
                _ => None,
            };
        }
        None
    }

    fn authenticate(
        &self,
        path: &str,
        headers: &lambda_http::http::HeaderMap,
    ) -> Result<String, Box<Response<Body>>> {
        if path == "/mcp" {
            let token =
                extract_bearer(headers).map_err(|e| Box::new(self.mcp_unauthorized(e.message)))?;
            if let Some(verifier) = &self.mcp_verifier {
                return verifier
                    .verify_subject(token)
                    .map_err(|msg| Box::new(self.mcp_unauthorized(msg)));
            }
            return extract_subject(headers, &self.config)
                .map_err(|e| Box::new(self.mcp_unauthorized(e.message)));
        }
        extract_subject(headers, &self.config)
            .map_err(|err| Box::new(error_response(&self.config.site_origin, err)))
    }

    fn mcp_unauthorized(&self, message: String) -> Response<Body> {
        let mut builder =
            base_response(&self.config.site_origin, 401).header("Content-Type", "application/json");
        if let Some(meta) = &self.oauth_meta {
            builder = builder.header("WWW-Authenticate", meta.www_authenticate_header());
        }
        builder
            .body(Body::Text(json!({ "message": message }).to_string()))
            .expect("valid 401 mcp response")
    }

    async fn run_on_worker(&self, req: DispatchRequest) -> Response<Body> {
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        let send_res = self
            .worker
            .lock()
            .map_err(|_| "Worker lock poisoned".to_owned())
            .and_then(|tx| {
                tx.send((req, reply_tx))
                    .map_err(|_| "Worker exited".to_owned())
            });
        if let Err(msg) = send_res {
            return error_response(
                &self.config.site_origin,
                ApiError {
                    status: 500,
                    message: msg,
                },
            );
        }

        match reply_rx.await {
            Ok(Ok(response)) => response,
            Ok(Err(err)) => error_response(&self.config.site_origin, err),
            Err(_) => error_response(
                &self.config.site_origin,
                ApiError {
                    status: 500,
                    message: "Hosted worker dropped response".into(),
                },
            ),
        }
    }
}

impl HostedCore {
    /// Execute a closure with a live PostgreSQL connection, reconnecting once if a warm Lambda
    /// invocation wakes up with a stale socket.
    fn with_db<T>(
        &self,
        f: impl FnOnce(&mut PostgresMaps) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let mut slot = self
            .db
            .lock()
            .map_err(|_| ApiError::bad_request("Database connection lock poisoned"))?;
        if slot.is_none() {
            *slot = Some(self.config.db.connect()?);
        }
        let db = slot.as_mut().expect("connected above");
        let res = f(db);
        if res.is_err() {
            // Drop potentially broken connection so the next request reconnects cleanly.
            if db.find_head(Id::NIL).is_err() {
                *slot = None;
            }
        }
        res
    }

    fn dispatch(&self, req: &DispatchRequest) -> Result<Response<Body>, ApiError> {
        if req.method == "POST" && req.path == "/mcp" {
            return self.handle_mcp(&req.subject, &req.body);
        }
        if req.method == "POST" && is_cbor_route(&req.path) {
            if !is_cbor_content_type(req.content_type.as_deref()) {
                return Ok(self.empty_response(415));
            }
            let bytes = self.dispatch_cbor(&req.subject, &req.path, &req.body)?;
            return Ok(self.cbor_response(bytes));
        }
        if let Some(resp) = self.dispatch_jobs(req)? {
            return Ok(resp);
        }
        if matches!(req.method.as_str(), "GET" | "HEAD") {
            let segments: Vec<&str> = req.path.trim_start_matches('/').split('/').collect();
            if let ["api", "maps", map, revision, "assets", asset] = segments.as_slice() {
                let target = AssetTarget {
                    map,
                    revision,
                    asset,
                };
                return self.serve_asset(
                    &req.subject,
                    req.method == "HEAD",
                    target,
                    req.range.as_deref(),
                );
            }
        }
        Ok(self.json_response(404, json!({ "message": "Map endpoint was not found" })))
    }

    fn handle_mcp(&self, subject: &str, body: &[u8]) -> Result<Response<Body>, ApiError> {
        let message: serde_json::Value = serde_json::from_slice(body)
            .map_err(|e| ApiError::bad_request(format!("Invalid MCP JSON-RPC body: {e}")))?;
        let adapter = CoreMcpAdapter {
            core: self,
            subject,
        };
        match handle_mcp_message(&adapter, &message) {
            Some(reply) => Ok(self
                .base_response(200)
                .header("Content-Type", "application/json")
                .header("MCP-Protocol-Version", STREAMABLE_PROTOCOL_VERSION)
                .body(Body::Text(reply.to_string()))
                .expect("valid MCP JSON-RPC response")),
            None => Ok(self.empty_response(202)),
        }
    }

    fn dispatch_jobs(&self, req: &DispatchRequest) -> Result<Option<Response<Body>>, ApiError> {
        let segments: Vec<&str> = req.path.trim_start_matches('/').split('/').collect();
        match (req.method.as_str(), segments.as_slice()) {
            ("POST", ["api", "jobs"]) => self.create_job(&req.subject, &req.body).map(Some),
            ("GET", ["api", "jobs"]) => self.list_jobs(&req.subject).map(Some),
            ("GET", ["api", "jobs", id_seg]) => self.get_job(&req.subject, id_seg).map(Some),
            ("POST", ["api", "jobs", id_seg, "cancel"]) => {
                self.cancel_job(&req.subject, id_seg).map(Some)
            }
            _ => Ok(None),
        }
    }

    fn create_job(&self, subject: &str, body: &[u8]) -> Result<Response<Body>, ApiError> {
        let spec: GenerationJobSpec = serde_json::from_slice(body)
            .map_err(|e| ApiError::bad_request(format!("Invalid job request: {e}")))?;
        let record = self.enqueue_job(subject, spec)?;
        Ok(self.json_response(202, json!(record)))
    }

    fn enqueue_job(
        &self,
        subject: &str,
        spec: GenerationJobSpec,
    ) -> Result<atlas_gis::postgres_maps::GenerationJobRecord, ApiError> {
        if spec.name.trim().is_empty() {
            return Err(ApiError::bad_request("Job request requires a map name"));
        }
        let orchestrator = self.orchestrator.as_ref().ok_or_else(|| {
            ApiError::not_implemented("Generation orchestrator is not configured")
        })?;
        let job_id = Id::from_bytes(*uuid::Uuid::new_v4().as_bytes());
        let request_value =
            serde_json::to_value(&spec).map_err(|e| ApiError::bad_request(e.to_string()))?;
        let mut record = self.with_db(|db| {
            if let Some(ref_id) = spec.referenced_map_id() {
                require_owner(db, ref_id, subject)?;
            }
            let parent = spec.parent_ref();
            let new_job = NewGenerationJob {
                job_id,
                subject: subject.to_owned(),
                map_id: spec.map.as_ref().map(|m| m.map_id),
                parent_map_id: parent.map(|p| p.map_id),
                parent_revision: parent.map(|p| p.revision),
                kind: spec.kind().to_owned(),
                target_through: spec.target_through.unwrap_or(0) as i32,
                request: request_value,
            };
            Ok(db.create_job(&new_job)?)
        })?;

        match orchestrator.start_execution(job_id) {
            Ok(arn) => {
                let _ = self.with_db(|db| Ok(db.set_job_execution_arn(job_id, &arn)?));
                record.execution_arn = Some(arn);
                Ok(record)
            }
            Err(err) => {
                let _ = self.with_db(|db| Ok(db.fail_job(job_id, 0, &err.to_string())?));
                Err(ApiError {
                    status: 500,
                    message: format!("Failed to start generation execution: {err}"),
                })
            }
        }
    }

    fn list_jobs(&self, subject: &str) -> Result<Response<Body>, ApiError> {
        let jobs = self.with_db(|db| Ok(db.list_jobs_for_subject(subject, 50)?))?;
        Ok(self.json_response(200, json!({ "jobs": jobs })))
    }

    fn get_job(&self, subject: &str, id_seg: &str) -> Result<Response<Body>, ApiError> {
        let job_id: Id = decode_segment(id_seg)?
            .parse()
            .map_err(|e| ApiError::bad_request(format!("Invalid jobId: {e}")))?;
        let job = self.read_owned_job(subject, job_id)?;
        Ok(self.json_response(200, json!(job)))
    }

    fn read_owned_job(
        &self,
        subject: &str,
        job_id: Id,
    ) -> Result<atlas_gis::postgres_maps::GenerationJobRecord, ApiError> {
        self.with_db(|db| {
            let Some(job) = db.get_job(job_id)? else {
                return Err(ApiError::not_found("Generation job was not found"));
            };
            if job.subject != subject {
                return Err(ApiError::forbidden("Job access is denied for this subject"));
            }
            Ok(job)
        })
    }

    fn cancel_job(&self, subject: &str, id_seg: &str) -> Result<Response<Body>, ApiError> {
        let job_id: Id = decode_segment(id_seg)?
            .parse()
            .map_err(|e| ApiError::bad_request(format!("Invalid jobId: {e}")))?;
        let job = self.cancel_owned_job(subject, job_id)?;
        Ok(self.json_response(200, json!(job)))
    }

    fn cancel_owned_job(
        &self,
        subject: &str,
        job_id: Id,
    ) -> Result<atlas_gis::postgres_maps::GenerationJobRecord, ApiError> {
        let job = self.with_db(|db| {
            let Some(job) = db.cancel_job(job_id, subject)? else {
                return Err(ApiError::not_found("Generation job was not found"));
            };
            Ok(job)
        })?;
        if let (Some(orch), Some(arn)) = (&self.orchestrator, &job.execution_arn) {
            if let Err(err) = orch.stop_execution(arn) {
                tracing::warn!(job_id = %job_id, error = %err, "Failed to stop Step Functions execution");
            }
        }
        Ok(job)
    }

    fn dispatch_cbor(&self, subject: &str, path: &str, body: &[u8]) -> Result<Vec<u8>, ApiError> {
        match path {
            "/api/maps/library" => self.handle_library(subject, decode_cbor(body)?),
            "/api/maps/read" => self.handle_read(subject, decode_cbor(body)?),
            "/api/maps/navigation" => self.handle_navigation(subject, decode_cbor(body)?),
            "/api/maps/editing" => self.handle_editing(subject, decode_cbor(body)?),
            "/api/contexts" => self.handle_contexts(subject, decode_cbor(body)?),
            "/api/catalogues" => {
                let call: crate::catalogues::CatalogueCall = decode_cbor(body)?;
                encode_cbor_value(&call.answer().map_err(ApiError::bad_request)?)
            }
            _ => Err(ApiError::bad_request("Unsupported CBOR route")),
        }
    }

    fn handle_library(&self, subject: &str, call: LibraryCall) -> Result<Vec<u8>, ApiError> {
        self.with_db(|db| match call {
            LibraryCall::List((cursor,)) => {
                let owned = db.owned_map_ids(subject)?;
                let items = collect_owned_saved(db.access(), cursor, &owned)?;
                Ok(codec::encode(&atlas_gis::map_store::Page {
                    items,
                    next: None,
                })?)
            }
            LibraryCall::Open((id,)) => {
                require_owner(db, id, subject)?;
                Ok(codec::encode(&db.access().open_saved(id)?)?)
            }
            LibraryCall::Find((id,)) => {
                require_owner(db, id, subject)?;
                Ok(codec::encode(&db.access().find_saved(id)?)?)
            }
            LibraryCall::Save((request,)) => {
                require_owner(db, request.reference.map_id, subject)?;
                let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                Ok(codec::encode(&db.access().save(request, now)?)?)
            }
            LibraryCall::Related((r,)) => {
                require_owner(db, r.map_id, subject)?;
                let owned = db.owned_map_ids(subject)?;
                let mut rel = db.access().related(&r)?;
                rel.children.retain(|c| owned.contains(&c.map_id));
                if rel
                    .parent
                    .as_ref()
                    .is_some_and(|p| !owned.contains(&p.map_id))
                {
                    rel.parent = None;
                }
                Ok(codec::encode(&rel)?)
            }
        })
    }

    // Arconis: docs/architecture/subsystems.arconis#item=j_aws_store — Read published GIS data.
    fn handle_read(&self, subject: &str, call: ReadCall) -> Result<Vec<u8>, ApiError> {
        let map_id = call.reference().map_id;
        self.with_db(|db| {
            require_owner(db, map_id, subject)?;
            if let ReadCall::Source(r, asset_id) = call {
                let a = db.access().asset(&r, &asset_id)?;
                self.files.validate_location(&a.location)?;
                let url = self
                    .files
                    .presign_get(&a.location, 900)?
                    .unwrap_or_else(|| asset_path(&r, &asset_id));
                return Ok(codec::encode(
                    &json!({ "mediaType": a.media_type, "url": url }),
                )?);
            }
            Ok(call.execute(db.access(), &self.files)?)
        })
    }

    fn handle_navigation(&self, subject: &str, call: NavigationCall) -> Result<Vec<u8>, ApiError> {
        let map_id = call.reference().map_id;
        self.with_db(|db| {
            require_owner(db, map_id, subject)?;
            Ok(futures::executor::block_on(
                call.execute(db.access(), &self.files),
            )?)
        })
    }

    fn handle_editing(&self, subject: &str, value: serde_json::Value) -> Result<Vec<u8>, ApiError> {
        if value["method"] == "geology" {
            return self.handle_geology_read_only(subject, value["args"][0].clone());
        }
        if let Some(call) = StructureCall::parse_value(value.clone()) {
            let parent_id = call.reference().map_id;
            return self.with_db(|db| {
                require_owner(db, parent_id, subject)?;
                let opened = call.execute(db, &self.files)?;
                db.register_owner(opened.map_id, subject)?;
                encode_cbor_value(&opened)
            });
        }
        if let Some(call) = AuthoredCall::parse_value(value.clone()) {
            return self.handle_authored_call(subject, call);
        }
        let call: EditingCall =
            serde_json::from_value(value).map_err(|e| ApiError::bad_request(e.to_string()))?;
        let map_id = call.reference().map_id;
        self.with_db(|db| {
            require_owner(db, map_id, subject)?;
            let log = PostgresTerrainLog(db);
            Ok(authored_maps::edit_with(
                call,
                db.edits(),
                &self.files,
                &crate::town_names::AtlasNames,
                &log,
            )?)
        })
    }

    fn handle_authored_call(&self, subject: &str, call: AuthoredCall) -> Result<Vec<u8>, ApiError> {
        let target_id = call.reference().map(|r| r.map_id);
        self.with_db(|db| {
            if let Some(id) = target_id {
                require_owner(db, id, subject)?;
            }
            let result = match call {
                AuthoredCall::NewMap(_) => {
                    call.execute_with(db, &self.files, crate::authored_terrain::history())?
                }
                AuthoredCall::Terrain(r, edit) => {
                    let log = PostgresTerrainLog(db);
                    AuthoredResult::Terrain(crate::authored_terrain::edit_with(
                        db,
                        &self.files,
                        &log,
                        &r,
                        &edit,
                    )?)
                }
                AuthoredCall::UndoTerrain((r,)) => {
                    let log = PostgresTerrainLog(db);
                    AuthoredResult::Terrain(crate::authored_terrain::step_with(
                        db,
                        &self.files,
                        &log,
                        &r,
                        false,
                    )?)
                }
                AuthoredCall::RedoTerrain((r,)) => {
                    let log = PostgresTerrainLog(db);
                    AuthoredResult::Terrain(crate::authored_terrain::step_with(
                        db,
                        &self.files,
                        &log,
                        &r,
                        true,
                    )?)
                }
            };
            if let AuthoredResult::Map(ref created) = result {
                db.register_owner(created.map_id, subject)?;
            }
            encode_cbor_value(&result)
        })
    }

    fn handle_geology_read_only(
        &self,
        subject: &str,
        arg: serde_json::Value,
    ) -> Result<Vec<u8>, ApiError> {
        let action: crate::geology::Action =
            serde_json::from_value(arg).map_err(|e| ApiError::bad_request(e.to_string()))?;
        match action {
            crate::geology::Action::Defaults { local } => {
                let controls = crate::geology::Controls::for_scale(local);
                Ok(codec::encode(&controls)?)
            }
            crate::geology::Action::Available { map } => self.with_db(|db| {
                require_owner(db, map.map_id, subject)?;
                Ok(codec::encode(&db.has_generated_job(map.map_id)?)?)
            }),
            _ => Err(ApiError::not_implemented(
                "Use POST /api/jobs for asynchronous hosted generation",
            )),
        }
    }

    fn handle_contexts(
        &self,
        subject: &str,
        call: crate::context_inventory::Call,
    ) -> Result<Vec<u8>, ApiError> {
        if !matches!(call, crate::context_inventory::Call::Maps) {
            return Err(ApiError::not_implemented(
                "Context management is not enabled on the hosted API",
            ));
        }
        self.with_db(|db| {
            let owned = db.owned_map_ids(subject)?;
            let mut maps = db.map_index()?;
            maps.retain(|m| owned.contains(&m.reference.map_id));
            encode_cbor_value(&maps)
        })
    }

    fn serve_asset(
        &self,
        subject: &str,
        head_only: bool,
        target: AssetTarget<'_>,
        range_header: Option<&str>,
    ) -> Result<Response<Body>, ApiError> {
        let reference = MapRef {
            map_id: decode_segment(target.map)?
                .parse()
                .map_err(|e| ApiError::bad_request(format!("Invalid mapId: {e}")))?,
            revision: decode_segment(target.revision)?
                .parse()
                .map_err(|e| ApiError::bad_request(format!("Invalid revision: {e}")))?,
        };
        let asset_id = decode_segment(target.asset)?;
        let asset = self.with_db(|db| {
            require_owner(db, reference.map_id, subject)?;
            Ok(db.access().asset(&reference, &asset_id)?)
        })?;
        let size = asset.byte_length;
        let parsed_range = match byte_range(range_header, size) {
            Ok(r) => r,
            Err(_) => {
                return Ok(self
                    .base_response(416)
                    .header("Content-Range", format!("bytes */{size}"))
                    .body(Body::Empty)
                    .expect("valid 416 response"));
            }
        };
        if head_only {
            return Ok(self
                .base_response(200)
                .header("Content-Type", &asset.media_type)
                .header("Content-Length", size.to_string())
                .header("Accept-Ranges", "bytes")
                .header("Cache-Control", "private, max-age=31536000, immutable")
                .body(Body::Empty)
                .expect("valid HEAD response"));
        }
        let (start, end, status) = match parsed_range {
            Some((s, e)) => (s, e, 206u16),
            None => (0, size.saturating_sub(1), 200u16),
        };
        let span = if size == 0 { 0 } else { end - start + 1 };
        if span > INLINE_ASSET_LIMIT {
            if let Some(url) = self.files.presign_get(&asset.location, PRESIGN_TTL_SECS)? {
                return Ok(self
                    .base_response(307)
                    .header("Location", url)
                    .header("Cache-Control", "no-store")
                    .body(Body::Empty)
                    .expect("valid 307 response"));
            }
        }
        let bytes = if span == 0 {
            Vec::new()
        } else {
            self.files.read_range(&asset.location, start, end)?
        };
        let mut builder = self
            .base_response(status)
            .header("Content-Type", &asset.media_type)
            .header("Accept-Ranges", "bytes")
            .header("Cache-Control", "private, max-age=31536000, immutable");
        if status == 206 {
            builder = builder.header("Content-Range", format!("bytes {start}-{end}/{size}"));
        }
        Ok(builder
            .body(Body::Binary(bytes))
            .expect("valid asset response"))
    }

    fn base_response(&self, status: u16) -> lambda_http::http::response::Builder {
        base_response(&self.config.site_origin, status)
    }

    fn empty_response(&self, status: u16) -> Response<Body> {
        self.base_response(status)
            .body(Body::Empty)
            .expect("valid empty response")
    }

    fn cbor_response(&self, bytes: Vec<u8>) -> Response<Body> {
        self.base_response(200)
            .header("Content-Type", "application/cbor")
            .header("Cache-Control", "no-store")
            .body(Body::Binary(bytes))
            .expect("valid cbor response")
    }

    fn json_response(&self, status: u16, value: serde_json::Value) -> Response<Body> {
        json_response(&self.config.site_origin, status, value)
    }
}

fn base_response(origin: &str, status: u16) -> lambda_http::http::response::Builder {
    Response::builder()
        .status(status)
        .header("Access-Control-Allow-Origin", origin)
        .header("Vary", "Origin")
        .header(
            "Access-Control-Expose-Headers",
            "Accept-Ranges, Content-Length, Content-Range",
        )
}

fn text_response(origin: &str, status: u16, text: &str) -> Response<Body> {
    base_response(origin, status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .body(Body::Text(text.to_owned()))
        .expect("valid text response")
}

fn json_response(origin: &str, status: u16, value: serde_json::Value) -> Response<Body> {
    base_response(origin, status)
        .header("Content-Type", "application/json")
        .body(Body::Text(value.to_string()))
        .expect("valid json response")
}

fn error_response(origin: &str, err: ApiError) -> Response<Body> {
    json_response(origin, err.status, json!({ "message": err.message }))
}

fn require_owner(db: &PostgresMaps, map_id: Id, subject: &str) -> Result<(), ApiError> {
    if db.is_owner(map_id, subject)? {
        Ok(())
    } else {
        Err(ApiError::forbidden("Map access is denied for this subject"))
    }
}

fn collect_owned_saved(
    maps: &dyn MapAccess,
    mut cursor: Option<Id>,
    owned: &BTreeSet<Id>,
) -> io::Result<Vec<atlas_gis::map_store::SavedMap>> {
    let mut out = Vec::new();
    loop {
        let page = maps.list_saved(cursor)?;
        for item in page.items {
            if owned.contains(&item.reference.map_id) {
                out.push(item);
            }
        }
        if page.next.is_none() {
            return Ok(out);
        }
        cursor = page.next;
    }
}

fn is_cbor_route(path: &str) -> bool {
    matches!(
        path,
        "/api/maps/read"
            | "/api/maps/navigation"
            | "/api/maps/editing"
            | "/api/maps/library"
            | "/api/contexts"
            | "/api/catalogues"
    )
}

fn is_cbor_content_type(ct: Option<&str>) -> bool {
    ct.is_some_and(|v| {
        v.split(';')
            .next()
            .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/cbor"))
    })
}

fn decode_cbor<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    let value: serde_json::Value =
        ciborium::from_reader(body).map_err(|e| ApiError::bad_request(e.to_string()))?;
    serde_json::from_value(value).map_err(|e| ApiError::bad_request(e.to_string()))
}

fn encode_cbor_value<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, ApiError> {
    let mut bytes = Vec::new();
    ciborium::into_writer(value, &mut bytes).map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(bytes)
}

fn decode_segment(raw: &str) -> Result<String, ApiError> {
    percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|e| ApiError::bad_request(e.to_string()))
}

fn header_str<'a>(headers: &'a lambda_http::http::HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn extract_bearer(headers: &lambda_http::http::HeaderMap) -> Result<&str, ApiError> {
    let auth = header_str(headers, "authorization")
        .ok_or_else(|| ApiError::unauthorized("Missing Authorization header"))?;
    auth.strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
        .ok_or_else(|| ApiError::unauthorized("Expected Bearer token"))
}

struct CoreMcpAdapter<'a> {
    core: &'a HostedCore,
    subject: &'a str,
}

impl McpBackend for CoreMcpAdapter<'_> {
    fn call(
        &self,
        endpoint: McpEndpoint,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let path = match endpoint {
            McpEndpoint::Library => "/api/maps/library",
            McpEndpoint::Read => "/api/maps/read",
            McpEndpoint::Editing => "/api/maps/editing",
        };
        let mut encoded = Vec::new();
        ciborium::into_writer(body, &mut encoded).map_err(|e| e.to_string())?;
        let reply_bytes = self
            .core
            .dispatch_cbor(self.subject, path, &encoded)
            .map_err(|e| e.message)?;
        ciborium::from_reader(reply_bytes.as_slice()).map_err(|e| e.to_string())
    }
}

impl HostedMcpOps for CoreMcpAdapter<'_> {
    fn site_origin(&self) -> &str {
        &self.core.config.site_origin
    }

    fn start_generation(&self, args: &serde_json::Value) -> Result<serde_json::Value, String> {
        let spec: GenerationJobSpec =
            serde_json::from_value(args.clone()).map_err(|e| format!("Invalid arguments: {e}"))?;
        let rec = self
            .core
            .enqueue_job(self.subject, spec)
            .map_err(|e| e.message)?;
        serde_json::to_value(rec).map_err(|e| e.to_string())
    }

    fn job_status(&self, args: &serde_json::Value) -> Result<serde_json::Value, String> {
        let job_id: Id = args
            .get("jobId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "`jobId` is required".to_owned())?
            .parse()
            .map_err(|e| format!("Invalid jobId: {e}"))?;
        let rec = self
            .core
            .read_owned_job(self.subject, job_id)
            .map_err(|e| e.message)?;
        serde_json::to_value(rec).map_err(|e| e.to_string())
    }

    fn cancel_job(&self, args: &serde_json::Value) -> Result<serde_json::Value, String> {
        let job_id: Id = args
            .get("jobId")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "`jobId` is required".to_owned())?
            .parse()
            .map_err(|e| format!("Invalid jobId: {e}"))?;
        let rec = self
            .core
            .cancel_owned_job(self.subject, job_id)
            .map_err(|e| e.message)?;
        serde_json::to_value(rec).map_err(|e| e.to_string())
    }
}

/// Extract the authenticated subject (`sub`) from the ALB-validated `Authorization` JWT.
///
/// The shared Ahara ALB validates RS256 signature, expiration, and issuer before forwarding
/// the bearer token to Lambda. This helper additionally checks `iss` and `client_id` / `aud`
/// when configured as defense in depth (supporting Cognito access tokens and OIDC ID tokens).
fn extract_subject(
    headers: &lambda_http::http::HeaderMap,
    config: &HostedConfig,
) -> Result<String, ApiError> {
    let token = extract_bearer(headers)?;
    let payload_b64 = token
        .split('.')
        .nth(1)
        .ok_or_else(|| ApiError::unauthorized("Malformed JWT"))?;
    let payload_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| ApiError::unauthorized("Invalid JWT payload encoding"))?;
    let claims: serde_json::Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| ApiError::unauthorized("Invalid JWT claims JSON"))?;

    check_issuer_and_client(&claims, config)?;
    let sub = claims
        .get("sub")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ApiError::unauthorized("JWT missing subject claim"))?;
    Ok(sub.to_owned())
}

/// An API key token must come from the key issuer for this API; any other token from the
/// pool for an allowed client.
fn check_issuer_and_client(
    claims: &serde_json::Value,
    config: &HostedConfig,
) -> Result<(), ApiError> {
    let actual_iss = claims.get("iss").and_then(serde_json::Value::as_str);
    if let Some(key) = config
        .key_auth
        .as_ref()
        .filter(|key| actual_iss == Some(key.issuer.as_str()))
    {
        if !client_or_audience_matches(claims, std::slice::from_ref(&key.audience)) {
            return Err(ApiError::unauthorized("API key token audience mismatch"));
        }
        return Ok(());
    }
    if let Some(expected_iss) = &config.jwt_issuer {
        if actual_iss != Some(expected_iss.as_str()) {
            return Err(ApiError::unauthorized("JWT issuer mismatch"));
        }
    }
    if !config.allowed_client_ids.is_empty()
        && !client_or_audience_matches(claims, &config.allowed_client_ids)
    {
        return Err(ApiError::unauthorized("JWT client or audience mismatch"));
    }
    Ok(())
}

fn client_or_audience_matches(claims: &serde_json::Value, allowed: &[String]) -> bool {
    if let Some(cid) = claims.get("client_id").and_then(serde_json::Value::as_str) {
        if allowed.iter().any(|a| a == cid) {
            return true;
        }
    }
    match claims.get("aud") {
        Some(serde_json::Value::String(s)) => allowed.iter().any(|a| a == s),
        Some(serde_json::Value::Array(arr)) => arr
            .iter()
            .any(|v| v.as_str().is_some_and(|s| allowed.iter().any(|a| a == s))),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_jwt(claims: serde_json::Value) -> String {
        let h = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256"}"#);
        let p = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(&claims).unwrap());
        format!("Bearer {h}.{p}.sig")
    }

    #[test]
    fn extract_subject_validates_cognito_issuer_and_client_id_claims() {
        let cfg = HostedConfig {
            db: DbConfig::Plain { url: String::new() },
            site_origin: "https://maps.ahara.io".into(),
            jwt_issuer: Some(
                "https://cognito-idp.us-east-1.amazonaws.com/us-east-1_example".into(),
            ),
            allowed_client_ids: vec!["app-client-1".into(), "mcp-client-2".into()],
            key_auth: Some(KeyAuth {
                issuer: "https://api.account.ahara.io".into(),
                audience: "https://api.maps.ahara.io".into(),
            }),
        };
        let mut headers = lambda_http::http::HeaderMap::new();
        headers.insert(
            "authorization",
            fake_jwt(json!({
                "sub": "11111111-2222-3333-4444-555555555555",
                "iss": "https://cognito-idp.us-east-1.amazonaws.com/us-east-1_example",
                "client_id": "app-client-1",
                "token_use": "access"
            }))
            .parse()
            .unwrap(),
        );
        assert_eq!(
            extract_subject(&headers, &cfg).unwrap(),
            "11111111-2222-3333-4444-555555555555"
        );

        let mut wrong_client = lambda_http::http::HeaderMap::new();
        wrong_client.insert(
            "authorization",
            fake_jwt(json!({
                "sub": "11111111-2222-3333-4444-555555555555",
                "iss": "https://cognito-idp.us-east-1.amazonaws.com/us-east-1_example",
                "client_id": "other-app-client"
            }))
            .parse()
            .unwrap(),
        );
        assert_eq!(
            extract_subject(&wrong_client, &cfg).unwrap_err().status,
            401
        );

        let key_token = |aud: &str| {
            let mut headers = lambda_http::http::HeaderMap::new();
            headers.insert(
                "authorization",
                fake_jwt(json!({
                    "sub": "11111111-2222-3333-4444-555555555555",
                    "iss": "https://api.account.ahara.io",
                    "aud": aud,
                    "key_id": "abcdefghijklmnop",
                    "token_use": "access"
                }))
                .parse()
                .unwrap(),
            );
            headers
        };
        assert_eq!(
            extract_subject(&key_token("https://api.maps.ahara.io"), &cfg).unwrap(),
            "11111111-2222-3333-4444-555555555555"
        );
        assert_eq!(
            extract_subject(&key_token("https://api.pathiel.ahara.io"), &cfg)
                .unwrap_err()
                .status,
            401
        );
    }
}
