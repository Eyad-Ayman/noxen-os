# The eyes of the camera app (src/apps/eye.rs starts it, one line in, one line
# out): finds a QR code, faces and the edges of a sheet of paper in the preview
# and makes a flat, white page of a photo. OpenCV only, nothing leaves the
# tablet, nothing is kept.
#
#   look <gray file> <w> <h> <turn> <what: letters of q f p>
#     -> {"q": text, "f": [[x, y, w, h]..], "p": [[x, y] * 4]}   all 0..1, upright
#   page <photo> <out.jpg>
#     -> {"ok": true, "found": was there a sheet}
import json
import sys

import cv2
import numpy as np

MODEL = "/usr/share/noxen-face/face_detection_yunet_2023mar.onnx"
TURN = {90: cv2.ROTATE_90_CLOCKWISE, 180: cv2.ROTATE_180, 270: cv2.ROTATE_90_COUNTERCLOCKWISE}


def order(q):
    """Corners from the top left, clockwise"""
    q = np.asarray(q, np.float32).reshape(4, 2)
    c = q.mean(0)
    q = q[np.argsort(np.arctan2(q[:, 1] - c[1], q[:, 0] - c[0]))]
    return np.roll(q, -int(np.argmin(q.sum(1))), axis=0)


def sheet(gray):
    """The four corners of the largest sheet, 0..1, or None"""
    h, w = gray.shape
    k = 400.0 / max(w, h)
    s = cv2.resize(gray, None, fx=k, fy=k, interpolation=cv2.INTER_AREA) if k < 1 else gray
    # print on the page goes, its edge stays
    s = cv2.GaussianBlur(cv2.morphologyEx(s, cv2.MORPH_CLOSE, np.ones((7, 7), np.uint8)), (5, 5), 0)
    sh, sw = s.shape
    best, area = None, 0.12 * sw * sh
    t, bw = cv2.threshold(s, 0, 255, cv2.THRESH_BINARY + cv2.THRESH_OTSU)
    edges = cv2.dilate(cv2.Canny(s, max(10, t * 0.35), max(30, t * 0.8)), np.ones((3, 3), np.uint8))
    for m in (edges, bw):
        for c in cv2.findContours(m, cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE)[0]:
            c = cv2.convexHull(c)
            a = cv2.contourArea(c)
            if a <= area:
                continue
            q = cv2.approxPolyDP(c, 0.03 * cv2.arcLength(c, True), True)
            if len(q) != 4 or cv2.contourArea(q) < 0.85 * a:
                continue
            q = order(q)
            # the frame of the picture itself is no sheet
            rim = (q[:, 0] < 3) | (q[:, 0] > sw - 4) | (q[:, 1] < 3) | (q[:, 1] > sh - 4)
            if rim.sum() > 2:
                continue
            v = np.roll(q, -1, 0) - q
            n = np.linalg.norm(v, axis=1)
            cos = np.abs((v * np.roll(v, -1, 0)).sum(1) / (n * np.roll(n, -1) + 1e-6))
            if n.min() < 0.12 * max(sw, sh) or cos.max() > 0.55:
                continue
            best, area = q, a
    return None if best is None else best / np.float32([sw, sh])


def flat(img, q):
    """The sheet seen from straight above"""
    h, w = img.shape[:2]
    q = np.float32(q) * np.float32([w, h])
    d = lambda a, b: float(np.linalg.norm(q[a] - q[b]))
    pw, ph = max(d(0, 1), d(3, 2)), max(d(0, 3), d(1, 2))
    k = min(1.0, 2400.0 / max(pw, ph))
    pw, ph = max(8, int(pw * k)), max(8, int(ph * k))
    m = cv2.getPerspectiveTransform(q, np.float32([[0, 0], [pw, 0], [pw, ph], [0, ph]]))
    return cv2.warpPerspective(img, m, (pw, ph), flags=cv2.INTER_AREA if k < 1 else cv2.INTER_LINEAR)


def white(img):
    """Shadows out: divided by the light on the paper, then a little contrast"""
    h, w = img.shape[:2]
    k = 300.0 / max(w, h)
    small = cv2.resize(img, (max(1, int(w * k)), max(1, int(h * k))), interpolation=cv2.INTER_AREA)
    light = cv2.medianBlur(cv2.dilate(small, np.ones((9, 9), np.uint8)), 21)
    light = cv2.resize(cv2.GaussianBlur(light, (0, 0), 5), (w, h), interpolation=cv2.INTER_LINEAR)
    out = cv2.divide(img, light, scale=250)
    x = np.arange(256, dtype=np.float32) / 255
    x = np.clip((x - 0.12) / 0.78, 0, 1)
    return cv2.LUT(out, np.uint8(np.round(x ** 1.15 * 255)))


class Eye:
    def __init__(self):
        self.qr = cv2.QRCodeDetector()
        self.net, self.size = None, None

    def faces(self, gray):
        h, w = gray.shape
        k = 320.0 / max(w, h)
        s = cv2.cvtColor(cv2.resize(gray, None, fx=k, fy=k, interpolation=cv2.INTER_AREA), cv2.COLOR_GRAY2BGR)
        size = (s.shape[1], s.shape[0])
        if self.net is None:
            self.net = cv2.FaceDetectorYN.create(MODEL, "", size, 0.75, 0.3, 50)
        if size != self.size:
            self.net.setInputSize(size)
            self.size = size
        f = self.net.detect(s)[1]
        if f is None:
            return []
        f = f[np.argsort(-f[:, 2] * f[:, 3])][:12, :4] / np.float32([size[0], size[1]] * 2)
        return [[round(float(v), 4) for v in r] for r in f]

    def look(self, path, w, h, turn, what):
        g = np.fromfile(path, np.uint8)[: w * h].reshape(h, w)
        if turn in TURN:
            g = cv2.rotate(g, TURN[turn])
        a = {}
        if "q" in what:
            a["q"] = self.qr.detectAndDecode(g)[0][:2000]
        if "f" in what:
            a["f"] = self.faces(g)
        if "p" in what:
            q = sheet(g)
            a["p"] = [] if q is None else [[round(float(v), 4) for v in r] for r in q]
        return a

    def page(self, src, dst):
        img = cv2.imread(src)
        q = sheet(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY))
        if q is not None:
            img = flat(img, q)
        ok = cv2.imwrite(dst, white(img), [cv2.IMWRITE_JPEG_QUALITY, 88])
        return {"ok": bool(ok), "found": q is not None}


def main():
    cv2.setNumThreads(2)
    eye = Eye()
    print("ready", flush=True)
    for line in sys.stdin:
        p = line.rstrip("\n").split("\t")
        try:
            if p[0] == "look":
                a = eye.look(p[1], int(p[2]), int(p[3]), int(p[4]), p[5])
            elif p[0] == "page":
                a = eye.page(p[1], p[2])
            else:
                a = {"error": "?"}
        except Exception as e:
            a = {"error": str(e)[:200].replace("\n", " ")}
        print(json.dumps(a), flush=True)


if __name__ == "__main__":
    main()
