"""The common English words of the keyboard, the most written first:
    python -I apps/words/typing.py ggml-base-q5_1.bin words.tsv tokenizer.json > noxen-shell/src/core/typing-en.txt
The order is that of Whisper's own word pieces (MIT, OpenAI), which follows how
often each is said. Only those that are English words of FreeDict and whole
words of TinyCLIP's list too (MIT, wkcn) stay, so half words and names of other
languages go. typing-ar.txt is written by hand."""
import json, re, struct, sys

b = open(sys.argv[1], "rb"); b.read(48)
m, n = struct.unpack("<2i", b.read(8)); b.read(4 * m * n)
real = {l.split("\t")[0] for l in open(sys.argv[2], encoding="utf8")}
clip = {k[:-4]: v for k, v in json.load(open(sys.argv[3], encoding="utf8"))["model"]["vocab"].items() if k.endswith("</w>")}
no = set("fuck shit bitch ass dick porn sex nazi rape cock cunt slut whore nigga nigger faggot penis vagina".split())
out, seen = [], set()
for _ in range(struct.unpack("<i", b.read(4))[0]):
    l, = struct.unpack("<I", b.read(4)); t = b.read(l)
    try: t = t.decode()
    except UnicodeDecodeError: continue
    if not re.fullmatch(r" [A-Za-z][a-z]*", t): continue
    w = t[1:].lower()
    if len(w) < 2 or w in seen or w in no: continue
    ends = [w] + [w[:-len(e)] + r for e, r in (("s", ""), ("es", ""), ("ed", ""), ("ed", "e"), ("ing", ""), ("ing", "e"), ("ies", "y"), ("ied", "y"), ("er", ""), ("ly", "")) if w.endswith(e) and len(w) - len(e) > 2]
    # two letters: only the ones that are words
    if len(w) == 2 and w not in "am an as at be by do go he hi if in is it me my no of oh ok on or so to tv up us we".split(): continue
    # a word piece ("vide", "accus") stands far lower in the list of whole words
    if any(e in real for e in ends) and w in clip: seen.add(w); out.append((len(out), w))
place = {w: i for i, (_, w) in enumerate(sorted((clip[w], w) for _, w in out))}
out = [w for i, w in out if len(w) == 2 or place[w] < 4 * i + 1200]
print(" ".join(out[:9000]))
