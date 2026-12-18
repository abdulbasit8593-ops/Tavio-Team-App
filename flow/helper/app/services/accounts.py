"""Which Google account is signed in to Flow, and every account seen before.

Flow tells us itself: every Flow page load asks its people service for "me"
(gaia id, email, name, avatar) and its credits service for the balance. The
data feed (app/services/flow_rpc.py) parses both; this module keeps them:

    <dataDir>/registry/accounts.json
        {"current": <gaiaId>, "accounts": {<gaiaId>: {email, name, avatar,
         credits, creditsAt, tierCode, renewsAt, firstSeenAt, lastSeenAt,
         projectsSyncedAt, projectsFullSyncAt, projectWatermark, projectCount}}}

Projects belong to the account whose project list contained them (see
registry.apply_project_list), so signing in to Flow with a different Google
account no longer makes its projects look like the old account's.

When Flow reports a DIFFERENT account than before, the API logs it, pushes an
`account` WebSocket frame and runs the warm-up again for the new account.
"""
from __future__ import annotations

import json
import threading
import time
from pathlib import Path

from app.config import CFG
from app.logger import LOG, iso_now_z


class Accounts:
    def __init__(self) -> None:
        self._lock = threading.RLock()
        self.path = Path(CFG.dataDir) / "registry" / "accounts.json"
        self.data = self._load()
        # True once Flow's own traffic said who is signed in during THIS run.
        # Until then `current` is the account from the previous run.
        self.confirmed = False

    # ---------- disk ----------
    def _load(self) -> dict:
        try:
            if self.path.exists():
                d = json.loads(self.path.read_text(encoding="utf-8"))
                if isinstance(d, dict):
                    d.setdefault("accounts", {})
                    d.setdefault("current", None)
                    return d
        except Exception:
            pass
        return {"current": None, "accounts": {}}

    def _save(self) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        tmp = self.path.with_suffix(".json.tmp")
        tmp.write_text(json.dumps(self.data, indent=2), encoding="utf-8")
        tmp.replace(self.path)

    def reset(self) -> None:
        """Forget every account (local data reset). The account Flow reported
        in this run stays known: its "me" answer is not sent again until a reload."""
        from app.services.flow_rpc import STORE
        with self._lock:
            self.data = {"current": None, "accounts": {}}
            self.confirmed = False
            self._save()
        if STORE.account:
            self.seen(STORE.account)

    # ---------- reads ----------
    def current_id(self) -> str | None:
        with self._lock:
            return self.data.get("current")

    def current(self) -> dict | None:
        with self._lock:
            gid = self.data.get("current")
            rec = self.data["accounts"].get(gid) if gid else None
            return dict(rec) if rec else None

    def get(self, gaia_id: str | None) -> dict | None:
        if not gaia_id:
            return None
        with self._lock:
            rec = self.data["accounts"].get(gaia_id)
            return dict(rec) if rec else None

    def all(self) -> list[dict]:
        with self._lock:
            cur = self.data.get("current")
            out = [dict(r, current=(gid == cur)) for gid, r in self.data["accounts"].items()]
        out.sort(key=lambda r: r.get("lastSeenAt") or "", reverse=True)
        return out

    def email_of(self, gaia_id: str | None) -> str | None:
        rec = self.get(gaia_id)
        return rec.get("email") if rec else None

    # ---------- writes ----------
    def seen(self, me: dict) -> dict:
        """Flow reported the signed-in account. Returns {switched, previous, account}."""
        gid = me.get("gaiaId") or me.get("email")
        if not gid:
            return {"switched": False, "previous": None, "account": None}
        now = iso_now_z()
        with self._lock:
            prev = self.data.get("current")
            rec = self.data["accounts"].setdefault(gid, {"gaiaId": gid, "firstSeenAt": now})
            for k in ("email", "name", "avatar"):
                if me.get(k):
                    rec[k] = me[k]
            rec["lastSeenAt"] = now
            self.data["current"] = gid
            first_confirmation = not self.confirmed
            self.confirmed = True
            self._save()
            return {"switched": bool(prev and prev != gid), "previous": prev, "firstConfirmation": first_confirmation,
                    "account": dict(rec)}

    def set_credits(self, cr: dict) -> None:
        with self._lock:
            gid = self.data.get("current")
            if not gid or gid not in self.data["accounts"]:
                return
            rec = self.data["accounts"][gid]
            rec["credits"] = cr.get("credits")
            rec["creditsAt"] = iso_now_z()
            for k in ("tierCode", "renewsAt"):
                if cr.get(k) is not None:
                    rec[k] = cr[k]
            self._save()

    def update(self, gaia_id: str, **fields) -> None:
        with self._lock:
            rec = self.data["accounts"].get(gaia_id)
            if rec is None:
                return
            rec.update({k: v for k, v in fields.items()})
            self._save()


accounts = Accounts()


# ---------- feed wiring ----------

def _on_account(me: dict) -> None:
    from app.engine.account import ACCOUNT
    res = accounts.seen(me)
    acc = res.get("account") or {}
    ACCOUNT.update({
        "signedIn": True, "gaiaId": acc.get("gaiaId"), "email": acc.get("email") or ACCOUNT.get("email"),
        "name": acc.get("name") or ACCOUNT.get("name"), "avatar": acc.get("avatar") or ACCOUNT.get("avatar"),
        "error": None,
    })
    if res.get("switched"):
        old = accounts.get(res["previous"]) or {}
        LOG.warn(f"Google account changed in Flow: {old.get('email') or res['previous']} -> {acc.get('email')}. "
                 "Projects are now listed for the new account; warming up again.")
        # The old account's credits/tier must not linger on the new one.
        for k in ("credits", "creditsText", "creditsAt", "tier", "tierCode", "renewsAt", "watermark"):
            ACCOUNT[k] = acc.get(k)
    elif res.get("firstConfirmation"):
        LOG.info(f"Signed in to Google Flow as {acc.get('name') or ''} <{acc.get('email')}>.")
    _push_account(switched=bool(res.get("switched")), previous=res.get("previous"))
    if res.get("switched") or res.get("firstConfirmation"):
        try:
            from app.services.warmup import warmup
            if res.get("switched"):
                warmup.trigger("account changed")
            elif warmup.state in ("idle", "signed-out", "failed"):
                # A run that is already waiting for the account carries on by itself.
                warmup.trigger("account detected", rerun_if_running=False)
        except Exception as err:
            LOG.warn(f"Could not start the warm-up: {err}")


def _on_credits(cr: dict) -> None:
    from app.engine.account import ACCOUNT
    accounts.set_credits(cr)
    ACCOUNT["credits"] = cr.get("credits")
    ACCOUNT["creditsText"] = f"{cr.get('credits'):,} credits" if isinstance(cr.get("credits"), int) else None
    ACCOUNT["creditsAt"] = iso_now_z()
    for k in ("tierCode", "renewsAt"):
        if cr.get(k) is not None:
            ACCOUNT[k] = cr[k]
    _push_account()


_last_push = 0.0


def _push_account(switched: bool = False, previous: str | None = None) -> None:
    global _last_push
    import asyncio
    from app.ws import fire_status, manager
    now = time.monotonic()
    if not switched and now - _last_push < 1.0:
        return
    _last_push = now
    try:
        from app.engine.account import public
        data = dict(public(), switched=switched, previous=previous)
        asyncio.get_running_loop().create_task(manager.send_all({"type": "account", "data": data}))
    except RuntimeError:
        pass
    fire_status()


def wire() -> None:
    """Listen to the data feed (called once at startup)."""
    from app.services import flow_rpc
    flow_rpc.on("account", _on_account)
    flow_rpc.on("credits", _on_credits)
