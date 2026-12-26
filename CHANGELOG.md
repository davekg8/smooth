# Changes

What is under a version here becomes the text of its release, and what the program shows before it updates. So it is written for
those who use Smooth: what they will notice, in plain words.

## 0.10.0

This brings in what is new in version 0.5.0 of [Smooth](https://github.com/fursonek/smooth/releases/tag/v0.5.0), made by its author and those who joined in.

### New

- Icons of programs in the background can be pinned to the bar. Choose "Pin icons" in quick settings, or go to *Settings → Bar → Tray icons*.
- With a bar on every screen, each can show only the apps that have a window there. It is "Open apps" under *Settings → Bar*.
- Panels can float beside the bar, so nothing on it moves when they open. Turn on "Floating panels" under *Settings → Bar*.
- The preview of a player has buttons for previous, pause and next, and they reach that player and no other.
- The volume of each app is one click away: the arrow next to the volume in quick settings.
- The size of the app icons on the bar can be chosen, from 16 to 32 pixels.
- A middle click can close an app instead of opening a new window. There is a switch for it under *Settings → Bar*.
- The disk island can show how busy the disk is instead of the free space.
- The accent can be the one of Windows.

### Better

- Changing a colour or a size no longer takes you back to the top of the settings.
- SourceTree and other programs that show their progress on the taskbar no longer crash at their start.
- Menus of icons in the background are no longer covered by the bar.
- Two updates right after each other no longer get in each other's way.

## 0.9.0

### New

- Claude can work on your PC: open programs, click, type, scroll and arrange windows. Download it under *Settings → Chat → Work on this PC*, then press
  *Work on this PC* above the field in the chat and say what to do. It is off again each time Smooth starts.
- The pill shows what Claude is doing. Escape stops it at once.
- Claude asks before it sends, deletes, buys or installs something. Smooth asks by itself before Enter in a messenger, Ctrl+Enter, and Delete in a folder.
- Terminals, the Run dialog, the registry editor and direct access to files are blocked. This stops the plain ways, not every way, so stay nearby.
- While it works, pictures of your whole screen go to Anthropic, and it uses much more of your limits than the chat does.

## 0.8.0

### New

- Speak to the assistant: hold the right Ctrl key, talk, let go, and the words are in the chat for you to read before you send them. They can also
  be sent at once, and the key can be another one. Switch it on under *Settings → Chat → Voice*, which downloads about 500 MB once. Your voice is
  understood on your PC and never leaves it.
- Ask about a screenshot: point at it in the pill, or pick a picture in Win+V, and press the chat button. The picture goes along with your question.
- Conversations are kept on your PC. The clock at the top of the chat lists them, to go on with or to delete. *Settings → Chat* can switch that off.
- What you have done with copied texts can use a model of its own, a faster one for example.

## 0.7.0

### New

- Smooth speaks French. It does so by itself on a French Windows; otherwise choose it under *Settings → General → Language*. To-dos and events
  understand it too: “Réunion vendredi à 15h30”.
- Choose the model that answers, next to Claude and Gemini in the chat or under *Settings → Chat*. The conversation goes on with the new one.
- In what you copied (Win+V), a text can be corrected, translated, summed up or explained by the assistant. Read what comes back, then press Enter
  to paste it where you were writing. Nothing is sent unless you press one of these buttons.

## 0.6.0

### New

- Islands can live at the left and right edge of the screen as well as in the middle. Drag one there, or choose its place under
  *Settings → Bar → Where they are*. What was in the middle stays in the middle until you move it.

## 0.5.0

### New

- A chat with Claude or Gemini, in the glass of the pill. It answers with your own account through Claude Code or Google Antigravity, so
  there is no key to enter. *Settings → Chat* chooses who answers, installs what is missing and signs in.
- Type a question in Start and press Enter: it goes to the chat. A word or two still opens apps, files and the web.
- Updates now come from this fork, davekg8/smooth.

## 0.4.1

### Fixed

- Maximized windows end where the bar begins. The space for the bar was not kept before, so it covered their edge.
- Pinned programs like Steam and Proton VPN have their icon back, and open with a click.
- Icons of programs in the background stay in the list. Some of them, Proton VPN for one, were gone after a moment.
- Windows of programs that run as administrator come back when you click them on the bar.
- Pins keep the order they have on the Windows taskbar, also when some of the programs are open already.
- Smooth no longer closes right after its start on some versions of Windows when there are a few notifications.
- The bar no longer waits for the Windows taskbar to answer. That could make it hang, most of all on older versions of Windows 11.
- Events that repeat every month show all their dates, and "the second Tuesday" or "the last working day" are understood.

### Better

- Win+B goes to the icons of programs in the background. The arrow keys move between them, and Shift+F10 or the menu key opens their
  menu.

Most of this comes from people who found the cause or sent the fix. Thank you @sakazux, @sh-ayu, @pyrosensei, @pabloescobar-reborn,
@sivasaiboggu and @MortezaFp!

## 0.4.0

### New

- Win+V opens what you copied: texts, links, colours, files, and pictures large enough to see. Type to search, and Enter puts it
  right where you were typing. What you need often can be kept for good.
- A screenshot flies into the pill and waits there for a few seconds. Drag it into a chat or a folder, or point at it for a closer
  look and draw on it. It goes away by itself and stays in the list. If you would rather not see it, there is a switch under
  *Settings → Notifications*.
- Everything in the list can be dragged out into any program.

### Better

- The bar no longer comes out over a game or a video in full screen when the pointer gets to the edge of the screen.

## 0.3.1

### Better

- A program started from Start, from search or from the bar has the keyboard at once. Before, you often had to click into it first,
  most of all with browsers.

## 0.3.0

### New

- The menu of an app in Start and in search opens the location of its file, and uninstalls it after a question. Apps from the Store
  also have a way to their settings there.
- The menu of an app on the bar opens the location of its file too.

### Better

- Menus over a panel are frosted, so that the text under them no longer shines through.

## 0.2.0

The first version to download, and the first that can replace itself with the next one.

### New

- Smooth looks for new versions. The pill says when there is one, a click shows what is new, and one more click brings it. If the
  new version does not start, the old one takes its place again.
- Windows can be moved by dragging their preview out of the bar, also to another screen.
- The agents of T3 Code can speak up in the pill when they need an answer. It is off until you switch it on under Notifications.
- Apps found by searching can be pinned to Start.

### Better

- Alt+Tab lays windows out wider than tall, so two or three of them are next to each other.
- A bar that hides comes back faster, and spreads out from where the pointer is.
- AI limits take less room: small rings on the bar, everything else after a click.
