"""TinyCLIP's files -> the one file noxen-look reads.
    python pack.py FOLDER OUT [noxen-look built for this computer]
FOLDER: model.safetensors and tokenizer.json of
wkcn/TinyCLIP-ViT-8M-16-Text-3M-YFCC15M (MIT). The numbers are kept as signed
bytes, each row with its scale: a quarter of the size, the same answers.
"""
import json, os, struct, subprocess, sys
import numpy as np

src, out = sys.argv[1:3]
b = open(os.path.join(src, "model.safetensors"), "rb").read()
n = struct.unpack("<Q", b[:8])[0]
W = {k: np.frombuffer(b, "<f4", int(np.prod(v["shape"])), 8 + n + v["data_offsets"][0]).reshape(v["shape"])
     for k, v in json.loads(b[8:8 + n]).items() if v.get("dtype") == "F32"}


def raw(k):
    return W[k].astype("<f4").tobytes()


def rows(m):
    m = m.reshape(m.shape[0], -1)
    s = np.maximum(np.abs(m).max(1), 1e-12) / 127
    return s.astype("<f4"), np.clip(np.rint(m / s[:, None]), -127, 127).astype(np.int8)


def mat(k, bias=True):
    s, q = rows(W[k + ".weight"])
    return s.tobytes() + q.tobytes() + (raw(k + ".bias") if bias else b"")


def norm(k):
    return raw(k + ".weight") + raw(k + ".bias")


def layers(t, count):
    r = b""
    for i in range(count):
        p = f"{t}.encoder.layers.{i}."
        r += norm(p + "layer_norm1") + norm(p + "layer_norm2")
        r += b"".join(mat(p + x) for x in ("self_attn.q_proj", "self_attn.k_proj", "self_attn.v_proj", "self_attn.out_proj", "mlp.fc1", "mlp.fc2"))
    return r


see = raw("vision_model.embeddings.class_embedding") + raw("vision_model.embeddings.position_embedding.weight")
see += mat("vision_model.embeddings.patch_embedding", False) + norm("vision_model.pre_layrnorm") + norm("vision_model.post_layernorm")
see += layers("vision_model", 10) + mat("visual_projection", False)

t = json.load(open(os.path.join(src, "tokenizer.json"), encoding="utf-8"))["model"]
V = t["vocab"]
# the letters as the model writes bytes
keep = [*range(33, 127), *range(161, 173), *range(174, 256)]
sign = {c: chr(c) for c in keep}
for c in range(256):
    if c not in sign:
        sign[c] = chr(256 + len(sign) - len(keep))
say = b"".join(struct.pack("<ii", V[sign[c]], V[sign[c] + "</w>"]) for c in range(256))
pairs = [m.split(" ") if isinstance(m, str) else m for m in t["merges"]]
say += struct.pack("<i", len(pairs)) + b"".join(struct.pack("<iii", V[x], V[y], V[x + y]) for x, y in pairs)
say += raw("text_model.embeddings.position_embedding.weight") + norm("text_model.final_layer_norm") + layers("text_model", 3) + mat("text_projection", False)
s, q = rows(W["text_model.embeddings.token_embedding.weight"])
tokens = b"".join(s[i].tobytes() + q[i].tobytes() for i in range(len(q)))

at = 8 + 12
head = b"NXLOOK1\n" + struct.pack("<iii", at + len(see), at + len(see) + len(say), at + len(see) + len(say) + len(tokens))
body = head + see + say + tokens
open(out, "wb").write(body)
if len(sys.argv) > 3:
    # the everyday things, said once now
    here = os.path.dirname(os.path.abspath(__file__))
    things = open(os.path.join(here, "things.txt"), encoding="utf-8").read().split("\n")
    text = "".join(f"a photo of {x}\n" for x in things if x)
    r = subprocess.run([sys.argv[3], out, "words"], input=text.encode(), stdout=subprocess.PIPE, check=True).stdout
    assert len(r) == 512 * text.count("\n"), len(r)
    open(out, "ab").write(r)
print(os.path.getsize(out), "bytes")
