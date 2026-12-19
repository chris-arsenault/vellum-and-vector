"""ALB validates API bearer tokens. MCP additionally verifies RS256 against issuer JWKS."""

import base64
from collections.abc import Callable
from dataclasses import dataclass
from functools import cache
from http import HTTPStatus
from typing import Final

import jwt

from atlas.contracts import RECORD, Record
from atlas.gis.database import Hosted
from atlas.gis.service import Reply, error
from atlas.hosts.application import Request, response
from atlas.hosts.mcp import VERSION

MCP: Final = "/mcp"


@cache
def keys(issuer: str) -> jwt.PyJWKClient:
    return jwt.PyJWKClient(f"{issuer.rstrip('/')}/.well-known/jwks.json")


def verify(issuer: str, token: str) -> Record:
    key = keys(issuer).get_signing_key_from_jwt(token)
    return RECORD.validate_python(
        jwt.decode(
            token,
            key,
            algorithms=["RS256"],
            issuer=issuer,
            leeway=60,
            options={
                "verify_aud": False,
                "require": ["exp", "iss", "sub"],
                "verify_iat": False,
                "verify_nbf": False,
            },
        )
    )


def matches(claims: Record, ids: tuple[str, ...]) -> bool:
    audience = claims.get("aud")
    return (
        claims.get("client_id") in ids
        or audience in ids
        or (isinstance(audience, list) and any(a in ids for a in audience))
    )


@dataclass(frozen=True)
class Identity:
    issuer: str
    clients: tuple[str, ...]
    key_issuer: str | None
    api: str
    domain: str
    origin: str
    verifier: Callable[[str, str], Record] = verify

    def claims(self, call: Request) -> tuple[str, Record]:
        """The issuer and what it claims. Only the MCP route checks the signature here. The gateway has checked the rest."""
        scheme, _, token = call.headers.get("authorization", "").partition(" ")
        if scheme not in ("Bearer", "bearer") or not token:
            raise PermissionError
        _, payload, _ = token.split(".")
        claims = RECORD.validate_json(
            base64.b64decode(payload + "=" * (-len(payload) % 4), altchars=b"-_", validate=True)
        )
        issuer = claims.get("iss")
        if (
            not isinstance(issuer, str)
            or not issuer
            or issuer not in (self.issuer, self.key_issuer)
        ):
            raise PermissionError
        return issuer, self.verifier(issuer, token) if call.path == MCP else claims

    def subject(self, call: Request) -> Hosted:
        issuer, claims = self.claims(call)
        if issuer == self.key_issuer:
            accepted = matches(claims, (self.api,))
        else:
            accepted = call.path == MCP or not self.clients or matches(claims, self.clients)
        sub = claims.get("sub")
        if not accepted or not isinstance(sub, str):
            raise PermissionError
        return Hosted(sub)

    def authenticate(self, call: Request) -> Hosted | Reply:
        try:
            return self.subject(call)
        except (PermissionError, ValueError, jwt.PyJWTError):
            reply = error(HTTPStatus.UNAUTHORIZED, "A valid bearer token is required")
            if call.path == MCP:
                reply.headers["WWW-Authenticate"] = (
                    f'Bearer resource_metadata="{self.api.rstrip("/")}/.well-known/oauth-protected-resource"'
                )
            return reply

    def public(self, call: Request) -> Reply | None:
        if call.path == "/health" and call.method in ("GET", "HEAD"):
            return Reply(HTTPStatus.OK, "text/plain", b"ok")
        if call.path == MCP and call.method == "HEAD":
            version = {"MCP-Protocol-Version": VERSION}
            return Reply(HTTPStatus.OK, "application/json", b"", version)
        if call.path == MCP and call.method == "GET":
            return Reply(HTTPStatus.METHOD_NOT_ALLOWED, "application/json", b"")
        document = self.metadata(call.path) if call.method == "GET" else None
        return response(document) if document else None

    def metadata(self, path: str) -> Record | None:
        """The OAuth discovery documents."""
        scopes = ["openid", "profile", "email"]
        match path:
            case (
                "/.well-known/oauth-protected-resource"
                | "/.well-known/oauth-protected-resource/mcp"
            ):
                return {
                    "resource": self.api,
                    "authorization_servers": [self.api],
                    "bearer_methods_supported": ["header"],
                    "scopes_supported": [*scopes],
                }
            case "/.well-known/oauth-authorization-server":
                domain = self.domain.rstrip("/")
                if not domain.startswith(("https://", "http://")):
                    domain = "https://" + domain
                return {
                    "issuer": self.issuer,
                    "authorization_endpoint": domain + "/oauth2/authorize",
                    "token_endpoint": domain + "/oauth2/token",
                    "revocation_endpoint": domain + "/oauth2/revoke",
                    "jwks_uri": self.issuer.rstrip("/") + "/.well-known/jwks.json",
                    "response_types_supported": ["code"],
                    "grant_types_supported": ["authorization_code", "refresh_token"],
                    "code_challenge_methods_supported": ["S256"],
                    "scopes_supported": [*scopes],
                }
            case _:
                return None
