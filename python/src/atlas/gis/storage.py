"""Storage for published assets, distinct from generation packs."""

from __future__ import annotations

import logging
from collections.abc import Generator, Iterable
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Protocol, TypeGuard, override

from botocore.client import BaseClient
from botocore.exceptions import BotoCoreError, ClientError

from atlas.maps.features import location

if TYPE_CHECKING:
    from mypy_boto3_s3 import S3Client


LOG = logging.getLogger(__name__)


class Storage(Protocol):
    def put(self, name: str, body: bytes, media_type: str) -> None: ...
    def remove(self, name: str) -> None: ...
    def read(self, name: str, offset: int, length: int) -> bytes: ...
    def size(self, name: str) -> int: ...
    def url(self, name: str, ttl: int = 900) -> str | None: ...


# Arconis: docs/architecture/subsystems.arconis#item=gis
@dataclass(frozen=True)
class Files(Storage):
    root: Path

    @override
    def put(self, name: str, body: bytes, media_type: str) -> None:
        self.root.mkdir(parents=True, exist_ok=True)
        path = self.path(name)
        stream = path.open("xb")
        try:
            with stream:
                stream.write(body)
        except OSError:
            path.unlink(missing_ok=True)
            raise

    @override
    def remove(self, name: str) -> None:
        self.path(name).unlink(missing_ok=True)

    def path(self, name: str) -> Path:
        path = self.root / location(name)
        if path.is_symlink():
            raise ValueError("Invalid map asset location")
        return path

    @override
    def size(self, name: str) -> int:
        return self.path(name).stat().st_size

    @override
    def read(self, name: str, offset: int, length: int) -> bytes:
        with self.path(name).open("rb") as stream:
            stream.seek(offset)
            return stream.read(length)

    @override
    def url(self, name: str, ttl: int = 900) -> None:
        location(name)


@dataclass(frozen=True)
# Arconis: docs/architecture/subsystems.arconis#item=cloud_store — Published private assets.
class PrivateAssets(Storage):
    client: S3Client
    bucket: str
    prefix: str

    @override
    def put(self, name: str, body: bytes, media_type: str) -> None:
        self.client.put_object(
            Bucket=self.bucket,
            Key=self.key(name),
            Body=body,
            ContentType=media_type,
            IfNoneMatch="*",
        )

    @override
    def remove(self, name: str) -> None:
        self.client.delete_object(Bucket=self.bucket, Key=self.key(name))

    def key(self, name: str) -> str:
        return f"{self.prefix.rstrip('/')}/{location(name)}" if self.prefix else location(name)

    @override
    def size(self, name: str) -> int:
        return self.client.head_object(Bucket=self.bucket, Key=self.key(name))["ContentLength"]

    @override
    def read(self, name: str, offset: int, length: int) -> bytes:
        reply = self.client.get_object(
            Bucket=self.bucket, Key=self.key(name), Range=f"bytes={offset}-{offset + length - 1}"
        )
        stream = reply["Body"]
        try:
            return stream.read()
        finally:
            stream.close()

    @override
    def url(self, name: str, ttl: int = 900) -> str:
        return self.client.generate_presigned_url(
            "get_object", Params={"Bucket": self.bucket, "Key": self.key(name)}, ExpiresIn=ttl
        )


def is_s3(value: object) -> TypeGuard[S3Client]:
    if not isinstance(value, BaseClient):
        return False
    service = value.meta.service_model
    return service.service_name == "s3"


def s3_client(value: object) -> S3Client:
    # boto3 creates service-specific classes at runtime.
    if not is_s3(value):
        raise TypeError("Expected an S3 client")
    return value


@dataclass
class Staged(Storage):
    """A new name is written before its row changes. Retire the previous name after commit."""

    store: Storage
    new: set[str] = field(default_factory=set[str])
    retired: set[str] = field(default_factory=set[str])

    @override
    def read(self, name: str, offset: int, length: int) -> bytes:
        return self.store.read(name, offset, length)

    @override
    def size(self, name: str) -> int:
        return self.store.size(name)

    @override
    def url(self, name: str, ttl: int = 900) -> str | None:
        return self.store.url(name, ttl)

    @override
    def put(self, name: str, body: bytes, media_type: str) -> None:
        self.store.put(name, body, media_type)
        self.new.add(name)

    @override
    def remove(self, name: str) -> None:
        self.retired.add(name)

    def cleanup(self, *, committed: bool) -> None:
        remove_unreferenced(self.store, self.retired if committed else self.new)


def remove_unreferenced(storage: Storage, names: Iterable[str]) -> None:
    """Nothing published names these files, so one that will not go is only reported."""
    for name in names:
        try:
            storage.remove(name)
        except (OSError, BotoCoreError, ClientError):
            LOG.exception("Could not remove unreferenced asset %s", name)


@contextmanager
def staged_assets(store: Storage) -> Generator[Staged]:
    changes = Staged(store)
    committed = False
    try:
        yield changes
        committed = True
    finally:
        changes.cleanup(committed=committed)
