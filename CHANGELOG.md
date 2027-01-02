# Changelog

## v27.01 - 2027-01-02

- Update looking for new versions, no longer automatic: **Check for Updates**, at the bottom
  of the settings, looks for one and installs it.
- Add the logo of Koi above the progress bar while an update is downloaded and installed.
- Add `reef.toml`, which describes Koi to Reef and can be built with `reef build`.
- Update the toggles, sliders, color picker, icons and tooltips to be those of Reef, and
  `reef-build` to compile the interface.
- Update the installation to use `reef-core`, shared with the other apps.
- Update the updates to use `reef-core`, shared with the other apps.
- Add installing a downloaded Koi in `%NB6_HOME%\bin`, by default `.nb6` in the user
  folder, on its first start: it is added to the `PATH`, opened from there, and the
  download is removed.

## v27.01 - 2027-01-01

- Add the GitHub Dark, GitHub Dark Dimmed, GitHub Light Dimmed and GitHub Light color themes.
- Add color themes, such as Catppuccin, Nord or Tokyo Night, and your own from the
  `themes` folder, chosen in Appearance or stepped through in the command palette.
- Fix the title bar losing the color of the theme when the window is shown again.
- Fix a stray </think> showing in some replies.
- Fix Koi saying that it will look at your calendar without looking: asking about events now
  goes to agent mode, and an answer that only announces a check is asked to carry it out.
- Fix Koi getting the weekdays and dates of the calendar wrong: it now reads the next events
  first, each with its weekday and how many days are left.
- Fix the git suggestions running programs named in the settings of a repository.
- Update acting without asking to still ask before writing files, saving memories or using the
  network once Koi has read external content.
- Fix reading a network path contacting another computer, which could receive the Windows
  credentials of the user.
- Add asking Koi in the chat for a saved password or user name: a card asks for the master
  password and another offers them to copy, without the model ever seeing them.
- Add events to Koi, with start and end, place, repetition and alert, kept apart from tasks
  and reminders.
- Add a calendar to Home, in place of the tasks page, with the month, what happens each day
  (events, tasks, reminders and routines), the tasks without a date and a form to add and edit.
- Add creating, listing and deleting events from the chat, which can be undone.
- Add skipping a single repetition of an event, from the calendar or the chat.
- Update the READMEs with the calendar.
- Update what you ask Koi to remember to be kept as a note in its own words, which tells
  whom it is about, instead of your message as it was.
- Add repeating events every so many days, weeks, months or years.
- Fix events from 00:00 to 23:59 being kept with those times instead of all day, which
  announced them the night before. Those already saved are corrected.
- Update the chat history to keep its rows clean: holding `Shift` offers organizing, which
  pins, renames or deletes several chats at once, with undo.
- Add asking which repositories of the computer have changes to commit, push or pull, when
  Oxide is installed.
- Add the core of Kura, a password vault kept encrypted on this computer.
- Add the Kura panel, opened from a button of the prompt box, to keep, search, copy and
  generate passwords without any model.
- Update Kura to keep the passwords in a single encrypted file, `.koi/db/vault.kura`, moving
  there the vault of the Kura application.
- Add Kura settings with the change of the master password.
- Add to the Kura panel importing the CSV of a browser, unlocking with Windows Hello and
  deleting all passwords or the whole vault.
- Update Koi to leave its window out of screen captures while the Kura panel is up, and to
  refuse looking at the screen, reading the clipboard and running commands while the vault is
  in use.
- Add the Spanish, French, Japanese and Chinese texts of the Kura panel.
- Update the command palette with a more compact list that fades and slides in and out.
- Add a Summary tab to Home with what is due today and the repositories of your chats, with
  a button to commit or push each one.
- Add to the Summary tab the activity of the last 7 days, read from the log of tool calls,
  leaving out the password vault. Each panel can be closed.
- Add asking in the chat what Koi did over the last days, which answers with figures and
  charts from the same log and the repositories of the Summary tab.
- Fix the counts of files and commits reading "1 files" and "1 commits".
- Update the panel of the sidebar to be wider.
- Fix the square frame around the rounded tooltips.
- Add tooltips to the buttons that show only an icon, with their keyboard shortcut.
- Add installing a new release from inside Koi: it downloads it, replaces itself and starts again.
- Update the card of a new release to slide out of the prompt box.
- Add reading spreadsheets of Excel and OpenDocument, attached or from the working folder.
- Fix accented letters lost when reading CSV files saved by Excel.
- Fix the notice of a newer release missing a new build published under the same version.
- Add **Let Koi do it** to routines: when due, Koi carries out the request in a new chat with
  the usual permissions, once the window is free, and notifies when it starts, asks or ends.
- Fix texts of the routines page shown in English in the other languages.
- Add pinning chats, which stay at the top of the history.
- Add `Ctrl+F` to find in the chat on screen, without regard to case or accents.
- Update the permission card, the card of questions and the offer to commit or push to slide
  out of the prompt box when they appear. In the mini window, the cards of permission and
  questions do the same.
- Add a notice of a newer release of Koi, with a button that opens its download page. It is
  looked for on GitHub when Koi opens and once a day, which a switch in the settings turns
  off.
- Update the card of changed files to leave more space between it and the reply.
- Add a tool that moves and renames files of the working folder without replacing others,
  which can be undone.
- Add **Replace selection** to the mini window: after asking about a selected text with
  `Ctrl+Alt+K`, it pastes the reply over it in its application.
- Add fixing the spelling and grammar to the questions suggested about a selected text, and
  answer it, like rewriting or translating, with only the resulting text.
- Add a button that renames a chat in the history and, while `Shift` is held over the chat,
  one that slides in before its name and asks the model for another.
- Add a history to the prompt box and the field of the mini window: while `Tab` is held, `Up`
  and `Down` browse the last 25 messages you sent in the chat and `Right` puts the one shown in
  the field.
- Update the field of the mini window to wrap long messages and grow in height with them. It
  follows the `Send with Ctrl + Enter` setting, like the prompt box.
- Update the fun facts switch to a `Header` setting that shows on an empty chat a greeting,
  a fun fact or nothing. The greeting uses your name or nickname, follows the time of day and
  wishes you a happy New Year, Christmas and Halloween on their dates.
- Update the version of Koi to `v27.01`.
- Update the audio of the voices 01, 02 and 04.
- Add holding `Shift` to talk in the live mode, as an option of the voice settings: the
  microphone is only open while the key is held, and letting go of it sends what was said.

## v26.12 - 2026-12-31

- Update the mini window to drop its small koi, leaving the koi in the main window. Going
  back to Koi fades the mini window out and the main one in, where the koi comes up to the
  surface.
- Update the player to arrange its cover, names and buttons like the prompt box does, in rows of
  three zones: while `Alt` is held they dance, slide to make room for the dragged one, and the
  card grows or shrinks with its rows. Places chosen before in the player go back to the default.
- Fix the label of the switch that offers to commit, which also showed the one of Fish memory.
- Add settings to free video memory: how long an unused model stays loaded, and unloading
  the models when a game or another application fills the screen.
- Add routines that notify when Koi starts, when a download arrives or when the disk runs low
  on space, besides those of a time.
- Add `Ctrl+Alt+K` to ask about the text selected in any application, and `Ctrl+Alt+S` to ask
  about a part of the screen, both in the mini window.
- Add tools to read and write the clipboard, change the volume and the dark mode of Windows,
  open the settings of Do Not Disturb, and list and close programs.
- Add reading PDF and Word (`.docx`) documents, both attached to a message and from the working
  folder.
- Add command line options to send a message (`--ask`), start a new chat (`--new`), open the
  live mode (`--live`), and show the help or the version, also to a Koi that is already open.
- Update the koi to start small and grow or shrink with the number of saved chats, up to 200,
  in place of its size slider.
- Add a name or nickname for Koi to call you by, asked while the first start installs and
  kept in the settings.
- Fix the live mode and dictation taking minutes to answer: Whisper was being compiled without
  optimizations.
- Update the replies to appear once they are complete, growing into place, instead of being
  written on screen as they arrive.
- Fix a reply showing up and vanishing at once when Koi dropped it to ask for it again.
- Update the context ring to fill up while the reply is generated, not only when it ends.
- Add three **profiles** to the settings, each keeping the layout, the look, the koi and the
  commands, to load, save and delete at any time.
- Fix icons stopping halfway through their movement when pointed at again before it ended.
- Add **Fish memory**, an optional setting that lets Koi remember the other chats had in the
  same folder. Chats saved before it count in the home folder until they are continued elsewhere.
- Fix the widgets of the prompt box going back to their places while one was dragged among them
  with `Alt` held, instead of keeping room for it.
- Update the theme setting to a slider of five levels, from light to the pure black of OLED
  screens, with a switch to follow Windows. The accent color stays the same in all of them.
- Update the attach button to show its plus sign inside a rounded square.
- Add `F11` to switch the window to full screen and back.
- Add **Allow isolated** to the approval of a command, which runs it in the sandbox of Pangolin:
  without network and with access to the working folder only.
- Add speaking on any computer: CosyVoice also runs on NVIDIA RTX cards, and Kokoro speaks on
  the processor of the others, which download about 350 MB instead of the CosyVoice model.
- Fix `koi.exe` being built for the processor of the machine that compiled it, which closed it
  on processors without AVX-512. Whisper is now built for AVX2.
- Add the logo for a moment when Koi opens, fading into the application.
- Add the README in French, Japanese and Simplified Chinese.
- Add French, Japanese and Simplified Chinese to the interface, marked as machine translations,
  and recognize Japanese and Chinese punctuation in what is written.
- Fix a newer `koi.exe` keeping the voice folder and libraries of the version that installed them.
- Update the build to include the Visual C++ runtime in `koi.exe`, so nothing has to be
  installed before it runs.
- Add to the first start a choice of folders for Ollama, its models and the voice, and the
  installation of the voice environment on the graphics card it is built for.
- Add the installation of Python, the environment of the voice and the voice folder, which now
  travels inside the executable.
- Add a first start screen with the logo that installs Ollama if it is missing, lets you choose
  the models to download, with `qwen3.5:4b` and `qwen3.5:9b` already chosen, and downloads the
  voice models.
- Add the download and silent installation of Ollama, and a catalog of models with tools that
  Koi can pull through it.
- Add the same movements to the sidebar, the text buttons, pills, checkboxes and dropdowns.
- Add a small movement to each icon button when pointed at: it grows, hops, turns, shakes or
  leans, and shrinks a little while pressed.
- Add dragging the sidebar to any edge of the window, and the theme and history buttons out of
  it, with each panel coming out from its button; every change of place is animated.
- Fix a dragged widget sometimes being dropped in the wrong place.
- Add sliding widgets and the live mode button into place when they are dropped.
- Add a wiggle to the widgets while they are arranged.
- Update arranging the widgets inside the prompt box: its rows have a left, a center and a
  right zone, the others slide out of the way while one is dragged, the text can be dragged to
  any row, and empty rows are hidden.
- Fix the agent ending its turn by saying it will fix a failed command without doing it: it
  is asked once to call the tool.
- Add coloring the mentions of existing files in the accent color in the prompt box.
- Fix files being suggested only for a mention written at the end of the message.
- Update the agent to make up to 40 model requests in one turn instead of 16, enough to
  compile and fix code several times.
- Add mentioning files with `@` in the prompt box: any file of the working folder is suggested
  as its name is typed, and those mentioned are attached to the message.
- Fix the agent giving up halfway through a task when the model says nothing after a tool: it
  is asked once to go on with its tools still at hand.
- Fix long command output losing its end, where errors are: the middle is cut instead.
- Update commands to run for up to 10 minutes instead of 1, enough to build a project.
- Fix only the beginning of long files being read: they are now read in parts, from any line.
- Update searching files to give every matching line instead of the first one of each file,
  skipping the `target` and `node_modules` folders.
- Update the mini window: it is moved only by a new grip beside the field, and clicks around
  the koi reach what is behind.
- Add an incognito chat button beside the permissions and dictation ones, movable like the
  others: its chats are not saved, nothing is remembered in them and their tools are not
  recorded in the audit log.
- Fix links being opened in the browser when asked to summarize them, and Koi saying that a
  page it had opened could not be opened.
- Fix opening web pages: an address is opened in the default browser.
- Add reading YouTube videos: a link to one gives its title, channel, description and
  subtitles.
- Add a tool that tells the version of Windows, the hardware, the free memory and the space
  of the disks, instead of writing PowerShell commands for it.
- Fix the conversation model saying it did something it had not: requests about tasks,
  reminders, routines and links go to the agent, and a reply that claims an action is redone
  by it.
- Fix training examples that repeated the messages copied by a fork or showed the output of
  a command as a reply.
- Add a command to export the saved chats as examples to train the conversation model.
- Add an animation on opening a saved chat: its messages come up from the bottom while the
  prompt box goes down.
- Fix passages of books: words are found whatever their accents and punctuation, the contents
  are skipped, long pages are read whole, paragraphs of web pages are no longer broken and the
  end of a text can be asked for.
- Fix the agent trying again and again to read something that fails.
- Add the time and buttons to copy your messages and to fork the chat from any message,
  yours or a reply.
- Fix passages not being copied when the model asks for them under the name of the tool that
  reads pages, and books being looked for only among the files.
- Update the conversation model to answer with less randomness.
- Update the steps of the tools to fold into one line that opens when pressed, and the
  working indicator to show what each step runs and how many are done.
- Add copying a page or passage of a book or long text straight into the chat, exactly as in
  the source and without the model writing it again.
- Add turning your own commands into buttons of the prompt box, moved and resized like the
  others while Alt is held.
- Add choosing the width of the prompt box and of the conversation in the settings.
- Add taking over shortcuts of Windows with the mini window one, such as Win + X or Win + C,
  while keeping the ones that switch windows, lock or edit text.
- Add choosing in the settings the shortcut of the mini window, sending with Ctrl + Enter and
  the text of the empty prompt box.
- Add sliders for the roundness of the corners and the spacing of the interface, and a switch
  for the fun facts.
- Add placing the buttons and pills above or below the text inside the prompt box, by dragging
  them there while Alt is held.
- Fix the model lists of the settings offering only the chosen models instead of every installed
  one that can call tools.
- Fix the mini window leaving the screen, which now stops at its edges and above the taskbar.
- Update carrying and throwing the koi, which now hangs from the part that was grabbed and
  swings with its own momentum.
- Fix parts of the koi leaving the window while it swims, is carried or is thrown.
- Add carrying and throwing the koi with the mouse, bouncing off the edges of the window, and
  making it dart away with a click.
- Add choosing whether the koi swims on top of the interface, now by default, or underneath.
- Add a dynamic mode in which the koi comes up to the surface after 45 seconds without
  activity and dives back on the next one.
- Update the fun fact to stay while typing and to fade out when the first message appears.
- Add choosing the font and size of the fun facts in the settings.
- Fix the live mode closing Koi on processors without AVX-512, by building Whisper for AVX2
  instead of for the processor of the computer that builds it.
- Add a confirmation with the warning sound of Windows before skipping the download of the
  speech models.
- Add `develop.py`, which installs the missing tools, pulls the models, prepares the voice and
  builds and runs Koi from its sources.
- Add a screen on the first start that downloads the speech models of the live mode and of
  reading aloud, showing the progress.
- Add a fun fact above the prompt box of an empty chat, also taken from `.koi/facts.txt`.
- Add choosing the font and size of the text and of code in the settings, with the fonts
  dropped in `.koi/fonts`.
- Add a moon button at the top right that switches between light and dark mode.
- Add choosing light, dark or the mode of Windows in the settings, which fades the whole window
  from one to the other.
- Fix replies failing when the model says nothing after using a tool.
- Add playing songs, albums, artists and playlists in Spotify when asked for by name.
- Update playing music to use the Spotify Web API, with an account connected in the
  settings, so that the window of Spotify no longer comes up.
- Fix messages being cut off by a band around the player, which now show behind it.
- Fix replies failing when the model writes a tool call that cannot be read.
- Fix charts shown as code when they have a caption line or series written as ranges.
- Update the player to come up from behind the prompt box, with a cover and buttons that can be moved and resized.
- Update the player to follow Spotify only.
- Update the waves of the talking koi to rings around it, like those of the live mode.
- Fix the delay of the player controls in showing what was pressed.
- Add a button that summarizes the chat when its context is running low.
- Fix silent empty replies and long tool results overflowing a small context.
- Add summarizing the earlier messages of a chat when it nears the context size.
- Add choosing the context size on a slider limited by what the models admit.
- Update the panel of the sidebar to be wider.
- Add checkboxes of widgets that start checked.
- Fix widgets shown as code when a result uses one above it.
- Update the texts and recognized words of other languages to come from the translation
  catalog, leaving only English in the code.
- Add widgets drawn inside replies, with sliders, checkboxes, computed results and a button
  that sends the values back.
- Add searching the settings.
- Add choosing the conversation model and the agent model in the settings, among the
  installed ones that can use tools.
- Fix Koi reasoning in circles when asked to delete a file, with a tool that deletes it and
  keeps a copy to undo it.
- Update the indicator of a reply on its way to leave out the text of the reasoning.
- Add editing the latest message, which returns to the prompt box with its attachments.
- Add undoing the deletion of a chat from the history.
- Add reading public web pages, asking first once Koi has read external content.
- Add editing part of a file without rewriting all of it.
- Update the attach and dictation icons to a larger size.
- Add an enlarged view of the attached pictures, which grows from the preview that is pressed.
- Update the live mode to replace voice notes, and open it by saying "Koi".
- Add cutting Koi short in the live mode by speaking over it.
- Update the live mode to answer sooner, ending a turn by what was said and loading the models when it starts.
- Update the release script from `release.bat` to `release.py`.
- Add what is said in the live mode to the chat and its history, and let it use tools with their permissions.
- Update the live mode to a single animated button that can be arranged, fading in and out, and closed with Esc.
- Add a first live mode, a spoken conversation that is not written in the chat, on the button that recorded voice notes.
- Update the folder pill to hold the git branch, whose name slides up on hover, in place of the branch pill.
- Add previews of the attached and pasted pictures, in the prompt box and in the sent message.
- Update the context pill to show only the percentage.
- Fix the pills turning see-through under the mouse.

## v26.12 - 2026-12-29

- Add a card under each reply with the files that Koi created, edited and deleted, and their changed lines.
- Add a spinner with the current step, the time spent and the latest reasoning while a reply is on its way, in place of the reasoning notice.
- Add the time of each reply and how long it took, next to its buttons.
- Add the prompt box in the middle of an empty chat, which slides to its place with the first message.
- Update the koi to keep its full color behind the messages, and make the reply bubbles opaque.
- Add whiskers and eyes to the koi, each with its own slider that can also remove them.
- Add middle fins, a fin on the back and a veiled tail to the koi, with see-through fins and their rays.
- Fix the empty space below long replies, taken up by the hidden text that their copy button uses.
- Fix the chat sliding up while a reply longer than the window arrives.
- Add the lines where an SQL statement fails to its error.
- When an answer has SQL that Koi did not run itself, run it afterwards and show its real result below.
- Add the real result of each SQL query to the chat, apart from what the model says about it.
- Update the instructions so that Koi runs SQL queries before reporting their results.
- Add a tool that runs SQL in a temporary database, so that query results are not guessed.
- Add tables drawn as tables inside replies, with a button to copy them.
- Fix quotes showing in some labels of flowchart links.
- Fix labels overlapping the boxes of flowcharts that flow to the right.
- Fix follow-up questions about an exercise going to the small model.
- Add a notice while the large model reasons before answering.
- Fix hard exercises leaving the large model reasoning without ever answering.
- Update `release.bat` to run from any folder on any PC with the repository.
- Add keeping attached pictures for the whole chat, also when it is reopened or retried.
- Fix attached pictures being lost after the first tool call.
- Fix exercises written with accents going to the small model.
- Fix Koi searching the web when asked to draw a chart or a diagram.
- Add sliders that move and animate the parameters of a function chart.
- Add bar, line and function charts drawn inside replies.
- Update calculations to be worked out with less randomness.
- Add flowcharts drawn inside replies.
- Add a stop button with a progress ring while a reply is read aloud.
- Add readable maths formulas in replies, instead of raw TeX.
- Update automatic mode to send calculations and proofs to the large model.
- Add a button to read a reply aloud. Koi no longer speaks on its own, so "Mute Koi" is gone.
- Update the large model to reason before answering, for better results in maths and multi-step requests.
- Add copying the whole chat, from the sidebar or the command palette.
- Add buttons to like or dislike a reply, saved with the chat.
- Add retrying the latest reply, from a button below it.
- Add a button to copy a reply, shown when the pointer is over it.
- Add your own commands, edited in the settings: call them with `/name`, from the command palette or with
  `Ctrl + 1` to `Ctrl + 9`.
- Add speech bubbles to the koi, with your own phrases if you want.
- Choose your koi in the settings: size, speed, chubbiness, fins, tail and spots on
  sliders from 1 to 100, and its way of swimming.
- Attach files and pictures by dropping them on the window or pasting them with `Ctrl + V`.
- Press the pill of the folder to choose another working folder.
- Add offers to commit and push your work: Koi writes the message once the changes have
  settled, or when you ask from the command palette. You can turn it off in the settings.
- Fix long tasks ending in an error: Koi takes up to 16 steps and, if they run out, tells
  you what it found.
- Ask Koi what fills your disk: it measures the free space and the largest folders without
  running commands.
- Fix the blank window when opening Koi after it started together with Windows.
- Fix the buttons not showing when you ask for options: such a request goes to agent mode,
  and options that a reply writes as a list get buttons too.
- Add questions with buttons: in agent mode Koi can ask you to choose between a few options,
  in both windows, and you can also write your own answer.
- Add your own instructions to the settings, under Replies: Koi keeps to them in every chat,
  up to 2000 characters.
- Add running PowerShell from the command palette: write `>` and a command. It runs in the
  folder of Koi without asking, and the chat keeps its output to ask about it.
- Add syntax highlighting to the code blocks of the replies, with syntect, in the accent color
  and the grays of the theme.
- Update the settings to group them as General, Replies, Permissions, Voice, Appearance and
  Accessibility.
- Add searching the history by title or by what was said, without regard to case or accents.
- Add format to the replies, in both windows: bold, italics, lists and inline code, with code
  blocks and tables in boxes that have a button to copy them. Links are shown with their
  address. Text is selected one stretch at a time, between code blocks.
- Add "Start with Windows" to the settings: Koi starts in the notification area when you sign
  in, so reminders, routines and Ctrl + Shift + K work without opening it. `koi --background`
  does the same by hand.
- Update the voice to hesitate and breathe in short replies too, and to laugh at *chuckles*
  or *risas*, but never when you or the reply talk about something serious.
- Update the messages to be as wide as the message box, and hold Alt to drag them to any of
  the three columns of the window.
- Fix Koi not always saving what you ask it to remember.
- Update routines to only show a notification at their time, without opening a chat or asking
  the model. "Run now" is now "Notify now".
- Fix Koi asking for confirmation or only promising instead of using its tools.
- Fix shutting down and restarting the PC, now or after a delay, and cancelling it.
- Add a row of 8 columns inside the message box: hold Alt to drop each widget in one of
  them. The text takes the widest free space, and the box widens when the widgets need it.
- Add asking Koi where you left off: it reads the git changes and recent files of a folder,
  your pending tasks and reminders and the latest chats, and says what to go on with. Outside a git repository it looks at the last project Koi was
  opened in, and lists no loose files.
- Add telling you where you left off by itself when you return to the computer after two
  hours, only if something is pending, without using tools. It can be switched off in the
  settings.
- Add "Where did I leave off?" to the command palette.
- Fix the audio meter and the elapsed time not showing while recording.

## v26.12 - 2026-12-28

- Add gold to the accent colors.
- Add a custom accent color, chosen with a color picker or from a palette of 8 rows and 16
  columns.
- Add a player for the song or video that any application is playing on Windows, with its
  cover, title, artist and album, and buttons to pause, skip and seek. It sits at the right,
  moves while Alt is held to any of the nine places inside each of the nine cells of the window, and shrinks to a strip when
  the sides are taken.
- Add Tasks, a subsection of Home for things to do with or without a due date, checked off by
  hand or by asking Koi.
- Add buttons to the notifications of reminders and tasks to accept, snooze 10 minutes, delay
  1 hour, 6 hours or 1 day, and mark as done. They work while Koi is running.
- Update every notification to show the logo of Koi.
- Update the sidebar to join Memories and Routines in a Home section, with one subsection for
  each.
- Add a security policy that asks to report vulnerabilities privately.
- Add a code of conduct.
- Update starting Koi while it is already running to show that one. `koi <folder>` with another
  folder replaces it, unless it is busy.
- Add an icon in the notification area: closing the window now leaves Koi running there, with
  its shortcut, reminders and routines. Its menu opens the window or the mini one and quits.
- Add the commands of the palette: chats, voice, the sections of the sidebar, zoom, settings,
  folders and more, searched in English or Spanish and shown with their shortcuts.
- Add a mini window with the koi over the other applications, opened and closed from anywhere
  with Ctrl + Shift + K, to ask, speak, approve and read the reply without the whole window.
- Add routines: requests that Koi carries out by itself at a time of the chosen days, in a new
  chat, asking for permission as usual. They are made in their own page of the sidebar or by
  asking Koi, run while Koi is open and notify when they start, ask or finish.
- Add Windows notifications for reminders, seen even while Koi is minimized.
- Add water ripples over the window where the mouse clicks or drags, which bounce off the
  edges and the prompt box, which stays clear inside. They can be switched off in the
  settings.
- Add a wake in the water behind the koi while it swims fast.
- Add moving the prompt box while Alt is held, to one of the nine cells of a dashed grid,
  saved in `.koi/json/layout.json`.
- Add moving the buttons and pills around or inside the prompt box while Alt is held, and
  switching them off with a click.
- Add enlarging and shrinking the prompt box, buttons and pills with the wheel while Alt is
  held.
- Update dragging so that the held widget follows the pointer until it is released.
- Fix enlarging the prompt box scaling only its width and text instead of the whole box.
- Add forking a chat that is running out of context: a new one starts at once with what was said,
  without the attached files or the results of tools. The earlier chat stays in the history.
- Update the context pill to show what the chat really takes of the model's context, as counted
  by Ollama and saved with the chat. From 80%, Koi proposes to continue in another chat.
- Add attaching text files and pictures to a message with the + button, shown as pills that
  remove them when pressed. A chat with attachments asks before running commands.
- Update the context ring to use the accent color.
- Add `koi <folder>`, such as `koi .`, to open Koi in a folder. Without one it opens in the home
  folder, and the file tools and commands work there instead of in `Documents\Koi`.
- Update the file search to skip hidden folders and those that start with a dot.
- Add the layout for working on files: a button to attach, pills with the folder, the branch
  and the used context, and a warning when the context runs low. Attaching, forking and measuring
  the context do not work yet.
- Add a contributing guide with how to report bugs, the code style and the commit format.
- Add a README with the features, the permissions, how to install Koi and its shortcuts.
- Update the listening for the name to take a small part of the processor: it uses two threads,
  examines only as much audio as it heard at once and no longer detects the language.
- Fix speech recognition being compiled without optimization in release builds, which made each
  transcription take several times longer. Run `cargo clean --release -p whisper-rs-sys` once.
- Update opening to remember installed programs and found folders in `.koi/json/apps.json`,
  refreshed at startup.
- Add opening programs, folders and files anywhere on the PC by their name, searching
  subfolders for them.
- Update the animation to stop while the window is minimized, and to draw every other frame
  while the koi rests in a window without the focus.
- Update the drawing of the koi to fade each path on its own, without redrawing a texture as
  large as the window in every frame.
- Add a look at the screen: Koi steps aside, takes one picture of the main screen and reads it
  with the local model. It always asks first, even when it acts without asking.
- Add a switch in the prompt box, and in the settings, between asking before Koi acts and
  acting at once. Commands still ask after Koi has read external content.
- Update the koi to swim around the window without stopping, with waves from its mouth while it
  talks, reported by the voice server.
- Update the logo to a single koi curled on itself, in the animation and in the icon.
- Add photos and videos on screen: Koi searches them, or takes them from its folder, shows
  them as cards and plays the videos inside the window with WebView2.
- Add a transition to a new chat: the messages slide down while the commas rise and turn twice.
- Add conversation and agent modes: `qwen3.5:4b` chats and hands over to `qwen3.5:9b` for
  tools, web searches and requests with several steps.
- Add Preferences to the settings: personality, tone, response length and mode, applied at once.
- Add Ctrl + H to open or close the History, and Ctrl + N to start a new chat.
- Add a New Chat button and a History section that keeps the chats, titled by the model.
- Update the logo to the shape of the icon, with the yin in a dim gray, and
  give the icon the lightened accent that the interface shows.
- Add an application icon for the window, the taskbar and the executable, drawn with
  the accent color of Windows each time it is compiled.
- Update the logo into a yin and yang ring, with an eye in each head.
- Add a language setting with English and Spanish, which changes the interface at once.
- Add barge-in: saying Koi, once enabled in the settings, silences it and listens, and the talk buttons stop the reply in progress.
- Add settings to mute Koi, use high contrast and have the controls and keys read aloud.
- Add a command palette on Ctrl + K, with no commands yet.
- Update the sidebar button icon to a panel outline.
- Add Ctrl + B to expand or collapse the sidebar, and Ctrl + B + 1 to 4 to open its sections.
- Update the versioning to `vyy.MM`, the year and month of the release.
- Add an About page with the version of Koi, its models and the details of the computer.
- Add a Memories page to create, edit and delete what Koi remembers.
- Update the danger zone icon to a trash can.
- Fix the leftovers of the former name: the initial of the assistant is now K, and old folders are no longer moved on start.
- Update the collapsed sidebar to a transparent background.
- Update the sidebar to a rail of icons that stays visible, with the chosen section in its own panel.
- Update the voice selector to a dropdown drawn with the colors of the application.
- Add a danger zone to the sidebar that deletes memories, logs or everything Koi keeps, after a confirmation.
- Add a sidebar that slides in from the menu button, with the voice, the accent color (Windows by default), and volume and gain sliders.
- Add voice, volume and gain preferences, which the voice server obeys once it is restarted.
- Fix the voice server not being found when Koi is installed, by reading it from `~/.koi/voice`.
- Update the voice server to stay running after Koi closes, so that later starts speak at once.
- Update the voice server to load in about 20 s with less memory, and to leave RAM while it is idle.
- Start the voice server with the application, without a console window.
- Update the shortcut that hides the conversation to Ctrl + Shift + C, keeping the prompt box, and draw the commas 15% smaller.
- Update the voice server to start speaking in about 0.6 s on a Radeon RX 9070 XT, with shorter first chunks, fewer flow steps and a warm-up.
- Add Ctrl + Alt + C to slide the chat away and leave only the commas, which now follow a perfect circle.
- Add two animated commas, centered and in the gray and accent colors, that show when Koi listens, thinks, replies, asks for permission, fails or reminds.
- Update the name from Rumbo to Koi, moving `~/.rum` to `~/.koi` and `Documents\Rumbo` to `Documents\Koi` on first start.
- Speak replies sentence by sentence through the voice server, falling silent on stop, a new message or a recording.
- Add a local voice server in `voice/`, with Fun-CosyVoice3 and four reference voices taken from Morgan.
- Update the interface, error messages and model instructions from Spanish to English.
- Fix the dictation icon, which was drawn with a stroke that was too heavy.

## v26.12 - 2026-12-27

- Add the chat core: conversation history and streamed replies from `qwen3.5:4b` through `ollama-rs`.
- Add the Slint chat window with a prompt field, a stop button, automatic scrolling and error messages.
- Add file and PowerShell tools limited to `Documents\Rumbo`, with permission rules, approval panel, backups before overwriting and a SQLite audit log.
- Start `ollama serve` in the background when the app opens and Ollama is not running.
- Update the window: maximized, larger text, a centered prompt box that grows with its text and holds the send button.
- Redesign the conversation with speech bubbles, the Inter font at 14px and the Windows accent color.
- Add persistent memory in `~/.rum/db/memory.sqlite3` with full-text search, reminders, and undo for file, memory and reminder changes.
- Keep the application data in `~/.rum`, split into `db`, `log` and `backups`.
- Add web search through DuckDuckGo, asking for approval before every search.
- Zoom the whole interface with Ctrl +, Ctrl - and Ctrl 0, remembered in `~/.rum/json/config.json`, and always open maximized.
- Remove the undo button and lift the prompt box away from the bottom edge.
- Add voice notes and dictation with a local Whisper model, a live audio meter and note playback.
- Redesign the permission prompt as a card with the action, the exact text to run and its own buttons.
