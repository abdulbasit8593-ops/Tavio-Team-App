# The team server on Amazon Lightsail

This page is for the owner. Today the team server runs on your own computer. This page moves it to a small computer
at Amazon that is always on. Then everyone on the team can sign in from anywhere, and the app updates itself.

Complete part 1 in the AWS console (about 15 minutes), then run the deployment commands in part 3 (about one hour, most of it waiting for the initial Rust build).

Nothing here has been done yet: there is no Amazon account. The steps were prepared and checked as far as that is
possible without one.

## What it costs

| What | Dollars a month |
|---|---|
| The machine: the plan with 2 GB memory, 2 vCPUs, 60 GB disk | 12 |
| The static IP (the machine's fixed address) | 0 while it is attached to the machine |
| The https name (made from the address) | 0 |
| Data traffic | 0 (the plan includes far more than the team uses) |
| **Total** | **12** (plus tax, if Amazon adds it for your country) |
| Optional: Amazon's daily snapshots of the machine | about 3 more |

The prices are from Amazon's own price page, read on 25 November 2026:
`https://aws.amazon.com/lightsail/pricing/`. Check them there before you buy. Amazon says new accounts can start for
free, but the page does not say for how long, so do not count on it.

A static IP that is **not** attached to a machine costs about 4 dollars a month. If you ever delete the machine,
delete the static IP too.

## 1. What you click at Amazon

The words on Amazon's pages change now and then. If a button is named a little differently, pick the nearest one.

1. Open `https://lightsail.aws.amazon.com` and sign in (or make the Amazon account first; it asks for a card).
2. Press **Create instance**.
3. **Region:** choose the one nearest to your team (for example, **Mumbai** / `ap-south-1`).
4. **Platform:** Linux/Unix. **Blueprint:** press **OS Only**, then **Ubuntu 24.04 LTS**.
5. **SSH key:** leave "Default key". Press **Download** beside it (later it is also under Account > SSH keys).
   Your browser saves a file like `LightsailDefaultKey-ap-south-1.pem` in your Downloads folder. Leave it there.
6. **Network type:** leave "Dual-stack".
7. **Plan:** the one for **12 dollars a month** (2 GB memory, 2 vCPUs, 60 GB SSD).
8. **Name:** `tavio-server`. Press **Create instance** and wait until it says "Running".
9. Click the instance, open its **Networking** tab, and press **Attach static IP** (or **Create static IP**). Name
   it `tavio-ip` and attach it. Write the address down. It looks like `203.0.113.7`.
10. On the same tab, under **IPv4 Firewall**, press **Add rule**, choose **HTTPS** (port 443) and save. The list must
    now have at least these three lines: SSH (22), HTTP (80) and HTTPS (443). If HTTP (80) is missing, add it the
    same way.

That is all you do at Amazon.

## 2. Inputs needed for deployment

Two things, and one choice:

- **The key guard URL** (your deployed Cloudflare Worker from `guard/README.md`, set via `TAKES_GUARD_URL` or `--guard-url`).
- **The static IP address** from step 9.
- **Where the key file is**, for example `~\Downloads\LightsailDefaultKey-ap-south-1.pem`.
- **The email of your owner account.** Give your own email if you want "Continue with Google" to work for it. If you
  say nothing, it is `owner@example.com`, as on your computer today.

The key file is a secret: whoever has it can get into the machine. Do not send the file itself by chat or email.

## 3. Run the deployment commands

All of it happens in the repository folder `<PROJECT_DIR>`.

| Step | Command | Time |
|---|---|---|
| 1. Send the server to the machine and set it up | `node tools/deploy/lightsail.mjs up --host <the address> --ssh-key "<the key file>" --guard-url https://tavio-key-guard.<your-subdomain>.workers.dev --owner-email <your email>` | 25 to 45 minutes the first time. Almost all of it is the machine building the server. |
| 2. Store the team's API key | `node tools/dev/team.mjs key "<the file with the Revana key>" --server https://<the server's name>` | a few seconds |
| 3. Build the installer for the team | `node tools/release/release.mjs build <version> --server https://<the server's name>` | about 7 minutes |
| 4. Put the installer on the server | `node tools/deploy/lightsail.mjs release <version>` | 1 to 3 minutes |

What step 1 does by itself: it installs what the machine needs, makes the machine's own secrets, builds and starts
the server, gets the https certificate, makes **your** account (the owner) and checks that the server answers.

- **The server's name** is made from the address, like `https://203-0-113-7.sslip.io`. It is free. If you buy a
  domain later, the server can use it instead; then everyone signs in once more with the new address. So it is
  better to decide before the team installs.
- **Your sign-in** is written to the file `<PROJECT_DIR>\dev-data\cloud\sign-in.txt` on this computer. It is
  shown nowhere else. Open the file to read your email and password.
- **The installer of step 3** has the server's address filled in on the sign-in page (the setting
  `TAKES_DEFAULT_SERVER`, or `"server"` in `tools/release/release.config.json`), so nobody on the team types it.

The cloud server starts **empty**. The test projects and the three test sign-ins on your computer's server are not
moved. They stay on your computer.

## 4. What you do in the app afterwards

1. Install the new installer on your computer and sign in with the email and password from `sign-in.txt`.
2. **Settings > Company Google Drive > Connect**, with the company's Google account.
3. **Manage > Models and APIs**: check which models are on.
4. **Manage > People > Invite**: one invite for each person, with their role.

## 5. How the team gets the app

- Each person gets their invite link from you. The link opens a page of the server with the **Download** button.
  The same page is `https://<the server's name>/download`.
- They run the installer. Windows may say "Windows protected your PC": **More info**, then **Run anyway**.
- In the app they join with the same invite link and choose a password. Then they are in.
- **Updates come by themselves.** When a new version is published to the server (steps 3 and 4 again), each app shows
  "A new version is ready." with a **Restart** button.

## Backups

- The machine makes a copy of everything every night and keeps the newest 7. But a copy on the same machine is lost
  if the machine is lost.
- **Free:** run `node tools/deploy/lightsail.mjs backup` now and then (once a week is enough). It
  brings a copy to this computer, into `dev-data\cloud\backups`. That folder holds secrets: keep it to yourself.
- **Paid, about 3 dollars a month:** in Lightsail, open the instance, the tab **Snapshots**, and switch
  **Automatic snapshots** on. Amazon then keeps the last 7 days of the whole machine. Amazon charges 5 cents for
  each GB a month, so about 3 dollars for the 60 GB disk.

## When something is wrong

Run `node tools/deploy/lightsail.mjs check`. It makes three checks:

1. **Does the address answer?** If not: in Lightsail, is the instance "Running"? Is the static IP still attached?
   Does the Networking tab list HTTP (80) and HTTPS (443)?
2. **Do the three parts run** (the database, the server, the https part)? If one does not: re-run step 1 of
   part 3. It is safe to run again: nothing is lost, and no secret or account is changed.
3. **What do the server's last lines say?** Inspect them to see what failed.

If the app says a take is "Waiting" for a long time: the check also asks the key guard. Its line must say that it
"answers and opens what this server seals".

The technical reference, for whoever looks after the machine: [`deploy/README.md`](../../deploy/README.md).
