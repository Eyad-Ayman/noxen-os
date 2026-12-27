#!/usr/bin/env python3
"""Android's plain "keep this, give it back" functions, written out.

fill.py leaves setTitle(x) doing nothing and getTitle() giving nothing. Where
the two belong together this makes them real: what is set is kept with the
object, a Builder hands all it was told to what it builds, a getter with a field
of its name and kind next to it gives that field. Only functions that did
nothing are changed, and a getter gives what it gave before until something is
set.

keep.py SOURCES(src/api-impl) [LIST]
"""
import os, re, sys

BLANK = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'', re.S)
BOX = {"int": "Integer", "long": "Long", "boolean": "Boolean", "float": "Float", "double": "Double", "byte": "Byte", "short": "Short", "char": "Character"}
METHOD = re.compile(r"((?:@Override\s+)?(?:(?:public|protected|private|static|final|synchronized)\s+)+)([\w.$]+(?:<[^;{}()]*>)?(?:\s*\[\])*)\s+(\w+)\s*\(([^(){};]*)\)\s*(\{\s*(?:return\s+([^;{}]*(?:\{\s*\})?);)?\s*\})")
CLASS = re.compile(r"\b(class|interface|enum|@interface)\s+(\w+)[^;{}()]*\{")
FIELD = re.compile(r"^[ \t]*(?:(?:public|protected|private|final|volatile|transient)\s+)*([\w.]+(?:<[^;{}()=]*>)?(?:\[\])*)\s+(\w+)\s*(?:=[^;{}]*)?;", re.M)
NOTHING = re.compile(r"(null|false|true|-?\d+[LlFf]?(?:\.\d+[Ff]?)?|\"\"|new [\w.]+\s*\[0\]|new [\w.]+\s*\[\]\s*\{\s*\}|java\.util\.Collections\.empty\w+\(\)|Collections\.empty\w+\(\))$")


def kind(t):
    """a type without package, generics and spaces"""
    t = re.sub(r"<.*>", "", t).replace("...", "[]").replace(" ", "")
    return t.split(".")[-1]


def split(args):
    r, deep, now = [], 0, ""
    for c in args:
        deep += {"<": 1, ">": -1}.get(c, 0)
        if c == "," and not deep:
            r.append(now)
            now = ""
        else:
            now += c
    r = [re.sub(r"@\w+(\([^)]*\))?\s*|\bfinal\s+", "", x).strip() for x in r + [now] if x.strip()]
    return [tuple(x.rsplit(None, 1)) for x in r]


def about(name, words):
    for w in words:
        if name.startswith(w) and name[len(w):len(w) + 1].isupper():
            return name[len(w):]


class Cls:
    def __init__(self, kindof, name, lo, at, hi, up):
        self.kind, self.name, self.lo, self.at, self.hi, self.up = kindof, name, lo, at, hi, up
        self.sets, self.gets, self.fields, self.ctors, self.makes, self.keeps = {}, {}, {}, [], [], False


def work(text):
    clean = BLANK.sub(lambda m: re.sub(r"[^\n]", " ", m[0]) if m[0][0] == "/" else m[0][0] + "_" * (len(m[0]) - 2) + m[0][-1], text)
    if "class" not in clean:
        return text, []
    all_, stack, depth = [], [], [0] * (len(clean) + 1)
    opens = {m.end() - 1: m for m in CLASS.finditer(clean)}
    for i, c in enumerate(clean):
        depth[i] = len(stack)
        if c == "{":
            m = opens.get(i)
            k = None
            if m:
                up = next((x for x in reversed(stack) if x), None)
                k = Cls(m[1], m[2], m.start(), i + 1, 0, up)
                all_.append(k)
            stack.append(k)
        elif c == "}" and stack:
            k = stack.pop()
            if k:
                k.hi = i

    def owner(p):
        best = None
        for k in all_:
            if k.at <= p < k.hi and (not best or k.at > best.at):
                best = k
        return best

    def direct(k, p):
        return depth[p] == depth[k.at]
    for m in METHOD.finditer(clean):
        k = owner(m.start())
        if not k or k.kind != "class" or not direct(k, m.start()):
            continue
        static, ret, name, args, gives = "static" in m[1], m[2], m[3], split(m[4]), m[6]
        if ret in ("return", "new", "else"):
            continue
        same = kind(ret) == k.name
        if not static and len(args) == 1 and (ret == "void" and gives is None or same and gives == "this"):
            x = about(name, ("set",))
            if x or name == "addExtras" and kind(args[0][0]) in ("Bundle", "PersistableBundle"):
                k.sets.setdefault(x or "Extras", (m, args[0], ret))
        if not static and not args and gives is not None:
            x = about(name, ("get",)) or (name[0].upper() + name[1:])
            if NOTHING.match(gives.strip().replace('"_', '"')):
                k.gets.setdefault(x, (m, ret, gives.strip()))
                i = about(name, ("is", "has"))
                if i and kind(ret) == "boolean":
                    k.gets.setdefault(i, (m, ret, gives.strip()))
        if not static and not args and name in ("build", "create", "obtain") and k.name.endswith("Builder"):
            k.makes.append((m, ret, (gives or "").strip()))
    for k in all_:
        if k.kind != "class":
            continue
        flat, d = [], 0
        for c in clean[k.at:k.hi]:
            d -= c == "}"
            flat.append(c if d == 0 or c == "\n" else " ")
            d += c == "{"
        # (long runs of nothing would make the searches below crawl)
        flat = re.sub(r"\s*\n\s*", "\n", re.sub(r"[ \t]+", " ", "".join(flat)))
        for f in FIELD.finditer(flat):
            if " static " not in " " + f[0] and f[1] not in ("return", "package", "import"):
                k.fields[f[2]] = f[1]
        k.ctors = [split(c[2]) for c in re.finditer(r"(public|protected|private|\s)\s*\b%s\s*\(([^(){};]*)\)\s*(?:throws [\w., ]+)?\s*\}" % re.escape(k.name), re.sub(r"\{", "", flat))]
        k.abstract = bool(re.search(r"\babstract\b[^;{}]*$", clean[max(0, k.lo - 60):k.lo]))

    out, said = {}, []

    def put(m, body):
        # one line more or less would move the compiler's line numbers: none
        out[m.start(5)] = (m.end(5), body)

    def get(k, x, key):
        m, ret, gives = k.gets[x]
        if m.start(5) in out:
            return False
        gives = text[m.start(6):m.end(6)].strip()
        put(m, "{ Object v = noxenKept == null ? null : noxenKept.get(\"%s\"); return v == null ? %s : (%s)v; }" % (key, gives, BOX.get(ret, ret)))
        return True

    def keep(k, x, on=None):
        m, (t, a), ret = k.sets[x]
        if m.start(5) in out:
            return
        k.keeps = True
        end = "" if ret == "void" else " return this;"
        if m[3] == "addExtras":
            t = kind(t)
            put(m, "{ if (%s == null) return%s; if (noxenKept == null) noxenKept = new java.util.HashMap<String, Object>(); Object b = noxenKept.get(\"Extras\"); android.os.%s n = b == null ? new android.os.%s() : (android.os.%s)b; n.putAll(%s); noxenKept.put(\"Extras\", n);%s }" % (a, end[7:-1] and " this", t, t, t, a, end))
        else:
            put(m, "{ if (noxenKept == null) noxenKept = new java.util.HashMap<String, Object>(); noxenKept.put(\"%s\", %s);%s }" % (x, a, end))

    fits = lambda a, b: kind(a) == kind(b)
    for k in all_:
        if k.kind != "class":
            continue
        # the field is there, only nobody gave it back
        for x in list(k.gets):
            m, ret, _ = k.gets[x]
            for f in (x[0].lower() + x[1:], "m" + x):
                if f in k.fields and fits(k.fields[f], ret) and m.start(5) not in out:
                    put(m, "{ return this.%s; }" % f)
                    said.append("%s.%s field" % (k.name, m[3]))
        for x in list(k.sets):
            if x in k.gets and fits(k.sets[x][1][0], k.gets[x][1]) and k.gets[x][0].start(5) not in out:
                keep(k, x)
                get(k, x, x)
                said.append("%s.%s" % (k.name, x))
        # a Builder and what it builds
        for m, ret, gives in k.makes:
            made = next((c for c in all_ if c.kind == "class" and c.name == kind(ret) and c is not k), None)
            if not made or made.abstract or not k.sets:
                continue
            both = [x for x in k.sets if x in made.gets and fits(k.sets[x][1][0], made.gets[x][1]) and made.gets[x][0].start(5) not in out]
            if not both:
                continue
            g = text[m.start(6):m.end(6)].strip() if m[6] else ""
            if gives == "null":
                if made.ctors and [] not in made.ctors:
                    said.append("! %s has no plain constructor" % made.name)
                    continue
                g = "new %s()" % ret
            elif not re.match(r"new\s+[\w.]+\s*\(", gives) and not (re.match(r"\w+$", gives) and gives in k.fields and fits(k.fields[gives], ret)):
                said.append("! %s.%s: %s" % (made.name, m[3], gives[:40]))
                continue
            put(m, "{ %s r = %s; if (noxenKept != null) { if (r.noxenKept == null) r.noxenKept = new java.util.HashMap<String, Object>(); r.noxenKept.putAll(noxenKept); } return r; }" % (ret, g))
            k.keeps = made.keeps = True
            for x in both:
                keep(k, x)
                get(made, x, x)
                said.append("%s.%s built" % (made.name, x))
    if not out:
        return text, said
    for k in all_:
        if k.keeps:
            out[k.at] = (k.at, " java.util.HashMap<String, Object> noxenKept;")
    for at in sorted(out, reverse=True):
        end, body = out[at]
        text = text[:at] + body + text[end:]
    # these lines are no longer fill.py's, to take out when one has an error
    text = re.sub(r"(noxenKept|return this\.)([^\n]*)// fill:[^\n]*", r"\1\2// kept", text)
    return text, said


def main():
    root, said = sys.argv[1], []
    for d, _, names in os.walk(os.path.join(root, "android")):
        for n in sorted(names):
            if n.endswith(".java"):
                p = os.path.join(d, n)
                with open(p, encoding="utf8") as f:
                    text = f.read()
                new, s = work(text)
                said += ["%s %s" % (os.path.relpath(p, root), x) for x in s]
                if new != text:
                    with open(p, "w", encoding="utf8") as f:
                        f.write(new)
    bad = [x for x in said if " ! " in x]
    print("kept %d, builders left alone %d" % (len(said) - len(bad), len(bad)))
    if len(sys.argv) > 2:
        with open(sys.argv[2], "w") as f:
            f.write("\n".join(said) + "\n")


if __name__ == "__main__":
    main()
