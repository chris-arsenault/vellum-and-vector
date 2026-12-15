"""Read the existing AVPK directory and inflate only requested chunks."""

from __future__ import annotations

import re
import zlib
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Protocol

if TYPE_CHECKING:
    from mypy_boto3_s3 import S3Client


class Store(Protocol):
    def read(self, key: str, offset: int, length: int) -> bytes: ...


def check(key: str, offset: int, length: int) -> None:
    if (
        offset < 0
        or length <= 0
        or not re.fullmatch(r"[a-zA-Z0-9_-]+(?:/[a-zA-Z0-9_-]+)+\.avpk", key)
    ):
        raise ValueError("Invalid generation range")


@dataclass(frozen=True)
class Disk:
    root: Path

    def read(self, key: str, offset: int, length: int) -> bytes:
        check(key, offset, length)
        path = (self.root / key).resolve()
        if not path.is_relative_to(self.root.resolve()):
            raise ValueError("Invalid generation path")
        with path.open("rb") as file:
            file.seek(offset)
            return file.read(length)


@dataclass(frozen=True)
class Bucket:
    client: S3Client
    bucket: str
    prefix: str

    def read(self, key: str, offset: int, length: int) -> bytes:
        check(key, offset, length)
        response = self.client.get_object(
            Bucket=self.bucket,
            Key=f"{self.prefix.rstrip('/')}/{key}",
            Range=f"bytes={offset}-{offset + length - 1}",
        )
        body = response["Body"]
        try:
            return body.read()
        finally:
            body.close()


@dataclass(frozen=True)
class Span:
    start: int
    length: int
    raw: int
    digest: bytes


def integer(data: bytes, offset: int, size: int = 4) -> int:
    if len(data) < offset + size:
        raise ValueError("Truncated AVPK directory")
    return int.from_bytes(data[offset : offset + size], "little")


def inflate(data: bytes) -> bytes:
    try:
        return zlib.decompress(data, -15)
    except zlib.error as exc:
        raise ValueError("Invalid AVPK compression") from exc


@dataclass(frozen=True)
class Pack:
    store: Store
    key: str
    kind: int
    metadata: bytes
    spans: tuple[Span, ...]
    prefix: bytes

    @classmethod
    def open(cls, store: Store, key: str, kind: int) -> Pack:
        data = store.read(key, 0, 65536)
        if (
            data[:4] != b"AVPK"
            or integer(data, 4, 2) != 1
            or integer(data, 6, 2) != kind
            or not 1 <= kind <= 6
        ):
            raise ValueError("Unexpected generation pack format")
        start = 24 + integer(data, 8)
        count = integer(data, 12)
        total = integer(data, 16, 8)
        if start > total or total < len(data):
            raise ValueError("Invalid pack length")
        header = data[24:start]
        if start > len(data):
            header += store.read(key, len(data), start - len(data))
        directory = inflate(header)
        first = 8 + integer(directory, 4)
        if count != integer(directory, 0) or first + 32 * count != len(directory):
            raise ValueError("Invalid pack directory")
        spans: list[Span] = []
        end = start
        for pos in range(first, len(directory), 32):
            offset = start + integer(directory, pos, 8)
            length = integer(directory, pos + 8)
            raw = integer(directory, pos + 12)
            if offset != end or offset + length > total:
                raise ValueError("Invalid chunk offset")
            spans.append(Span(offset, length, raw, directory[pos + 16 : pos + 32]))
            end = offset + length
        if end != total:
            raise ValueError("Incomplete pack directory")
        return cls(store, key, kind, directory[8:first], tuple(spans), data)

    def chunk(self, index: int) -> bytes:
        if not 0 <= index < len(self.spans):
            raise IndexError("Unknown chunk")
        span = self.spans[index]
        data = self.prefix[span.start : span.start + span.length]
        if len(data) < span.length:
            data += self.store.read(self.key, span.start + len(data), span.length - len(data))
        result = inflate(data)
        if len(result) != span.raw:
            raise ValueError("Wrong chunk length")
        return result
