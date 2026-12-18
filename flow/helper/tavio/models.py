"""GET /api/models: what Google Flow can make and with which settings, read from the engine's own tables
(app/engine/settings.py). The app builds its forms from this; nothing here is typed twice."""
from __future__ import annotations

import re

VEO_INGREDIENTS_MAX = 3            # app/mcp/server.py (_infer_settings): "Veo uses only 3 ingredients"
# The ONE Veo tier this helper ever uses (the owner, 2026-11-25: "always uses the Veo 3.1 lower priority always"). Flow's
# other tiers (Veo 3.1 - Lite / Fast / Quality) are never chosen: a take that names any Veo model is made with this one.
VEO = "Veo 3.1 - Lite [Lower Priority]"


def is_veo(name: str | None) -> bool:
    return "veo" in (name or "").lower()
SIZES = ["1k", "2k", "4k"]         # pictures: 1k = as made; 2k / 4k = Flow's own "Upscaled" download of the picture


def slug(name: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")


def models_view() -> dict:
    from app.engine import settings as S

    out = []
    for name in S.IMAGE_MODELS:
        out.append({
            "id": slug(name), "name": name, "kind": "image",
            "costs_credits": not S.is_free(name), "needs_allow_credits": not S.is_routine(name),
            "aspect_ratios": list(S.IMAGE_RATIOS), "counts": [1, 2, 3, 4], "sizes": list(SIZES),
            "ways": {
                "text": {"references": {}},
                "ingredients": {"references": {"ingredient": {"min": 1, "max": None}}},
            },
            "falls_back_to": "Nano Banana 2.1" if name == "Nano Banana Pro" else None,
        })
    for name in S.VIDEO_MODELS:
        if name != S.canonical_model(name):
            continue                                   # an old name Flow no longer shows ("Omni Flash")
        if is_veo(name) and name != VEO:
            continue                                   # Flow's other Veo tiers: never used, so not offered
        omni = S._is_omni(name)
        out.append({
            "id": slug(name), "name": name, "kind": "video",
            "costs_credits": not S.is_free(name), "needs_allow_credits": not S.is_routine(name),
            "aspect_ratios": list(S.VIDEO_RATIOS), "counts": [1, 2, 3, 4], "resolutions": list(S.VIDEO_RESOLUTIONS),
            "ways": {
                "text": {"seconds": [int(x[:-1]) for x in S.allowed_durations(name, "frames")], "references": {}},
                "frames": {"seconds": [int(x[:-1]) for x in S.allowed_durations(name, "frames")],
                           "references": {"start": {"min": 1, "max": 1}, "end": {"min": 0, "max": 1}}},
                "ingredients": {"seconds": [int(x[:-1]) for x in S.allowed_durations(name, "ingredients")],
                                "references": {"ingredient": {"min": 1, "max": None if omni else VEO_INGREDIENTS_MAX}}},
            },
        })
    return {
        "ok": True,
        "models": [{k: v for k, v in m.items() if v is not None or k == "falls_back_to"} for m in out],
        "aliases": dict(S.MODEL_ALIASES) | {m: VEO for m in S.VIDEO_MODELS if is_veo(m) and m != VEO},
        "notes": {
            "costs_credits": "false = Flow's panel showed 0 credits for this model on the owner's plan. Flow's panel is "
                             "read again before every Generate click: a take whose panel shows a cost is refused unless "
                             "allow_credits is true.",
            "sizes": "2k and 4k are Flow's own upscaled download of a finished picture; the take is made at 1k first.",
            "falls_back_to": "When Nano Banana Pro reaches its daily cap its takes are made with Nano Banana 2.1 "
                             "(setting pro_fallback).",
            "veo": f"Every Veo take is made with {VEO}, whatever Veo name it asks for. It runs without allow_credits "
                   "and uses a few of the Google account's credits per video (about 5 to 10), although Flow's panel "
                   "shows 0.",
            "bigger": "POST /api/takes/{id}/bigger gets a finished picture in 2k or 4k, or a finished video in 1080p "
                      "or 4k, when Flow's download menu offers it.",
        },
    }


def find_model(name: str | None, kind: str) -> str | None:
    """Flow's own name for what the app sent (a name, an id, an old name), or None when Flow has no such model."""
    from app.engine import settings as S
    if not name:
        return None
    if kind == "video" and is_veo(str(name)):
        return VEO                                     # any Veo name: always the Lower Priority tier
    known = S.IMAGE_MODELS if kind == "image" else [m for m in S.VIDEO_MODELS if m == S.canonical_model(m)]
    for m in known:
        if slug(m) == slug(str(name)):
            return m
    c = S.canonical_model(str(name))
    return c if c in known else None
