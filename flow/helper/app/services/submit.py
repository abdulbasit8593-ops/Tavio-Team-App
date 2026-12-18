"""One submission path for every way the API starts a generation.

    settings -> clear old references -> prompt (with @ mentions) ->
    wanted references -> Generate -> tracked session

Used by POST /api/submit-generation-tracked, POST /api/generate (the job
queue), POST /api/generate-and-return (integration jobs) and the pipeline.
The whole sequence runs under `submit_lock` (one settings panel, one prompt
box), each browser step under `engine_lock`.

References: Flow keeps the frames / ingredients of the previous generation.
A request that describes its references - `references`, or @ mentions in the
prompt (@[name] or @[name](mediaId), typed through Flow's own "@" menu, which
attaches each image the way Flow does for a person: app/engine/mentions.py) -
starts from a clean prompt box; a request without either uses what is attached
(e.g. by POST /api/select-media). keep_references overrides that either way.
`references` states the final references wanted - {start, end} or
{ingredients: [...]} - and Flow's prompt box is brought to exactly that.

Flow's own answer to Generate decides the outcome (app/engine/prompt.py):
accepted -> a session that follows Flow's media ids; refused -> an error with
Flow's message and code (`flowError`), and nothing is tracked.
"""
from __future__ import annotations

from app.logger import LOG
from app.services.locks import engine_lock, submit_lock


class SubmitError(RuntimeError):
    def __init__(self, message: str, flow_error: dict | None = None, status: int = 500) -> None:
        super().__init__(message)
        self.flow_error = flow_error
        self.status = status


def wanted_references(refs) -> dict | None:
    """The API's reference list -> the wanted state for apply_references.
    Accepts [{mediaId | mediaName, role: start | end | ingredient | add}] or an
    already-shaped {start, end, ingredients} dict."""
    if not refs:
        return None
    if isinstance(refs, dict):
        out = {k: refs[k] for k in ("start", "end", "ingredients") if k in refs}
        return out or None
    out: dict = {}
    for r in refs:
        if isinstance(r, str):
            r = {"mediaId": r}
        mid = r.get("mediaId") or r.get("mediaName")
        if not mid:
            continue
        role = (r.get("role") or "ingredient").lower()
        if role in ("start", "end"):
            out[role] = mid
        else:
            out.setdefault("ingredients", []).append(mid)
    return out or None


async def submit_generation(prompt: str, settings: dict | None = None, *, project_id: str | None = None,
                            log=LOG, wait_for_slot: bool = True, slot_timeout_s: float = 600.0,
                            references=None, keep_references: bool | None = None,
                            before_settings=None, before_prompt=None, on_phase=None):
    """Prepare and submit one generation; returns (session, flow_answer).
    Raises SubmitError (with Flow's error details when Flow refused).

    project_id       open this project first (default: the project the generation tab shows)
    references       final references wanted: a dict / list (see wanted_references)
                     or a zero-argument callable returning one (evaluated after
                     before_prompt - e.g. once uploads have media ids)
    keep_references  True: keep what Flow's prompt box has attached; False: clear it;
                     None (default): clear it when the request carries references or @ mentions
    before_settings  async hook(project_id) - e.g. upload references first
    before_prompt    async hook(project_id, settings_state) - called after the settings
                     are applied with Flow's settings state (incl. creditCost) or None;
                     may raise SubmitError to refuse (a credit gate)
    on_phase         callback(str) for progress text"""
    from app.engine.browser import refresh_active_page
    from app.engine.location import classify_location
    from app.engine.media import apply_references
    from app.engine.mentions import clear_prompt_box, mentions_in, plain_text
    from app.engine.prompt import generate_prompt, set_prompt
    from app.engine.settings import ensure_batch_view, set_settings
    from app.services.generation_tracker import MAX_CONCURRENT_GENERATIONS, generation_tracker

    if not prompt or not str(prompt).strip():
        raise SubmitError("A prompt is required.", status=400)
    settings = dict(settings or {})
    phase = on_phase or (lambda _t: None)

    async with submit_lock:
        # 1. a free slot (checked inside the lock: two submissions can never take the same slot)
        if wait_for_slot:
            phase("Waiting for a free generation slot")
            if not await generation_tracker.wait_for_slot(timeout_s=slot_timeout_s, log=log):
                raise SubmitError(f"Timed out waiting for a free generation slot "
                                  f"(Flow runs at most {MAX_CONCURRENT_GENERATIONS} at once).", status=409)
        elif generation_tracker.inflight() >= MAX_CONCURRENT_GENERATIONS:
            raise SubmitError(f"Google Flow already runs {generation_tracker.inflight()}/"
                              f"{MAX_CONCURRENT_GENERATIONS} generations.", status=409)

        # 2. inside the right project
        phase("Opening the project")
        async with engine_lock:
            page = await refresh_active_page(log)
            if not page:
                raise SubmitError("Browser not active - launch it first (POST /api/launch).", status=400)
            here = classify_location(page.url).get("projectId")
            if project_id and project_id != here:
                from app.engine.navigate import open_project_page
                nav = await open_project_page(project_id, log, page=page)
                if not nav.get("ok"):
                    raise SubmitError(nav.get("error") or "Could not open the project.", status=502)
                here = nav.get("projectId") or project_id
                bv = await ensure_batch_view(log)
                if not bv.get("ok"):
                    log.warn(f"Could not switch the project to batch view: {bv.get('error')}")
            if not here:
                raise SubmitError("Not inside a Flow project - pass projectId or open one first "
                                  "(POST /api/open-project).", status=400)
        project = here

        if before_settings:
            await before_settings(project)

        # 3. settings (verified against what Flow shows)
        settings_state = None
        if settings:
            phase("Applying settings")
            async with engine_lock:
                await refresh_active_page(log)
                r = await set_settings(settings, log)
            if not r.get("ok"):
                raise SubmitError(f"Settings were not applied: {r.get('error')}", status=422)
            settings_state = r.get("state")

        if before_prompt:
            await before_prompt(project, settings_state)

        # 4. references: a clean slate, the prompt (its @ mentions attach images
        #    the way Flow does for a person), then the final wanted state
        wanted = wanted_references(references() if callable(references) else references)
        n_mentions = len(mentions_in(str(prompt)))
        async with engine_lock:
            page = await refresh_active_page(log)
            clear = (not keep_references) if keep_references is not None else bool(wanted or n_mentions)
            if clear:
                phase("Clearing the prompt box")
                c = await clear_prompt_box(page, log)
                if not c.get("ok"):
                    raise SubmitError(f"Could not clear what Flow's prompt box still holds: {c.get('error')}")
            phase("Typing the prompt" + (f" with {n_mentions} @ reference(s)" if n_mentions else ""))
            r = await set_prompt(str(prompt), log)
            if not r.get("ok"):
                raise SubmitError(f"Could not type the prompt: {r.get('error')}", status=422)
            if wanted:
                phase("Attaching references")
                a = await apply_references(wanted, log)
                if not a.get("ok"):
                    raise SubmitError(f"References were not attached: {a.get('error')}", status=422)

            # 5. Generate: Flow's own answer decides. It answers an image submission only when the images are
            #    done, so images wait briefly and the tracker reads the answer later: the next submission (and
            #    Flow's other slots) do not wait for this one's images.
            phase("Submitting to Google Flow")
            mode_now = (settings.get("mode") or (settings_state or {}).get("mode") or "").lower()
            if mode_now == "image":
                from app.config import CFG
                res = await generate_prompt(log, answer_timeout_s=float(CFG.imageAnswerWaitSeconds))
            else:
                from app.config import CFG
                res = await generate_prompt(log, answer_timeout_s=float(CFG.videoAnswerWaitSeconds))
        if not res.get("ok"):
            raise SubmitError(res.get("error") or "Google Flow did not accept the generation.",
                              flow_error=res.get("flowError"), status=502)
        mode = (settings.get("mode") or "").lower() or None
        if not mode:
            try:
                from app.ws import manager
                mode = ((manager.last_browser_status or {}).get("flowState") or {}).get("mode")
            except Exception:
                mode = None
        session = generation_tracker.create_session(plain_text(str(prompt)), mode or "video", settings, project,
                                                    submit=res, typed_prompt=str(prompt))
        return session, res
