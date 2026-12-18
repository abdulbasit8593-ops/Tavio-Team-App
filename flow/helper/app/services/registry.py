"""Persistent identity registry for projects and generations.

Gives every project and every generation a stable, human-readable id that
survives page reloads and server restarts, so the API "knows what it has seen
before". Stored as JSON under <dataDir>/registry/:

    registry/projects.json                 {projectId: {...}}
    registry/generations/<projectId>.json  {genUid: {...}} + an editId index

A project record carries its OWNER (the gaia id of the Google account whose
Flow project list contained it), Flow's last-modified time for the project
itself (`updatedSec`/`updatedAt` - a rename, not new media), when this API last
read its content (`syncedSec`/`syncedAt`) and, from a content check, the
creation time of its newest media on Flow (`flowNewestSec`). A project whose
newest media is newer than our last read is `stale`: the warm-up and the
project page refresh exactly those.

A generation's IDENTITY is the set of clip ids in its row (the /edit/<id>
values, plus tile ids and media names as fallbacks). On rescan we match a
scanned row to an existing generation if ANY of its clip ids is already known —
so a generation is recognised even when only some of its clips are on screen,
and two generations of the same prompt stay distinct.
"""
from __future__ import annotations

import json
import re
import threading
from pathlib import Path

from app.config import CFG
from app.logger import iso_now_z


def _signed_in_owner() -> str | None:
    """The gaia id of the account Flow says is signed in (None until known)."""
    try:
        from app.services.accounts import accounts
        return accounts.current_id() if accounts.confirmed else None
    except Exception:
        return None


class Registry:
    def __init__(self) -> None:
        self._lock = threading.RLock()
        self.root = Path(CFG.dataDir) / "registry"
        self.gens_dir = self.root / "generations"
        self.projects_path = self.root / "projects.json"
        self.root.mkdir(parents=True, exist_ok=True)
        self.gens_dir.mkdir(parents=True, exist_ok=True)

        self.projects: dict = self._load(self.projects_path, default={})
        self.meta: dict = self._load(self.root / "meta.json", default={"projectSeq": 0, "genSeq": 0})
        self._gen_cache: dict[str, dict] = {}  # projectId -> generations store

    # ---------- disk ----------

    @staticmethod
    def _load(path: Path, default):
        try:
            if path.exists():
                return json.loads(path.read_text(encoding="utf-8"))
        except Exception:
            pass
        return default

    @staticmethod
    def _save(path: Path, data) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)  # survive dir deletion
        tmp = path.with_suffix(path.suffix + ".tmp")
        tmp.write_text(json.dumps(data, indent=2), encoding="utf-8")
        tmp.replace(path)

    def _save_meta(self) -> None:
        self._save(self.root / "meta.json", self.meta)

    def _gens_path(self, project_id: str) -> Path:
        return self.gens_dir / f"{project_id}.json"

    def _gen_store(self, project_id: str) -> dict:
        if project_id not in self._gen_cache:
            store = self._load(
                self._gens_path(project_id),
                default={"generations": {}, "clipIndex": {}, "downloads": {}, "order": []},
            )
            store.setdefault("downloads", {})    # older files predate downloads
            store.setdefault("order", [])        # Flow order (top=newest first)
            store.setdefault("imageHashes", {})  # sha256 -> mediaName (upload dedup)
            self._gen_cache[project_id] = store
        return self._gen_cache[project_id]

    def _save_gens(self, project_id: str) -> None:
        self._save(self._gens_path(project_id), self._gen_store(project_id))

    def reset(self) -> None:
        """Forget everything (called after the registry files were deleted for a
        fresh start): projects, generations, id sequences and caches."""
        with self._lock:
            self.root.mkdir(parents=True, exist_ok=True)
            self.gens_dir.mkdir(parents=True, exist_ok=True)
            self.projects = {}
            self.meta = {"projectSeq": 0, "genSeq": 0}
            self._gen_cache = {}
            self._save(self.projects_path, self.projects)
            self._save_meta()

    # ---------- projects ----------

    def touch_project(self, project_id: str, name: str | None = None, owner: str | None = None) -> dict:
        """Get (or create) a project's registry record and mark it seen now.
        A project opened while account `owner` is signed in belongs to it."""
        with self._lock:
            rec = self.projects.get(project_id)
            seen_before = rec is not None
            now = iso_now_z()
            if rec is None:
                self.meta["projectSeq"] += 1
                rec = {
                    "uid": f"PRJ-{self.meta['projectSeq']:04d}",
                    "projectId": project_id,
                    "name": name,
                    "firstSeenAt": now,
                    "lastSeenAt": now,
                    "scanCount": 0,
                }
                self.projects[project_id] = rec
                self._save_meta()
            else:
                rec["lastSeenAt"] = now
                if name:
                    rec["name"] = name
            owner = owner or _signed_in_owner()
            if owner and not rec.get("owner"):
                rec["owner"] = owner
            self._save(self.projects_path, self.projects)
            out = dict(rec)
            out["seenBefore"] = seen_before
            return out

    def bump_scan(self, project_id: str, generation_count: int) -> None:
        with self._lock:
            rec = self.projects.get(project_id)
            if rec:
                rec["scanCount"] = rec.get("scanCount", 0) + 1
                rec["generationCount"] = generation_count
                rec["lastScanAt"] = iso_now_z()
                self._save(self.projects_path, self.projects)
        self.mark_synced(project_id)

    def mark_synced(self, project_id: str, owner: str | None = None) -> None:
        """We just read this project's content from Flow (full scan, refresh,
        archive): it is up to date as of now."""
        import time as _t
        with self._lock:
            rec = self.projects.get(project_id)
            if rec is None:
                return
            rec["syncedSec"] = int(_t.time())
            rec["syncedAt"] = iso_now_z()
            rec["newOnFlow"] = 0
            if owner and not rec.get("owner"):
                rec["owner"] = owner
            rec.pop("staleSince", None)
            self._save(self.projects_path, self.projects)

    def set_project_fields(self, project_id: str, **fields) -> None:
        with self._lock:
            rec = self.projects.get(project_id)
            if rec is None:
                return
            rec.update(fields)
            self._save(self.projects_path, self.projects)

    def set_owner(self, project_id: str, owner: str | None) -> None:
        if not owner:
            return
        with self._lock:
            rec = self.projects.get(project_id)
            if rec is not None and rec.get("owner") != owner:
                rec["owner"] = owner
                self._save(self.projects_path, self.projects)

    @staticmethod
    def is_stale(rec: dict) -> bool:
        """Flow has media in this project that is newer than our last read of
        it (from a content check: `flowNewestSec`), so the archive is behind."""
        newest = rec.get("flowNewestSec")
        synced = rec.get("syncedSec")
        return bool(newest and synced and newest > synced + 2)

    def apply_project_list(self, owner: str, listed: list[dict], complete: bool) -> dict:
        """Merge Flow's own project list for one account (newest-modified first).

        `listed` rows: {projectId, name, updatedSec, updatedAt, coverUrl, coverMediaId}.
        Every listed project becomes owned by `owner`. With `complete=True`
        (the whole list was read, last page reached) this account's projects
        that are missing from it are marked deleted - never another account's.
        Returns {added, changed, deleted, restored, stale, unchanged}."""
        from app.engine.projects import _is_default_name   # lazy: import cycle
        with self._lock:
            now = iso_now_z()
            added, changed, deleted, restored, stale = [], [], [], [], []
            unchanged = 0
            seen: set[str] = set()
            for p in listed:
                pid = p.get("projectId")
                if not pid or pid in seen:
                    continue
                seen.add(pid)
                rec = self.projects.get(pid)
                if rec is None:
                    self.meta["projectSeq"] += 1
                    rec = {"uid": f"PRJ-{self.meta['projectSeq']:04d}", "projectId": pid,
                           "firstSeenAt": now, "scanCount": 0}
                    self.projects[pid] = rec
                    added.append(pid)
                    self._save_meta()
                else:
                    prev = rec.get("updatedSec")
                    if prev is not None and (p.get("updatedSec") or 0) > prev:
                        changed.append(pid)
                    else:
                        unchanged += 1
                    if rec.get("deleted"):
                        restored.append(pid)
                rec["name"] = p.get("name")
                rec["isNamed"] = not _is_default_name(p.get("name"))
                rec["updatedSec"] = p.get("updatedSec")
                rec["updatedAt"] = p.get("updatedAt")
                if p.get("coverUrl"):
                    rec["coverUrl"] = p["coverUrl"]
                if p.get("coverMediaId"):
                    rec["coverMediaId"] = p["coverMediaId"]
                rec["owner"] = owner
                rec["exists"] = True
                rec["lastSeenAt"] = now
                rec["lastListedAt"] = now
                rec.pop("deleted", None)
                rec.pop("deletedAt", None)
                if self.is_stale(rec):
                    rec.setdefault("staleSince", now)
                    stale.append(pid)
            if complete:
                for pid, rec in self.projects.items():
                    if rec.get("owner") == owner and pid not in seen and not rec.get("deleted"):
                        rec["deleted"] = True
                        rec["deletedAt"] = now
                        rec["exists"] = False
                        deleted.append(pid)
            self._save(self.projects_path, self.projects)
            return {"added": added, "changed": changed, "deleted": deleted, "restored": restored,
                    "stale": stale, "unchanged": unchanged}

    def all_projects(self) -> list[dict]:
        with self._lock:
            return list(self.projects.values())

    def project_record(self, project_id: str) -> dict | None:
        """One project's registry record (a copy), or None if never seen."""
        with self._lock:
            rec = self.projects.get(project_id)
            return dict(rec) if rec else None

    def known_project_ids(self) -> set[str]:
        """Every projectId currently in the registry (seen before) — the boundary
        set for an incremental 'scan only what's new' sync."""
        with self._lock:
            return set(self.projects.keys())

    def reconcile_projects(self, live: list[dict], detect_deletions: bool = True,
                           owner: str | None = None) -> dict:
        """Sync the cached project registry against a fresh live scan.

        - New projects (in `live`, not in the registry) get a record + uid.
        - Existing projects are refreshed (name/thumbnail/lastSeenAt) and any
          `deleted` flag is cleared (a project can reappear if it wasn't really
          gone), and `exists` set True.
        - Projects in the registry but NOT in `live` are marked deleted (a
          soft flag, not removed) so the app knows they are gone but the id is
          still resolvable — ONLY when `detect_deletions` is True. An incremental
          sync sees just the top of the list, so it must pass False (a project
          missing from a partial scan is not proof it was deleted).
          Returns {added, deleted, live} id lists.
        """
        with self._lock:
            live_ids = {p.get("projectId") for p in live if p.get("projectId")}
            now = iso_now_z()
            added, deleted = [], []
            for p in live:
                pid = p.get("projectId")
                if not pid:
                    continue
                rec = self.projects.get(pid)
                if rec is None:
                    self.meta["projectSeq"] += 1
                    rec = {
                        "uid": f"PRJ-{self.meta['projectSeq']:04d}",
                        "projectId": pid,
                        "firstSeenAt": now,
                        "scanCount": 0,
                    }
                    self.projects[pid] = rec
                    added.append(pid)
                    self._save_meta()
                rec["name"] = p.get("name")
                rec["isNamed"] = p.get("isNamed")
                rec["thumbnail"] = p.get("thumbnail")
                rec["thumbnailSrc"] = p.get("thumbnailSrc") or rec.get("thumbnailSrc")
                rec["lastSeenAt"] = now
                rec["exists"] = True
                if owner:
                    rec["owner"] = owner
                rec.pop("deleted", None)
                rec.pop("deletedAt", None)
            if detect_deletions and owner:
                # Only this account's projects can be proven gone by its list.
                for pid, rec in self.projects.items():
                    if rec.get("owner") == owner and pid not in live_ids and not rec.get("deleted"):
                        rec["deleted"] = True
                        rec["deletedAt"] = now
                        rec["exists"] = False
                        deleted.append(pid)
            self._save(self.projects_path, self.projects)
            return {"added": added, "deleted": deleted, "live": sorted(live_ids)}

    def project_list(self, owner: str | None = None, include_unowned: bool = False) -> list[dict]:
        """The cached project list: every known project with a local thumbnail
        path (if downloaded), its owner, Flow's last-modified time, when we last
        read it and an `exists` flag. Fast - no browser.

        `owner` limits the list to one account's projects (plus projects whose
        owner is not known yet when `include_unowned`); None lists everything."""
        thumbs_dir = Path(CFG.dataDir) / "project_thumbnails"
        with self._lock:
            out = []
            for pid, rec in self.projects.items():
                if owner is not None and rec.get("owner") != owner \
                        and not (include_unowned and not rec.get("owner")):
                    continue
                local = None
                if thumbs_dir.is_dir():
                    for f in thumbs_dir.glob(f"{pid}.*"):
                        local = str(f)
                        break
                out.append({
                    "projectId": pid,
                    "uid": rec.get("uid"),
                    "name": rec.get("name"),
                    "isNamed": rec.get("isNamed"),
                    "exists": rec.get("exists", not rec.get("deleted", False)),
                    "deleted": rec.get("deleted", False),
                    "deletedAt": rec.get("deletedAt"),
                    "thumbnail": rec.get("thumbnail"),
                    "thumbnailSrc": rec.get("thumbnailSrc"),
                    "localThumbnail": local,
                    "thumbnailUrl": f"/api/project-thumbnail?projectId={pid}" if local else None,
                    "firstSeenAt": rec.get("firstSeenAt"),
                    "lastSeenAt": rec.get("lastSeenAt"),
                    "generationCount": rec.get("generationCount"),
                    "owner": rec.get("owner"),
                    "updatedAt": rec.get("updatedAt"),
                    "updatedSec": rec.get("updatedSec"),
                    "syncedAt": rec.get("syncedAt"),
                    "stale": self.is_stale(rec),
                    "newOnFlow": rec.get("newOnFlow") if self.is_stale(rec) else 0,
                    "flowMediaCount": rec.get("flowMediaCount"),
                    "checkedAt": rec.get("checkedAt"),
                    "coverMediaId": rec.get("coverMediaId"),
                })
            # Flow's order (most recently modified first), projects never
            # listed by Flow after them by when we last saw them; deleted last.
            out.sort(key=lambda x: (x.get("updatedSec") or 0, x.get("lastSeenAt") or ""), reverse=True)
            out.sort(key=lambda x: bool(x["deleted"]))
            return out

    def owner_counts(self) -> dict:
        """{ownerGaiaId or None: number of live projects} - for 'N projects in other accounts'."""
        with self._lock:
            out: dict = {}
            for rec in self.projects.values():
                if rec.get("deleted"):
                    continue
                out[rec.get("owner")] = out.get(rec.get("owner"), 0) + 1
            return out

    # ---------- generations ----------

    @staticmethod
    def _stable_ids(gen: dict) -> set[str]:
        """The stable, globally-unique clip identifiers used for IDENTITY:
        editIds (the /edit/<id>) and tileIds. These are unique per clip, so two
        DIFFERENT generations always have ZERO overlap — that's what makes
        identity by set-overlap self-correcting."""
        ids: set[str] = set()
        for t in gen.get("tiles", []):
            if t.get("editId"):
                ids.add("e:" + str(t["editId"]))
            tid = t.get("tileId")
            # Positional stand-ins ("pos:...") belong to a tile that has no
            # media yet; they are not identity and must never be persisted.
            if tid and not str(tid).startswith("pos:"):
                ids.add("t:" + str(tid))
        return ids

    @staticmethod
    def _all_clip_ids(gen: dict) -> list[str]:
        """Every id a clip can be located by, for the injection mapping."""
        ids: list[str] = []
        for t in gen.get("tiles", []):
            for k in ("editId", "tileId", "mediaName", "assetToken"):
                v = t.get(k)
                if v and not str(v).startswith("pos:"):
                    ids.append(str(v))
        return ids

    @staticmethod
    def _trim_tiles(gen: dict) -> list[dict]:
        """Per-tile fields worth persisting for the manifest (max useful info).
        `errorMessage` keeps Google's own failure text on record — failed tiles
        VANISH from the Flow page on refresh, so this is the only place the
        error survives."""
        return [
            {k: t.get(k) for k in
             ("tileId", "editId", "mediaName", "thumbName", "isVideo", "liked",
              "title", "state", "errorMessage")}
            for t in gen.get("tiles", [])
        ]

    def register_generation(self, project_id: str, gen: dict, authoritative: bool = False) -> dict:
        """Assign (or look up) a generation's stable uid.

        Matches the scanned row to the STORED generation with the greatest
        overlap of unique clip ids. Because editIds/tileIds are unique per clip,
        a real re-scan overlaps its own record and nothing else, while a
        different generation overlaps by zero. This is compared against each
        stored record's own id-set (not a flat mutable index), so a single stray
        id from a transient misread can never cascade-merge two generations.

        `authoritative=True` (full-sweep rows) REPLACES the stored id-set and
        tiles with this reading instead of unioning/keeping-the-fullest. That is
        the self-heal path: if a past scan ever stitched two rows together (grid
        mutated mid-sweep), the union would keep the poison forever — replacement
        washes it out on the next full rescan.
        """
        with self._lock:
            store = self._gen_store(project_id)
            gens = store["generations"]
            index = store["clipIndex"]

            ids = self._stable_ids(gen)
            best_uid, best_overlap = None, 0
            if ids:
                for uid, rec in gens.items():
                    stored = set(rec.get("stableIds", []))
                    ov = len(ids & stored)
                    if ov > best_overlap:
                        best_overlap, best_uid = ov, uid
            if ids and best_uid is None and authoritative:
                # Heal records registered while video ids were still session
                # tokens (before identities came from Flow's data feed): such a
                # record has ONLY token ids and can never overlap a UUID reading.
                # Adopt it when everything else about the row matches exactly.
                for uid, rec in gens.items():
                    sids = rec.get("stableIds", [])
                    if (sids and all(str(x).startswith("t:AB-") for x in sids)
                            and rec.get("prompt") == gen.get("prompt")
                            and rec.get("created") == gen.get("created")
                            and rec.get("tileCount") == len(gen.get("tiles", []))):
                        best_uid, best_overlap = uid, 1
                        break

            now = iso_now_z()
            tiles = self._trim_tiles(gen)
            meta_fields = {
                k: gen.get(k) for k in
                ("prompt", "model", "aspectRatio", "duration", "resolution",
                 "mode", "created", "references")
            }
            if best_uid and best_overlap > 0:
                rec = gens[best_uid]
                seen_before = True
                rec["lastSeenAt"] = now
                for f, v in meta_fields.items():
                    if v:
                        rec[f] = v
                if authoritative:
                    # Full-sweep reading = the truth. Replace ids and tiles so a
                    # previously stitched/poisoned record heals instead of
                    # accumulating forever.
                    rec["stableIds"] = sorted(ids)
                    rec["tiles"] = tiles
                    rec["tileCount"] = len(tiles)
                else:
                    rec["stableIds"] = sorted(set(rec.get("stableIds", [])) | ids)
                    # keep the fullest tile reading (liked/title can change → refresh)
                    if len(tiles) >= rec.get("tileCount", 0):
                        rec["tiles"] = tiles
                    rec["tileCount"] = max(rec.get("tileCount", 0), len(tiles))
                rec["likedCount"] = sum(1 for t in rec.get("tiles", []) if t.get("liked"))
                rec["failedCount"] = sum(1 for t in rec.get("tiles", []) if t.get("state") == "failed")
                uid = best_uid
            else:
                self.meta["genSeq"] += 1
                uid = f"GEN-{self.meta['genSeq']:05d}"
                gens[uid] = {
                    "uid": uid,
                    "projectId": project_id,
                    **meta_fields,
                    "tiles": tiles,
                    "tileCount": len(tiles),
                    "likedCount": sum(1 for t in tiles if t.get("liked")),
                    "failedCount": sum(1 for t in tiles if t.get("state") == "failed"),
                    "stableIds": sorted(ids),
                    "firstSeenAt": now,
                    "lastSeenAt": now,
                }
                self._save_meta()
                seen_before = False

            # clipIndex is ONLY for stamping badges (clipId -> uid); rebuilt from
            # correct matches each scan, so it never drives identity.
            for cid in self._all_clip_ids(gen):
                index[cid] = uid

            self._save_gens(project_id)
            return {"uid": uid, "firstSeenAt": gens[uid]["firstSeenAt"], "seenBefore": seen_before}

    _LEGACY_TOKEN = re.compile(r"^t:AB-")   # Flow CDN tokens (pre-identity video ids)

    def prune_ghosts(self, project_id: str, matched_uids: set[str]) -> list[str]:
        """After a COMPLETE sweep, drop records the sweep did not match that are
        stale by construction:
          * ghosts - rows registered mid-flight whose tiles never produced
            anything (no media, no recorded error), re-minted by a reload;
          * legacy token-only records - video rows registered under rotating
            CDN tokens before identities came from Flow's data feed. A complete
            sweep re-registers every visible row under its UUID, so an
            unmatched token-only record is a duplicate, never history - UNLESS
            one of its clips is archived on this PC, in which case dropping it
            would orphan a file the dashboard can still show.
        Records with UUID media, an errorMessage, or media on disk are history
        and are kept."""
        from app.engine.media_tracker import local_media_file   # lazy: import cycle

        with self._lock:
            store = self._gen_store(project_id)
            gens = store["generations"]

            def is_ghost(rec: dict) -> bool:
                return not any(t.get("mediaName") or t.get("errorMessage") for t in rec.get("tiles", []))

            def is_legacy(rec: dict) -> bool:
                ids = rec.get("stableIds", [])
                return bool(ids) and all(self._LEGACY_TOKEN.match(str(i)) for i in ids)

            def has_media_on_disk(rec: dict) -> bool:
                return any(local_media_file(project_id, t.get("mediaName"))
                           for t in rec.get("tiles", []) if t.get("mediaName"))

            dead = [uid for uid, rec in gens.items()
                    if uid not in matched_uids
                    and (is_ghost(rec) or (is_legacy(rec) and not has_media_on_disk(rec)))]
            for uid in dead:
                del gens[uid]
            if dead:
                gone = set(dead)
                store["order"] = [u for u in store.get("order", []) if u not in gone]
                self._save_gens(project_id)
            return dead

    def set_clip_index(self, project_id: str, mapping: dict[str, str]) -> None:
        """Replace the badge-stamping clip index wholesale (after a FULL scan).
        Stale entries from mis-scans would otherwise stamp wrong uids forever."""
        with self._lock:
            store = self._gen_store(project_id)
            store["clipIndex"] = dict(mapping)
            self._save_gens(project_id)

    @staticmethod
    def row_settled(gen: dict) -> bool:
        """True when every tile of a scanned row has reached a final state
        (media exists or it failed). An unsettled KNOWN row must still be
        re-scanned so its record picks up the finished media."""
        tiles = gen.get("tiles", [])
        return bool(tiles) and all(
            t.get("mediaName") or t.get("state") == "failed" for t in tiles
        )

    def record_settled(self, project_id: str, uid: str) -> bool:
        """Whether the STORED record's tiles are all settled."""
        with self._lock:
            rec = self._gen_store(project_id)["generations"].get(uid)
            if not rec:
                return False
            tiles = rec.get("tiles", [])
            return bool(tiles) and all(
                t.get("mediaName") or t.get("state") == "failed" for t in tiles
            )

    def is_known_generation(self, project_id: str, gen: dict) -> str | None:
        """Peek: the uid of the stored generation this row matches, WITHOUT
        registering anything. Used to detect the 'everything below is old'
        boundary during an incremental scan."""
        with self._lock:
            gens = self._gen_store(project_id)["generations"]
            ids = self._stable_ids(gen)
            if not ids:
                return None
            best_uid, best_overlap = None, 0
            for uid, rec in gens.items():
                ov = len(ids & set(rec.get("stableIds", [])))
                if ov > best_overlap:
                    best_overlap, best_uid = ov, uid
            return best_uid if best_overlap > 0 else None

    def set_order(self, project_id: str, uids: list[str]) -> None:
        """Record the full Flow order (top=newest first), from a full scan."""
        with self._lock:
            store = self._gen_store(project_id)
            store["order"] = list(uids)
            self._save_gens(project_id)

    def prepend_order(self, project_id: str, new_uids: list[str]) -> None:
        """New generations appear at the TOP of the grid — put them at the front
        of the Flow order, preserving any existing order below."""
        if not new_uids:
            return
        with self._lock:
            store = self._gen_store(project_id)
            existing = [u for u in store.get("order", []) if u not in set(new_uids)]
            store["order"] = list(new_uids) + existing
            self._save_gens(project_id)

    def get_order(self, project_id: str) -> list[str]:
        with self._lock:
            return list(self._gen_store(project_id).get("order", []))

    def project_generations(self, project_id: str, ordered: bool = True) -> list[dict]:
        with self._lock:
            store = self._gen_store(project_id)
            gens = store["generations"]
            if ordered and store.get("order"):
                order = store["order"]
                pos = {u: i for i, u in enumerate(order)}
                return sorted(gens.values(), key=lambda g: pos.get(g["uid"], 10**9))
            return list(gens.values())

    def clip_is_video(self, project_id: str, media_name: str | None) -> bool | None:
        """Whether the stored tile of this media is a video (None = not known)."""
        if not media_name:
            return None
        with self._lock:
            store = self._gen_store(project_id)
            gen = store["generations"].get(store.get("clipIndex", {}).get(media_name) or "")
            for t in (gen or {}).get("tiles") or []:
                if media_name in (t.get("mediaName"), t.get("tileId")) and isinstance(t.get("isVideo"), bool):
                    return t["isVideo"]
        return None

    # ---------- clip downloads (played from PC) ----------

    def mark_clip_downloaded(self, project_id: str, media_name: str, path: str) -> dict:
        with self._lock:
            store = self._gen_store(project_id)
            gen_uid = store.get("clipIndex", {}).get(media_name)
            rec = {
                "mediaName": media_name,
                "path": path,
                "downloadedAt": iso_now_z(),
                "genUid": gen_uid,
            }
            store["downloads"][media_name] = rec
            self._save_gens(project_id)
            return rec

    def clip_download(self, project_id: str, media_name: str) -> dict | None:
        with self._lock:
            return self._gen_store(project_id)["downloads"].get(media_name)

    def downloaded_media(self, project_id: str) -> set[str]:
        with self._lock:
            return set(self._gen_store(project_id)["downloads"].keys())

    def forget_clip_download(self, project_id: str, media_name: str) -> bool:
        """The recorded download is gone from disk: stop claiming we have it."""
        with self._lock:
            store = self._gen_store(project_id)
            existed = store["downloads"].pop(media_name, None) is not None
            if existed:
                self._save_gens(project_id)
            return existed

    # ---------- image hashes (upload dedup / gallery) ----------

    def mark_image_hash(self, project_id: str, media_name: str, sha256: str) -> None:
        with self._lock:
            store = self._gen_store(project_id)
            store["imageHashes"][sha256] = media_name
            self._save_gens(project_id)

    def forget_image_hash(self, project_id: str, media_name: str) -> bool:
        """Drop a hash -> mediaName mapping that no longer resolves (e.g. media
        recorded before Flow's 2026-09 rewrite, or since deleted). Without this
        a stale entry would keep steering every future reference to a media id
        the picker no longer offers."""
        with self._lock:
            store = self._gen_store(project_id)
            hashes = store.get("imageHashes", {})
            dead = [h for h, m in hashes.items() if m == media_name]
            for h in dead:
                del hashes[h]
            if dead:
                self._save_gens(project_id)
            return bool(dead)

    def find_by_hash(self, project_id: str, sha256: str) -> str | None:
        with self._lock:
            return self._gen_store(project_id)["imageHashes"].get(sha256)

    def image_hashes(self, project_id: str) -> dict:
        with self._lock:
            return dict(self._gen_store(project_id)["imageHashes"])


registry = Registry()
