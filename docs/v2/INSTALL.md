# Install Tavio Generator 2.0 and try it as owner, manager and editor

This page is for the owner. For now **this computer is the team server**. Later the server moves to the cloud; the
last part says what changes then.

Every command below is typed in a terminal (PowerShell), in the repository folder `<PROJECT_DIR>`.

## 1. Start the team server

```
node tools/dev/team.mjs start
```

Wait for the line `The team server is running: http://127.0.0.1:8787`. The first start builds the server and takes
some minutes. Later starts take a few seconds.

- No window opens. The server runs in the background.
- Leave this computer on while you use the app.
- To see if it runs: `node tools/dev/team.mjs status`

## 2. Install the app

Run this file (double-click it):

```
<PROJECT_DIR>\dist-release\2.0.0\Tavio_Generator_2.0.0_x64-setup.exe
```

- Windows may say "Windows protected your PC". Click **More info**, then **Run anyway**.
- It needs no administrator password.
- It replaces the old Tavio Generator (0.1.0). If it asks about the older version, choose either answer: both are
  fine. The old app's test projects are not shown any more: they belong to the old test server.
- Start the team server (step 1) before you open the app the first time.
- Then open **Tavio Generator** from the Start menu.

## 3. Sign in

The app shows the sign-in page.

- **Server address:** `http://127.0.0.1:8787`
- **Email** and **Password:** from the file `<PROJECT_DIR>\dev-data\team\sign-in.txt`

That file has three sign-ins:

| Who | Email | What this person sees |
|---|---|---|
| Owner (the top role) | `owner@example.com` | Everything. Only the owner connects the company's Google Drive and makes other owners. |
| Manager | `manager@example.com` | Projects, and the **Manage** pages: Production, History, People, Models and APIs, Keys, Costs. |
| Editor | `editor@example.com` | Projects, Library, Needs you, Docs, Settings. No Manage pages, no prices, no keys. |

The passwords are long on purpose. Copy and paste them. Keep the file to yourself.

**On another laptop.** An installer that was built for the team's server has the **Server address** filled in already,
on the sign-in page, under "Join with an invite link" and under "I have a reset link" (the link's first part). A
person only types the email and the password, or pastes the link. The address can still be changed by hand.

## 4. Switch between the three

1. In the app: **Settings** (bottom of the left menu) > **Your account** > **Sign out**.
2. Sign in again with another email and its password from the file.

Each person's projects stay on the server. Nothing is lost when you switch.

Good to know while trying: a project you are done with goes away with a right click on it, **Archive** (it is under
the **Archived** tab, **Put back** returns it). A take that failed has **Try again** in its right-click menu. Every
project keeps its own Make form.

## 5. Making videos and pictures

- **With an API key (Revana).** Nothing can be made until the team's key is stored on the server. Until then the Keys
  page is empty and takes wait. A key that must go for good is removed at **Manage > Keys**, the three dots of its
  row, **Remove**: the server erases it and it cannot be used again; what was made with it stays in Costs and History.
- **With Google Flow.** It needs no key. A manager switches it on at **Manage > Keys > Google Flow** and sets which
  models use it at **Manage > Models and APIs**. Each person then needs the Chrome extension (next part).

## 6. Put the Chrome extension in (for Google Flow)

Once per computer. In the app open **Settings > Google Flow**. It shows these steps and the folder to pick.

1. Open Google Chrome.
2. Click in the address bar, type `chrome://extensions` and press Enter.
3. At the top right, switch **Developer mode** on.
4. At the top left, click **Load unpacked**.
5. Pick the folder the app shows and click **Select Folder**.
6. "Tavio Generator: Google Flow" is in the list now. Its switch must be on (blue).
7. A new Chrome window opens with Google Flow. This is the **Flow window**. If it asks, sign in to Google Flow there
   with the company's Google account. Everyone on the team uses that one account.

It can live in the same Chrome as your FlowPilot extension. Each one only touches the windows it opened itself.

## 7. The yellow bar in Chrome

Chrome shows a yellow bar: "Tavio Generator: Google Flow started debugging this browser".

- This is normal. It means the app can work in the Flow window.
- **Do not press Cancel** on it.
- Keep the Flow window open. It can sit behind other windows, but do not minimize it.
- If Cancel was pressed: click the extension's button in Chrome and press **Reconnect**.

## 8. Stop the server

```
node tools/dev/team.mjs stop
```

Nothing is deleted. The next `start` has the same people, projects and keys.

## Later: the server in the cloud

Only one thing changes for the people: the **Server address** on the sign-in page. It becomes the cloud server's
address (it starts with `https://`). Each person signs out once and signs in with the new address.

The steps are in [`LIGHTSAIL.md`](LIGHTSAIL.md) (the server goes to Amazon Lightsail). The cloud server is a new, empty server: its
people are invited again, and its keys are stored again. One more thing works only there: the app updates itself.
With the server on this computer you install a new version by hand.
