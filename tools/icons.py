"""Writes crates/gfx/src/icons.rs: the names we use from the Phosphor icon font and their places in it.
Run after adding a name (needs the package fonttools):  python tools/icons.py"""
from fontTools.ttLib import TTFont
NAMES = """robot chat-circle-text chart-bar git-branch github-logo apple-logo app-window arrow-clockwise arrow-counter-clockwise arrow-left arrow-right arrow-up-right arrows-out-simple arrow-bend-down-left
bell bell-slash bluetooth battery-charging browser browsers broom calculator calendar-blank calendar-dots camera caret-down caret-left caret-right caret-up
caret-up-down chat-circle check check-circle circle circle-half clipboard clipboard-text clock clock-countdown cloud cloud-fog cloud-lightning cloud-moon cloud-rain cloud-snow cloud-sun
command copy cpu cube currency-circle-dollar desktop desktop-tower device-mobile dots-three dots-nine download-simple drop eject envelope-simple eye eyedropper eye-slash
file file-audio file-doc file-image file-pdf file-text file-video file-zip folder folder-open folder-simple
game-controller gauge gear gear-six globe globe-simple graphics-card hard-drive hard-drives headphones headset hourglass-medium house image image-square info
keyboard key laptop leaf lightning link list list-checks lock lock-simple magnifying-glass memory microphone microphone-slash minus minus-circle monitor monitor-play moon moon-stars mouse
music-note music-notes note-pencil notification palette paper-plane-tilt paperclip pause pencil-simple phone phone-call play play-pause plug plugs plugs-connected plus plus-circle power presentation-chart prohibit push-pin push-pin-slash
map-pin question rocket-launch screencast screwdriver selection shield shield-check sidebar-simple sign-out skip-back skip-forward sliders sliders-horizontal snowflake sparkle speaker-high speaker-low speaker-none speaker-simple-high speaker-simple-low speaker-simple-none speaker-simple-slash speaker-slash
square squares-four stack star stop stopwatch sun sun-dim sun-horizon text-aa text-t thermometer thermometer-simple timer toggle-right translate trash tray tray-arrow-down
usb user user-circle video-camera video-camera-slash warning warning-circle wave-sine waveform wifi-high wifi-low wifi-medium wifi-none wifi-slash wifi-x wind windows-logo wrench x x-circle
network network-slash ethernet arrows-clockwise arrow-square-out app-store-logo hand-tap corners-out frame-corners rows columns grid-four numpad smiley math-operations ruler percent hash at link-simple floppy-disk lightbulb sun-dim fan cards
highlighter number-circle-one scan qr-code crop record magic-wand layout grid-nine briefcase coffee bed calendar-check bell-z bell-ringing alarm hourglass video hand cursor cursor-click tabs note shapes paint-brush images
square-half square-split-horizontal square-split-vertical squares-four arrows-out-cardinal arrows-in-simple arrows-out printer export upload-simple clock-counter-clockwise flag heart smiley-wink cat pizza airplane car soccer-ball bowl-food users tag
hash-straight currency-dollar function arrow-line-down arrow-line-right funnel swap wifi-medium shield-star app-window list-magnifying-glass file-code terminal-window terminal intersect magnet resize rectangle circles-four dots-six-vertical link-break broadcast""".split()
font = TTFont("assets/fonts/Phosphor.ttf")
letters = {g: chr(c) for c, g in font.getBestCmap().items()}
# The font writes an icon where its name is typed: a ligature for each.
at = {"x": "e4f6"} # a single letter stays a letter
for lookup in font["GSUB"].table.LookupList.Lookup:
    for t in lookup.SubTable:
        for first, all in getattr(getattr(t, "ExtSubTable", t), "ligatures", {}).items():
            for l in all: at["".join(letters.get(g, "?") for g in [first] + l.Component)] = f"{ord(letters[l.LigGlyph]):x}"
missing = [n for n in NAMES if n not in at]
if missing: print("not in the font:", " ".join(missing))
with open("crates/gfx/src/icons.rs", "w", encoding="utf-8", newline="\n") as f:
    f.write("//! Made by tools/icons.py from the Phosphor icon font. Do not edit.\n#[allow(dead_code)]\npub mod icon {\n")
    for n in sorted(set(NAMES)):
        if n in at: f.write(f"    pub const {n.upper().replace('-', '_')}: char = '\\u{{{at[n]}}}';\n")
    f.write("\n    /// All of them by name.\n    pub const ALL: &[(&str, char)] = &[" + ", ".join(f'("{n.upper().replace("-", "_")}", {n.upper().replace("-", "_")})' for n in sorted(set(NAMES)) if n in at) + "];\n")
    f.write("}\n")
