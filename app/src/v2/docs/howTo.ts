// The how-to pages of Docs, as data: every sentence a person reads there is in this one file. Each page is a few
// numbered steps in plain words, for something the app can do today. When a page of the app changes, change its
// how-to here. `for` says who sees a page: everyone, managers and the owner, or the owner alone.

export interface HowToPart {
  /** A small heading when a page has more than one list of steps. */
  heading?: string;
  steps: string[];
}

export interface HowTo {
  /** What `ui_show` names it by (`filters.topic`), and its place in the list. */
  id: string;
  title: string;
  /** One sentence under the title. */
  summary: string;
  for: 'everyone' | 'managers' | 'owner';
  parts: HowToPart[];
  /** Good to know. */
  notes?: string[];
}

export const HOW_TO: HowTo[] = [
  {
    id: 'sign-in',
    title: 'Sign in, or join with an invite',
    summary: 'Everyone has an account of their own on the team server.',
    for: 'everyone',
    parts: [
      {
        heading: 'You have an account',
        steps: [
          'Open Tavio Generator. The first screen asks who you are.',
          'Type the server address your team gave you, your email and your password.',
          'Press Sign in. You stay signed in on this laptop until you press Sign out in Settings.',
        ],
      },
      {
        heading: 'You got an invite',
        steps: [
          'A manager sends you a message with an invite link.',
          'On the first screen press "Join with an invite link" and paste the link.',
          'Type your name, choose a password, type it again, and press Join.',
        ],
      },
      {
        heading: 'With Google, without a password',
        steps: [
          'When your team\'s server offers it, the first screen has "Continue with Google" under the password, and the join screen has "Join with Google" once the invite link is pasted.',
          'Press it. Your browser opens Google\'s sign-in page: pick your Google account there.',
          'Go back to Tavio Generator. It goes on by itself.',
        ],
      },
    ],
    notes: [
      'An invite link works once, for 7 days.',
      'A password needs at least 10 characters.',
      'To join with Google, use the Google account of the address the invite was sent to. You then need no password.',
      'A Google address nobody on the team signs in with is refused, in the app and in the browser.',
    ],
  },
  {
    id: 'forgot-password',
    title: 'Forgot your password',
    summary: 'A manager sends you a reset link, and you choose a new password with it.',
    for: 'everyone',
    parts: [
      {
        heading: 'You cannot sign in',
        steps: [
          'Ask a manager for a reset link. They send you a message with the link.',
          'Open Tavio Generator. On the first screen press "I have a reset link" and paste the link.',
          'Type a new password, type it again, and press Set the password. You are signed in.',
        ],
      },
      {
        heading: 'You are signed in and want another password',
        steps: [
          'Open Settings. Under Your account, the line Password has a button.',
          'When you have a password: press Change the password, type your current password, then the new one twice.',
          'When you have none, because you sign in with Google: press Set a password and type the new one twice. From then on you can also sign in with your email and this password.',
        ],
      },
    ],
    notes: [
      'A reset link works once, within 24 hours. A newer link ends the one before.',
      'A password needs at least 10 characters.',
      'Using a reset link signs you out on your other computers and disconnects Claude. Sign in there again, and press Connect Claude again.',
      'Changing your password in Settings signs you out on your other computers, not on this one.',
      'A manager makes reset links for editors, the owner for anyone. The owner\'s own link is made on the team server itself.',
    ],
  },
  {
    id: 'make',
    title: 'Make a video or a picture',
    summary: 'Everything is made inside a project: one project for one ad.',
    for: 'everyone',
    parts: [
      {
        steps: [
          'On Projects press New project, give it a name and press Make the project.',
          'Open the project. The Make form is on the left, the gallery beside it.',
          'At the top of the form choose Video or Picture.',
          'Pick the model. Under "How to make it" choose the way, for example "Prompt and references" or "Start and end frame".',
          'Write the prompt and choose the settings, such as the duration and the aspect ratio of a video or the size of a picture.',
          'Press Generate, or Ctrl + Enter. A new tile appears in the gallery, counts up while it is being made, and shows the result when it is ready.',
          'Click the tile to look at it beside the gallery.',
        ],
      },
    ],
    notes: [
      'Only the models and the settings your managers chose are offered.',
      'Your laptop makes what you send. Keep the app open until it is ready; you can go on working meanwhile.',
      'The small lock beside a setting keeps it as it is until you press the lock again.',
      'A tile that failed says why in one sentence. Right-click it and choose "Try again" to send the same request once more as a new take; the failed one stays. The same button is in the item when you open it.',
      'To make something like it again, right-click a tile and choose "Use the prompt and settings again".',
      'Every project keeps its own Make form: the prompt, the references, the model and the settings you left there are back when you open the project again, also after the app was closed. A new project starts with an empty prompt and no references.',
    ],
  },
  {
    id: 'references',
    title: 'Use references',
    summary: 'A reference is a picture, a video or a sound for the model to follow.',
    for: 'everyone',
    parts: [
      {
        steps: [
          'In the Make form, beside References, press Add (for a picture model: Add a picture). You can also drop files on the form, or paste a picture you copied.',
          'Each reference gets a name. Where the model reads names, type @ in the prompt and pick the reference, or press Mention a reference.',
          'To use something you already made, right-click its tile and choose Use as a reference.',
          'To make a video from frames, pick "Start and end frame" (or "Start frame") under "How to make it", add the start frame, and an end frame if the model takes one and you want one.',
        ],
      },
    ],
    notes: [
      'The form says how many references the model takes.',
      'A picture model follows its references without their names in the prompt.',
    ],
  },
  {
    id: 'download',
    title: 'Find the files of what you made',
    summary: 'What you make is saved on this laptop by itself.',
    for: 'everyone',
    parts: [
      {
        steps: [
          'Everything you make on this laptop is saved by itself: in your Downloads folder, in the folder Tavio Generator, under the name of the project.',
          'Click a finished tile to open it, and press Show in folder. Or right-click the tile and choose Show in folder. The folder opens with the file marked.',
          'An older item whose file the team server keeps shows Download instead: press it, and the file is saved in the same folder.',
        ],
      },
    ],
    notes: [
      'A video is saved as an .mp4 file, a picture as the kind of file the model made (.png, .jpg or .webp).',
      "The full file of what another person made is on their laptop. You can open it in your team's Google Drive once they sent it there.",
      'To keep the files safe or to hand them on, use Send to Drive.',
      'The gallery filter "Downloaded only" shows what is saved on this laptop.',
    ],
  },
  {
    id: 'send-to-drive',
    title: 'Send a project to Google Drive',
    summary: "The full files of what you made are on your laptop. Send to Drive puts a copy of them into your team's Google Drive.",
    for: 'everyone',
    parts: [
      {
        heading: 'Send a project',
        steps: [
          'Open the project and press Send to Drive at the top. It first says how many files there are and how big, for example "12 files, 340 MB".',
          'Press Send. One line shows how far it is, for example "Sending file 3 of 12 · 96 MB of 340 MB". You can go on working, and you can press Stop.',
          "The files go from your laptop straight into your team's Google Drive: into the folder Tavio Generator, then a folder with the project's name. They keep the names they have on your laptop.",
          'When it is done, the window says how many files of the project are in the Drive.',
        ],
      },
      {
        heading: 'Who can open the files in Drive',
        steps: [
          "Your team has one Google Drive: the company's. You never sign in to Google for it, and neither does anyone else on the team.",
          'Everyone who sees your take in the app reads "In your team\'s Google Drive" on it.',
          'A manager can switch on "Anyone with the link can view" for a project, in the Send to Drive window. Then Open in Drive and Open the Drive folder appear for everyone on the team, and the link can be given to a client.',
          'While that switch is off, the app only says "In Drive": the files are safe there, and the owner can open them.',
        ],
      },
    ],
    notes: [
      'A file that is already in the Drive is not sent again. Press Send to Drive again after you made more: only the new files go.',
      'If the internet breaks or the app is closed while it sends, it goes on from where it was, by itself.',
      'A file you moved or deleted on your laptop is skipped, and the window names it.',
      'Send to Drive sends your own files. In a shared project each person sends theirs; they all land in the same folder of the project.',
      'The app never deletes anything in the Drive.',
      'If the window says "Your team\'s Google Drive is not connected yet", ask the owner. A send that was running waits, and goes on by itself when the owner has connected it.',
    ],
  },
  {
    id: 'company-drive',
    title: "The company's Google Drive",
    summary: "The owner connects the company's Google account once. From then on everyone on the team can send files to its Drive, and nobody else ever signs in to Google.",
    for: 'owner',
    parts: [
      {
        steps: [
          'Open Settings and find the part "Company Google Drive".',
          "Press Connect. Your browser opens Google: sign in with the company's Google account, not your own, and allow Tavio Generator to put files in its Drive.",
          'Go back to Tavio Generator. Settings now says "Connected as" with the account\'s address, and since when.',
          'That is all. Everyone on the team can press Send to Drive now.',
        ],
      },
      {
        heading: 'When Google ends the sign-in',
        steps: [
          'Needs you then says "Google Drive needs you to connect again", and Settings says "Google ended the sign-in".',
          "Press Connect again and sign in with the company's Google account. Nothing is lost: the sends that waited go on by themselves.",
        ],
      },
    ],
    notes: [
      'The sign-in is kept locked on the team server, next to the API keys. It is not kept on your laptop or on anyone else\'s.',
      'The app can see only the files it puts in the Drive itself, and nothing else in it.',
      'Disconnect makes the team server forget the sign-in. The files stay in the Drive. Nobody can send new files until you connect again.',
      'While the Google app is in "Testing", Google ends the sign-in every 7 days. Pressing "Publish app" in the Google console stops that.',
    ],
  },
  {
    id: 'google-flow',
    title: 'Make with Google Flow',
    summary: 'Some models are made with Google Flow instead of an API: in your own Chrome, signed in to the company\'s Google account.',
    for: 'everyone',
    parts: [
      {
        heading: 'Set it up once on your laptop',
        steps: [
          'Open Settings and, under Google Flow, press Open Google Flow settings. A small helper program of this app starts.',
          'Put the extension into Google Chrome: the page lists the steps, and shows the folder to pick.',
          'A Chrome window with Google Flow opens: the Flow window. Sign in there with the company\'s Google account. Your manager gives you that account.',
          'When every line on the page has a green dot, you are done.',
        ],
      },
      {
        heading: 'Make with it',
        steps: [
          'Make as always: pick the model in the Make form and press Generate. A model that is made with Google Flow offers the settings Google Flow has.',
          'Keep Chrome and the Flow window open while something is being made. The window can sit behind other windows; do not minimize it.',
          'For a bigger file of a finished item, right-click its tile and choose Get in 4K (a picture also has Get in 2K, a video Get in 1080p). If Google asks credits for it, the app asks you first.',
          'This also works on another laptop of the team that is signed in to Google Flow with the company\'s Google account, for an item someone else made with Google Flow: the bigger file is saved in the project\'s folder on the laptop that asked for it.',
        ],
      },
    ],
    notes: [
      'Chrome shows a yellow bar that says the extension "started debugging this browser". That is normal. Do not press Cancel on it.',
      'Everyone on the team uses the one company account, so its credits, its daily limits and its pauses are shared by the whole team.',
      'When Google Flow gives a warning, such as "unusual activity", the queue pauses and Needs you says so. In Settings you choose what the app does then: wait for you, pause for a while, or reload the Flow window.',
      'Veo 3.1 is always made as Veo 3.1 - Lite [Lower Priority] there.',
    ],
  },
  {
    id: 'google-flow-team',
    title: 'Google Flow for the team',
    summary: 'Managers decide whether the team makes with Google Flow, and which models.',
    for: 'managers',
    parts: [
      {
        steps: [
          'Open Keys. Under Google Flow, switch on "The team can make with Google Flow". It needs no key.',
          'Open Models and APIs. The switch "Make Omni, Nano Banana and Veo 3.1 with Google Flow" sets those models to Google Flow and switches them on for the team.',
          'For one model, use "Made with" in its row: its API, or Google Flow.',
          'Give everyone the company\'s Google account, and ask them to set Google Flow up once (the page "Make with Google Flow").',
        ],
      },
    ],
    notes: [
      'Made with Google Flow, a take costs nothing in dollars: a cost of 0 is recorded. It uses the credits and the daily limits of the company\'s Google account.',
      'Before Google Flow is switched off, for the team or for a model, the app warns that it is going to cost more and names the API\'s prices. Those models are then made with the paid API again.',
      'A small orange mark shows a model that is switched on and made with the paid API although Google Flow could make it.',
      'While Google Flow is off for the team, the models keep their setting and are made with their API. The switch on Models and APIs then shows off.',
    ],
  },
  {
    id: 'share',
    title: 'Share a project',
    summary: 'Sharing adds a person to your project. It does not make a copy: you both work in the same project.',
    for: 'everyone',
    parts: [
      {
        steps: [
          'Open the project and press Share with people at the top.',
          'Pick the person, and choose what they may do: Can edit (they make things in it too) or Can view (they only look).',
          'Press Share. The project appears in their app on the "Shared with me" tab within seconds, with every take in it.',
          'To change what a person may do, open it again and change it in the list "Who has this project".',
          'To take the project back from a person, press Take back in the same list.',
        ],
      },
    ],
    notes: [
      'Only the person who made the project, or a manager, can share it or take it back.',
      'Taking a project back erases nothing.',
      'What a person makes in a shared project stays theirs.',
    ],
  },
  {
    id: 'library',
    title: 'The team\'s library',
    summary: 'The Library holds the clips and pictures the team saved to use again. Everyone on the team sees it.',
    for: 'everyone',
    parts: [
      {
        heading: 'Save something for everyone',
        steps: [
          'In a project, right-click a finished tile of your own and choose "Save to the library". Or open the item and find the same line in its More menu.',
          'Give it a name if you like, and press Save to the library.',
        ],
      },
      {
        heading: 'Find and use a clip',
        steps: [
          'Open Library in the menu. The newest saves are first. Point at a clip to play it.',
          'Search by a word of its name, of its prompt, or by the name of who made it. You can also show videos or pictures only, or one model.',
          'Click a clip to see its prompt, who made it and who saved it.',
          "Press Show in folder to find the file of a clip you made, or Use as a reference to put it into the Make form of the project this tab had open last (the toast has Open the last project). The full file of another person's clip is on their laptop: the clip says so.",
        ],
      },
      {
        heading: 'Take something out',
        steps: [
          'Open the clip in the Library and press "Take out of the library", or right-click it and choose the same line.',
          'The app asks first. The clip leaves the Library for everyone.',
        ],
      },
    ],
    notes: [
      'Saving copies and moves nothing: the item stays in its project too.',
      'You can save and take out what you made yourself. A manager can do it for anyone\'s.',
      'Taking a clip out erases nothing, and it can be saved again.',
    ],
  },
  {
    id: 'remove',
    title: 'Remove an item',
    summary: 'Removing takes an item out of your gallery. It is never erased, and you can put it back.',
    for: 'everyone',
    parts: [
      {
        heading: 'Remove it',
        steps: [
          'Right-click the tile and choose "Remove from my gallery". Or open the item and find the same line in its More menu.',
          'The app asks "Remove this from your gallery?". Press Remove.',
        ],
      },
      {
        heading: 'Put it back',
        steps: [
          'Open the project. Above the gallery press Filter and switch on "Removed by me". The gallery now lists what you removed from this project, each marked "Removed".',
          'Right-click the item and choose "Put back in my gallery". Or open the item and press the same button.',
          'Switch "Removed by me" off again. The item is back in the gallery, where it was.',
        ],
      },
    ],
    notes: [
      'The item stays in the team\'s history, and managers still see it.',
      'In a project you share, an item you remove also leaves the gallery of the other people in it. It comes back for them when you put it back.',
      'Only the person who made an item can remove it or put it back.',
    ],
  },
  {
    id: 'archive',
    title: 'Archive a project',
    summary: 'A project you are done with can be put away. Nothing in it is deleted, and you can put it back.',
    for: 'everyone',
    parts: [
      {
        heading: 'Put it away',
        steps: [
          'On Projects, right-click one of your own projects and choose Archive.',
          'The app asks "Archive this project?". Press Archive. The project moves to the Archived tab.',
        ],
      },
      {
        heading: 'Put it back',
        steps: [
          'On Projects open the Archived tab.',
          'Right-click the project and choose Put back. It is in My projects again, with everything in it.',
        ],
      },
    ],
    notes: [
      'An archived project cannot be opened by a click, so nothing is made in it by accident. Put it back to open it.',
      'Archiving deletes nothing: the items, their files on your laptop and the team\'s history stay.',
      'You can archive the projects you made. Archiving is yours alone: for the people a project is shared with, nothing changes.',
    ],
  },
  {
    id: 'connect-claude',
    title: 'Connect Claude',
    summary: 'With Claude connected, Claude can do in this app what you can do, as you and with your rights.',
    for: 'everyone',
    parts: [
      {
        steps: [
          'Install Claude Code on this laptop, if it is not there yet.',
          'Open Settings. Under Claude press Connect Claude.',
          'Open a new Claude Code session. Claude now has this app\'s tools.',
          'Keep Tavio Generator open and signed in while Claude makes things. Claude sends its requests through this app, and this laptop makes them.',
          'To take it back, press Disconnect in the same place.',
        ],
      },
    ],
    notes: [
      'What Claude makes appears in the project like your own items, and its files land in the project\'s folder on this laptop.',
      'With the app closed, Claude can still look things up, but it cannot make anything. It says so and sends nothing until you open the app.',
      'What Claude does is marked as done by an AI agent.',
      'When Claude Code is not found, the page shows one line to copy and run in a terminal yourself.',
      'What Claude can do here is listed under "Claude\'s tools" on this page.',
    ],
  },
  {
    id: 'update',
    title: 'Update the app',
    summary: 'The app gets new versions from the team server by itself.',
    for: 'everyone',
    parts: [
      {
        steps: [
          'After you sign in, and every 6 hours, the app looks for a new version, downloads it, and installs it at the next start.',
          'To update at once, open Settings: under This app press "Restart and update now" when a version is downloaded.',
          'When the owner has set a deadline, a line at the top says "Update by ..." until you have updated. Press "Restart and update now" on it at a good moment.',
          'When the deadline passes while the app is open, the app says so, updates and restarts by itself.',
        ],
      },
    ],
    notes: ['Your work is saved. What you were sending goes out after the update.'],
  },
  {
    id: 'invite',
    title: 'People: invite, roles, switch off',
    summary: 'A manager lets a new person in with an invite link, and looks after the people on the team.',
    for: 'managers',
    parts: [
      {
        heading: 'Invite a person',
        steps: [
          'Open People and press Invite.',
          'Type the person\'s name as Slack shows it and their email, choose the role, and press Make the invite.',
          'Press Copy the message and send it to the person yourself, for example in Slack. It holds their invite link and the link to download the app.',
          'They install the app and join with the link.',
        ],
      },
      {
        heading: 'Look after a person',
        steps: [
          'The three dots at the end of a person\'s row hold what you may do for them.',
          'Switch off: the person is signed out and cannot sign in. Nothing of theirs is erased. Switch on lets them in again.',
          'Send a reset link: for a person who forgot their password, or has none because they joined with Google. Send them the message. It works once, within 24 hours, and can be taken back.',
          'Change key: the key this person\'s work runs on.',
        ],
      },
    ],
    notes: [
      'An invite link works once, for 7 days. An invite nobody has used yet is listed on the People page and can be taken back. A new invite for the same address ends the older one.',
      'Only the owner invites a manager, makes an editor a manager or a manager an editor, and makes a reset link for a manager.',
      'A new role reaches the person\'s open app within a minute.',
      'The owner is not switched off or changed here.',
    ],
  },
  {
    id: 'keys',
    title: 'Keys',
    summary: 'A key lets the team use an API that makes pictures and videos.',
    for: 'managers',
    parts: [
      {
        steps: [
          'Open Keys and press Add key.',
          'Choose the API, give the key a label, paste the key, and press Add the key.',
          'The key is locked on the team server and never shown again: the page shows only its last four characters.',
          'The three dots at the end of a key\'s row: Rename, Replace key (a new key in its place), Switch off, Make default, and Remove.',
          'Remove asks first, then erases the key from the team server for good: it cannot be used again, by anyone. What was made with it stays in Costs and History. The people and the models that were on it go to the team\'s other keys.',
          'To give one person a key of their own, open People, the three dots of their row, Change key.',
        ],
      },
    ],
    notes: [
      'One API can have several keys. The work is spread over the keys that are on.',
      'The page shows what each key has left and what it spent. The small arrow beside the balance reads it again.',
      'When the API refuses a key, the row says so and Needs you lists it. Replace the key, or switch it off.',
      'A key you may want again is switched off. A key you no longer trust, or no longer have, is removed: then it is erased.',
      'When the last key of an API is removed or switched off, the page says that nothing can be made with that API until a key is added or switched on.',
    ],
  },
  {
    id: 'models',
    title: 'Models and allowed settings',
    summary: 'Managers choose once, for every editor, which models are offered and which settings may be used.',
    for: 'managers',
    parts: [
      {
        steps: [
          'Open Models and APIs. The list has two tabs, Videos and Pictures. Search by name, pick a maker, or show only the models that are On, Off, New or Cannot be used.',
          'Switch a model on or off with the switch at the end of its row. A model that is off is not offered to editors. To switch several at once, tick them and press Switch on or Switch off.',
          'Click a model\'s name for everything about it: what it can do, its price, and its allowed settings.',
          'To limit a setting, take the tick away from the values editors may not pick, for example leave one quality only.',
          'In the same panel, under API and keys, choose the API the model runs on, and which keys of that API it uses. Only an API that has a key is listed.',
        ],
      },
    ],
    notes: [
      'Every change is saved at once and reaches every editor\'s Make form within seconds.',
      'The list is the APIs\' own list. A new model arrives switched off and is marked New. Refresh the list reads it again.',
      'A model without a key that is on is hidden from editors, and Needs you says so.',
      'Prices are for managers only. Editors never see a price.',
    ],
  },
  {
    id: 'oversight',
    title: 'Production, History and Costs',
    summary: 'Managers see everyone\'s work, and what it cost.',
    for: 'managers',
    parts: [
      {
        steps: [
          'Production shows every project of every person, with who made it and what is in it. Search by name, or pick a person.',
          'History shows everything anyone made: the prompt, the settings, the references, the state and the cost. Filter by person, project, model or state, or search the prompts. Click a row to see everything about it.',
          'Costs shows what was spent today, this week, this month or in all time, grouped by person, project, model, API, or by person or AI agent.',
        ],
      },
    ],
    notes: [
      'Nothing is ever erased: an item an editor removed stays in History, marked "Removed by the editor". Switch on Show removed to see those.',
      'Production and History do not follow live. Use their button to read again.',
      'A take that is still being made on a laptop that does not answer any more is listed under Needs you, with the button "Give up on it".',
    ],
  },
  {
    id: 'update-deadline',
    title: 'Set an update deadline',
    summary: 'For an important update the owner says by when everyone must be on the new version.',
    for: 'owner',
    parts: [
      {
        steps: [
          'Put the new version on the team server first.',
          'Open Settings. Under Updates the page says the newest version on the team server.',
          'Choose the day and the time by which everyone must be on it, and press Set the deadline.',
          'Every app on an older version now shows "Update by ..." until it has updated.',
          'To move the time, choose another and press Change the deadline. To call it off, press Clear the deadline.',
        ],
      },
    ],
    notes: [
      'When the time has passed, apps that are still open update and restart by themselves, and the team server refuses older versions.',
      'Clearing the deadline lets everyone work again, also on an older version.',
      'Claude can do the same for you with its tool manage_update_deadline.',
    ],
  },
];

/** The words of a how-to in one lower-case text, for the search box. */
export function howToText(page: HowTo): string {
  return [page.title, page.summary, ...page.parts.flatMap((p) => [p.heading ?? '', ...p.steps]), ...(page.notes ?? [])].join(' ').toLowerCase();
}
