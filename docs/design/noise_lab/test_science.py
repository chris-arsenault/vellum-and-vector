import numpy as np
import pytest

from . import native


def test_sampling_requires_computed_draft(tmp_path):
    import atlas_native
    from uuid import uuid4
    from atlas.generation.packs import Disk

    draft = atlas_native.NativeDraft(
        {"world": str(uuid4()), "space": str(uuid4())}, None, Disk(tmp_path)
    )
    with pytest.raises(ValueError, match="Compute"):
        native.heights(draft, np.ones((2, 2)))
