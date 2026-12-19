import time
from pathlib import Path
from unittest.mock import patch

import jwt
import pytest
from cryptography.hazmat.primitives.asymmetric import rsa

from atlas.gis.database import Hosted
from atlas.gis.service import Reply
from atlas.hosts.application import Request
from atlas.hosts.identity import Identity
from atlas.hosts.lan import Pages, address
from atlas.hosts.schema import checksum, lock_id, migrations_dir

AUTH = Identity(
    "https://pool.invalid",
    ("web",),
    "https://keys.invalid",
    "https://api.invalid",
    "id.invalid",
    "https://atlas.invalid",
)


def test_current_login_paths() -> None:
    assert AUTH.public(Request("GET", "/api/maps/read")) is None
    challenge = AUTH.authenticate(Request("POST", "/mcp"))
    assert isinstance(challenge, Reply)
    assert challenge.status == 401
    assert (
        'resource_metadata="https://api.invalid/.well-known/oauth-protected-resource"'
        in challenge.headers["WWW-Authenticate"]
    )
    discovery = AUTH.public(Request("GET", "/.well-known/oauth-authorization-server"))
    assert discovery
    assert b"https://id.invalid/oauth2/authorize" in discovery.body
    key = rsa.generate_private_key(65537, 2048)
    public = key.public_key()

    def check(path: str, issuer: str, client: str, *, expired: bool = False) -> Hosted | Reply:
        token = jwt.encode(
            {
                "iss": issuer,
                "sub": "reader",
                "client_id": client,
                "exp": int(time.time()) + (-300 if expired else 300),
            },
            key,
            algorithm="RS256",
            headers={"kid": "test"},
        )
        return AUTH.authenticate(Request("POST", path, {"authorization": "Bearer " + token}))

    assert check("/api/jobs", AUTH.issuer, "web") == Hosted("reader")
    assert isinstance(check("/api/jobs", AUTH.issuer, "foreign"), Reply)
    with patch.object(jwt.PyJWKClient, "get_signing_key_from_jwt", return_value=public):
        assert check("/mcp", AUTH.issuer, "https://agent.invalid") == Hosted("reader")
        assert isinstance(check("/mcp", AUTH.issuer, "web", expired=True), Reply)
        assert isinstance(check("/mcp", "https://untrusted.invalid", "web"), Reply)
        assert check("/mcp", "https://keys.invalid", AUTH.api) == Hosted("reader")
        assert isinstance(check("/mcp", "https://keys.invalid", "foreign"), Reply)
    with patch.object(
        jwt.PyJWKClient,
        "get_signing_key_from_jwt",
        return_value=rsa.generate_private_key(65537, 2048).public_key(),
    ):
        assert isinstance(check("/mcp", AUTH.issuer, "web"), Reply)


def test_lan_paths(tmp_path: Path) -> None:
    for bind in ["127.0.0.1:4123", "10.0.0.2:4123", "[::1]:4123", "[fd00::1]:4123"]:
        assert address(bind)[1] == 4123
    for bind in ["0.0.0.0:80", "[::]:80", "8.8.8.8:80", "198.51.100.1:80"]:
        with pytest.raises(ValueError, match="loopback or private LAN"):
            address(bind)
    root = tmp_path / "frontend"
    root.mkdir()
    (tmp_path / "private").write_text("private")
    (root / "index.html").write_text("editor")
    (root / "escape").symlink_to(tmp_path / "private")
    assert Pages(root).get("/").body == b"editor"
    assert Pages(root).get("/%2e%2e/private").status == 404
    assert Pages(root).get("/escape").status == 404


def test_migration_ledger_primitives() -> None:
    assert lock_id() == 5051563343747674175
    assert len(checksum(b"SELECT 1;\n")) == 16
    files = sorted(p.name for p in migrations_dir().glob("*.sql"))
    assert files[:4] == [
        "001_map_schema.sql",
        "002_hosted_workspace.sql",
        "003_published_columns.sql",
        "004_living_parent_only.sql",
    ]
