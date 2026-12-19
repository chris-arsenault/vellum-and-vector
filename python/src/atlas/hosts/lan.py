"""LAN editor, asset ranges and generation over one private origin."""

from __future__ import annotations

import mimetypes
import os
import socket
import ssl
import sys
from contextlib import closing, nullcontext
from dataclasses import dataclass, field
from functools import partial
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from ipaddress import IPv4Address, IPv6Address, ip_address, ip_network
from pathlib import Path
from socketserver import BaseServer
from threading import Lock
from typing import Final
from urllib.parse import unquote, urlsplit

from atlas.gis.database import Database, Lan, Maps
from atlas.gis.service import UNAVAILABLE, Refusal, Reply, answered, error
from atlas.gis.storage import Files
from atlas.hosts.application import Application, Request
from atlas.hosts.contexts import Contexts
from atlas.hosts.generation import Generation
from atlas.hosts.schema import initialize

PRIVATE = tuple(map(ip_network, ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7")))


def address(bind: str) -> tuple[IPv4Address | IPv6Address, int]:
    host, _, port = bind.rpartition(":")
    ip = ip_address(host.removeprefix("[").removesuffix("]"))
    if not (ip.is_loopback or ip.is_link_local or any(ip in network for network in PRIVATE)):
        raise ValueError("Bind the atlas backend to a loopback or private LAN address")
    return ip, int(port)


@dataclass(frozen=True)
class Pages:
    """The built editor, where one is installed."""

    root: Path | None

    def get(self, path: str) -> Reply:
        if path == "/health":
            return Reply(HTTPStatus.OK, "text/plain", b"ok")
        missing = error(HTTPStatus.NOT_FOUND, "Map endpoint was not found")
        if self.root is None:
            return missing
        resolved = self.root.resolve()
        file = (resolved / ("index.html" if path == "/" else unquote(path).lstrip("/"))).resolve()
        if not file.is_relative_to(resolved) or not file.is_file():
            return missing
        cache = (
            "public, max-age=31536000, immutable"
            if file.is_relative_to(resolved / "assets")
            else "no-cache"
        )
        return Reply(
            HTTPStatus.OK,
            mimetypes.guess_type(file)[0] or "application/octet-stream",
            file.read_bytes(),
            {"Cache-Control": cache},
        )


@dataclass(frozen=True)
class Site:
    """Everything a LAN request needs. One writer at a time uses the writing connection."""

    generation: Generation
    pages: Pages
    reader: str
    writer: str
    assets: Files
    contexts: Contexts | None
    writes: Lock = field(default_factory=Lock)

    @classmethod
    def configured(cls, generation: Generation) -> Site:
        frontend = os.environ.get("ATLAS_FRONTEND")
        resources = os.environ.get("ATLAS_GENERATION_RESOURCES")
        return cls(
            generation,
            Pages(Path(frontend) if frontend else None),
            os.environ["ATLAS_MAP_READER_URL"],
            os.environ["ATLAS_MAP_DATABASE_URL"],
            Files(Path(os.environ["ATLAS_MAP_ASSETS"])),
            Contexts(Path(resources)) if resources else None,
        )

    def answer(self, call: Request) -> Reply:
        with (
            nullcontext() if call.read_only else self.writes,
            Database.connect(self.reader if call.read_only else self.writer, autocommit=True) as db,
        ):
            maps = Maps(db, Lan(), self.assets)
            return Application(maps, self.generation, contexts=self.contexts).handle(call)


REFUSALS: Final = (
    Refusal((ValueError,), HTTPStatus.BAD_REQUEST, "Invalid request"),
    UNAVAILABLE,
)


class Handler(BaseHTTPRequestHandler):
    def __init__(
        self, site: Site, request: socket.socket, client: tuple[str, int], server: BaseServer
    ) -> None:
        # The base class answers the request before its constructor returns.
        self.site = site
        super().__init__(request, client, server)

    def route(self) -> Reply:
        path = urlsplit(self.path).path
        if self.command in ("GET", "HEAD") and not path.startswith("/api/"):
            return self.site.pages.get(path)
        length = int(self.headers.get("Content-Length", "0"))
        if length < 0 or "Transfer-Encoding" in self.headers:
            return error(HTTPStatus.BAD_REQUEST, "Expected a body with a known length")
        headers = {k.lower(): v for k, v in self.headers.items()}
        return self.site.answer(Request(self.command, path, headers, self.rfile.read(length)))

    def reply(self) -> None:
        reply = answered(self.route, REFUSALS)
        self.send_response(reply.status)
        self.send_header("Content-Type", reply.content_type)
        for key, val in reply.headers.items():
            self.send_header(key, val)
        if "Content-Length" not in reply.headers:
            self.send_header("Content-Length", str(len(reply.body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(reply.body)

    def do_GET(self) -> None:
        self.reply()

    def do_HEAD(self) -> None:
        self.reply()

    def do_POST(self) -> None:
        self.reply()


class Server6(ThreadingHTTPServer):
    address_family = socket.AF_INET6


def server(gen: Generation) -> ThreadingHTTPServer:
    ip, port = address(os.environ.get("ATLAS_BIND", "127.0.0.1:4123"))
    listener = Server6 if isinstance(ip, IPv6Address) else ThreadingHTTPServer
    http = listener((str(ip), port), partial(Handler, Site.configured(gen)))
    if cert := os.environ.get("ATLAS_TLS_CERTIFICATE"):
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(cert, os.environ["ATLAS_TLS_PRIVATE_KEY"])
        http.socket = ctx.wrap_socket(http.socket, server_side=True)
    return http


# Arconis: docs/architecture/subsystems.arconis#item=native_generator — Python LAN host.
def main() -> None:
    # The local supervisor checks the process name before sending a signal.
    comm = Path("/proc/self/comm")
    if comm.exists():
        comm.write_text("atlas_server")
    address(os.environ.get("ATLAS_BIND", "127.0.0.1:4123"))
    with Database.connect(os.environ["ATLAS_MAP_DATABASE_URL"], autocommit=True) as db:
        initialize(db)
    with closing(Generation(lan=True)) as gen, server(gen) as http:
        scheme = "https" if isinstance(http.socket, ssl.SSLSocket) else "http"
        sys.stdout.write(f"{scheme}://{http.server_address[0]}:{http.server_port}/\n")
        sys.stdout.flush()
        http.serve_forever()


if __name__ == "__main__":
    main()
