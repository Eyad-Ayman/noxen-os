#!/usr/bin/env python3
"""What Android apps ask of Android and the translation layer lacks, filled in.

An app that names one class, method or field nobody has ends at that line. This
reads what apps really use (their dex code), compares it with the layer's
api-impl.jar and writes the rest into the layer's sources: methods that do
nothing and give back nothing, so an app goes on without that one feature.
Nothing of the apps is copied, only the names of Android's own functions.

fill.py SOURCES(src/api-impl) API.jar CORE.jar OUT.json APP.apk...
"""
import glob
import json, os, re, struct, sys, zipfile

SIZE = [0] * 256
for spec in ("00-01:1 02:2 03:3 04:1 05:2 06:3 07:1 08:2 09:3 0a-12:1 13:2 14:3 15-16:2 17:3 18:5 19-1a:2 1b:3 1c:2 1d-1e:1 1f-20:2 21:1 22-23:2 24-26:3 "
             "27-28:1 29:2 2a-2c:3 2d-3d:2 3e-43:1 44-6d:2 6e-72:3 73:1 74-78:3 79-8f:1 90-af:2 b0-cf:1 d0-e2:2 e3-f9:1 fa-fb:4 fc-fd:3 fe-ff:2").split():
    r, n = spec.split(":")
    a, _, b = r.partition("-")
    for i in range(int(a, 16), int(b or a, 16) + 1):
        SIZE[i] = int(n)


class Dex:
    def __init__(self, b):
        self.b = b
        u, h = self.u, self.h
        _, so, tn, to, pn, po, fn, fo, mn, mo, cn, co = [u(56 + 4 * i) for i in range(12)]

        def text(i):
            o = u(so + 4 * i)
            while b[o] & 128:
                o += 1
            return b[o + 1:b.index(0, o + 1)].decode("utf8", "replace")
        t = [text(u(to + 4 * i)) for i in range(tn)]
        protos = []
        for i in range(pn):
            p = u(po + 12 * i + 8)
            protos.append((tuple(t[h(p + 4 + 2 * k)] for k in range(u(p))) if p else (), t[u(po + 12 * i + 4)]))
        self.methods = [(t[h(mo + 8 * i)], text(u(mo + 8 * i + 4)), *protos[h(mo + 8 * i + 2)]) for i in range(mn)]
        self.fields = [(t[h(fo + 8 * i)], text(u(fo + 8 * i + 4)), t[h(fo + 8 * i + 2)]) for i in range(fn)]
        self.classes, self.codes = {}, []
        for i in range(cn):
            o = co + 32 * i
            sup, it, d = u(o + 8), u(o + 12), u(o + 24)
            ms, fs = set(), set()
            if d:
                n = []
                for _ in range(4):
                    v, d = self.leb(d)
                    n.append(v)
                for k in n[:2]:
                    x = 0
                    for _ in range(k):
                        a, d = self.leb(d)
                        _, d = self.leb(d)
                        x += a
                        fs.add(self.fields[x][1])
                for k in n[2:]:
                    x = 0
                    for _ in range(k):
                        a, d = self.leb(d)
                        _, d = self.leb(d)
                        c, d = self.leb(d)
                        x += a
                        ms.add(self.methods[x][1:])
                        if c:
                            self.codes.append(c)
            self.classes[t[u(o)]] = (t[sup] if sup != 0xffffffff else None, [t[h(it + 4 + 2 * k)] for k in range(u(it))] if it else [], ms, fs, u(o + 4))

    def u(self, o):
        return struct.unpack_from("<I", self.b, o)[0]

    def h(self, o):
        return struct.unpack_from("<H", self.b, o)[0]

    def leb(self, o):
        r = n = 0
        while True:
            c = self.b[o]
            o += 1
            r |= (c & 127) << n
            n += 7
            if c < 128:
                return r, o

    def uses(self):
        """(methods, fields) the code uses: index -> how (static, interface, other)"""
        m, f, b, h = {}, {}, self.b, self.h
        for c in self.codes:
            o = c + 16
            end = o + 2 * self.u(c + 12)
            while o < end:
                op = b[o]
                if op == 0 and b[o + 1]:
                    k, n = b[o + 1], h(o + 2)
                    o += 2 * {1: n * 2 + 4, 2: n * 4 + 2, 3: (n * self.u(o + 4) + 1) // 2 + 4}.get(k, 1)
                    continue
                if 0x6e <= op <= 0x72 or 0x74 <= op <= 0x78:
                    kind = (op - 0x6e) % 6
                    m.setdefault(h(o + 2), "static" if kind == 3 else "interface" if kind == 4 else "other")
                elif 0x52 <= op <= 0x6d:
                    f.setdefault(h(o + 2), "static" if op >= 0x60 else "other")
                o += 2 * SIZE[op]
        return m, f


# whose child each class of Android is, where it matters: ART refuses an app's
# class that uses one as its parent ("not instance of")
UP = dict(x.split("<") for x in """
view/accessibility/AccessibilityEvent<view.accessibility.AccessibilityRecord
app/DialogFragment<app.Fragment app/Presentation<app.Dialog accounts/AccountAuthenticatorActivity<app.Activity
app/RecoverableSecurityException<java.lang.SecurityException media/MediaDrmException<java.lang.Exception
os/NetworkOnMainThreadException<java.lang.RuntimeException net/ssl/EchConfigMismatchException<javax.net.ssl.SSLException
graphics/RecordingCanvas<graphics.Canvas graphics/drawable/AnimatedImageDrawable<graphics.drawable.Drawable
graphics/drawable/AnimatedStateListDrawable<graphics.drawable.StateListDrawable graphics/drawable/PaintDrawable<graphics.drawable.ShapeDrawable
hardware/camera2/CameraCharacteristics<hardware.camera2.CameraMetadata hardware/camera2/CaptureRequest<hardware.camera2.CameraMetadata
hardware/camera2/CaptureResult<hardware.camera2.CameraMetadata hardware/camera2/TotalCaptureResult<hardware.camera2.CaptureResult
renderscript/Allocation<renderscript.BaseObj renderscript/Element<renderscript.BaseObj renderscript/ScriptIntrinsicBlur<renderscript.BaseObj
opengl/GLES30<opengl.GLES20 service/chooser/ChooserTargetService<app.Service service/quicksettings/TileService<app.Service
text/style/LocaleSpan<text.style.MetricAffectingSpan text/style/ScaleXSpan<text.style.MetricAffectingSpan
text/method/ReplacementTransformationMethod<text.method.TransformationMethod
webkit/HttpAuthHandler<os.Handler webkit/SslErrorHandler<os.Handler webkit/JsPromptResult<webkit.JsResult
widget/NumberPicker<widget.LinearLayout window/SplashScreenView<widget.FrameLayout window/OnBackAnimationCallback<window.OnBackInvokedCallback
view/animation/BounceInterpolator<view.animation.Interpolator text/PrecomputedText<text.Spannable text/DynamicLayout<text.Layout
util/LogPrinter<util.Printer graphics/Interpolator<java.lang.Object
view/inputmethod/DeleteGesture<view.inputmethod.HandwritingGesture view/inputmethod/InsertGesture<view.inputmethod.HandwritingGesture
view/inputmethod/SelectGesture<view.inputmethod.HandwritingGesture view/inputmethod/RemoveSpaceGesture<view.inputmethod.HandwritingGesture
view/inputmethod/JoinOrSplitGesture<view.inputmethod.HandwritingGesture view/inputmethod/DeleteRangeGesture<view.inputmethod.HandwritingGesture
view/inputmethod/SelectRangeGesture<view.inputmethod.HandwritingGesture
accessibilityservice/AccessibilityService<app.Service net/VpnService<app.Service service/notification/NotificationListenerService<app.Service
speech/tts/TextToSpeechService<app.Service app/ListFragment<app.Fragment app/PreferenceFragment<app.Fragment content/AsyncTaskLoader<content.Loader
database/CursorIndexOutOfBoundsException<java.lang.IndexOutOfBoundsException accounts/NetworkErrorException<java.lang.Exception
graphics/PaintFlagsDrawFilter<graphics.DrawFilter graphics/drawable/RotateDrawable<graphics.drawable.Drawable
transition/ChangeImageTransform<transition.Transition transition/ChangeTransform<transition.Transition
""".split())


# their constants are an enum's: apps ask for ordinal() and switch over them
def constants(c, add):
    for x in add.get(c, []):
        if x[0] == "m" and x[1] in ("values", "valueOf", "ordinal", "name"):
            return [x[1] for x in add[c] if x[0] == "f" and x[2] == c]
    return None


def dexes(path):
    with zipfile.ZipFile(path) as z:
        return [Dex(z.read(n)) for n in z.namelist() if n.endswith(".dex")]


# new classes with an empty constructor
PLAIN = set()
NUM = {"I": "int", "J": "long", "Z": "boolean", "F": "float", "D": "double", "B": "byte", "S": "short", "C": "char", "V": "void"}


def java(t):
    n = 0
    while t[n] == "[":
        n += 1
    return (NUM[t[n]] if t[n] in NUM else t[n + 1:-1].replace("/", ".").replace("$", ".")) + "[]" * n


def nothing(t):
    if t in NUM:
        return "false" if t == "Z" else "0"
    if t[0] == "[" and t[1] != "[":
        return "new %s[0]" % java(t[1:])
    return {"Ljava/util/List;": "java.util.Collections.emptyList()", "Ljava/util/Collection;": "java.util.Collections.emptyList()",
            "Ljava/util/Set;": "java.util.Collections.emptySet()", "Ljava/util/Map;": "java.util.Collections.emptyMap()"}.get(t, "null")


def body(cls, name, args, ret, how, inter):
    a = ", ".join("%s a%d" % (java(x), i) for i, x in enumerate(args))
    short = re.split(r"[/$]", cls[1:-1])[-1]
    if name == "<init>":
        return None if inter else "public %s(%s) {}" % (short, a)
    end = "" if ret == "V" else "return this;" if ret == cls and how != "static" else "return %s;" % nothing(ret)
    # Thing.obtain(): apps use what they get without a look
    if ret == cls and how == "static" and cls in PLAIN:
        end = "return new %s();" % short
    word = "public static " if how == "static" else "default " if inter else "public "
    return "%s%s %s(%s) {%s}" % (word, java(ret), name, a, " %s " % end if end else "")


def close(text, at):
    """where the block that opens after `at` ends"""
    i, deep = text.index("{", at), 0
    skip = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'', re.S)
    while True:
        m = skip.match(text, i)
        if m:
            i = m.end()
            continue
        if text[i] == "{":
            deep += 1
        elif text[i] == "}":
            deep -= 1
            if not deep:
                return i
        i += 1


def block(text, names):
    lo, hi = 0, len(text)
    for n in names:
        clean = re.sub(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"', lambda m: re.sub(r"[^\n]", " ", m[0]), text, flags=re.S)
        m = re.compile(r"\b(class|interface|enum|@interface)\s+%s\b" % re.escape(n)).search(clean, lo, hi)
        if not m:
            return None
        lo = m.start()
        hi = close(text, lo)
    return m[1], hi, lo


def main():
    src, api, core, out, *apps = sys.argv[1:]
    # from the compiler: what can't be there (drop), what the layer's own
    # classes have as protected (soft); "Class.method"
    told = json.load(open(out)) if os.path.exists(out) else {}
    drop, soft = set(told.get("drop", [])), set(told.get("soft", []))
    have = {}
    for d in dexes(api):
        have.update(d.classes)
    # Java's own classes, to look into: a parent among them that is not known
    # would have to be taken as having everything
    base = {}
    for p in glob.glob(os.path.join(os.path.dirname(core), "dex", "art", "*.jar")):
        for d in dexes(p):
            base.update(d.classes)
    with zipfile.ZipFile(core) as z:
        inside = {"L%s;" % n[:-6] for n in z.namelist() if n.endswith(".class")}
    mine = lambda c: c.startswith("Landroid/") and not c.startswith("Landroid/support/") and c not in inside

    def known(c, key, field=False):
        if not c or (c not in have and c not in base and c != "Ljava/lang/Object;"):
            return bool(c)
        if c == "Ljava/lang/Object;":
            return not field and key[0] in ("getClass", "hashCode", "equals", "toString", "notify", "notifyAll", "wait", "clone", "finalize")
        s, i, m, f, _ = have.get(c) or base[c]
        return key in (f if field else m) or known(s, key, field) or any(known(x, key, field) for x in i)

    methods, fields, shape = {}, {}, {}
    for a in apps:
        ds = dexes(a)
        own = set().union(*(d.classes for d in ds))
        want = lambda c: mine(c) and c not in own
        for d in ds:
            for s, i, _, _, _ in d.classes.values():
                for x in i:
                    if want(x):
                        shape[x] = "interface"
                if s and want(s):
                    shape[s] = "class"
            m, f = d.uses()
            for i, how in m.items():
                c, n, args, ret = d.methods[i]
                if want(c):
                    methods.setdefault((c, n, args, ret), how)
                    if how == "interface":
                        shape.setdefault(c, "interface")
            for i, how in f.items():
                c, n, t = d.fields[i]
                if want(c):
                    fields.setdefault((c, n, t), how)
    named = {c for k in methods for c in (k[0], k[3], *k[2])} | {c for k in fields for c in (k[0], k[2])} | set(shape)
    named = {c.lstrip("[") for c in named}
    missing = {c for c in named if mine(c) and c not in have}
    for c in list(missing):
        while "$" in c:
            c = c[:c.rindex("$")] + ";"
            if c not in have:
                missing.add(c)
    add, count = {}, [0, 0, 0]
    for (c, n, args, ret), how in sorted(methods.items(), key=str):
        if c in missing or not known(c, (n, args, ret)):
            add.setdefault(c, []).append(("m", n, args, ret, how))
            count[0] += 1
    for (c, n, t), how in sorted(fields.items()):
        if c in missing or not known(c, n, True):
            add.setdefault(c, []).append(("f", n, t, how))
            count[1] += 1

    def lines(c, inter):
        for x in add.get(c, []):
            if x[0] == "f":
                # a constant that is there and is itself, not null
                own = " = new %s()" % java(x[2]) if x[3] == "static" and x[2] in PLAIN and constants(x[2], add) is None else ""
                s = "public %s%s %s%s;" % ("static " if x[3] == "static" else "", java(x[2]), x[1], own)
                if inter:
                    continue
            else:
                s = body(c, x[1], x[2], x[3], x[4], inter)
            tag = "%s.%s%s" % (c, x[1], x[2] if x[0] == "m" else "")
            near = "%s.%s" % (re.split(r"[/$]", c[1:-1])[-1], x[1])
            if s and tag not in drop and near not in drop:
                yield (s.replace("public ", "protected ", 1) if near in soft else s), tag

    def make(c, deep=0):
        inter = shape.get(c, "") == "interface" and not any(x[1] == "<init>" for x in add.get(c, []))
        if c not in shape and re.search(r"(Listener|Dispatcher);$", c):
            inter = True
        short = re.split(r"[/$]", c[1:-1])[-1]
        e = constants(c, add)
        if e is not None:
            return "%spublic %senum %s { %s } // fill:%s\n" % ("\t" * deep, "static " if deep else "", short, ", ".join(sorted(e)), c)
        up = UP.get(c[9:-1], "java.lang.RuntimeException" if short.endswith("Exception") else "")
        if up:
            up = up if up.startswith("java") else "android." + up
            j = "L%s;" % up.replace(".", "/")
            there = have[j][4] & 0x200 if j in have else shape.get(j) == "interface"
            up = (" extends " if inter or not there else " implements ") + up
        pad = "\t" * deep
        s = "%spublic %s%s %s%s {\n" % (pad, "static " if deep else "", "interface" if inter else "class", short, up)
        s += "".join("%s\t%s // fill:%s\n" % (pad, l, t) for l, t in lines(c, inter))
        if up.endswith("app.Service") and not any(x[1] == "onBind" for x in add.get(c, [])):
            s += "%s\tpublic android.os.IBinder onBind(android.content.Intent a0) { return null; }\n" % pad
        if not inter and not any(x[1] == "<init>" and not x[2] for x in add.get(c, [])):
            s += "%s\tpublic %s() {}\n" % (pad, short)
        for k in sorted(missing):
            if k.startswith(c[:-1] + "$") and "$" not in k[len(c):]:
                s += "\n" + make(k, deep + 1)
        return s + pad + "}\n"

    new = []
    # a parent nobody named is needed too
    missing.update("Landroid/%s;" % p.replace(".", "/") for k, p in UP.items() if "Landroid/%s;" % k in missing and not p.startswith("java") and "Landroid/%s;" % p.replace(".", "/") not in have)
    PLAIN.update(c for c in missing if shape.get(c) != "interface")
    for c in sorted(missing):
        outer = c[:c.rindex("$")] + ";" if "$" in c else None
        if outer in missing:
            continue
        count[2] += 1
        if outer is None:
            p = c[1:-1] + ".java"
            if os.path.exists(os.path.join(src, p)):
                continue
            os.makedirs(os.path.dirname(os.path.join(src, p)), exist_ok=True)
            with open(os.path.join(src, p), "w") as f:
                f.write("package %s;\n\n/** Nothing behind it yet (tools/android/fill.py) */\n%s" % (c[1:c.rindex("/")].replace("/", "."), make(c)))
            new.append(p)
    lost = []
    for c in sorted((set(add) - missing) | {c for c in missing if "$" in c and c[:c.rindex("$")] + ";" not in missing}):
        inner = c in missing
        host = c[:c.rindex("$")] + ";" if inner else c
        top, *rest = host[1:-1].split("$")
        p = os.path.join(src, top + ".java")
        if not os.path.exists(p):
            lost.append(c)
            continue
        with open(p, encoding="utf8") as f:
            text = f.read()
        b = block(text, [top.split("/")[-1], *rest])
        if not b:
            lost.append(c)
            continue
        # what an enum lacks comes after its last constant: the others keep their numbers
        if b[0] == "enum":
            e = [x[1] for x in add.get(c, []) if x[0] == "f" and x[2] == c]
            add[c] = [x for x in add.get(c, []) if not (x[0] == "f" and x[2] == c)]
            at = text.index("{", b[2]) + 1
            clean = re.sub(r"//[^\n]*|/\*.*?\*/", lambda m: " " * len(m[0]), text[:b[1]], flags=re.S)
            end = clean.find(";", at)
            end = b[1] if end < 0 else end
            end = len(clean[:end].rstrip().rstrip(",").rstrip())
            if e and "(" not in clean[at:end]:
                text = text[:end] + "".join(", " + x for x in e)[0 if clean[at:end].strip() else 1:] + text[end:]
                b = block(text, [top.split("/")[-1], *rest])
                with open(p, "w", encoding="utf8") as f:
                    f.write(text)
            elif e:
                lost.append(c + "." + ",".join(e))
            if not add[c]:
                continue
        s = make(c, 1) if inner else "".join("\t%s // fill:%s\n" % x for x in lines(c, b[0] == "interface"))
        # the constructor nobody wrote goes once there is another one
        short = re.split(r"[/$]", c[1:-1])[-1]
        if not inner and any(x[1] == "<init>" for x in add[c]) and ("<init>", (), "V") in have[c][2] and not re.search(r"(?<!new )(?<![\w.])%s\s*\([^;{}]*\)\s*\{" % short, text[b[2]:b[1]]):
            s += "\tpublic %s() {}\n" % short
        if s:
            with open(p, "w", encoding="utf8") as f:
                f.write(text[:b[1]].rstrip() + "\n\n" + s + text[b[1]:])
    json.dump({"drop": sorted(drop), "soft": sorted(soft), "new": new}, open(out, "w"))
    print("missing methods %d, fields %d, classes %d; no place for: %s" % (*count, " ".join(lost)))


if __name__ == "__main__":
    main()
