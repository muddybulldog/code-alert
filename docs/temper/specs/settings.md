# Settings and sounds

**Owns:** the settings file and every setting in it; the sounds, when one is chosen and how it is played; reminders; the global shortcuts; the Settings window. **Paths:** `app/src/settings.rs`, `app/src/update.rs`, `app/src/sound.rs`, `app/scripts/make-sounds.py`, `app/assets/sounds/`, `mac/Sources/CodeAlert/SettingsView.swift`, `mac/Sources/CodeAlert/Hotkeys.swift`

## ST1. The settings file

- **ST1.1 Where.** Settings are kept in one JSON file, `~/.code-alert/settings.json`.
- **ST1.2 Loading.** The file is read once, when the app starts. A file that is missing, cannot be read or is not a JSON object gives every setting its default. Each field is read by itself: a known field whose value is of the wrong type takes its own default, and every other field keeps the value in the file.
- **ST1.6 Times out of range.** A length of time from the file (`hover_delay`, `done_dwell`) is used as no less than 0 and no more than an hour, and as 0 when it is not a number a clock can hold. A value like that never stops the app.
- **ST1.3 Missing and unknown fields.** A field missing from the file takes its default (ST2). A field the app does not know is ignored, and is gone from the file after the next save.
- **ST1.4 Saving.** The whole file is written after every change, as indented JSON. The `.code-alert` folder is made if needed. The text is written to `settings.json.tmp` and then renamed over `settings.json`, so the file is never half written. A save that fails is ignored and the change stays in effect until the app quits.
- **ST1.5 Applying a change.** The Settings window sends the complete set of settings on every change. The engine takes it as it is, without checking ranges, except `update_skipped`, which keeps the value the engine had, and saves only when it differs from what it holds. The values listed in ST2 are what the window offers; a file edited by hand can hold others.
- **ST1.6 Pictures.** When the app is started to make a picture, the file is neither read nor written and every setting has its default.
- **ST1.7 Earlier default sounds.** `sound_set` records which set of default sounds the file has been moved to; the current set is 3, and a file without the field counts as set 0. On loading a file below set 2:
  - When `sounds` has no `finished_long` entry, one is added: the sound chosen for `finished` when there is one and it is not `Glass`, otherwise `Big finish`. Then `needs_you` changes from `Ping` to `Knock knock`, `finished` from `Glass` to `Done`, and `error` from `Basso` to `Alarm chord`.
  - `compacting` changes from `Submarine` to `Wave`, and `reminder` from `Purr` to `Knock knock`.
  - Any other chosen sound, including `Off`, is kept. The two steps above are for a file below set 2.
  - A file below set 3 that has no `app_start` moment gets it with `Hello`; one that has it keeps what it says.
  - `sound_set` becomes 3, so a person who later picks one of the replaced sounds, or silences the start-up sound, keeps that.

## ST2. The settings

- **ST2.1 Table.** Every setting, by its name in the file.

| Name in the file | Default | Offered values | What it does |
|---|---|---|---|
| `onboarded` | `false` | set by the app | The guided setup was finished or skipped. See Panel PN14. |
| `update_skipped` | empty | set by the app | The newer version whose notice the person put off with `Later` (ST8.6). Only the engine changes it (ST1.5). |
| `expand_on_hover` | `true` | on, off | Expand on hover: the panel opens when the pointer rests on the pill. |
| `hover_delay` | `0.15` | 0 to 1 second, in steps of 0.05 | How long the pointer must rest before the panel opens. Offered only while `expand_on_hover` is on. |
| `collapse_on_leave` | `true` | on, off | The panel closes when the pointer leaves it. |
| `expand_for_attention` | `true` | on, off | The panel opens by itself when a request arrives. |
| `expand_when_done` | `true` | on, off | Expand when done: the panel opens by itself when an agent finishes or fails. |
| `done_dwell` | `6.0` | 2 to 20 seconds, in steps of 1 | How long the panel stays open after it opened for a finished turn. Offered only while `expand_when_done` is on. |
| `smart_suppression` | `true` | on, off | The panel does not open by itself while the session's own terminal is the front app. |
| `hide_when_idle` | `false` | on, off | Hide when idle: the closed pill disappears after 30 seconds with no session working or waiting for the person, and comes back on activity. |
| `max_width` | `520.0` | 380 to 760 points, in steps of 10 | The widest the open panel gets. |
| `max_height` | `460.0` | 240 to 800 points, in steps of 10 | The tallest the open panel gets. |
| `notch_width_adjust` | `0.0` | -40 to 80 points, in steps of 1 | Added to the notch width macOS reports, on a screen that has a notch. |
| `notch_height_adjust` | `0.0` | -10 to 20 points, in steps of 1 | Added to the menu bar height macOS reports. The pill is never lower than 22 points. |
| `text_size` | `13.0` | 11 to 16 points, in steps of 0.5 | Text size in the panel. |
| `title_project` | `true` | on, off | Show the project before a session's name. |
| `model_tag` | `false` | on, off | Show the AI model as a tag on the session's row. |
| `show_subagents` | `true` | on, off | Show subagents: what each is doing, under its session. When off, the row only has a tag with how many are running. |
| `click_to_jump` | `true` | on, off | A click on a session's row goes to the session. See "Going to a session". |
| `idle_cleanup_minutes` | `120` | 30, 60, 120, 240, 480, 1440, or 0 for never | Forget quiet sessions after: a session with no waiting request is dropped when it has had no event for this many minutes. 0 means never. |
| `reminder_minutes` | `0` | 0 for off, 1, 2, 3, 5, 10, 30, 60 | Minutes a request waits before the reminder sound (ST5). 0 means off. |
| `long_task_minutes` | `2` | 1, 2, 3, 5, 10, 15, 20, 30 | Minutes of work after which a finished turn counts as a long task and plays the `finished_long` sound. A value below 1 counts as 1. |
| `stall_minutes` | `5` | 0 for never, 2, 3, 5, 10, 15, 20, 30, 60 | Minutes a working session with no waiting request may send no event before it is marked as stalled. 0 means never. |
| `sounds_on` | `true` | on, off | Sounds on. When off, no moment plays a sound. |
| `volume` | `0.6` | 0 to 1, in steps of 0.05 | How loud every sound is played. A value outside 0 to 1 is brought to the nearer end. |
| `sounds` | see ST3.1 | one sound name, or `Off`, per moment | The sound for each moment. |
| `working_loop` | `true` | on, off | The `working` sound repeats for as long as work is on, instead of playing once when it starts (ST4.7). |
| `sound_set` | `3` | set by the app | See ST1.7. |
| `quiet_hours` | `false` | on, off | No sounds during the quiet hours. |
| `quiet_from` | `1320` (22:00) | a time of day, as minutes after midnight | Start of the quiet hours. Offered only while `quiet_hours` is on. |
| `quiet_until` | `480` (08:00) | a time of day, as minutes after midnight | End of the quiet hours. Offered only while `quiet_hours` is on. |
| `managed_agents` | empty | set by connecting and disconnecting | The agents whose hooks the app keeps installed. See "Agents and hooks". |
| `auto_repair` | `true` | on, off | Put hooks back when another tool removes them. See "Agents and hooks". |
| `cursor_answers` | `false` | on, off | Answer Cursor's command approvals in the panel. See "Agents and hooks". |
| `native_approvals` | `false` | on, off | Leave approvals to the agent's own prompt; the panel only points at them. See "Agents and hooks". |
| `shortcuts_on` | `true` | on, off | Use the global shortcuts (ST6). |
| `check_for_updates` | `true` | on, off | Ask GitHub about once a day whether a newer version has been released, and say so when one has (ST8). |

- **ST2.2 Owned elsewhere.** The table says what each setting is for. The exact behaviour of the panel settings belongs to "Panel", of stalled and forgotten sessions to "Sessions", and of the agent settings to "Agents and hooks".
- **ST2.3 Long task.** The work counted for `long_task_minutes` is the length of the turn without the time it spent waiting for the person. A turn is long only when that is more than the limit.

## ST3. Sounds and moments

- **ST3.1 Moments.** A moment is a kind of event a sound can be chosen for. There are ten. What makes each of the first nine happen in a session belongs to "Sessions"; `working` is decided here (ST4.7).

| Moment | Shown as | When | Default sound |
|---|---|---|---|
| `needs_you` | Needs you | An approval or a question is waiting | `Knock knock` |
| `finished` | Finished | The agent completed its turn | `Done` |
| `finished_long` | Long task finished | The same, after a long task (ST2.3) | `Big finish` |
| `error` | Error | The turn failed | `Alarm chord` |
| `prompt_sent` | Prompt sent | The person submitted a prompt | `Off` |
| `session_start` | Session start | A new agent session appeared | `Off` |
| `compacting` | Memory full | The agent is compacting its context by itself | `Wave` |
| `reminder` | Reminder | Something has been waiting for the person a while (ST5) | `Knock knock` |
| `app_start` | App start | Code Alert was started by a person (Panel PN3.12) | `Hello` |
| `working` | Working | Agents are at work (ST4.7) | `Off` |

- **ST3.2 The app's own sounds.** Six sounds are part of the program: `Done` (`done.wav`), `Big finish` (`big-finish.wav`), `Knock knock` (`knock-knock.wav`), `Alarm chord` (`alarm-chord.wav`), `Wave` (`wave.wav`) and `Hello` (`hello.wav`). Before one is played it is written to the folder `code-alert-sounds` in the person's temporary folder, unless the same bytes are already there.
- **ST3.3 The Mac's sounds.** Fourteen of macOS's alert sounds are offered: `Basso`, `Blow`, `Bottle`, `Frog`, `Funk`, `Glass`, `Hero`, `Morse`, `Ping`, `Pop`, `Purr`, `Sosumi`, `Submarine`, `Tink`. Such a name is played from `/System/Library/Sounds/NAME.aiff`.
- **ST3.4 Finding a sound by name.** A name is looked up among the app's own sounds first, then as a file of ST3.3, then as a file of ST3.8. An empty name, `Off`, a name containing `/`, `\` or `..` or a control character, and a name for which no file exists give no sound. A name never leads outside the app's own sounds, `/System/Library/Sounds` and the sounds folder of ST3.8.
- **ST3.8 The person's own sounds.** The folder `~/.code-alert/sounds` holds sounds the person adds. Each regular file in it whose name ends in `.wav`, `.aif`, `.aiff`, `.caf`, `.m4a` or `.mp3` (any capitalisation) and does not start with `.` is a sound, named by its whole file name, extension included (`barrel.wav`), so it never shares a name with a sound of ST3.2 or ST3.3. Files in folders inside it are not offered. The folder is read afresh each time the list of sounds to choose from is built (ST7.5), and a name is looked up at the moment it is played, so a file added, renamed or removed counts from then on. A chosen file that is gone plays nothing and keeps its name in `sounds`. The engine checks only the name and that the file is there; whether the file holds sound the player can read is left to the player, which plays nothing when it cannot.
- **ST3.5 Sound files.** Every file in `app/assets/sounds` is a WAV file with one channel, 16 bits and 44,100 samples a second. Each starts with at least 80 ms of silence and ends with at least 300 ms of silence, so a player that garbles the first instant or drops the last one does not clip the sound.
- **ST3.6 The recipe.** `python3 scripts/make-sounds.py FOLDER`, run from `app`, computes all six sounds and writes them to FOLDER with that silence at both ends. The files in `app/assets/sounds` are the ones the app plays.
- **ST3.7 What each of the app's sounds means.** One sentence per sound, kept with the sound in `OWN_SOUNDS` and shown in setup (Panel PN14.6):
  - `Knock knock`: `Two knocks that go up and stay up: something is waiting for you.`
  - `Done`: `A light touch that settles down: the turn is finished.`
  - `Big finish`: `Three chords that come home: a long task is finished.`
  - `Alarm chord`: `A rough chord that does not resolve: something broke.`
  - `Wave`: `A swell into an open chord: the agent is tidying its memory.`
  - `Hello`: `Three light steps up: Code Alert has started.`

## ST4. Playing a sound

- **ST4.1 When nothing plays.** A moment plays nothing when `sounds_on` is off, during the quiet hours (ST4.3), when its entry in `sounds` is missing or gives no sound (ST3.4), or when the app was started to make a picture.
- **ST4.2 Once.** The same moment coming again within 900 milliseconds plays nothing the second time. Two different moments are not held apart.
- **ST4.3 Quiet hours.** With `quiet_hours` on, the quiet hours run from `quiet_from` up to but not including `quiet_until`, by the Mac's local time of day. When `quiet_from` is the later of the two, the range crosses midnight. When both are equal there are no quiet hours.
- **ST4.4 How it is played.** The engine picks the file and the volume and hands both to the front end with its next snapshot. The front end plays the file through macOS's sound player at that volume. Each sound is handed over once, and one sound does not wait for or stop another. The repeating `working` sound is the one exception, and is handed over as ST4.7 says.
- **ST4.5 Trying a sound.** The play button beside a moment in the Settings window plays that moment's chosen sound at the current volume. Choosing a different sound for a moment plays the new one the same way. Both play even when `sounds_on` is off or it is the quiet hours. `Off` plays nothing.
- **ST4.6 Switching sounds off quickly.** The speaker button in the open panel and the "Sounds" entry in the menu bar item's menu each flip `sounds_on` and save.
- **ST4.7 Work, and the `working` sound.** Work is on while at least one listed session is working (Sessions SE5.1) and not stalled (Sessions SE11.1), and no request, real or sample, is waiting on any card. The session of the setup tour (Panel PN14.7) does not count as working. The engine works this out each time it builds a snapshot.
  - With `working_loop` on, every snapshot carries `loop`: the file of the `working` sound and the volume, while work is on and nothing of ST4.1 holds; otherwise `loop` is absent. The front end plays that file over and over while `loop` is present, starting it when `loop` appears, starting it afresh when the file changes, changing only the volume when only the volume changes, and stopping it as soon as `loop` is absent. So a request arriving stops the loop, and it starts again once nothing waits and work is still on. One loop plays at a time, and it does not stop or hold back any other sound.
  - With `working_loop` off, `loop` is always absent, and the `working` moment plays once, as any other moment, each time work goes from off to on. Work that goes off because a request arrived and on again when it is answered counts as going on again.
  - The play button of the `working` row (ST4.5) plays the sound once, whatever `working_loop` says.
  - Quitting the app stops the loop with it.

**May miss:**

- A sound of the person's own is played only from `~/.code-alert/sounds`; a file elsewhere has to be copied there. A name, not a path, is what is saved, so nothing in `settings.json` can point the player at another file.
- Only `working` repeats. Every other moment has no end the engine could stop a loop at.
- A loop is as seamless as its file: MP3 and AAC files usually carry a little silence at each end, which is heard as a gap at each repeat. WAV, AIFF and CAF loop without one.
- A stalled session ends the loop, so a hung agent does not play forever; a long command that is quiet past `stall_minutes` ends it too.
- The loop may start or stop up to a few seconds after a session stalls or the quiet hours begin or end, as late as the engine's next snapshot (Panel PN1.5).

## ST5. Reminders

- **ST5.1 When.** With `reminder_minutes` above 0, a request that has been on its session's card for at least that many minutes plays the `reminder` moment. The request of the setup tour (Panel PN14.7) never does. The time counts from when the request took the card, so a request queued behind another starts counting when its turn comes.
- **ST5.2 Once per request.** A request is reminded about once. There is no repeat, however long it goes on waiting.
- **ST5.3 Checked each second.** Waiting requests are checked at most once a second. Several requests that come due in the same check play one sound.
- **ST5.4 Same rules as any moment.** The reminder is held back by everything in ST4.1. A request whose reminder was held back that way still counts as reminded.
- **ST5.5 From the agent.** The `reminder` moment is also played when an agent itself reports that it is idle and waiting for input, whatever `reminder_minutes` says. See "Sessions".

## ST6. Global shortcuts

- **ST6.1 The four shortcuts.** A global shortcut is a key combination that works from any app. There are four, and their keys are fixed:

| Keys | Name sent to the engine | What it does |
|---|---|---|
| Control-Option-Space | `toggle` | Opens or closes the panel. |
| Control-Option-Y | `allow` | The Allow shortcut. See "Approvals". |
| Control-Option-N | `deny` | The Deny shortcut. See "Approvals". |
| Control-Option-J | `jump` | Goes to the first session in the list. See "Going to a session". |

- **ST6.2 Claimed only when needed.** The `toggle` and `jump` shortcuts are claimed while `shortcuts_on` is on. The `allow` and `deny` shortcuts are claimed only while `shortcuts_on` is on and some session's current request is an approval or a plan; the rest of the time those keys are left to other apps. A shortcut that is no longer wanted is released at once.
- **ST6.3 No permission.** The shortcuts are claimed through macOS's hot key service, which needs no permission from the person. When macOS refuses a key, because another app holds it, that shortcut does nothing and the claim is tried again each time the engine reports.
- **ST6.4 Not for pictures.** No shortcut is claimed when the app was started to make a picture.
- **ST6.5 Decided in the engine.** A press only tells the engine which shortcut it was. What it does, and every guard on an answer, is decided there.

## ST7. The Settings window

- **ST7.1 Opening.** "Settings" in the menu bar item's menu and the settings button in the open panel each open the window, titled "Code Alert Settings". Opening it makes Code Alert the active app and reads each agent's connection status afresh. One window exists at a time; opening it again brings it forward.
- **ST7.2 At once.** Every change takes effect and is saved at once (ST1.4, ST1.5). There is no Save or Cancel.
- **ST7.3 Agents tab.** Lists the supported agents found on this Mac with their connection status, and offers Connect, Disconnect, Repair or Try Again for each, "Connect All", and "Remove Everything Code Alert Added…", which asks first. Holds the `auto_repair`, `native_approvals` and `cursor_answers` switches. See "Agents and hooks". This is the tab the window opens on.
- **ST7.4 Panel tab.** Holds `max_width`, `max_height`, `text_size`; `expand_on_hover`, `hover_delay`, `collapse_on_leave`, `expand_for_attention`, `expand_when_done`, `done_dwell`, `smart_suppression`, `hide_when_idle`; `click_to_jump`, `title_project`, `model_tag`, `show_subagents`, `idle_cleanup_minutes`; `notch_width_adjust` and `notch_height_adjust`.
- **ST7.5 Sounds tab.** Holds `sounds_on` and `volume`; one row per moment with a list to choose from (`Off`, the app's own sounds, the Mac's sounds, then the person's own sounds of ST3.8 under the heading `Your sounds`) and a play button (ST4.5); a chosen sound that is not among those is listed under its name followed by ` (missing)`; the `working` row also holds the `working_loop` switch, labelled `Loop`; an `Open Sounds Folder` button, which creates `~/.code-alert/sounds` when it is not there and shows it in the Finder; `quiet_hours` with `quiet_from` and `quiet_until`; and `reminder_minutes`, `long_task_minutes` and `stall_minutes`.
- **ST7.6 Shortcuts tab.** Holds the `shortcuts_on` switch and lists the four shortcuts of ST6.1. The keys cannot be changed.
- **ST7.7 About tab.** Offers "Show Setup Again", which sends `setup_again` (Panel PN14.9). Shows the version; when a newer one is known (ST8.4), a line naming it with a button: `Install` where this copy can install it itself (ST8.9), which sends `update_install`, and otherwise one that opens its page; while an install is under way the line shows its state in place of the button (ST8.12); the `check_for_updates` switch; a `Check Now` button with the state of the latest look (ST8.7); and where the app keeps its files, and offers "Show Sample Sessions" and "Clear Them" (see "Approvals") and "Quit Code Alert".

## ST8. Updates

- **ST8.1 Who looks.** Only a copy that a person started (Shell MA1.3, `greet`) looks for a newer version: by itself while `check_for_updates` is on (ST8.2), and when the person asks, whatever that switch says (ST8.7). A copy started for a picture or a recording never does, and neither does one that is not live.
- **ST8.2 When.** While `check_for_updates` is on, the engine asks for a look by putting the address in the snapshot's `check_update`, once: at the first snapshot, and again a day after the last answer. Having asked, it does not ask again for an hour, so that a look that got no answer is tried again then. One look is out at a time: while a look asked for in the last 30 seconds has no answer, neither the day's turn nor `Check Now` asks for another, and its answer serves both. `next_wake_ms` covers each of these waits (Panel PN1.5).
- **ST8.3 What is asked.** The address is fixed in the engine (`update::LATEST`, GitHub's "latest release" for this project). The app sends a plain request for it, with no cookies, nothing stored and nothing that says who is asking, and reports the release's tag name back with the action `latest_release`; when it could not get one (no network, another status than 200, an answer of a megabyte or more, a name longer than 40 characters) it reports an empty name. An empty name changes nothing that is known. A look the person asked for is the same request to the same address.
- **ST8.4 What counts as newer.** A tag is a version when, after an optional leading `v`, it is two to four whole numbers of at most six digits joined by dots, and nothing else. It is newer when its numbers, compared one by one with a missing number counting as 0, are greater than this copy's own version. A tag that is not a version, the same version and an older one are no news, and take away any news there was.
- **ST8.5 What is shown.** While a newer version is known, the snapshot carries `update` with that `version`, this copy's own version as `current`, the page to open as `url`, and `card`. It also carries `install` and `state` (ST8.9, ST8.12). The page is fixed in the engine (`update::PAGE`) and is never taken from the answer. The About tab says that the version is available, and offers to install it or to open that page (ST7.7). `card` is true when all of these hold: `check_for_updates` is on; the version is newer, by ST8.4's comparison, than the one in `update_skipped` (an `update_skipped` that is empty or not a version counts as none); setup is not running (Panel PN14.1); and no request is waiting on a session's card. While it is true the open panel shows the update notice at its bottom (Shell MA18). The closed pill shows nothing about a newer version. Nothing is downloaded or installed until the person clicks `Install` (ST8.10), no sound plays, the panel does not open for it, and the notice alone is not something to open for (Panel PN3.2).
- **ST8.6 Later.** The action `update_later` carries the `version` the notice showed. When that is the newer version now known, the engine saves it as `update_skipped`; otherwise the action does nothing. The notice is then not shown for that version or an older one, in this run or a later one, and is shown again when a version newer than it is known. The About tab still names the version. `update_skipped` is kept as it is while no newer version is known.
- **ST8.7 Check Now.** The action `check_update_now` asks for a look at once, in any live copy a person started: unless a look is already out (ST8.2), the address goes in the next snapshot's `check_update`. In any other copy it does nothing. From the first such action the snapshot carries `update_check`, the state of the latest look: `checking` from the action until an answer comes or 30 seconds pass; `failed` when the 30 seconds passed or the answer's name was empty; `newer` when the answer was a newer version; `current` for any other answer (ST8.4). Every later answer, to a look of either kind and also one that comes after the 30 seconds, sets it again by the same rules, so the About tab and the news never disagree. The About tab shows, beside the button: `Checking…`; `Code Alert VERSION is up to date.` with this copy's version; nothing more than the line of ST7.7 for `newer`; `Couldn't check. Try again later.` The button is dimmed while `checking` and while a version is being installed (`update.state` `downloading` or `ready`, ST8.10), and those are the only times a press does nothing. An answer that comes while a version is being installed changes neither the news nor `update_check`. The result is not kept across a quit. A `failed` look takes away no news there was.
- **ST8.8 Pictures.** In demo mode the demo name `update` shows the open panel of `calm` with the notice for a made-up newer version, with `install` true and `state` `idle`; `update-installing` shows the same with `state` `downloading` and `part` 40; `update-failed` shows it with `install` false and `state` `failed` (Panel PN13.2). Nothing is asked of the network, and the updater of ST8.9 is never started.
- **ST8.9 Installing from the app: who can.** The app carries the Sparkle framework (Shell MA15.6) to fetch, check and put in place a newer version. It is used for nothing else: it never looks for a version by itself, shows no window of its own, keeps no list of skipped versions and sends no description of the Mac. Only a copy that may look (ST8.1) can install. At start, such a copy's Swift side reports `updater` with `able`: true only when all five of these hold: (1) the program runs from inside an app bundle whose `Info.plist` carries the update key and the feed address (Shell MA15.6); (2) the running program is signed with a Developer ID, not ad hoc and not unsigned; (3) the bundle is not on a read-only volume and was not started by macOS from a randomised place (translocation); (4) this account can write to the bundle and to the folder that holds it; and (5) the updater started without an error. The snapshot's `update.install` is true when `able` was reported true and no install has failed or been refused in this run (ST8.13). In every other copy, and until `updater` has been reported, it is false and the notice and the About tab offer the page as before. No copy asks for an administrator's name or password to update: where one would be needed at start, `able` is false, and Swift looks at condition (4) again before it reports `ready` (ST8.12), reporting `failed` when it no longer holds.
- **ST8.10 The click.** The action `update_install` carries the `version` shown. The engine acts on it only when that is the newer version now known, `install` is true and `state` is `idle`; otherwise it does nothing. It then sets `state` to `downloading` and puts `fetch_update` in the next snapshot, once, with the feed's address and an `id`, a number that is one more for each install started in this run. Swift sends that `id` back with every `update_found` and `update_progress`, and the engine ignores a report whose `id` is not the current install's. The updater reads the feed from the address in `fetch_update` and from no other. That address is fixed in the engine (`update::FEED`): `https://github.com/bryan-inagaki/code-alert/releases/latest/download/appcast.xml`. `update_install` works whatever `check_for_updates` and `update_skipped` say, since the person asked. While `state` is `downloading` or `ready` the news is held as it was at the click: no look is asked for (ST8.2, ST8.7; `Check Now` is dimmed), and an answer to a look that was already out changes nothing that is known.
- **ST8.11 What is fetched, and the engine's word on it.** On `fetch_update` Swift has the updater read the feed, and reports what it offers with `update_found`: its `version`, its `build` and the address of its archive, `url`. Nothing is downloaded yet. The feed itself must be signed with the project's update key, and the updater reads no feed that is not (Shell MA15.6), so the version and the address in it are the releaser's own. A feed whose item offers a patch from an older version (a delta) besides the whole archive is refused by Swift, which reports `failed`: the app fetches whole archives only, from the one address the engine saw. The engine lets the download go on, by putting `download_update` in the next snapshot once, only when the `version` and the `build` (the feed's two names for the version, shown and compared) are both exactly the one the person clicked and `url` starts with `https://github.com/bryan-inagaki/code-alert/releases/download/` (`update::ARCHIVES`) with no `@`, `..`, `%`, `\`, space or control character in it and at most 300 characters. Otherwise the install has failed (ST8.13). The requests for the feed and for the archive are the updater's own: they name the asker only as `Code-Alert`, carry no description of the Mac and nothing about the person or their sessions, and no release notes are fetched. The archive must carry a signature made with the project's update key, which the updater checks against the public half built into this copy before it unpacks anything; when that check fails nothing is installed and the install has failed. The update key is the lock: this spec does not rely on the updater also comparing the Developer ID of the app inside (ST8 May miss).
- **ST8.12 Progress, and the relaunch.** Swift reports `update_progress` with `state`: `downloading`, with `part` from 0 to 100 when the size is known; `ready` when the archive was fetched, checked and unpacked and all that is left is to swap the app and start it again; `failed` for any error. The snapshot's `update.state` is `idle`, `downloading`, `ready` or `failed`, and carries `part` while downloading. While `state` is `ready` the engine puts `relaunch_update` in a snapshot, once, as soon as no request, real or sample, has been waiting on any card for 5 seconds without a break. Setup does not hold it, and neither does the sample request of its tour (Panel PN14.7). On that word Swift tells the updater to install and start the new copy; the app quits as part of it. Until that word nothing of this copy is replaced. When this copy is still running 60 seconds after that word, the install has failed (ST8.13). `next_wake_ms` covers the 5 seconds and the waits of ST8.13.
- **ST8.13 Cancel, failure and quitting.** The action `update_cancel`, while `state` is `downloading` or `ready` and `relaunch_update` has not been given, puts `cancel_update` in the next snapshot once and sets `state` back to `idle`; Swift stops the updater and what was fetched is not installed. An install has failed when Swift reports `failed`, when ST8.11 refuses what the feed offers, when `state` is `downloading` and 60 seconds pass with no `update_found` or `update_progress` of the current install, or when the 60 seconds of ST8.12 pass; the engine then also sends `cancel_update`. After a failure `state` is `failed` and `install` is false for the rest of this run: the notice and the About tab say it could not be installed and offer the page. Quitting the app while `state` is `downloading` or `ready`, by any route but `relaunch_update`, installs nothing: the copy that starts next is the old one, and it starts over with `state` `idle`. A report from Swift that does not fit the state (`update_found` or `update_progress` while `idle` or `failed`, or with another `id`) is ignored.
- **ST8.14 What the notice shows.** `card` (ST8.5) is also true, whatever `update_skipped` and `check_for_updates` say, while `state` is `downloading` or `ready` and no request is waiting and setup is not running. `update_later` does nothing while `state` is `downloading` or `ready`. The texts are in Shell MA18.
- **ST8.15 Releasing.** A release that copies with ST8.9 can install is made of two files attached to the GitHub release: the archive `Code-Alert-VERSION.zip` and the feed `appcast.xml`. The feed holds one item, for that version: its version, the least macOS it runs on (15.0), and the archive's address under `update::ARCHIVES`, length and signature; it offers no deltas, it names this app's bundle id, and the feed as a whole is signed with the update key. The script signs the archive only after checking that the app inside it is the notarised app it checked. `sh mac/scripts/release.sh` makes both from a built, signed and notarised app, signing with the update key in the login Keychain of the person releasing; it publishes nothing, and it refuses an app whose `Info.plist` lacks the update key or the feed address. The private half of the update key is never in the repo, in the app or in a file the build reads; the public half is in `mac/scripts/update-key.pub`. A release with no `appcast.xml`, or one whose feed names another version, can still be seen by the look and got from the page; installing it from the app fails (ST8.13).
- **ST8.16 What the project says about the network.** `AGENTS.md` and the README's table of what the app touches say the same as this section: one request a day for the latest version's number, and, only after a click on `Install`, the feed and the archive from this project's GitHub releases; nothing about the person, their sessions or their Mac is sent with any of them; no other request is added.

**Must do:**

- When a newer version is known and `check_for_updates` is on, the open panel shows a notice at its bottom that names the new version and this copy's own, with `Later` and a button to get it, except after `Later` for that version, while setup is running, and while a request is waiting.
- In a copy that can install (a signed app in a place this account can write to), the button reads `Install`. One click fetches the new version, checks it and starts it in place of this one, with no other click and no window from Code Alert or macOS. The notice shows how far the download is, with `Cancel`.
- Nothing is fetched beyond the daily look until `Install` is clicked, and nothing of the running copy is replaced until the engine gives the word to relaunch.
- A version is installed only when it is the version the person clicked, its archive comes from this project's releases on GitHub, and the archive is signed with the project's update key. When any of these fails, nothing is installed.
- The relaunch waits while an agent is waiting for an answer, and for 5 seconds after the last one was answered. A look's answer that arrives during an install does not change or remove the notice.
- `Cancel`, a failure, or quitting before the relaunch installs nothing. After a failure the notice says so and `Get it` opens the release page.
- In every other copy (a development build, one run from a disk image or started by macOS from a randomised place, one this account cannot replace) the button reads `Get it` and opens the fixed release page; nothing is downloaded, and no password is ever asked for.
- The updater never looks for versions by itself, shows no window, and sends nothing about the person or the Mac. A picture, a recording and a demo never start it.
- `Later` hides the notice for that version and any older one, across a quit, until a still newer version is released. About keeps naming the version.
- The notice stays in view at the bottom of the open panel however long the session list is; the list scrolls above it.
- The closed pill, the top row, sounds and the panel opening by itself are unchanged by a newer version: the top row no longer names it.
- `Check Now` in About looks at once, also with `check_for_updates` off, and says `Checking…`, then that this copy is up to date, that a version is available, or that it couldn't check.
- A look asked for by hand sends the same request as the daily one: the fixed address, nothing about the person.
- No notice is shown in a recording or in a picture other than `--demo update`, and a waiting approval or question has the whole panel as before.

**May miss:**

- `Later` cannot be undone except by a newer release; About still offers the page.
- The result of `Check Now` is not kept across a quit.
- There is no way to hide the notice for a few days only.
- A version cannot be installed from the app when the look knows an older one than the feed offers (a release came out since the last look); the notice then says it could not install and offers the page, which shows the latest.
- After one failed install, this run offers only the page; installing from the app is offered again after the app is started again.
- Copies of 0.2.0 and older cannot install from the app: they open the page once more.
- Sessions and their history are not carried across the relaunch: the panel is empty until the agents report again. A hook that fires in the moment the app is being swapped is not seen.
- The whole path, from click to the new copy running, cannot be tried before a release that carries it is out; it is checked by hand with a copy built to call itself older.
- When the update key is lost, later versions may reach installed copies only by hand.
- An archive signed with the update key is installed whoever signed the app inside it: the Developer ID is not compared by this app, and the updater may or may not compare it.
- Sample requests on cards hold the relaunch like real ones, until answered or cleared. A setup in progress does not, and starts again in the new copy.
- A crash or a forced quit while a fetched version is ready may still let the updater install it. So may a quit while a download is being unpacked, when the unpacking takes more than 15 seconds: the quit waits that long for it and then goes ahead.
- Once the word to relaunch has been given, `Cancel` does nothing: the swap is under way. When that swap stalls and the install is marked failed, a later quit may still let the updater install the fetched version.
- A password prompt from macOS can still appear when the app's permissions change after the check, or files inside the bundle belong to another account.
- The updater's helper may show a small window of its own while it swaps the app; this is checked by hand on the first release.
- When the app quits for the swap and the swap then fails, nothing says so: the old copy has to be started again by hand.
- A click aimed at the last row can land on the notice when the list changes height at that moment, and a click aimed at the notice can land on a card that takes its place when a request arrives at that moment.
