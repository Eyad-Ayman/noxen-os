"""NOXEN OS, GPLv3. The offline dictionary: words.tsv out of the two FreeDict
dictionaries (Arabeyes word list, GPL 2 or later).
  python3 -I pack.py ENG-ARA-FOLDER ARA-ENG-FOLDER TOKENIZER.json OUT
A line: the word as it is searched (small letters, no vowel signs), a tab, the
word, a tab, its meanings. In the order of the bytes, so one word is found by
halving the file and nothing stays in memory. TOKENIZER.json is a word list in
the order of use (CLIP's): the common meaning comes first."""
import glob, gzip, html, json, re, struct, sys

def plain(t):
    t = re.sub("[\u064b-\u0652\u0640]", "", t)
    t = re.sub("\\s+", " ", t.translate(str.maketrans("أإآٱةى", "ااااهي")).lower()).strip()
    # "the book" is written as one word: under its own letter, with "book"
    return t[2:] if t.startswith("ال") and " " not in t and len(t) > 4 else t

def read(d):
    b = glob.glob(d + "/**/*.ifo", recursive=True)[0][:-4]
    i, t = gzip.open(b + ".idx.gz").read(), gzip.open(b + ".dict.dz").read()
    p = 0
    while p < len(i):
        e = i.index(b"\0", p)
        a, n = struct.unpack(">II", i[e + 1:e + 9])
        x = re.split("</?(?:div|li|ol|ul|br)[^>]*>", t[a:a + n].decode())
        yield i[p:e].decode().strip(), [html.unescape(re.sub("<[^>]*>", "", m)).strip() for m in x if m.strip()]
        p = e + 9

use = {k[:-4]: v for k, v in json.load(open(sys.argv[3], encoding="utf8"))["model"]["vocab"].items() if k.endswith("</w>")}
def common(w):
    return max((use.get(x, 60000) for x in w.lower().split()), default=99999) + 20000 * w.count(" ")
arab = lambda t: any("\u0600" <= c <= "\u06ff" for c in t)
said, many = {}, {}
def add(w, m):
    if not w or not m or "\t" in w or len(w.split()) > 4 or arab(w) == arab(m) or len(m) > 80:
        return
    k = plain(w)
    if not k: return
    w = w if arab(w) else w.lower()
    said[k] = min(said.get(k, w), w, key=len)
    s = many.setdefault(k, {})
    q = plain(m)
    # said by both dictionaries: surer
    s.setdefault(q, [m if arab(m) else m.lower(), 0])[1] += 1
for d in sys.argv[1:3]:
    for w, ms in read(d):
        for m in ms:
            for one in re.split("[;،,]", m):
                add(w, one.strip()); add(one.strip(), w)
n = 0
with open(sys.argv[4], "wb") as f:
    for k in sorted(many, key=lambda k: k.encode()):
        ms = sorted(many[k].values(), key=lambda v: (common(v[0]) - 15000 * (v[1] - 1)) if not arab(v[0]) else (-v[1], v[0].count(" ")))
        f.write(f"{k}\t{said[k]}\t{'; '.join(m for m, _ in ms[:7])}\n".encode()); n += 1
print(n, "words")
