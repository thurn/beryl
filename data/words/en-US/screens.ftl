### The start, settings, gallery, testing and bug report screens.
###
### Rules for every file in this folder (the build script of vellum_messages reads them all):
### - Each message id is lowercase words joined by hyphens and starts with its area.
### - The English text is the old text, character for character. A comment directly above
###   a message cites the MTG Arena recording and time its wording comes from, or says it is
###   composed.
### - A count that changes a word uses a plural selector on the number: { $count -> ... }.
### - Mana and tap symbols are written as quoted text, { "{T}" }, so the output is unchanged.
### - A variable that the client adds when it formats is declared directly above the message
###   with "# client: picked, of"; the constructor takes every other variable.
### - An English fragment passed as a hole is a nested message with its own id, written
###   { other-message-id }. Lists and possessives come from the formatter's functions.
### - Text that is data (a card's name, a player's name) is a variable, never a message.

# Composed: the title of the main menu.
screen-vellum = Vellum

# Composed: the game setup page.
screen-single-player = Single Player

# Composed: the manual table directory.
screen-multiplayer = Multiplayer

# Composed: the accessible name and tooltip for the desktop exit button.
screen-quit-game = Quit Game

# Composed: the application information page.
screen-about = About

# Composed: the directory of utilities under About.
screen-developer-tools = Developer Tools

# Composed: headings in About.
screen-about-credits = Credits

# Composed.
screen-about-licenses = Licenses

# Composed: the project license identifier comes from the Cargo workspace.
screen-about-source = Vellum · { $license }

# Composed from the typeface notices in the bundled fonts and the download page.
screen-about-fonts = Cinzel, Crimson Pro, Open Sans, Tinos, LocaleNames, LocaleNames Latin and Noto Sans JP use the SIL Open Font License 1.1.

# Composed from the attribution supplied with the Mana font.
screen-about-symbols = Mana by Andrew Gioia uses the SIL Open Font License 1.1. The mana, tap and card type symbols are copyright Wizards of the Coast.

# Composed from the icon attribution on the download page.
screen-about-icons = Phosphor Icons · Copyright 2023 Phosphor Icons · MIT License

# Composed: the label of the gear button that opens the settings, and the settings sheet's title.
screen-settings = Settings

# Composed: the label of the button that closes a sheet.
screen-close = close

# Composed: the button and the title of the bug report.
screen-report-bug = Report bug

# Composed.
screen-undo = Undo

# Composed.
screen-log = Log

# Composed.
screen-concede = Concede

# Composed.
screen-choose-for-me = Choose for me

# Composed.
screen-concede-confirm = Confirm Concede

# Composed.
screen-on = On

# Composed.
screen-off = Off

# Composed.
screen-yes = Yes

# Composed.
screen-no = No

# Composed.
screen-back = Back

# HZqIS7wFshc 19:14 (Options menu) and 19:17 (Gameplay screen).
screen-tab-gameplay = Gameplay

# HZqIS7wFshc 19:14 (Options menu).
screen-tab-graphics = Graphics

# HZqIS7wFshc 19:14 (Options menu).
screen-tab-audio = Audio

# Composed.
screen-tab-input = Input

# Composed. These headings group the main menu settings.
screen-section-accessibility = Accessibility
screen-section-language-privacy = Language & Privacy

# Composed: the credits list, one author with their license.
screen-credit-heading = { $kinds }: { $author } { $license }

# Composed: the credits at the foot of the settings sheet.
screen-credit-line = { $kinds }: { $author } ({ $license })

# Composed.
screen-master = Master

# Composed.
screen-music = Music

# Composed.
screen-effects = Effects

# Composed.
screen-mute = Mute

# Composed.
screen-mute-in-background = Mute in background

# Composed.
screen-fps-limit = FPS Limit

# Composed.
screen-fps-display = Display

# Composed.
screen-fps-sixty = 60

# Composed.
screen-fps-thirty = 30

# Composed.
screen-full-screen = Full Screen

# Composed.
screen-window-fullscreen = Full screen

# Composed.
screen-window-windowed = Windowed

# Composed.
screen-font-scale = Font Scale

# Composed: a share of the display, or a text size, in percent.
screen-percent = { $percent }%

# Composed: a window's size in points.
screen-window-size = { $width } x { $height }

# Composed.
screen-reduce-motion = Reduce Motion

# Composed.
screen-motion-system = System

# Composed.
screen-colourblind-indicators = Colourblind indicators

# Composed.
screen-fps-monitor = FPS monitor

# Composed.
screen-quality-level = Quality Level

# Composed.
screen-quality-automatic = Automatic

# Composed.
screen-quality-baseline = Baseline

# Composed.
screen-quality-enhanced = Enhanced

# Composed.
screen-enhanced-unavailable = Enhanced unavailable

# Composed.
screen-resolution = Resolution

# HZqIS7wFshc 19:17 (Gameplay screen).
screen-auto-tap = Auto Tap

# HZqIS7wFshc 19:17 (Gameplay screen).
screen-auto-order-triggers = Auto Order Triggered Abilities

# HZqIS7wFshc 19:17 (Gameplay screen).
screen-auto-choose-replacements = Auto Choose Replacement Effects

# HZqIS7wFshc 19:17 (Gameplay screen, shortcuts table).
screen-full-control = Full Control

# Composed.
screen-send-crash-reports = Send crash reports

# Composed.
screen-send-gameplay-logs = Send gameplay logs

# Composed.
screen-language = Language

# Composed.
screen-language-english = English

# Composed: Japanese is named in English, because no bundled font has Japanese characters.
screen-language-japanese = Japanese

# Composed: a language is named in itself.
screen-language-french = Français

# Composed: a language is named in itself.
screen-language-italian = Italiano

# Composed: a language is named in itself.
screen-language-german = Deutsch

# Composed: a language is named in itself.
screen-language-spanish = Español

# Composed: the shortcut of the start screen's primary button.
screen-play = Play

# Composed.
screen-gallery = Gallery

# Composed.
screen-testing = Testing

# Composed.
screen-host-a-table = Host a table

# Composed.
screen-next-example = Next example

# Composed.
screen-previous-example = Previous example

# Composed.
screen-restart-example = Restart example

# Composed.
screen-new-game = New Game

# Composed.
screen-export-bug-reports = Export Bug Reports

# Composed.
screen-export-bug-reports-tip = Includes screenshots, replays, and logs

# Composed: the seed field's placeholder.
screen-random = random

# Composed.
screen-sound = Sound

# Composed.
screen-ai-effort = AI effort

# Composed: the disclosure for Seed and Fair deal.
screen-advanced = Advanced

# Composed.
screen-seed = Seed

# Composed: blank means random. The largest accepted seed is a 32-bit unsigned integer.
screen-invalid-seed = Enter a whole number from 0 to 4294967295, or leave blank.

# Composed.
screen-dealing = Dealing…

# Composed.
screen-start = Start

# Composed.
screen-concede-and-start = Concede & Start

# Composed.
screen-return-to-game = Return to Game

# Composed.
screen-fair-deal = Fair deal

# Composed.
screen-deck = Deck

# Composed: the label of the format choice.
screen-format = Format

# Composed: the format of fixed decklists between two players.
screen-constructed = Constructed

# Composed: the free-for-all format with a commander.
screen-commander = Commander

# Composed: the label of the opponent count of a Commander game.
screen-opponents = Opponents

# Composed: the legend over the player's deck dropdown.
screen-deck-legend = YOUR DECK

# Composed: the legend over the opponent's deck dropdown.
screen-opponent-deck-legend = OPPONENT'S DECK

# Composed: the deck dropdowns' choice of a deck the game's seed picks.
screen-random-deck = Random

# Composed: the subtitle under "New Game", the player's deck and then the opponent's.
screen-decks-versus = { $deck } vs. { $opponent }

# Composed.
screen-drag-to-select = Drag to select

# Composed: the bug report field's placeholder.
screen-what-went-wrong = What went wrong?

# Composed: the line under the bug report's description field.
screen-bug-sends = Sends this report to Vellum's developer.

# Composed.
screen-saving = Saving…

# Composed.
screen-submit = Submit

# Composed.
screen-saved = Saved

# Composed.
screen-ai-play = AI play

# Composed.
screen-whole-window = Whole window

# Composed.
screen-close-tool = Close

# Composed.
screen-no-examples = No examples

# Composed.
screen-them = Them

# Composed.
screen-find-a-card = Find a card

# Composed.
screen-scenarios = Scenarios
screen-previous-page = Previous page
screen-next-page = Next page

# Composed.
screen-stories = Stories

# Composed.
screen-play-a-card = Play a card

# Composed.
screen-playground = Playground

# Composed: an example's title, then its label where that says more.
screen-example-text = { $title } · { $label }

# Composed: the card, the example played now and where it is among the card's examples.
screen-example-caption = { $card } · { $example } ({ $number }/{ $count })

# Composed.
screen-no-stories = No stories available

# Composed.
screen-replay = Replay

# Composed: as the owner wrote it.
screen-analytics-title = Analytics

# Composed: as the owner wrote it.
screen-analytics-body = Is it ok if we collect anonymized crash reports and gameplay logs in order to help with debugging? You can change this at any time in the Settings.

### The Input tab's column and context headings and controller button names.

# Composed.
screen-input-keyboard = Keyboard
# Composed.
screen-input-controller = Controller
# Composed.
screen-input-cell = { $action } ({ $device })
# Composed.
screen-input-unbound = None
# Composed.
screen-input-reset = Reset
# Composed.
screen-input-press-key = Press a key
# Composed.
screen-input-press-button = Press a button
# Composed: shown when a captured key or button is already bound to another action in the same context.
screen-input-conflict = { $action } uses { $binding }. Press again to take it.
# Composed: the notice after a key or button was bound to an action.
screen-input-saved = Binding saved.
# Composed: the notice after a key or button was taken from the action `$action` for another.
screen-input-lost = { $action } lost its binding.
# Composed: the notice after the input bindings were restored to their defaults.
screen-input-reset-notice = Bindings reset.

# Composed.
screen-input-global = Global
# Composed.
screen-input-game = Game
# Composed.
screen-input-manual = Manual table
# Composed.
screen-input-sheet = Sheets
# Composed.
screen-input-lobby = Lobby
# Composed.
screen-input-start = Start screen
# Composed.
screen-input-testing = Testing

# Composed from the positions and names of Xbox controller buttons.
screen-pad-a = A
screen-pad-b = B
screen-pad-x = X
screen-pad-y = Y
screen-pad-left-shoulder = Left shoulder
screen-pad-right-shoulder = Right shoulder
screen-pad-left-trigger = Left trigger
screen-pad-right-trigger = Right trigger
screen-pad-menu = Menu
screen-pad-view = View
screen-pad-up = D-pad up
screen-pad-down = D-pad down
screen-pad-left = D-pad left
screen-pad-right = D-pad right
screen-pad-left-stick = Left stick
screen-pad-right-stick = Right stick

# Composed: beside a turning spinner in the corner of the start screen and the lobby while the app
# downloads a newer version of itself.
screen-updating = Updating

# Composed: in the corner of the start screen and the lobby for ten seconds after the app switched
# to a newer version of itself; the release number of that version.
screen-updated = Updated to v{ $serial }

# Composed: in the corner of the start screen and the lobby whenever no update notice shows there;
# the release number of the version that is running.
screen-version = v{ $serial }
