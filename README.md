<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/wordmark-dark.png">
    <img src="docs/images/wordmark-light.png" width="440" alt="Code Alert: seven bars rising to a peak, one of them amber">
  </picture>
</p>

<p align="center">
  <strong>Know the moment a coding agent needs you. Answer it without leaving your work.</strong><br>
  A quiet panel at the top of your Mac's screen for everyone who runs more than one agent at a time.
</p>

<p align="center">
  <a href="https://github.com/bryan-inagaki/code-alert/releases/latest"><img src="https://img.shields.io/github/v/release/bryan-inagaki/code-alert?color=3FD0C2" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/macOS-15%2B-3FD0C2" alt="macOS 15 or newer">
  <img src="https://img.shields.io/badge/Claude_Code-supported-E0964A" alt="Claude Code supported">
  <img src="https://img.shields.io/badge/Codex-supported-A34E86" alt="Codex supported">
  <img src="https://img.shields.io/badge/core-Rust-B7410E" alt="Core written in Rust">
  <img src="https://img.shields.io/badge/app-Swift-F05138" alt="App written in Swift">
  <img src="https://img.shields.io/badge/your%20data-stays%20on%20your%20Mac-2EA44F" alt="Your data stays on your Mac">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-59636E" alt="License: MIT"></a>
</p>

<p align="center">
  <a href="#get-started"><strong>Get started</strong></a> ·
  <a href="#what-it-does"><strong>What it does</strong></a> ·
  <a href="#agents"><strong>Agents</strong></a> ·
  <a href="#what-it-touches-on-your-mac"><strong>What it touches</strong></a> ·
  <a href="docs/temper/specs/index.md"><strong>The spec</strong></a>
</p>

---

Code Alert is a small Mac app that sits by the notch. While your agents work it stays out of the way. When one of them stops to ask you something, it tells you which one, lets you read the request and answer it on the spot, or takes you straight to the right terminal tab.

<p align="center">
  <img src="docs/images/demo.gif" alt="Three agents work while you write. One asks to run a command; the panel opens, you click Allow once, and it closes. Another finishes and is marked done." width="860">
</p>

## Why Code Alert

I run coding agents all day, usually several at once. The work was fine. The watching was not: every few minutes I was flipping through terminal tabs to see whether one of them had stopped to ask me something. A mark on a tab helps when you are looking at the terminal. It does not help when you are in a browser or another project, and it does not tell you which of six windows to go to.

I wanted something that would interrupt me when I was needed, clearly enough that I could not miss it, and leave me alone the rest of the time.

| Without it… | With Code Alert… |
|---|---|
| **you check every tab to see who is waiting** | the pill turns amber and names the session that is asking |
| **an agent sits on an approval for twenty minutes** | a sound and a card tell you the moment it asks |
| **answering means finding the right window first** | you allow, deny or answer from the panel, and keep your place |
| **a finished task goes unnoticed** | it stays marked until you have looked |
| **a session quietly hangs** | it is marked as stalled after a few minutes of silence |

It is deliberately plain. No characters, no arcade sounds, no dashboard to run your agents from. They stay in your terminal, where you started them.

## What it does

<table>
<tr><td width="34%" valign="top">

**See who is doing what**

Each session has a small wave in its own colour. One session shows its title; several show a count. The pill keeps one width, so it never jumps around.

</td><td width="33%" valign="top">

**Hear when you are needed**

Separate sounds for a request, a finish, the finish of a long task and an error. All optional, with quiet hours, and you choose what counts as long.

</td><td width="33%" valign="top">

**Answer from where you are**

Read the whole command and allow or deny it, answer a question, or approve a plan. The panel never takes the keyboard unless you click into a text box.

</td></tr>
</table>

<p align="center">
  <img src="docs/images/approvals.png" alt="The open panel with a question and a plan waiting for an answer" width="760">
</p>

<table>
<tr><td width="34%" valign="top">

**Go to the right place**

Click a session to go to its terminal: the right session, tab and pane in Rex; the right pane or tab in tmux, kitty, WezTerm, iTerm and Terminal; the right app for the rest.

</td><td width="33%" valign="top">

**Follow subagents**

Subagents are listed under the session that started them, each with what it is doing now. A session waiting on five helpers reads as busy, not idle.

</td><td width="33%" valign="top">

**Notice the quiet ones**

A session that has been working with no word for a while is marked as stalled. One that finished or failed stays marked until you have seen it.

</td></tr>
</table>

<p align="center">
  <img src="docs/images/sessions.png" alt="The open panel: sessions at work, one with five subagents listed under it" width="760">
</p>

> ### An allow is never an accident
> A request can be allowed only once its card has been still on screen for a second and any long text has been scrolled to its end. A card that appears under your pointer cannot be approved by a stray click. Deny never waits.

## Agents

| Agent | In the panel | Checked against a real install |
|---|---|---|
| **Claude Code** | Status, approvals, questions, plans | Yes |
| **Codex** | Status, approvals, questions, plans | Yes |
| **Cursor** | Status; allow and deny if you switch it on | Yes |
| Gemini CLI, Copilot CLI, Droid, Qwen Code, CodeBuddy, Qoder, Qoder CN, WorkBuddy, Trae, Grok Build, Windsurf / Devin, Kiro, Kimi, OpenCode | Status only | Not yet |

The last row is written from each agent's own documentation and has not been run against the real thing. If you use one of them, [tell me how it goes](https://github.com/bryan-inagaki/code-alert/issues).

Sessions started from T3 Code show up like any other. Clicking one brings T3 Code to the front; it cannot open the exact thread.

## Get started

**[Download the latest release](https://github.com/bryan-inagaki/code-alert/releases/latest)**, unzip it, and move **Code Alert** to your Applications folder. It needs a Mac with Apple silicon and macOS 15 or later. The app is signed and notarised, so it opens without a warning.

From 0.3.0 on, when a newer version is out, the panel says so and offers **Install**. Nothing is downloaded or installed until you click it, and Code Alert never asks for a password (macOS may still ask, in the rare case where the app's permissions changed since it started). If a copy can't update itself (it runs from a disk image, or you can't write to its folder), the button opens the release page instead. Copies of 0.2.0 and older can't install from the panel, so they need one more download by hand.

Or build it yourself, with [Rust](https://rustup.rs) and Xcode with Swift 6:

```sh
git clone https://github.com/bryan-inagaki/code-alert.git
cd code-alert
sh mac/scripts/build.sh
open "mac/dist/Code Alert.app"
```

Then open Settings (the sliders icon in the panel, or the menu bar icon) and connect your agents on the **Agents** tab. Sessions that are already running need a restart to pick it up.

<details>
<summary><strong>Look around first, with made-up sessions</strong></summary>

```sh
mac/.build/release/code-alert --samples
```

Nothing is ever sent to an agent for a sample session.

</details>

<details>
<summary><strong>Shortcuts</strong></summary>

| To | Do this |
|---|---|
| Open or close the panel | Rest the pointer on the pill, click it, or press ⌃⌥Space |
| Allow the request at the top | The button on its card, or ⌃⌥Y |
| Deny it | The button, or ⌃⌥N |
| Go to the session at the top | Click it, or press ⌃⌥J |

The shortcuts can be switched off in Settings.

</details>

## What it touches on your Mac

A tool that can approve a command on your behalf should say exactly what it does.

| | |
|---|---|
| **Hooks** | Connecting an agent adds entries to that agent's own settings file that call a small helper. The file is backed up first. Disconnecting removes those entries and nothing else. |
| **Its own files** | Settings, backups, the helper's launcher, a local socket and the `sounds` folder for your own sounds live in `~/.code-alert`. Delete that folder and the app, and it is gone. |
| **The network** | Nothing about you or your sessions leaves your Mac. The agents talk to the app over a socket in your home folder. No account, no server, no telemetry. The app asks GitHub for the number of the latest version once a day, so it can tell you about an update; a switch in Settings turns that off. Only after you click **Install** does it fetch the update itself, from this project's GitHub releases. Nothing about you, your sessions or your Mac is sent with any of these requests. |
| **When it is not running** | A hook costs one file check, and your agent behaves as if Code Alert were not installed. |
| **Answers** | An answer goes only to the exact request that was on the card. A request too large to show in full cannot be allowed from the panel, only denied or handed back to the terminal. |

"Remove Everything" in Settings takes the hooks out of every agent at once.

## Is it for you?

**A good fit** if you run two or more agents at a time in a terminal, do other things while they work, and want to be told when to come back.

**Not what it is:** a place to start agents, assign them work or arrange them into teams. It watches the sessions you already run and gets you to them.

**What it needs:** a Mac on macOS 15 or later. It sits around the notch, or at the top centre of a screen without one.

## How it is built

The core is Rust: the sessions, the socket, the hook installer and every decision about an answer. The app around it is Swift, an AppKit panel with SwiftUI views, and it decides nothing. It draws what the core tells it and reports what was clicked. That split is why the rules can be tested without a screen.

Code Alert was built with coding agents, by someone running several of them at once. It was the tool I wanted while building it.

| | |
|---|---|
| [**The spec**](docs/temper/specs/index.md) | What the app must do, as numbered rules, one file per area |
| [**Security**](docs/temper/security.md) | The security rules and the fixes behind them |
| [**AGENTS.md**](AGENTS.md) | Layout, commands and conventions, for people and for agents |

## Status

Early, and in daily use. Claude Code and Codex get the most attention; expect rough edges with the agents marked "Not yet".

Found a problem or have an idea? [Open an issue](https://github.com/bryan-inagaki/code-alert/issues).

## License

[MIT](LICENSE). The Code Alert name and logo aren't covered by the license. Please don't use them for your own products.

<details>
<summary><strong>Developing Code Alert</strong></summary>

```sh
cd app && cargo test
```

The Swift side has no tests of its own. It can render a picture of any state without touching the desktop, which is how its look is checked:

```sh
mac/.build/release/code-alert --screenshot out.png --demo asks
mac/.build/release/code-alert --settings-shot out.png --tab sounds
```

A live run that touches nothing real: set `HOME` to a throwaway folder. Conventions are in [AGENTS.md](AGENTS.md).

</details>
