"""Makes assets/symbols.txt from Unicode's own lists: every emoji and the signs around them, with their names and
words in Turkish and English.  python tools/symbols.py FOLDER, where FOLDER holds tr.json and en.json
(cldr-json, cldr-annotations-full) and emoji-test.txt (unicode.org/Public/emoji/latest)."""
import json, pathlib, re, sys
d = pathlib.Path(sys.argv[1])
words = {l: json.load(open(d / f"{l}.json", encoding="utf-8"))["annotations"]["annotations"] for l in ("tr", "en")}
plain = lambda s: s.replace("️", "")
for l in words: words[l] = {plain(k): v for k, v in words[l].items()}
NEWEST = 15.1  # later ones have no picture in the font of Windows yet
out, seen, group = [], set(), ""
def line(ch, english):
    parts = []
    for l in ("tr", "en"):
        w = words[l].get(plain(ch), {})
        name = (w.get("tts") or [english])[0]
        more = [x for x in w.get("default", []) if x != name]
        parts.append(name + ("|" + " ".join(dict.fromkeys(" ".join(more).split())) if more else ""))
    return "\t".join([ch, *parts])
for row in open(d / "emoji-test.txt", encoding="utf-8"):
    if row.startswith("# group:"): group = row.split(":")[1].strip()
    m = re.match(r"([0-9A-F ]+?)\s*; fully-qualified\s*# \S+ E([\d.]+) (.+)", row)
    if not m or float(m[2]) > NEWEST or group == "Component": continue
    ch = "".join(chr(int(c, 16)) for c in m[1].split())
    # One of each: the skin tones are left out.
    if any(0x1F3FB <= ord(c) <= 0x1F3FF for c in ch): continue
    seen.add(plain(ch)); out.append(line(ch, m[3]))
emoji = len(out)
for ch, w in words["en"].items():
    if len(ch) != 1 or ch in seen or ch.isalnum() or ord(ch) < 0xA1 or ord(ch) > 0x2FFF and ord(ch) < 0x1F000 or "tts" not in w: continue
    out.append(line(ch, w["tts"][0]))
pathlib.Path("assets/symbols.txt").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
print(emoji, "emoji,", len(out) - emoji, "signs")
