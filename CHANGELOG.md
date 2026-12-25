# Changelog

## Unreleased

### Fixed

- Enlarged terminal images stay centered and fully visible when the window
  and image have different proportions.

## 0.1.6

### Fixed

- Background services started through a shared Codex server follow the
  conversation that launched them. Closing a session leaves the shared
  server and other conversations' services running.

## 0.1.5

### Added

- Click an image link in Codex to preview it in the side pane. Command-click
  the link to open the original image in its default macOS app.
- Paste screenshots and drop image files into Codex. Click a thumbnail in
  the prompt or the conversation to enlarge it.
- Web links in mouse-enabled terminals open in the browser with a click.

### Changed

- The main window also opens where it was last placed, as long as that
  display is still connected, even after Koi quit unexpectedly.
- The sidebar's project menu has a search box, and its list scrolls once
  there are more than twelve projects.
- A collapsed project shows a status dot next to its session count when an
  agent is running in it, colored by the agent that most needs attention.

### Fixed

- The mouse pointer changes over links, preview tabs and their close
  buttons in Codex. The prompt keeps its text cursor.
- Command-C copies the selection highlighted by Codex. Shift-drag still
  selects text directly in the terminal.
- Images in Codex follow the text when scrolling or resizing the terminal.

## 0.1.4

### Changed

- A project shown again after being hidden moves to the bottom of the
  sidebar instead of returning to its old place.
- Showing a tab expands its project in the sidebar if it was collapsed.
- The main window opens at the size it was last resized to.

### Fixed

- Codex sessions no longer show as idle while working: the turn Codex runs
  in the background to title a conversation is no longer taken for the end
  of the user's turn.
- Ctrl-C pressed repeatedly right after an agent exits is held back until
  the shell that takes over has finished starting, so it always comes up
  with the user's setup.
- Clicking Add Project while its folder picker is open brings the picker
  back to the front instead of opening another one.

## 0.1.3

### Fixed

- Closing tabs no longer brings up tabs of hidden projects; once the last
  shown tab is closed, the overview appears.
- The shell that takes over when an agent exits keeps the user's prompt and
  setup even if ctrl-c is pressed again right after quitting the agent.

## 0.1.2

### Added

- Updates. Koi looks for a new release at startup and once a day and tells
  you about each version once. It downloads the update, checks it against the
  release's checksums and installs it when you restart or quit Koi. Check by
  hand from the app menu, or turn automatic checks off in the settings.

## 0.1.1

### Added

- Background services window. It lists the servers and watchers agents leave
  running, grouped by session, with their ports, CPU and memory, and stops
  them one at a time, per session or all at once. Open it from the status
  bar, the Workspace menu, the Dock menu or with ⌘⇧B.
- The Dock menu opens the background services and the settings.

### Fixed

- Closing a session or quitting Koi also stops the services its agent
  detached from the terminal, such as those started with `nohup`.
- ⌘W closes the settings and background services windows.
- The Window menu and the Dock menu list Koi's windows when Koi runs in
  Chinese.
- Window titles cut long session names short, so the Dock and Window menus
  stay narrow.

## 0.1.0

First release.
