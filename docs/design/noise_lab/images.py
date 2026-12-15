"""Local rendered-image diagnostics. All geometric measurements use source pixels."""

import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
from PIL import Image, ImageOps
from skimage import color, measure, morphology, segmentation, transform


def load(path: Path, crop: tuple[int, int, int, int] | None):
    with Image.open(path) as source:
        im = ImageOps.exif_transpose(source)
        size = im.size
        if crop is not None:
            x, y, w, h = crop
            if min(x, y) < 0 or min(w, h) <= 0 or x + w > im.width or y + h > im.height:
                raise ValueError(f"Crop outside {path} ({im.size})")
            im = im.crop((x, y, x + w, y + h))
        return np.asarray(im.convert("RGBA")), size


def diagnose(rgba, channel, threshold, origin):
    rgb = rgba[..., :3]
    alpha = rgba[..., 3] / 255.0
    values = (
        color.rgb2gray(rgb)
        if channel == "luma"
        else rgba[..., "rgba".index(channel)] / 255.0
    )
    mask = (alpha > 0) & (values >= threshold)
    labels = measure.label(mask, connectivity=2)
    skeleton = morphology.skeletonize(mask)
    overlay = np.rint(rgb * alpha[..., None]).astype(np.uint8)
    overlay[segmentation.find_boundaries(labels, mode="inner")] = (255, 171, 41)
    overlay[skeleton] = (59, 237, 243)
    regions = []
    for region in measure.regionprops(labels):
        row, col = region.centroid
        regions.append(
            {
                "area_px": int(region.area),
                "perimeter_px": float(region.perimeter),
                "centroid_xy": [col + origin[0], row + origin[1]],
                "eccentricity": float(region.eccentricity),
                "solidity": float(region.solidity),
            }
        )
    return overlay, {
        "regions": regions,
        "components": len(regions),
        "foreground_px": int(mask.sum()),
        "skeleton_px": int(skeleton.sum()),
    }


def differences(a, b):
    # Compare visible colors and coverage. Hidden RGB under zero alpha is irrelevant.
    def visible(rgba):
        f = rgba.astype(float) / 255
        f[..., :3] *= f[..., 3:]
        return f

    left, right = visible(a), visible(b)
    scores = {}
    for factor in (1, 2, 4, 8):
        if factor > min(a.shape[:2]):
            break
        delta = np.max(np.abs(left - right), axis=-1)
        if factor == 1:
            full = delta
        scores[factor] = float(delta.mean())
        if 2 * factor <= min(a.shape[:2]):
            left, right = (
                transform.pyramid_reduce(x, channel_axis=-1) for x in (left, right)
            )
    return full, scores


def inspect_image(
    path: Path,
    out: Path,
    compare: Path | None = None,
    crop=None,
    channel="luma",
    threshold=0.5,
):
    if not 0 <= threshold <= 1:
        raise ValueError("Threshold must be between zero and one")
    source, size = load(path, crop)
    origin = list(crop[:2]) if crop else [0, 0]
    report = {
        "origin_xy": origin,
        "source_size": size,
        "size": source.shape[1::-1],
        "channel": channel,
        "threshold": threshold,
        "units": "pixels from top left",
        "inputs": [],
    }
    images = [(path, source)]
    if compare:
        other, other_size = load(compare, crop)
        if other_size != size:
            raise ValueError("Use registered images with matching source dimensions")
        images.append((compare, other))
    fig, axes = plt.subplots(
        len(images),
        3 if compare else 2,
        squeeze=False,
        figsize=(15 if compare else 10, 4.6 * len(images)),
        layout="constrained",
    )
    for i, (filename, rgba) in enumerate(images):
        overlay, metrics = diagnose(rgba, channel, threshold, origin)
        report["inputs"].append(dict(path=str(filename), **metrics))
        for ax, pixels, title in zip(
            axes[i],
            (rgba, overlay),
            (
                filename.name,
                f"{metrics['components']} components · amber edges · cyan skeleton",
            ),
        ):
            display = Image.fromarray(pixels)
            display.thumbnail((1250, 1250), Image.Resampling.LANCZOS)
            ax.imshow(display)
            ax.set_title(title, fontsize=10)
            ax.set_axis_off()
    if compare:
        delta, scores = differences(source, other)
        report.update(
            changed_px=int(np.count_nonzero(delta)), mean_difference_by_scale=scores
        )
        axes[0, 2].imshow(delta, cmap="inferno", vmin=0, vmax=1)
        axes[0, 2].set_title(f"Absolute change · {report['changed_px']:,} pixels")
        axes[0, 2].set_axis_off()
        axes[1, 2].plot(list(scores), list(scores.values()), "o-")
        axes[1, 2].set(
            xlabel="Reduction factor",
            ylabel="Mean absolute change (0–1)",
        )
        axes[1, 2].set_ylim(0, max(scores.values()) * 1.15 or 1)
    fig.suptitle(
        f"{channel} ≥ {threshold:g}   ·   origin {origin}   ·   {source.shape[1]} × {source.shape[0]} px"
    )
    out.mkdir(parents=True, exist_ok=True)
    panel, data = (out / f"{path.stem}_analysis.{ext}" for ext in ("png", "json"))
    fig.savefig(panel, dpi=130)
    plt.close(fig)
    data.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    return [panel, data]
