"""Google Flow's own error codes and the exact messages Flow shows for them.

Flow reports a refused or failed generation (or upload) with a numeric code
from its `PublicErrorCode` enum. The table below is Flow's own: names and
messages were read from its front-end bundle (the function that turns a code
into the text Flow puts on a failed tile or in its error toast), so a client
of this API sees exactly the words a person sees in Flow.

    describe(2)                      -> {code: 2, name: "PUBLIC_ERROR_USER_QUOTA_REACHED",
                                         message: "You've reached your usage limit. ..."}
    describe("PUBLIC_ERROR_SEXUAL")  -> same shape
    describe(35, kind="video")       -> generic codes fall back to Flow's generic text
                                        ("Sorry, this video failed to generate.")

Codes without a message of their own map to Flow's generic failure text, as
Flow itself does.
"""
from __future__ import annotations

import re

GENERIC = {
    "video": "Sorry, this video failed to generate.",
    "image": "Sorry, this image failed to generate.",
    None: "Something went wrong. Please try again.",
}

# code -> (enum name, Flow's message or None for "generic")
CODES: dict[int, tuple[str, str | None]] = {
    0: ("PUBLIC_ERROR_UNSPECIFIED", None),
    1: ("PUBLIC_ERROR_UNSAFE_GENERATION", "This generation might violate our policies. Please try a different prompt or send feedback."),
    2: ("PUBLIC_ERROR_USER_QUOTA_REACHED", "You've reached your usage limit. Please try again later."),
    3: ("PUBLIC_ERROR_USER_REQUESTS_THROTTLED", "Flow is experiencing high demand. Please try again later."),
    4: ("PUBLIC_ERROR_HIGH_TRAFFIC", "Flow is experiencing high demand. Please try again later."),
    5: ("PUBLIC_ERROR_MODEL_DISABLED_DUE_TO_TRAFFIC", "Flow is experiencing high demand. Please try again later."),
    7: ("PUBLIC_ERROR_NON_ENGLISH_PROMPT", "Only English prompts are supported at this time."),
    8: ("PUBLIC_ERROR_UNSAFE_IMAGE_UPLOAD", "This upload might violate our policies. Please try a different image or send feedback."),
    9: ("PUBLIC_ERROR_GENERATION_ALREADY_IN_PROGRESS", None),
    11: ("PUBLIC_ERROR_MODEL_ACCESS_DENIED", None),
    12: ("PUBLIC_ERROR_PROMINENT_PEOPLE_FILTER_FAILED", "This prompt might violate our policies about generating prominent people. Please try a different prompt or send feedback."),
    14: ("PUBLIC_ERROR_VIOLENCE_FILTER", "This prompt might violate our policies about generating violent content. Please try a different prompt or send feedback."),
    15: ("PUBLIC_ERROR_DANGER_FILTER", "This prompt might violate our policies about generating harmful content. Please try a different prompt or send feedback."),
    16: ("PUBLIC_ERROR_SEXUAL", "This prompt might violate our policies about generating sexual content. Please try a different prompt or send feedback."),
    17: ("PUBLIC_ERROR_MINOR_UPLOAD", "This prompt might violate our policies about generating harmful content related to minors. Please try a different prompt or send feedback."),
    18: ("PUBLIC_ERROR_SEXUAL_UPLOAD", "This prompt might violate our policies about generating sexual content. Please try a different prompt or send feedback."),
    19: ("PUBLIC_ERROR_PROMINENT_PEOPLE_UPLOAD", "This prompt might violate our policies about generating prominent people. Please try a different prompt or send feedback."),
    20: ("PUBLIC_ERROR_PHOTOREAL_UPLOAD", "This generation might violate our policies. Please try a different prompt or send feedback."),
    21: ("PUBLIC_ERROR_MINOR", "This prompt might violate our policies about generating harmful content related to minors. Please try a different prompt or send feedback."),
    22: ("PUBLIC_ERROR_MINOR_HARM_UPLOAD", "This prompt might violate our policies about generating harmful content related to minors. Please try a different prompt or send feedback."),
    23: ("PUBLIC_ERROR_PHOTOREAL_INPUT_IMAGE", "This generation might violate our policies. Please try a different prompt or send feedback."),
    24: ("PUBLIC_ERROR_PROMINENT_PEOPLE_INPUT_IMAGE", "This prompt might violate our policies about generating prominent people. Please try a different prompt or send feedback."),
    25: ("PUBLIC_ERROR_MINOR_INPUT_IMAGE", "This prompt might violate our policies about generating harmful content related to minors. Please try a different prompt or send feedback."),
    26: ("PUBLIC_ERROR_UNKNOWN_IMAGE_FILE_FORMAT", "This image format is not supported. Please try a different image."),
    27: ("PUBLIC_ERROR_VIDEO_GENERATION_TIMED_OUT", "Generation timed out. Please try again."),
    28: ("PUBLIC_ERROR_MODEL_OVERLOADED", "Flow is experiencing high demand. Please try again later."),
    29: ("PUBLIC_ERROR_HANDLE_INVALID", None),
    30: ("PUBLIC_ERROR_HANDLE_TAKEN", None),
    31: ("PUBLIC_ERROR_IMAGE_TOO_LARGE", "This image is too large. Please try a smaller image."),
    32: ("PUBLIC_ERROR_PER_MODEL_DAILY_QUOTA_REACHED", "You've reached your usage limit. Please try again later."),
    33: ("PUBLIC_ERROR_AUDIO_FILTERED", "Audio generation failed. Please try a different prompt or send feedback."),
    34: ("PUBLIC_ERROR_PER_MODEL_DAILY_QUOTA_REACHED_UPGRADEABLE", "You've reached your usage limit. Please try again later."),
    35: ("PUBLIC_ERROR_SOMETHING_WENT_WRONG", None),
    36: ("PUBLIC_ERROR_COLLECTION_INVALID", None),
    39: ("PUBLIC_ERROR_COLLECTION_FULL", None),
    40: ("PUBLIC_ERROR_COLLECTION_DEPTH_EXCEEDED", None),
    41: ("PUBLIC_ERROR_IP_INPUT_IMAGE", "I can't generate the video you requested right now due to interests of third-party content providers. Please edit your prompt and try again."),
    42: ("PUBLIC_ERROR_APP_UNAVAILABLE", None),
    44: ("PUBLIC_ERROR_IMAGE_TOO_SMALL", "This image is too small. Please try a larger image."),
    45: ("PUBLIC_ERROR_USER_REGION_DISALLOWED", None),
    46: ("PUBLIC_ERROR_USER_MINOR", None),
    47: ("PUBLIC_ERROR_IMAGE_OUTPUT_IP_FILTER", "I can't generate the video you requested right now due to interests of third-party content providers. Please edit your prompt and try again."),
    48: ("PUBLIC_ERROR_WORKSPACE_ACCOUNT_QUOTA_REACHED", "You've reached your usage limit. Please try again later."),
    49: ("PUBLIC_ERROR_UNUSUAL_ACTIVITY", "We noticed some unusual activity. Note that browser extensions that modify the page may cause issues. Please visit the [Help Center](https://support.google.com/flow) for more information."),
    50: ("PUBLIC_ERROR_UNUSUAL_ACTIVITY_TOO_MUCH_TRAFFIC", "We noticed some unusual activity. Please wait a few moments before retrying or visit the [Help Center](https://support.google.com/flow) for more information. Note that browser extensions that modify the page may also cause issues."),
    51: ("PUBLIC_ERROR_CONCURRENT_LIMIT_REACHED", "Too many generations are running. Please wait and try again."),
    52: ("PUBLIC_ERROR_MEDIA_GENERATION_CANNOT_BE_CANCELED", "Sorry, this generation cannot be canceled at this time."),
    53: ("PUBLIC_ERROR_UNSAFE_VIDEO_UPLOAD", "This upload might violate our policies. Please try a different video or send feedback."),
    54: ("PUBLIC_ERROR_VIDEO_UPLOAD_TIMEOUT", "Video upload timed out. Please try again."),
    55: ("PUBLIC_ERROR_VIDEO_DURATION_TOO_LONG", "This video exceeds the maximum allowed duration. Please try a shorter video."),
    56: ("PUBLIC_ERROR_APPLET_SIZE_LIMIT_EXCEEDED", "This tool exceeds the maximum size limit."),
    57: ("PUBLIC_ERROR_APPLET_STORAGE_QUOTA_EXCEEDED", "You've reached your tool storage limit. Try deleting old tools."),
    58: ("PUBLIC_ERROR_VIDEO_UPLOAD_FAILED", "Video upload failed. Please try again."),
    59: ("PUBLIC_ERROR_SPEECH_EDIT", "Unable to edit the speech in this video. Please try a different prompt or send feedback."),
    60: ("PUBLIC_ERROR_VIDEO_EDIT", "Editing uploaded videos isn't available in your region right now. Please try editing a different video."),
    61: ("PUBLIC_ERROR_REPUTATIONAL", "Unable to generate videos that might cause reputational risk or misrepresent current events. Please try a different prompt or send feedback."),
    63: ("PUBLIC_ERROR_UNDERSPECIFIED_ANIMAL", "Unable to generate the video. Try specifying the animal you'd like to show and try again."),
    64: ("PUBLIC_ERROR_RESPONSE_TOO_LONG", "The response was too long. Please try a different prompt or ask for a shorter response."),
    65: ("PUBLIC_ERROR_PROJECT_NOT_ALLOWLISTED", "This project is not allowlisted for Flow Enterprise."),
    66: ("PUBLIC_ERROR_USER_ROLE_NOT_GRANTED", "You do not have permission to use Flow Enterprise for this project."),
    67: ("PUBLIC_ERROR_PROJECT_FLOW_ENTERPRISE_NOT_ENABLED", "The Flow API is not enabled for this project."),
    68: ("PUBLIC_ERROR_VERTEX_SAFETY_FILTER_TRIGGERED", "This request could not be completed because the prompt or reference image triggered content safety filters. Please adjust your prompt or remove reference media and try again."),
    69: ("PUBLIC_ERROR_VERTEX_UNSUPPORTED_INPUT", "This request could not be completed. Please check that your uploaded media meets supported formats/resolutions and that your prompt does not exceed maximum length."),
    70: ("PUBLIC_ERROR_VERTEX_QUOTA_EXHAUSTED", "Your organization has reached its current generation limit for this model. You can wait a moment and try again, or ask your administrator to increase your workspace’s quota."),
    71: ("PUBLIC_ERROR_VERTEX_QUOTA_EXHAUSTED_ADMIN", "Your project has exhausted its allocated quota for this model. To prevent interruptions for your team, submit a Quota Increase Request (QIR) in the Google Cloud Console."),
    72: ("PUBLIC_ERROR_VERTEX_SERVICE_UNAVAILABLE", "We’re having trouble connecting to the generation service right now. Your prompt and assets are saved. Please try again in a few moments."),
    73: ("PUBLIC_ERROR_UNSAFE_SEARCH", "Your search query contained disallowed terms. Please try a different search."),
    74: ("PUBLIC_ERROR_IAM_POLICY_DENIED", "The IAM policy could not be set for this project."),
}

NAMES: dict[str, int] = {name: code for code, (name, _msg) in CODES.items()}

# Codes Flow treats as "you are out of quota" (its own grouping).
QUOTA_CODES = {2, 32, 34, 48, 70, 71}
# Codes that mean "content policy refused it" (prompt, input image or output).
POLICY_CODES = {1, 8, 12, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 33, 41, 47, 53, 61, 68, 73}
# Codes that mean "busy / try again later".
CAPACITY_CODES = {3, 4, 5, 28, 49, 50, 51, 72}

_NAME_RE = re.compile(r"PUBLIC_ERROR_[A-Z0-9_]+")


def category(code: int | None) -> str:
    if code in QUOTA_CODES:
        return "quota"
    if code in POLICY_CODES:
        return "policy"
    if code in CAPACITY_CODES:
        return "capacity"
    if code == 27:
        return "timeout"
    return "failed"


def describe(code_or_name, kind: str | None = None) -> dict:
    """{code, name, message, category} for a numeric code or an enum name.
    Unknown codes keep their raw value and get Flow's generic text."""
    code = None
    name = None
    if isinstance(code_or_name, bool):
        code_or_name = None
    if isinstance(code_or_name, int):
        code = code_or_name
    elif isinstance(code_or_name, str):
        s = code_or_name.strip()
        if s.isdigit():
            code = int(s)
        else:
            m = _NAME_RE.search(s)
            if m:
                name = m.group(0)
                code = NAMES.get(name)
    if code is not None and code in CODES:
        name, msg = CODES[code]
    else:
        msg = None
    return {
        "code": code,
        "name": name,
        "message": msg or GENERIC.get(kind) or GENERIC[None],
        "category": category(code),
    }


def names_in(text: str | None) -> list[str]:
    """Every PUBLIC_ERROR_* name mentioned in a blob of text (response body)."""
    if not text:
        return []
    seen: list[str] = []
    for m in _NAME_RE.finditer(text):
        if m.group(0) not in seen:
            seen.append(m.group(0))
    return seen


def table() -> list[dict]:
    """The whole table, for the docs and GET /api/flow-errors?table=1."""
    return [{"code": c, "name": n, "message": m or None, "category": category(c)}
            for c, (n, m) in sorted(CODES.items())]
