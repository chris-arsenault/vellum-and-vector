from io import BytesIO
from pathlib import Path

import pytest
from botocore.response import StreamingBody
from botocore.session import Session
from botocore.stub import Stubber

from atlas.gis.assets import byte_range
from atlas.gis.storage import Files, PrivateAssets, s3_client, staged_assets
from atlas.maps.features import location


@pytest.mark.parametrize("name", ["../pack.bin", "x/y.png", "map.TIF", "a..tif", "x"])
def test_asset_location(name: str) -> None:
    with pytest.raises(ValueError, match="Invalid map asset location"):
        location(name)


def test_ranges() -> None:
    assert byte_range("bytes=-5", 12) == (7, 11)
    assert byte_range("bytes=2-", 12) == (2, 11)
    assert byte_range("bytes=2-99", 12) == (2, 11)
    for header in ("bytes=-", "bytes=-0", "bytes=1-2,4-5", "bytes=4-3"):
        with pytest.raises(ValueError, match="Unsatisfiable byte range"):
            byte_range(header, 12)


def test_private_storage() -> None:
    client = s3_client(
        Session().create_client(
            "s3",
            region_name="us-east-1",
            aws_access_key_id="fixture",
            aws_secret_access_key="fixture",
            endpoint_url="https://storage.invalid",
        )
    )
    store = PrivateAssets(client, "maps", "assets")
    params = {"Bucket": "maps", "Key": "assets/map.tif"}
    stub = Stubber(client)
    stub.add_response("head_object", {"ContentLength": 40}, params)
    stub.add_response(
        "get_object", {"Body": StreamingBody(BytesIO(b"tile"), 4)}, {**params, "Range": "bytes=2-5"}
    )
    stub.add_response(
        "put_object",
        {},
        {**params, "ContentType": "image/tiff", "Body": b"data", "IfNoneMatch": "*"},
    )
    stub.add_response("delete_object", {}, params)
    with stub:
        assert store.size("map.tif") == 40
        assert store.read("map.tif", 2, 4) == b"tile"
        assert "/assets/map.tif?" in store.url("map.tif")
        store.put("map.tif", b"data", "image/tiff")
        store.remove("map.tif")
        stub.assert_no_pending_responses()


def edit(store: Files) -> None:
    with staged_assets(store) as staging:
        staging.put("new.tif", b"new", "image/tiff")
        staging.remove("old.tif")
        assert store.size("old.tif") == 3


def abandon(store: Files) -> None:
    with staged_assets(store) as staging:
        staging.put("new.tif", b"new", "image/tiff")
        staging.remove("old.tif")
        raise ValueError("stale")


def test_staged_edits(tmp_path: Path) -> None:
    store = Files(tmp_path)
    store.put("old.tif", b"old", "image/tiff")
    with pytest.raises(ValueError, match="stale"):
        abandon(store)
    assert store.size("old.tif") == 3
    assert not store.path("new.tif").exists()
    edit(store)
    assert not store.path("old.tif").exists()
    assert store.size("new.tif") == 3
