# Where the API keys are, and who can see them

For the owner. Checked on 25 November 2026 (the details are in `docs/v2/BUILD.md`, "Keys never reach a laptop: the
check"). No key and no secret is written on this page.

## In one line

An API key is kept in one place only: the team server. No laptop ever gets it, not an editor's, not a manager's and
not your own second laptop. Nobody can read a key back out of the app, not even you.

## Where a key is kept

- A manager or the owner types the key once, on the **Keys** page ("Add key" or "Replace key").
- The app sends it straight to the team server. Outside this PC that connection is always https; the app refuses
  anything else. The key box is emptied the moment the button is pressed. The app writes the key nowhere on that
  laptop: no file, no database, no log, not the clipboard.
- The team server locks the key with its **master key** and writes the locked key in its database. It is saved at
  once and for good: it was still there after the server was stopped and started again.
- From then on the plain key is only inside the team server program while it runs, and inside the key guard on
  Cloudflare for the moment of each request.

## Who can see what

| Who | What they see of a key |
|---|---|
| Editor | Nothing. An editor's app has no Keys page, and the server refuses every question about keys. |
| Manager, owner | The Keys page: the key's label, its API, its **last 4 characters** (shown as `••••` and four characters), On or Off, the balance, who uses it and what it spent. Never the key itself. |
| Claude through the app's door | The same list as the person it works for. It cannot add or read a key. |

A key can be replaced, renamed, switched off or made the default. It cannot be shown again. If a key is lost, make a
new one at the API and use "Replace key".

## What a laptop gets instead

When a person makes a take, their app gets a **sealed key**: the key locked in a box that only the key guard on
Cloudflare can open. The app sends its request to the guard, the guard opens the box, puts the real key on and passes
the request to the API.

- The sealed key is kept in the app's memory only, never on the laptop's disk.
- It works for 10 minutes and only for the address of its own API. The app gets a fresh one every 40 seconds while
  it works.
- **A stolen or infected laptop gives no key away.** There is none on it.
- What a skilled person with a signed-in laptop can still do: send requests of their own to the API through the
  guard. That can spend money on the key. It does not give them the key. Switch the person off on the People page
  and it stops within 10 minutes.

## What is on this PC, because it is the team server

These are worth as much as the keys themselves:

| What | Where (in `<PROJECT_DIR>`) |
|---|---|
| The database, with the locked keys | `dev-data\pg` |
| The master key, which opens them | `dev-data\team\server\master.key` |
| The key guard's secret | `dev-data\live\guard.key` (the same secret is on Cloudflare) |

- Whoever copies the database **and** the master key can open every key.
- Whoever has the guard's secret and one sealed key from any laptop can open that key.
- Any text file with a key written in it is the key. Once a key is stored in the app, delete such files (also from
  Downloads and the Recycle Bin).

So this PC must be kept safe: a Windows password, nobody else's account on it, no remote access left open, Windows
Defender on with no exclusions, and no copy of the `dev-data` folder on a shared drive, in a chat or in a backup that
others can open. A virus on this PC can read these files. If this PC was ever not clean while a key was on it, make
a new key at the API and replace the old one.

## What was checked

With made-up keys, on a test copy of the whole system (no real key, no real API, nothing on Cloudflare):

- The owner and a manager stored keys on the Keys page; an editor made videos and pictures.
- Everything the team server and the guard answered to the three apps was recorded: 1,335 calls. The key was in
  none of them.
- The three apps' folders (2,571 files), their saved sign-ins in Windows, every log and a full copy of the database
  were searched for the key in every way it could be written. **Not found anywhere.** In the database it is there
  locked only.
- A hand-made "attacker laptop" got a sealed key and could not open it. The guard refused every address that was not
  the API's.
- The installer's parts were looked through: no key, no master key and no guard secret is inside.

## What is left to do

Done on 25 November 2026, on your yes:

- **The changed guard is on Cloudflare.** It passes on only the three kinds of request the app uses.
- **The guard's list of allowed addresses is filled in** with the three real API addresses. A key can never be sent
  anywhere else, whatever a laptop or the database says.
- Both were checked on the live guard with made-up keys: a key for another address was refused, the other kinds of
  request were refused, and a key the server seals is still opened.

Still open:

1. Let the guard also check which part of the API a request is for, not only its address. Then a laptop can reach
   only what the app needs.
2. Ask Revana whether their API can show a key to somebody who already uses it. It should not. Nobody has checked.
3. Now and then, compare the API's own bill with the Costs page.
4. When a new API or a new upload address is added to the app, it must be added to the guard's list too, or its
   requests are refused.
