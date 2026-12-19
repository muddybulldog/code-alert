# Panel

**Owns:** what the engine decides the panel shows: the snapshot, the closed pill, when the panel opens and closes, the order and content of session rows, colours, the wave, the subagent list, when finished work counts as seen, the sounds and flash it asks for, the empty state and the demo modes. **Paths:** `app/src/engine.rs`, `app/src/present.rs`, `app/src/wave.rs`, `app/src/palette.rs`

Terms used throughout. The **panel** is Code Alert's window at the top of the screen. Closed, it is the **pill**: a strip level with the menu bar. Open, it is a list with one **row** per session. The **front end** is the program that draws the panel and reports what the person did. A session **needs the person** when its phase is `NeedsApproval`, `Question`, `PlanReview` or `Attention`, and is **working** when its phase is `Thinking`, `Tool`, `Subagents` or `Compacting` (see Sessions for how a session gets its phase). A session is **stalled** when Sessions says so: it is working, has no request waiting, and has not been heard from for the number of minutes set in `stall_minutes` (5 to start with; 0 switches this off). **Unread** is the mark a session carries from the moment it finishes or fails until that counts as seen (PN9). Colours are named as in `palette.rs`: `NEED` (255, 212, 82), `WORK` (63, 208, 194), `DONE` (140, 200, 255), `CORAL` (251, 113, 133), `TEXT` (242, 243, 245), `DIM` (163, 166, 173), `FAINT` (128, 132, 140).

## PN1. The snapshot

- **PN1.1 One call.** The front end calls `update` whenever something happened: a message from an agent, the pointer entering or leaving the panel, a click, a shortcut, or a timer. Each call returns a snapshot, a full description of what should be on screen. The front end draws the snapshot and decides nothing about it.
- **PN1.2 Inputs.** A call may carry: the screen (`notch_w`, the width of the camera notch, 0 when there is none; `bar_h`, the height of the strip the pill lives in); `pointer_in`, whether the pointer is on the panel's window; `typing`, whether a text box in the panel has the keyboard; `front_app`, the bundle id of the app in front; `still`, whether the person asked macOS to reduce motion; `on_screen`, the cards wholly on screen (see Approvals AP2.2); and `actions`, what the person did, in order. Until a screen is reported the engine assumes no notch and a strip 24 points high. A screen, once reported, stays until another is reported.
- **PN1.3 Order within a call.** The engine takes in the messages from agents, then records the cards on screen, then carries out the actions in the order given, then sweeps quiet sessions and checks reminders (at most once a second), then follows the pointer (PN3), then settles what counts as seen (PN9), then builds the snapshot.
- **PN1.4 What it holds.** The snapshot says: whether the panel is `open`; whether the pill is `hidden`; `has_content` (PN3.2); `still`; the pill's size (`pill_w`, `pill_h`, `middle_w`, `has_notch`); the `summary` line and `summary_need` (PN6); `check_update`, `update`, `update_check`, `fetch_update`, `download_update`, `cancel_update` and `relaunch_update` (Settings ST8); the closed `pill` (PN2), present whenever at least one session is listed, while setup is running (PN2.11), and at rest (PN2.12); `empty` (PN11); `setup` (PN14); `sessions`, one row per session in list order (PN4, PN5); `flash` (PN10.5); which shortcuts to claim; `sounds` to play now and the repeating `loop` (PN10); `next_wake_ms` (PN1.5); `quit`; `show_settings`; the settings; and the state of each agent's connection.
- **PN1.5 When to call again.** `next_wake_ms` is the longest the front end may wait before calling `update` again. It is the smallest of the following that apply, and never less than 10 milliseconds: the rest of the hover delay while the pointer rests on the closed pill; the waits of the look for a newer version (Settings ST8.2, ST8.7) and of an install (Settings ST8.12, ST8.13); 1 second while the panel is open; the rest of the 350 milliseconds of PN3.5; the rest of a hold (PN3.4, PN3.7); 5 seconds while the panel is closed and a session is listed; the rest of a flash; the time to the next check of the agents' hooks, 20 seconds apart, when the engine is live; the rest of the 30 seconds of PN3.10 when "hide when idle" is on and the panel is closed; the rest of the tour's timed part (PN14.7). When none applies it is absent, and the front end waits for the next event.
- **PN1.6 Reduced motion.** While `still` is true, every wave in the snapshot reports 30 seconds since its state began, the time by which every move has finished, so each is drawn in its settled pose.

## PN2. The closed pill

- **PN2.1 Height.** The pill's height is `bar_h` plus the setting `notch_height_adjust`, and never less than 22 points.
- **PN2.2 Middle.** On a screen with a notch the pill's middle is as wide as the notch: `notch_w` plus the setting `notch_width_adjust`. On a screen without one it is 10 points.
- **PN2.3 Width.** With at least one session listed, the pill is the middle plus 140 points (`PILL_SIDE`) on each side. That width does not change with the number of sessions or with what the pill says. With no session listed, the pill is the middle plus 52 points (`IDLE_SIDE`) on each side (PN2.12); PN2.11 is the exception. A hidden pill (PN3.10) is as wide as the notch, and has no width on a screen without one.
- **PN2.4 One session.** With exactly one session listed, the left side names it: the agent's id and badge, and the session's title (see Sessions), with no reason word. The right side shows one mark, the session's wave (PN8) with its subagents beside it (PN8.9), followed by a status. The status is `No progress ` and the time it has been silent (the time form of PN5.5) in `NEED` when the session is stalled; the tool's verb alone when its phase is `Tool`; otherwise the session's status words (PN5.7), preceded by `Sample · ` for a sample session. A status that is not about a stall is in the colour of the phase: `FAINT` for `Ready`, `WORK` for a working phase, `NEED` for a phase that needs the person, `DONE` for `Done`, `CORAL` for `Failed`.
- **PN2.5 Wants a look.** A session wants a look when it needs the person, or its phase is `Failed` or `Done` and it is unread, or it is stalled.
- **PN2.6 Several sessions: the words.** With two or more sessions listed, the left side carries words that count the sessions, taken from the first line below that applies:
  - one or more need the person: `1 needs you`, `2 need you`, in `NEED`;
  - one or more failed and unread: `N failed`, in `CORAL`;
  - one or more stalled: `N stalled`, in `NEED`;
  - one or more working: `N working`, in `TEXT`;
  - one or more done and unread: `N done`, in `DONE`;
  - otherwise the number of sessions listed: `N idle`, in `DIM`.
- **PN2.7 Several sessions: the name.** When exactly one of several sessions wants a look, the left side also names it: the agent's id and badge, the session's project, or its title when it has no project, and a reason word. The reason is `stalled` in `NEED` when it is stalled; else `failed` in `CORAL` when its phase is `Failed`; else `done` in `DONE` when its phase is `Done`; else `asks` in `NEED`. When none or more than one wants a look, no session is named.
- **PN2.8 Marks, up to four sessions.** With two to four sessions (`PILL_MARKS` is 4), the right side shows one mark per session, in list order (PN4.1). Each is that session's wave, without subagents beside it and without a status.
- **PN2.9 Marks, more than four sessions.** With five or more sessions, only sessions that want a look keep a mark of their own: the first three of them in list order. Every other session, including any further ones that want a look, shares one last mark. So there are at most four marks.
- **PN2.10 The shared mark.** The shared mark carries the number of sessions it stands for. Its wave is that of the first working session among them in list order, so the mark moves while they work, or of the first of them when none is working. It is drawn in grey (`DIM`) and is never shown as stalled. A mark that stands for one session carries no number.
- **PN2.11 Before setup is finished.** While setup is running (PN14.1) and no session is listed, the pill has its full width (PN2.3) and says `Code Alert` on the left, in `TEXT`, and `Set up` on the right, in `WORK`, with no marks. A person who has just started the app would otherwise not know there is something to do. It ends when setup ends (PN14.10).
- **PN2.12 At rest.** With no session listed and setup not running (PN14.1), the pill has `logo` set, so that the left shows the app's own mark (seven bars, the fifth amber) in place of words, and carries one mark on the right: a wave in the `Ready` phase, settled, in `DIM`, neither unread nor stalled. It is the same on a screen with a notch and on one without. A notch would otherwise hide the pill whole, and on any screen it shows that the app is running. With the setting `hide_when_idle` on it is hidden as PN3.10 says.

## PN3. Opening and closing

- **PN3.1 Hover.** With the setting `expand_on_hover` on, the closed panel opens when the pointer has stayed on the pill for `hover_delay` seconds without a break (0.15 to start with). The count starts again when the pointer leaves. Hover opens nothing while the pill is hidden. It opens the panel with no session listed too: the panel then says nothing is running, or shows setup while that is running (PN14), and shows that the app is there.
- **PN3.2 Something to open for.** `has_content` is true when at least one session is listed or setup is running (PN14.1).
- **PN3.3 Leaving.** A panel opened by hover closes when the pointer has been off it for 350 milliseconds without a break, provided the setting `collapse_on_leave` is on, no hold is running, and no text box in the panel has the keyboard. With `collapse_on_leave` off it stays open until closed by PN3.6.
- **PN3.4 Manual.** A click on the pill, "Open Panel", or the open-and-close shortcut opens a closed panel and holds it open for 4 seconds. After the hold it follows PN3.3. A shortcut press that did not take effect while the panel was closed opens it the same way (see Approvals AP2.5).
- **PN3.5 Typing.** While a text box in the panel has the keyboard, the panel is never closed by the pointer leaving, however it was opened.
- **PN3.6 Closing by hand.** The same click, menu item or shortcut closes an open panel at once and ends any hold. Escape pressed in the panel does the same. Going to a session (PN9.2), including by the jump shortcut, which goes to the first session in the list, also closes the panel. While setup is running, PN14.11 says what closes the panel.
- **PN3.7 Opening for a finished task.** When Sessions reports that a session finished or failed, and the setting `expand_when_done` is on, the panel opens and is held open for `done_dwell` seconds (6 to start with). A hold already running is kept when it ends later. A panel opened this way closes once the hold is over and the pointer has been off it for 350 milliseconds, whatever `collapse_on_leave` says. A panel that was already open stays open under the rules it was opened by, with the hold added.
- **PN3.8 Opening for attention.** When Sessions reports that a session needs the person, and the setting `expand_for_attention` is on, the panel opens, and from then on counts as opened for attention even if it was already open. A panel opened for attention stays open while any session has a request waiting on a card. It closes when no request waits any more and the pointer has been off it for 350 milliseconds, or by PN3.6. While setup is running, PN14.11 says what closes the panel.
- **PN3.9 Already looking.** With the setting `smart_suppression` on, the panel does not open by itself (PN3.7, PN3.8) while it is closed and the app in front is the app the session reported running in (its `__CFBundleIdentifier`). This does not apply to a session that reported a non-empty `REX_BLOCK` or `TMUX_PANE`, because one window then holds many sessions. The sound for the moment still plays.
- **PN3.10 Hide when idle.** With the setting `hide_when_idle` on, the pill is hidden when the panel is closed and, for 30 seconds without a break, no session has been working or has needed the person. The count starts when the engine starts. A hidden pill comes back as soon as a session works or needs the person, or the panel is opened. The pill is never hidden while setup is running (PN14.1).
- **PN3.11 Samples.** "Show samples" opens the panel and holds it open for 8 seconds (see Approvals AP3.4).
- **PN3.12 Starting.** When the app is started with `greet` (Shell MA1.3), the panel is open from the start and held open: for 4 seconds; it then closes like a panel opened for a finished task (PN3.7), once the hold is over and the pointer has been off it for 350 milliseconds. While setup is running, PN14.11 says what closes it. The `app_start` sound plays as it opens, under the same rules as any moment (Settings ST4.1). Starting the app can then be seen and heard on every screen.

## PN4. The list

- **PN4.1 Order.** Sessions with a request on a card come first, as Approvals AP2.6 says. The others follow in these groups: needs approval, a question or a plan review; then `Attention`; then `Failed`; then `Done` and unread; then working; then `Done` and seen; then `Ready`. Within a group the session heard from most recently is first.
- **PN4.2 Full card or one line.** A row is a full card when any of these holds: it is first in the list; it has a request waiting; it needs the person; it is working; it failed and is unread; or it was heard from less than 60 minutes ago. Every other row takes one line.
- **PN4.3 What one line leaves out.** A one-line row has no prompt, no line under the title and no subagent list. It keeps its wave, title, project, tags and time tag.

## PN5. A row

- **PN5.1 Title and project.** A row shows the session's title (see Sessions). With the setting `show_project` on, it also shows the project when the session has one and the title is not already the project's name, and with it the worktree, when there is one, cut to 28 characters.
- **PN5.2 Cutting text.** Where a rule says text is cut to N characters, runs of spaces and line breaks become one space first, and text longer than N becomes its first N - 1 characters followed by `…`.
- **PN5.3 Tags.** A row's tags are, in this order, each only when it applies:
  - `No progress ` and the time the session has been silent, in `NEED`, when it is stalled;
  - `Sample`, in grey, for a sample session;
  - the number of running subagents, as `1 subagent` or `3 subagents`, in `WORK`, when the setting `show_subagents` is off and at least one is running;
  - the model, cut to 24 characters, in grey, when the setting `show_model` is on and the model is known;
  - the agent's name without a trailing ` Code` or ` CLI` (so `Claude`, `Gemini`), in the agent's colour. This tag is always present;
  - the name of the app the session runs in, in grey, when it is known and differs from the agent's name.
- **PN5.4 Time tag.** A row shows how long ago the session was last heard from, except when its phase is `Done` and it is unread: the unread mark takes that place.
- **PN5.5 Time form.** A time ago reads `<1m` under 60 seconds, then whole minutes as `5m`, whole hours as `3h` from 60 minutes, and whole days as `2d` from 24 hours. The "No progress" tag and status use the same form, so a session silent for 6 minutes reads `No progress 6m`.
- **PN5.6 Prompt.** A full card shows the person's last prompt, cut to 160 characters, unless the session has none or the prompt cut to 70 characters is the same as the title.
- **PN5.7 Status words.** A session's status words are: `Ready`; `Thinking`; for `Tool`, the tool's verb followed by its detail cut to 90 characters; for `Subagents`, `Waiting for 1 subagent` or `Waiting for 3 subagents`; `Needs your approval`; `Has a question for you`; `Has a plan to review`; for `Attention`, the notice's text cut to 90 characters, or `Waiting for you` when there is none; for `Compacting`, `Tidying its memory`; for `Done`, `Finished`; for `Failed`, `Error: ` and the error cut to 80 characters, or `Stopped with an error` when there is none.
- **PN5.8 Line under the title.** A full card with no request waiting shows one line, taken from the first case below that applies. A card with a request shows no such line: the request says what it needs (see Approvals AP1).
  - The phase is `Done` or `Subagents` and the agent's last reply is not empty: the reply as plain text (PN5.9), in `DIM`.
  - `Thinking`: `Working…`, in `FAINT`.
  - `Tool`, `Subagents`, `Compacting` or `Ready`: the status words, in `FAINT`.
  - `Done`, with the setting `click_to_jump` on: `Done — click to jump`, in `DONE`.
  - Otherwise the status words in the colour of the phase (PN2.4).
  
  While the session is stalled the line is in `NEED`. The line may take 1 row of text when the prompt is shown above it and 3 rows when it is not.
- **PN5.9 Plain reply.** A reply is shown without its Markdown. Each link `[words](address)` becomes its words. Blank lines are dropped, leading `#` marks are removed from each line, and only the first 3 lines are kept, joined with spaces. `**` and backticks are removed. The result is cut to 400 characters.
- **PN5.10 Tooltip.** A row whose phase is `Done` and whose last reply is not empty carries a tooltip: the reply's first 4 lines that are not blank, each cut to 90 characters.
- **PN5.11 Flags.** A row says whether the session needs the person, and separately whether it is waiting where only the agent's own window can answer: its phase is `Attention` and no request is on its card.

## PN6. The summary line

- **PN6.1 Words.** The open panel's header carries one line, the first below that applies:
  - no session listed: `Code Alert`;
  - one or more need the person: `N waiting for you`;
  - one or more stalled: `W working · S stalled`, where W counts every working session, the stalled ones included;
  - one or more working: `N working`;
  - otherwise `1 session` or `N sessions`.
- **PN6.2 Emphasis.** `summary_need` is true when a session needs the person or is stalled, and false otherwise.

## PN7. Colours of sessions

- **PN7.1 The list.** There are eight tints (`TINTS`), in this order: sea (63, 208, 194), which is `WORK`; violet (167, 139, 250); lime (163, 230, 53); magenta (232, 121, 249); deep blue (99, 132, 255); green (74, 222, 128); pink (249, 128, 198); silver (214, 222, 235).
- **PN7.2 What a tint colours.** A session's tint is the colour its wave is drawn in while it works, so sessions can be told apart. The colours that mean needs you, finished and failed are the same for every session.
- **PN7.3 Getting one.** Every listed session has a tint, given when it is first listed. A new session gets the first tint in the list that no listed session holds.
- **PN7.4 Keeping it.** A session keeps its tint for as long as it is listed, whatever other sessions come and go. When it leaves the list its tint is free again.
- **PN7.5 Past eight.** When every tint is held, a new session gets the tint held by the fewest sessions. Among those, it gets the one whose latest holder received it longest ago. So the ninth session shares with the first and the tenth with the second. A tint that has come free is used before any is shared again.
- **PN7.6 Subagents.** Each row of a session's subagent list (PN12) carries the session's tint.

## PN8. The wave

- **PN8.1 What it is.** The wave is the small mark that shows a session's state. The snapshot gives, for each wave: the phase as a number (PN8.2), the seconds since the phase began, whether the finish was long, whether the session is unread, the subagents beside it, the tint, and whether the session is stalled. `wave.rs` turns these into parts: capsules with a place, a size, a turn, a colour, an opacity and a glow. Sizes below are in the wave's own units; the wave is about 20 units wide and made of five parts, 4 units apart.
- **PN8.2 Phase numbers.** `Ready` 0, `Thinking` 1, `Tool` 2, `Subagents` 3, `NeedsApproval` 4, `Question` 5, `PlanReview` 6, `Attention` 7, `Compacting` 8, `Done` 9, `Failed` 10. Any other number is read as `Ready`.
- **PN8.3 Ready.** Five low upright bars in `FAINT`, tallest in the middle, slowly rising and falling together between 2.4 and 4.6 units for the middle bar.
- **PN8.4 Working.** For `Thinking` and `Subagents`: five upright bars in `WORK`, tallest in the middle, with a crest that rolls from one bar to the next. For `Tool`: the same, rolling faster and a little lower, with a ripple that adds up to 4 units to one bar after another and repeats every 1.4 seconds counted from when the phase began. For `Compacting`: the wave rolls slower and starts low; it grows taller and wider and glows over the first 1.5 seconds, eases back by 3.6 seconds, and stays low after that.
- **PN8.5 Needs the person.** For `NeedsApproval`, `Question`, `PlanReview` and `Attention`: within 0.16 seconds the bars become four dots in `NEED`, 4.4 units across, and the fifth part fades out. The second and fourth dots hop up at 0.11 seconds, drop back at 0.42 seconds, and hop up again at 0.53 seconds, where they stay: every other dot is up. From 1.4 seconds on the dots hop once every 3.2 seconds, and the two low dots pulse in strength.
- **PN8.6 Done.** The bars drop into two dots in `DONE` within about a third of a second: one up and to the left, 4.4 units across, and one down and to the right, 5.2 units across. A `Done` wave that is not unread is drawn at 0.55 of full strength.
- **PN8.7 Long finish.** When the finish was long (see Sessions), the bars first climb in three steps starting at 0, 0.24 and 0.52 seconds, the middle bar reaching 18 units. From 0.52 seconds they turn from `WORK` to `DONE` over 0.3 seconds and glow, the glow fading out by 1.8 seconds. From 1.7 seconds they settle into the same two dots as PN8.6.
- **PN8.8 Failed.** The bars jump to 15 units within 0.06 seconds and turn `CORAL` within 0.1 seconds, shake from side to side with a shake that dies away, and from 0.21 seconds fall, over 0.14 seconds, into a jagged line of five slanted strokes in `CORAL`.
- **PN8.9 Subagents beside it.** Only the mark of a pill that names a single session (PN2.4) has subagents beside it, and at most two. Each is a small wave of three bars to the left of the main wave, which moves right to make room. One splits off over 0.45 seconds when its subagent starts. When its subagent finishes it comes back over 0.4 seconds, turning from `WORK` to `DONE`, and is shown only for the first half second after the finish. Running subagents come before ones just finished. With reduced motion only running ones are shown, already split off.
- **PN8.10 Subagent rows.** A row of the subagent list has a wave of its own: the `Done` shape for one that has finished, the needs-the-person shape for one with a request waiting, and the `Tool` shape otherwise, counted from when it finished or started.
- **PN8.11 Stalled.** A stalled session's wave says so, in its row and in its own mark in the pill. A stalled wave is drawn flat, as five short bars in `NEED` that slowly brighten and dim, in place of the shape of its phase.

## PN9. When finished work counts as seen

- **PN9.1 Marked.** A session becomes unread when it finishes or fails (see Sessions). Unread shows in its wave (PN8.6), in its place in the list (PN4.1), in the pill (PN2.5, PN2.6), in whether it keeps a full card (PN4.2) and in place of its time tag (PN5.4).
- **PN9.2 Clicking the row.** Clicking the head of a row marks that session as seen. Going to a session, which a click also does when the setting `click_to_jump` is on, marks it as seen and closes the panel. Going to the tour's session during setup leaves the panel open (PN14.11).
- **PN9.3 Working again.** A session stops being unread when the person sends it a prompt or it starts a tool (see Sessions).
- **PN9.4 Looked at.** An open panel has been looked at when the person opened it, by hover or by hand (PN3.1, PN3.4), or when the pointer has been in it at any time since it opened.
- **PN9.5 Applied on closing.** Work that finished or failed stays marked while the panel is open, so it can be told from the rest. When a panel that has been looked at closes, every session whose phase is `Done` or `Failed` counts as seen. A failed session keeps its phase and its place in the list; it is no longer named or counted in the pill.
- **PN9.6 Nobody there.** A panel that opened by itself (PN3.7, PN3.8) and closed without the pointer ever being in it changes nothing: its finished sessions stay unread.

## PN10. Sounds and the flash

- **PN10.1 Asked, not played.** The engine plays nothing itself. Each snapshot lists the sounds to play now, each as a file and a volume from 0 to 1, and a sound is listed in one snapshot only.
- **PN10.2 Moments.** A sound belongs to a moment: `needs_you`, `finished`, `finished_long`, `error`, `prompt_sent`, `session_start`, `compacting`, `reminder`, `app_start` or `working`. `working` and its `loop` belong to Settings ST4.7. `app_start` is asked for once, when the panel opens at the start (PN3.12). Sessions says when each of the first seven happens, and when a notice from an agent counts as a `reminder`. The sound for a moment is the one the settings name for it; a moment set to `Off`, or to a sound that cannot be found, is silent.
- **PN10.3 When silent.** No sound is asked for a moment, and no `loop` is given, when sounds are switched off, during quiet hours, or when the engine is not live (PN13.1). The same moment twice within 900 milliseconds is one sound.
- **PN10.4 Reminder.** With the setting `reminder_minutes` above 0, a request that has been on its card for that many minutes causes one `reminder` sound. The request of the setup tour (PN14.7) causes none. Each request is reminded of once. The check runs at most once a second, and several requests that fall due in the same check share one sound.
- **PN10.5 Flash.** After a press that did not take effect (see Approvals AP2.5), the snapshot names that card in `flash` for 450 milliseconds, and the front end flashes it.
- **PN10.6 Trying a sound.** Trying a sound from Settings asks for that sound at the set volume whether or not sounds are switched on.

## PN11. Nothing to show

- **PN11.1 Empty.** When no session is listed and setup is not running (PN14.1), the snapshot carries `empty`, and the panel says nothing is running. `empty` offers nothing: its `connect` is always false.
- **PN11.2 Agents found but not connected.** `empty` lists by name every agent that was found on this Mac and has none of Code Alert's hooks in place. The list is filled only when the engine is live.

## PN12. The subagent list

- **PN12.1 When shown.** A full card shows a subagent list when the setting `show_subagents` is on and the session has at least one subagent running or finished since the person's last prompt (see Sessions). With the setting off, the tag of PN5.3 stands in for it.
- **PN12.2 Rows.** The list has at most 4 rows (`SUBAGENT_ROWS`). Running subagents take rows first, up to 4, in the order Sessions lists them. Rows left over go to the finished ones that finished last, oldest of those first. So 3 running and 5 finished give 3 running rows and 1 finished row; 9 running give 4 running rows and none finished.
- **PN12.3 A row.** A row shows the subagent's name, its state, the name of the agent it belongs to, and, until it has finished, what it is doing right now. The state is `Working`, `Waiting` (it has a request waiting for the person) or `Done`, then ` · ` and a time: how long it has run so far, or how long it ran. The time reads `48s` under a minute, `5m` under an hour, and `1h 12m` from then on.
- **PN12.4 Summary.** The list's summary counts all of the session's subagents, not only those with a row: `N running, M done`, leaving out a part whose number is 0 (so `2 running` or `3 done` alone). The list also gives the total.
- **PN12.5 More.** When some subagents have no row, a last line counts them: `N more running, M more done`, leaving out a part whose number is 0. With every subagent on a row there is no such line.
- **PN12.6 Darker.** The list is marked to be drawn darker when its session needs the person.

## PN13. Demo modes

- **PN13.1 Not live.** Started in mode `demo`, the engine shows made-up sessions only, with the default settings. It reads and writes no files, listens for no agents, connects nothing, goes to no session and asks for no sounds other than a tried one (PN10.6).
- **PN13.2 The sets.** The `--demo` launch option picks the sessions for a picture:
  - `asks`: sessions waiting on a question and on a plan;
  - `calm`: nobody asking; one session waits for its subagents and the rest are at work or done;
  - `busy`: ten sessions: two waiting, one failed, one stalled, the rest at work;
  - `solo`: one session from `calm`, alone;
  - `empty`: no session;
  - `update`, `update-installing`, `update-failed`: the sessions of `calm`, with a newer version known, on offer, being installed, or failed to install (Settings ST8.8);
  - `setup-welcome`, `setup-connect`, `setup-sounds`, `setup-behaviour`, `setup-tour`: setup at that step (PN14.12);
  - anything else: the sample sessions of Approvals AP3.
- **PN13.3 Held open.** For a picture the panel can be set open or closed outright; set open, it is held open for an hour.

## PN14. Setup

- **PN14.1 When it runs.** Setup can run only in an engine that is live and was started by a person (Shell MA1.3 `greet`). There it is running when the setting `onboarded` is false, or after the person asked for it again (PN14.9) until it finishes. It does not depend on any agent being found. A recording never runs it. A picture shows it only as PN14.12 says.
- **PN14.2 Steps.** Five, in this order, named `welcome`, `connect`, `sounds`, `behaviour`, `tour`. Setup starts at `welcome`. The step is kept in memory only: after the app is quit and started again, setup starts at `welcome` again.
- **PN14.3 The snapshot.** While setup is running the snapshot carries `setup`: the step's name, its number from 1 and the count 5, `aside` (PN14.8), and the step's own data (PN14.5 to PN14.7). Otherwise `setup` is absent. While setup is running `empty` never offers to connect (`connect` is false).
- **PN14.4 Moving.** `setup_next` moves to the next step; on `tour` it finishes setup (PN14.10). `setup_back` moves to the step before; on `welcome` it does nothing. `setup_skip` finishes setup from any step. Each is ignored when setup is not running. Leaving `tour` by `setup_back` removes the tour's session (PN14.7).
- **PN14.5 `connect`.** The step lists every agent that was found on this Mac, in the order of Settings, each as Settings lists it (Agents AG11.3, AG11.4): its name, its status (`installed`, `partial`, `missing` or `broken`), and its note when it has one, whatever the note says. The note is how the result of a connect is known. `connect {id}` and `connect_all` work as they do from Settings, except that while setup is running neither sets `onboarded`. When no agent was found the list is empty and the step carries the names of all agents Code Alert works with. `setup_next` is allowed whatever is connected.
- **PN14.6 `sounds`.** The step lists four moments in this order: `needs_you`, `finished`, `finished_long`, `error`. Each carries the moment's label, the sound now set for it, and that sound's meaning when it is one of the app's own (Settings ST3.7), else no meaning. The step also carries `sounds_on` and `volume`, changed with `set_settings` as from Settings. Trying a row plays its sound as PN10.6 says. The `behaviour` step carries `expand_for_attention` and `expand_when_done`, changed with `set_settings`.
- **PN14.7 `tour`.** Entering the step adds one sample session (Approvals AP3) named `Sample task` and removes any other sample sessions. The engine moves it through four parts and the step carries the current part's name and caption:
  - `working`, for 4 seconds: the session is thinking. Caption: `This is an agent at work. Its wave moves while it works.`
  - `asks`: the session has an approval waiting for the command `npm test`. It lasts until its card is answered or 20 seconds have passed, as said below. Caption: `Amber means it needs you. Answer here, without leaving your work.`
  - `done`, for 4 seconds: the session finished. Caption: `Finished work is marked until you have seen it.`
  - `end`: the session stays as finished. Caption: `A click on a session takes you to its terminal. Start an agent and it will appear here.`

  The engine drives the tour's session itself: no event from an agent ever reaches a sample (AP3.3), so each part sets the session's state directly, and `asks` puts a request on its card as a sample has one. Entering `asks` asks for the `needs_you` sound and entering `done` for the `finished` sound, each chosen under Settings ST4.1 as for any moment. `asks` ends when the card is answered or passed to the terminal (allow, deny, allow always, pass through), or after 20 seconds, when the engine takes the request off the card itself; either way the next part is `done`. Nothing is sent to any agent (AP3.2). All three times, the 20 seconds of `asks` included, count only while the panel is open and setup is not aside (PN14.8, PN14.11); closed or aside, no time passes for the tour. An answer to its card moves the tour to `done` at once, with its sound; while aside it has no card to answer (PN14.8). No reminder (PN10.4) is ever played for the tour's request. `next_wake_ms` covers the end of each timed part (PN1.5 gains this wait). When the tour's session is gone for any other reason ("Show samples", "Clear samples", removing its row), the tour shows `end` with no session. The session is removed when the step is left or setup finishes. A real session is never changed by the tour.
- **PN14.8 Stepping aside.** While any session that is not a sample has a request waiting on a card, `aside` is true: the front end shows one line for setup above the list, and the cards. It is false again when no such request waits. The step does not change. A tour at `asks` when aside begins goes back to the start of `working`, with its request taken off its card and no sound, so that only real requests are on cards, and take the answer shortcuts, while setup is aside; when aside ends, `working` runs its 4 seconds and `asks` follows as before.
- **PN14.9 Again.** `setup_again` starts setup at `welcome` whatever `onboarded` says and opens the panel, which is then kept open as PN14.11 says. It does not change `onboarded`. It is ignored in an engine where setup cannot run (PN14.1).
- **PN14.10 Finishing.** Finishing, by `setup_next` on `tour` or by `setup_skip`, sets `onboarded`, saves the settings, removes the tour's session and ends setup. Nothing else ends it: connecting an agent, from the step or from Settings, does not. When setup is not running, connecting an agent from Settings sets `onboarded`, as it always has.
- **PN14.11 Staying open.** While setup is running, an open panel is *kept* when it was opened on purpose for setup: at the start (PN3.12), by `setup_again` (PN14.9), or by hand (PN3.4: a click on the pill, "Open Panel", the toggle shortcut). A panel opened by hover (PN3.1) or by itself (PN3.7, PN3.8) is not kept: it shows the step, and the closing rules of PN3 apply to it as written, with the last two rows of the table as the only exceptions. It becomes kept when the person presses `setup_next` or `setup_back`. A kept panel stays kept until it closes. For a kept panel this table says what happens, in place of the closing rules of PN3 and PN9.2:

  | What happens | Kept, setup not aside | Kept, setup aside (PN14.8) |
  |---|---|---|
  | The pointer leaves, or a hold runs out | stays open | as PN3 says: a panel that PN3.8 opened, or counts as opened, for attention stays open while a request waits; otherwise it counts as opened by hand (PN3.3) |
  | The last waiting request is answered and the pointer is away (PN3.8) | stays open | aside ends with it (PN14.8), so the panel stays open |
  | Click on the pill, "Open Panel", the toggle shortcut, Escape | closes | closes |
  | Going to any session but the tour's, a real one or another sample | closes | closes |
  | Going to the tour's session (a click on its row, the jump shortcut, or passing its card to the terminal) | marks it seen; stays open | marks it seen; stays open |
  | Setup finishes (PN14.10) | closes at once | closes at once |

  When aside ends with a kept panel open, it is "not aside" again and stays open. Closed, setup keeps its step, and the pill says `Set up` (PN2.11) when no session is listed. Opening the panel again by any route shows the step.
- **PN14.12 Pictures.** In demo mode the demo names `setup-welcome`, `setup-connect`, `setup-sounds`, `setup-behaviour` and `setup-tour` show the open panel at that step with no session but the tour's, two agents listed as found and not connected in `connect`, and the tour at `asks`. Nothing is read or written.
- **PN14.13 Steady.** For 1 second after setup stops being aside, the engine ignores `connect`, `connect_all`, `setup_next`, `setup_back` and `setup_skip` while setup is running: the step has just taken the place of a card, and a click aimed at that card, or the second click of a double click, must not connect an agent or move the step. It is the same guard as a card's (Approvals AP2). At any other time, and when setup is not running, those actions are taken at once.

**Must do:**

- On a first launch by a person, the panel opens on the `welcome` step whether or not any agent is found, and, while no session is listed, the closed pill says `Set up` until setup is finished or skipped.
- The five steps come in the order `welcome`, `connect`, `sounds`, `behaviour`, `tour`; Back and Next move between them and `Skip setup` ends setup from any step.
- The `connect` step lists every agent found with its status, connects one or all, shows each agent's note after a connect, and says so when no agent is found.
- Connecting an agent does not end setup. While setup is running, only finishing the `tour` step or skipping sets `onboarded`, and after that a launch never starts setup by itself.
- The `sounds` step plays each of the four moments' sounds and shows the meaning of each of the app's own sounds; the sounds switch and the volume work from the step.
- The `behaviour` step's two switches change the same two settings as the Settings window.
- The `tour` step shows one sample session go through working, asking and done, each with its caption, with the `needs_you` and `finished` sounds; its card can be answered; nothing is sent to any agent, and no real session is changed.
- While a real request waits on a card, setup is one line above the list and the cards are answered as always; setup returns to its step afterwards.
- A panel opened for setup on purpose (at launch, by "Show Setup Again", or by a click on the pill) does not close because the pointer left it. One opened by hover or by an agent finishing or asking shows the step and closes the ordinary way. Closed, setup keeps its step, and the tour's time does not pass while it is closed.
- "Show Setup Again" in Settings starts setup at `welcome` and leaves `onboarded` as it was.
- A recording and a screenshot never start setup; `--demo setup-…` pictures each step.
- A person whose settings file already has `onboarded` true sees no change at launch.

**May miss:**

- The step reached is not kept across a quit: setup starts again at `welcome`.
- Setup has no step for shortcuts, the update check or opening at login.
- Agents installed after the `connect` step was passed are not offered again unless setup is run again or Settings is used.
