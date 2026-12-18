"""Warm-up: what the API does when it starts, and again whenever the Google
account signed in to Flow changes, so the dashboard and clients see CURRENT
data instead of whatever was cached last time.

  1. browser   Chrome is running and a Google Flow tab has loaded
  2. account   Flow said who is signed in (its own "me" answer)
  3. credits   the account's credit balance (Flow's credits endpoint)
  4. projects  the account's project list from Flow: new, changed and deleted
               projects (incremental; full on an account's first sync and once
               a day)
  5. archives  each archived project's media list is read from Flow (one
               request per project, no page load); a project with media newer
               than our last read gets a quick refresh of the top of its grid
               (the newest few, one at a time on the scan tab); the others are
               flagged `stale`, and the dashboard refreshes such a project when
               it is opened

Progress streams as {"type": "warmup"} WebSocket frames; GET /api/warmup returns
the same object; POST /api/warmup/run starts it again.

States: idle -> running -> ready | signed-out | failed. A run that is asked for
while one is running is queued (one extra run at most), never run twice at once.
"""
from __future__ import annotations

import asyncio
import json
import time

from app.config import CFG
from app.logger import LOG, SILENT, iso_now_z

STEPS = [
    ("browser", "Chrome and Google Flow"),
    ("account", "Signed-in Google account"),
    ("credits", "Credit balance"),
    ("projects", "Project list"),
]
MAX_ARCHIVE_REFRESH = 3
MAX_ARCHIVE_CHECKS = 25
LARGE_CHANGE = 60          # more new items than this: suggest a full rescan instead
BROWSER_WAIT_S = 120
ACCOUNT_WAIT_S = 40


class Warmup:
    def __init__(self) -> None:
        self.state = "idle"
        self.reason: str | None = None
        self.run_id = 0
        self.started_at: str | None = None
        self.finished_at: str | None = None
        self.error: str | None = None
        self.summary: dict = {}
        self.steps: dict[str, dict] = {}
        self._reset_steps()
        self._task: asyncio.Task | None = None
        self._rerun_reason: str | None = None

    # ---------- public ----------
    def public(self) -> dict:
        from app.engine.account import public as account_public
        return {
            "state": self.state, "reason": self.reason, "runId": self.run_id,
            "startedAt": self.started_at, "finishedAt": self.finished_at, "error": self.error,
            "steps": [dict(self.steps[k]) for k, _ in STEPS],
            "summary": self.summary, "account": account_public(),
        }

    def running(self) -> bool:
        return bool(self._task and not self._task.done())

    def trigger(self, reason: str = "request", rerun_if_running: bool = True) -> dict:
        """Start a warm-up (or queue one more run after the current one)."""
        if self.running():
            if rerun_if_running:
                self._rerun_reason = reason
            return self.public()
        try:
            self._task = asyncio.get_running_loop().create_task(self._run(reason))
        except RuntimeError:
            pass
        return self.public()

    # ---------- internals ----------
    def _reset_steps(self) -> None:
        self.steps = {k: {"key": k, "label": label, "status": "pending", "detail": None,
                          "startedAt": None, "endedAt": None} for k, label in STEPS}

    def _broadcast(self) -> None:
        try:
            from app.ws import manager
            asyncio.get_running_loop().create_task(manager.send_all({"type": "warmup", "data": self.public()}))
        except RuntimeError:
            pass

    def _step(self, key: str, status: str, detail: str | None = None) -> None:
        st = self.steps[key]
        if status == "running" and not st["startedAt"]:
            st["startedAt"] = iso_now_z()
        if status in ("done", "failed", "skipped", "waiting"):
            st["endedAt"] = iso_now_z()
        st["status"] = status
        if detail is not None:
            st["detail"] = detail
        self._broadcast()

    async def _run(self, reason: str) -> None:
        while True:
            self._rerun_reason = None
            try:
                await self._run_once(reason)
            except asyncio.CancelledError:
                raise
            except Exception as err:
                self.state = "failed"
                self.error = str(err)
                self.finished_at = iso_now_z()
                LOG.error(f"Warm-up failed: {err}")
                self._broadcast()
            if not self._rerun_reason:
                break
            reason = self._rerun_reason

    @staticmethod
    async def _account_from_header() -> bool:
        """Flow's answer naming the account can be missed after a restart in the user's own Chrome (2026-10-29: the
        warm-up failed "Signed-in account unknown" while generating worked). The page header shows the signed-in email:
        an account already known by that email is taken as confirmed. An unknown email still fails."""
        from app.engine.account import read_header
        from app.services.accounts import _on_account, accounts
        try:
            r = await read_header()
        except Exception:
            return False
        email = (r.get("email") or "").lower() if r.get("ok") and r.get("signedIn") else ""
        known = next((a for a in accounts.all() if email and (a.get("email") or "").lower() == email), None)
        if not known or not known.get("gaiaId"):
            return False
        LOG.info(f"Signed-in account read from Flow's header: {known['email']} (Flow's own answer was not heard).")
        _on_account({"gaiaId": known["gaiaId"], "email": known["email"], "name": r.get("name") or known.get("name"),
                     "avatar": known.get("avatar")})
        return accounts.confirmed

    async def _run_once(self, reason: str) -> None:
        from app.engine.state import STATE
        from app.services.accounts import accounts

        self.run_id += 1
        self.reason = reason
        self.state = "running"
        self.error = None
        self.summary = {}
        self.started_at = iso_now_z()
        self.finished_at = None
        self._reset_steps()
        LOG.info(f"Warm-up started ({reason}): checking the account, its projects and the archive.")
        self._broadcast()

        # 1. browser
        self._step("browser", "running", "waiting for Chrome")
        deadline = time.monotonic() + BROWSER_WAIT_S
        while time.monotonic() < deadline:
            page = STATE.active_page
            try:
                if STATE.context and page and not page.is_closed() and (page.url or "").startswith("https://"):
                    break
            except Exception:
                pass
            await asyncio.sleep(1.0)
        else:
            self._step("browser", "failed", "Chrome is not running - launch it (POST /api/launch).")
            return self._finish("failed", "Chrome is not running.")
        self._step("browser", "done", "Chrome is running")

        # 2. account
        self._step("account", "running", "waiting for Google Flow to say who is signed in")
        reloaded = False
        deadline = time.monotonic() + ACCOUNT_WAIT_S
        while not accounts.confirmed:
            url = ""
            try:
                url = STATE.active_page.url if STATE.active_page else ""
            except Exception:
                pass
            # Tavio helper: signed out, flow.google.com sends the tab to its public page /about
            if "accounts.google.com" in url or "/signin" in url or "flow.google.com/about" in url:
                self._step("account", "waiting", "Not signed in - sign in to Google Flow in the Chrome window. "
                                                 "The warm-up continues by itself once you are signed in.")
                return self._finish("signed-out", None)
            if time.monotonic() > deadline:
                if not reloaded and STATE.active_page is not None:
                    reloaded = True
                    deadline = time.monotonic() + 25
                    self._step("account", "running", "reloading the Flow tab to hear the account answer")
                    try:
                        await STATE.active_page.reload(wait_until="domcontentloaded")
                    except Exception:
                        pass
                    continue
                if await self._account_from_header():
                    break
                self._step("account", "failed", "Google Flow did not report a signed-in account.")
                return self._finish("failed", "Signed-in account unknown.")
            await asyncio.sleep(1.0)
        acc = accounts.current() or {}
        self._step("account", "done", f"{acc.get('name') or ''} <{acc.get('email')}>".strip())

        # 3. credits
        self._step("credits", "running")
        from app.engine.account import ACCOUNT, refresh_credits
        cr = await refresh_credits()
        if cr.get("ok"):
            self._step("credits", "done", f"{cr['credits']:,} credits" + (f" · {ACCOUNT.get('tier')}" if ACCOUNT.get("tier") else ""))
        else:
            self._step("credits", "failed", cr.get("error") or "could not read the balance")

        # 4. projects
        self._step("projects", "running", "reading the project list from Google Flow")
        from app.services.project_sync import sync_projects
        res = await sync_projects("incremental", LOG, download_thumbnails=False)
        if not res.get("ok"):
            self._step("projects", "failed", res.get("error"))
            return self._finish("failed", res.get("error"))
        self.summary["projects"] = {k: res.get(k) for k in
                                    ("mode", "listed", "complete", "added", "changed", "deleted", "restored", "stale")}
        from app.services.registry import registry
        total = len([p for p in registry.project_list(owner=acc.get("gaiaId")) if not p.get("deleted")])
        self.summary["projects"]["total"] = total
        self._step("projects", "done",
                   f"{total} project(s) · {len(res['added'])} new · {len(res['changed'])} changed · "
                   f"{len(res['deleted'])} deleted ({res['mode']})")

        detail = "ready"
        self._finish("ready", None)
        LOG.success(f"Warm-up done for {acc.get('email')}: {total} project(s), "
                    f"{len(res['added'])} new, {len(res['changed'])} renamed/changed; {detail}.")
        try:
            from app.ws import fire_status
            fire_status()
        except Exception:
            pass

    def _finish(self, state: str, error: str | None) -> None:
        self.state = state
        self.error = error
        self.finished_at = iso_now_z()
        for st in self.steps.values():
            if st["status"] == "pending":
                st["status"] = "skipped"
        self._broadcast()


warmup = Warmup()
