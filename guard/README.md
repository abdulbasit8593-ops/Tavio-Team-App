# The key guard

## What it is

The team's API keys stay on the team server. A laptop never gets one.

When a laptop makes a video, the team server gives it a **sealed key**: the API key locked in a box. The laptop
cannot open the box. Only the key guard can. So the laptop sends each request to the key guard, the guard opens the
box, puts the real key on the request and passes it on to the API. The answer comes back the same way.

- The guard is one small program on Cloudflare (a "Worker"): `worker.js` in this folder.
- It makes nothing and keeps nothing. No video, no picture and no prompt is stored there.
- The finished video does not go through the guard. The laptop fetches it straight from the API.
- A sealed key works for 10 minutes and only for the addresses of its own API. The laptop gets a fresh one every
  40 seconds while it works.
- If the guard cannot be reached, takes wait. They go on by themselves when it is back. Managers read why on the Keys
  page; editors read "Waiting".

What the guard protects: the key itself. Nobody can copy it out of a laptop, because it is never there. What it does
not do: while a person's app is making something, a skilled person could send other requests to the same API through
the guard, for up to 10 minutes. That can cost money on that key, but it never gives them the key.

The guard passes on three kinds of request only: GET, HEAD and POST (what the app sends). Everything else is refused.
This is in `worker.js` since 25 November 2026. **The Worker on Cloudflare is still the file of 24 November** and
passes every kind on, until the changed file is put there (`docs/v2/KEYS.md` says what was checked and what is left).

## Deployment layout

When deployed to Cloudflare Workers, the guard lives at:

    https://tavio-key-guard.<your-subdomain>.workers.dev

- Its shared secret (`GUARD_KEY`) must match the team server's `TAKES_GUARD_KEY` (stored locally in `dev-data/live/guard.key`
  during deployment, ignored by git). Never commit or share it.
- The secret is worth as much as the API keys: whoever has it and one sealed key from a laptop can read the API key.
- `ALLOWED_HOSTS` in `wrangler.toml` restricts forwarding to `api.revana.si,api.kie.ai,kieai.redpandaai.co`. Any new API
  host or upload host must be added there and redeployed, or requests are refused with `guard_host`.

The steps below explain how to deploy it to your own Cloudflare account.

## What you need before you start

- A Cloudflare account (the free plan is enough to start).
- One secret, made once: 32 random bytes written as base64. Make it on your own computer:

      node -e "console.log(require('crypto').randomBytes(32).toString('base64'))"

  It prints one line of 44 characters that ends with `=`. This is the **guard secret**. The guard and the team server
  must have the same one. Do not send it by chat or email, and do not put it in a file that is shared.

## Put it on Cloudflare: the dashboard way

1. Sign in at dash.cloudflare.com and open **Workers & Pages**.
2. Press **Create**, choose to start with a plain "Hello World" Worker, name it `tavio-key-guard`, and press
   **Deploy**.
3. Press **Edit code**. Delete everything in the editor, paste the whole of `worker.js` from this folder, and press
   **Deploy**.
4. Go back to the Worker, open **Settings**, and under **Variables and Secrets** press **Add**. Choose the type
   **Secret**, the name `GUARD_KEY`, paste the guard secret as the value, and press **Deploy**.
5. The Worker's page shows its address, like `https://tavio-key-guard.<your-name>.workers.dev`. Open
   `<that address>/health` in a browser. It must show `{"ok":true}`.

## Put it on Cloudflare: the `wrangler` way

In a terminal, in this folder:

    npx wrangler login
    npx wrangler deploy
    npx wrangler secret put GUARD_KEY

The last command asks for the value: paste the guard secret and press Enter. `wrangler deploy` prints the guard's
address.

## Tell the team server

The team server needs two values (in its environment, where its other `TAKES_...` values are):

    TAKES_GUARD_URL=https://tavio-key-guard.<your-name>.workers.dev
    TAKES_GUARD_KEY=<the guard secret>

Start the team server again. Then check that the two fit together:

    takes-server guard check

It must answer "The key guard answers and opens what this server seals." If it says the two do not have the same
secret, one of the two values was not pasted whole. This check needs no database.

Without these two values the team server hands out no work at all: nobody can make anything, and the Keys page says
"The key guard is not set up on the team server." It never sends a plain key to a laptop instead.

One more value is optional: `TAKES_GUARD_SEALED_S`, how many seconds a sealed key works (600 when it is left out).

Every person's app must be the version that knows the key guard. An older app gets no work from this team server.

## Change the secret later

Do it when someone who knew the secret leaves, or once a year.

1. Make a new secret (the `node` line above).
2. Put it on Cloudflare as `GUARD_KEY` (Settings > Variables and Secrets > edit, or `npx wrangler secret put
   GUARD_KEY`).
3. Put the same value in the team server's `TAKES_GUARD_KEY` and start the team server again.
4. Run `takes-server guard check`.

Between step 2 and step 3 the laptops' requests are refused and their takes wait. Nothing fails: they go on within
a minute after step 3.

## Cloudflare's limits that matter

- **100,000 requests a day on the free plan** (it starts again at midnight UTC). One video of about 3 minutes of
  making costs about 63 requests through the guard: one for the price, one to send it, one every 3 seconds to ask
  how far it is, one for the result's address, and one for each reference file. That is about 1,500 such videos a
  day. When the day's requests are used up, Cloudflare refuses further ones: takes wait and go on the next day, or at
  once after a change to the paid plan (about 5 dollars a month for 10 million requests).
- **A request can carry 100 MB at most** (free and Pro plans). Only one kind of request carries a file through the
  guard: a reference file that is sent to a Kie key. (For a Revana key the file goes straight to an address Revana
  signs, and the finished video never goes through the guard.) For a Kie key a picture may be at most 30 MB, a sound
  15 MB and a video 99 MB: a larger file is refused in words when Generate is pressed.
- The guard uses almost none of Cloudflare's computing time: it only opens the sealed key and passes bytes on.

## For developers

- The contract (the addresses, the headers, the sealed key's shape, the guard's own error codes) is at the top of
  `worker.js` and in `docs/v2/LAPTOP.md`, "The key guard".
- On your own computer the same `worker.js` runs under Node: `tools/dev/guard.mjs`. `tools/dev/stack.mjs` and
  `tools/dev/try.mjs` start it with the rest, each with a secret of its own.
- On Cloudflare the Worker was checked with made-up keys (`tools/dev/guard-live-check.mjs`) and with `takes-server
  guard check` (24 November 2026). Still to check there with a real API key: one picture and one video from the app;
  a video with a reference file on a Kie key (the file goes through the guard as the request's body).
- To put a changed `worker.js` there: `npx wrangler deploy` in this folder, or the dashboard's **Edit code**. Both
  keep the secret. An upload through Cloudflare's API must say `keep_bindings: ["secret_text"]` in its metadata, or
  the secret is lost with it.
- Optional settings on Cloudflare: `ALLOWED_HOSTS` (see `wrangler.toml`). Never set `ALLOW_LOCAL` there.
