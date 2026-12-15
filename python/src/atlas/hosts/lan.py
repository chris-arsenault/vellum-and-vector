"""LAN editor, asset ranges and generation over one private origin."""

import mimetypes
import os
import socket
import ssl
from contextlib import closing, nullcontext
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from ipaddress import IPv4Address, IPv6Address, ip_address, ip_network
from pathlib import Path
from threading import Lock
from urllib.parse import unquote, urlsplit

import psycopg

from atlas.gis.database import Database, Lan, Maps
from atlas.gis.service import Reply, error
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


def static(root: Path | None, path: str) -> Reply:
    missing = error(404, "Map endpoint was not found")
    if root is None:
        return missing
    resolved = root.resolve()
    file = (resolved / ("index.html" if path == "/" else unquote(path).lstrip("/"))).resolve()
    if not file.is_relative_to(resolved) or not file.is_file():
        return missing
    cache = (
        "public, max-age=31536000, immutable"
        if file.is_relative_to(resolved / "assets")
        else "no-cache"
    )
    return Reply(
        200,
        mimetypes.guess_type(file)[0] or "application/octet-stream",
        file.read_bytes(),
        {"Cache-Control": cache},
    )


def server(gen: Generation) -> ThreadingHTTPServer:
    ip, port = address(os.environ.get("ATLAS_BIND", "127.0.0.1:4123"))
    frontend = os.environ.get("ATLAS_FRONTEND")
    root = Path(frontend) if frontend else None
    reader, writer = os.environ["ATLAS_MAP_READER_URL"], os.environ["ATLAS_MAP_DATABASE_URL"]
    resources = os.environ.get("ATLAS_GENERATION_RESOURCES")
    contexts = Contexts(Path(resources)) if resources else None
    assets = Files(Path(os.environ["ATLAS_MAP_ASSETS"]))

    writes = Lock()

    class Handler(BaseHTTPRequestHandler):
        def route(self) -> Reply:
            path = urlsplit(self.path).path
            if self.command in ("GET", "HEAD"):
                if path == "/health":
                    return Reply(200, "text/plain", b"ok")
                if not path.startswith("/api/"):
                    return static(root, path)
            length = int(self.headers.get("Content-Length", "0"))
            if length < 0 or "Transfer-Encoding" in self.headers:
                return error(400, "Expected a body with a known length")
            call = Request(
                self.command,
                path,
                {k.lower(): v for k, v in self.headers.items()},
                self.rfile.read(length),
            )
            with (
                nullcontext() if call.read_only else writes,
                Database.connect(reader if call.read_only else writer, autocommit=True) as db,
            ):
                return Application(Maps(db, Lan(), assets), gen, contexts=contexts).handle(call)

        def do_GET(self) -> None:
            try:
                reply = self.route()
            except ValueError:
                reply = error(400, "Invalid request")
            except (OSError, psycopg.Error):
                reply = error(500, "Map storage unavailable")
            self.send_response(reply.status)
            self.send_header("Content-Type", reply.content_type)
            for key, val in reply.headers.items():
                self.send_header(key, val)
            if "Content-Length" not in reply.headers:
                self.send_header("Content-Length", str(len(reply.body)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(reply.body)

        do_HEAD = do_GET
        do_POST = do_GET

    class Server(ThreadingHTTPServer):
        address_family = socket.AF_INET6 if ip.version == 6 else socket.AF_INET

    http = Server((str(ip), port), Handler)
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
        print(f"{scheme}://{http.server_address[0]}:{http.server_port}/", flush=True)
        http.serve_forever()


if __name__ == "__main__":
    main()
