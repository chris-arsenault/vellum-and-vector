from io import BytesIO
from pathlib import Path
from struct import pack
from zlib import compress

import pytest
from botocore.response import StreamingBody
from botocore.session import Session
from botocore.stub import Stubber

from atlas.generation.packs import Bucket, Disk, Pack
from atlas.gis.storage import s3_client
from tools.checkpoints import Measure


def fixture() -> bytes:
    blocks = (b"unused" * 12000, b"stored")
    directory = pack("<II", 2, 0)
    data = b""
    for block in blocks:
        chunk = compress(block, level=0, wbits=-15)
        directory += pack("<QII16s", len(data), len(chunk), len(block), bytes(16))
        data += chunk
    header = compress(directory, wbits=-15)
    return (
        pack("<4sHHIIQ", b"AVPK", 1, 3, len(header), 2, 24 + len(header) + len(data))
        + header
        + data
    )


def test_lazy_ranges(tmp_path: Path) -> None:
    root = tmp_path / "map"
    root.mkdir()
    file = root / "terrain.avpk"
    file.write_bytes(fixture())
    storage = Measure(Disk(tmp_path))
    document = Pack.open(storage, "map/terrain.avpk", 3)
    assert storage.reads == 1
    assert document.chunk(1) == b"stored"
    assert storage.reads == 2
    assert storage.size < file.stat().st_size
    with pytest.raises(ValueError, match="Invalid generation range"):
        Pack.open(storage, "../map/terrain.avpk", 3)
    with pytest.raises(ValueError, match="Unexpected generation pack format"):
        Pack.open(storage, "map/terrain.avpk", 2)
    file.write_bytes(b"AVPK")
    with pytest.raises(ValueError, match="Truncated AVPK directory"):
        Pack.open(storage, "map/terrain.avpk", 3)


def test_private_s3_range() -> None:
    client = s3_client(
        Session().create_client(
            "s3",
            region_name="us-east-1",
            aws_access_key_id="fixture",
            aws_secret_access_key="fixture",
            endpoint_url="https://storage.invalid",
        )
    )
    storage = Bucket(client, "atlas", "generation")
    stub = Stubber(client)
    stub.add_response(
        "get_object",
        {"Body": StreamingBody(BytesIO(b"chunk"), 5)},
        {"Bucket": "atlas", "Key": "generation/map/product.avpk", "Range": "bytes=14-18"},
    )
    key = "map/products/landmass-topology/revision.avpk.islands"
    params = {"Bucket": "atlas", "Key": "generation/" + key}
    stub.add_client_error("head_object", "404", http_status_code=404, expected_params=params)
    stub.add_response(
        "put_object", {}, {**params, "Body": b"saved", "ContentType": "application/octet-stream"}
    )
    stub.add_response("head_object", {"ContentLength": 5}, params)
    stub.add_response(
        "get_object",
        {"Body": StreamingBody(BytesIO(b"saved"), 5)},
        {**params, "Range": "bytes=0-4"},
    )
    stub.add_response("delete_object", {}, params)
    with stub:
        assert storage.read("map/product.avpk", 14, 5) == b"chunk"
        assert not storage.exists(key)
        storage.put(key, b"saved")
        assert storage.exists(key)
        assert storage.read(key, 0, 5) == b"saved"
        storage.delete(key)
        stub.assert_no_pending_responses()


def test_family_sidecars_and_invalid_paths(tmp_path: Path) -> None:
    store = Disk(tmp_path)
    key = "map/products/rivers-lakes/revision.avpk.cascades"
    assert not store.exists(key)
    store.put(key, b"first")
    assert store.read(key, 1, 3) == b"irs"
    store.put(key, b"replacement")
    assert store.read(key, 0, 16) == b"replacement"
    store.delete(key)
    assert not store.exists(key)
    for bad in ("../map/revision.avpk", "map/any.avpk..", "map/rev.avpk.cascades/../x"):
        with pytest.raises(ValueError, match="Invalid generation range"):
            store.put(bad, b"bad")


def test_list_and_delete_prefix_disk_and_s3(tmp_path: Path) -> None:
    store = Disk(tmp_path)
    store.put("map-a/head.avpk", b"head")
    store.put("map-a/manifests/r1.avpk", b"m1")
    store.put("map-a/products/landform-definitions/p1.avpk", b"p1")
    store.put("map-a/products/landform-definitions/p1.avpk.volcanics", b"s1")
    (tmp_path / "map-a" / "manifests" / "r1.avpk.tmp-123").write_bytes(b"temp")
    store.put("map-b/head.avpk", b"other")

    assert store.list_prefix("map-a") == [
        "map-a/head.avpk",
        "map-a/manifests/r1.avpk",
        "map-a/products/landform-definitions/p1.avpk",
        "map-a/products/landform-definitions/p1.avpk.volcanics",
    ]
    with pytest.raises(ValueError, match="Invalid generation prefix"):
        store.list_prefix("../map-a")
    store.delete_prefix("map-a")
    assert store.list_prefix("map-a") == []
    assert store.exists("map-b/head.avpk")

    client = s3_client(
        Session().create_client(
            "s3",
            region_name="us-east-1",
            aws_access_key_id="fixture",
            aws_secret_access_key="fixture",
            endpoint_url="https://storage.invalid",
        )
    )
    bucket = Bucket(client, "atlas", "generation")
    stub = Stubber(client)
    stub.add_response(
        "list_objects_v2",
        {
            "IsTruncated": True,
            "NextContinuationToken": "page-2",
            "Contents": [{"Key": "generation/map-a/head.avpk"}],
        },
        {"Bucket": "atlas", "Prefix": "generation/map-a/"},
    )
    stub.add_response(
        "list_objects_v2",
        {
            "IsTruncated": False,
            "Contents": [
                {"Key": "generation/map-a/products/wind/p1.avpk"},
                {"Key": "generation/map-a/products/wind/p1.avpk.tmp-skip"},
            ],
        },
        {"Bucket": "atlas", "Prefix": "generation/map-a/", "ContinuationToken": "page-2"},
    )
    with stub:
        assert bucket.list_prefix("map-a") == [
            "map-a/head.avpk",
            "map-a/products/wind/p1.avpk",
        ]
        stub.assert_no_pending_responses()
