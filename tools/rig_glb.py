#!/usr/bin/env python3
"""Bind a static T-pose character GLB to a humanoid skeleton and write a VRM 1.0 avatar.

Inputs
  model.glb      static mesh, decoded and dequantized (`gltf-transform copy` + `dequantize`)
  weights.npz    per-vertex top-4 joints `J` and weights `W` (computed in Blender, vertex order
                 identical to the GLB) and `weights.json` with the joint positions in Blender
                 coordinates (x forward, y left, z up)
  blender_pos    `.npy` with the Blender vertex positions, used to verify the vertex order

The skeleton is VRM style: every joint node has an identity rotation, so bones lie along the
world axes. The character is rotated to face +Z, scaled to 1.65 m, and stood on y = 0.

Usage: rig_glb.py model.glb weights.npz blender_pos.npy "Display Name" out.vrm
"""

import json
import struct
import sys

import numpy as np

HEIGHT = 1.65

COMPONENT = {5120: np.int8, 5121: np.uint8, 5122: np.int16, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
TYPES = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}


def read_glb(path):
    data = open(path, "rb").read()
    jlen, _ = struct.unpack("<II", data[12:20])
    js = json.loads(data[20 : 20 + jlen])
    off = 20 + jlen
    blen, _ = struct.unpack("<II", data[off : off + 8])
    return js, data[off + 8 : off + 8 + blen]


def accessor(js, binary, index):
    acc = js["accessors"][index]
    view = js["bufferViews"][acc["bufferView"]]
    dtype = np.dtype(COMPONENT[acc["componentType"]])
    n = TYPES[acc["type"]]
    start = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
    stride = view.get("byteStride") or dtype.itemsize * n
    count = acc["count"]
    if stride == dtype.itemsize * n:
        return np.frombuffer(binary, dtype, count * n, start).reshape(count, n).copy()
    out = np.empty((count, n), dtype)
    for i in range(count):
        out[i] = np.frombuffer(binary, dtype, n, start + i * stride)
    return out


class Blob:
    def __init__(self):
        self.data = bytearray()
        self.views = []

    def add(self, raw, target=None):
        while len(self.data) % 4:
            self.data.append(0)
        view = {"buffer": 0, "byteOffset": len(self.data), "byteLength": len(raw)}
        if target:
            view["target"] = target
        self.data += raw
        self.views.append(view)
        return len(self.views) - 1


def main():
    src, wpath, bpath, display, dst = sys.argv[1:6]
    js, binary = read_glb(src)
    prim = js["meshes"][0]["primitives"][0]
    attrs = prim["attributes"]
    pos = accessor(js, binary, attrs["POSITION"]).astype(np.float64)
    nor = accessor(js, binary, attrs["NORMAL"]).astype(np.float32)
    uv = accessor(js, binary, attrs["TEXCOORD_0"]).astype(np.float32)
    idx = accessor(js, binary, prim["indices"]).reshape(-1).astype(np.uint32)

    w = np.load(wpath)
    J, W = w["J"], w["W"]
    meta = json.load(open(wpath.replace(".npz", ".json")))
    bpos = np.load(bpath)
    assert len(pos) == len(J) == len(bpos), (len(pos), len(J), len(bpos))
    # Blender = (gx, -gz, gy): the vertex order must match.
    expect = np.stack([pos[:, 0], -pos[:, 2], pos[:, 1]], 1)
    err = np.abs(expect - bpos).max()
    assert err < 1e-4, f"vertex order mismatch: {err}"

    names = meta["names"]
    parents = meta["parents"]
    jb = {n: np.array(meta["pos"][n]) for n in names}

    # Blender (bx, by, bz) -> glTF facing +Z: (by, bz, bx), then stand on y = 0 and scale.
    def to_game(b):
        b = np.asarray(b, dtype=np.float64)
        return np.stack([b[..., 1], b[..., 2], b[..., 0]], -1)

    gpos = to_game(bpos.astype(np.float64))
    ymin = gpos[:, 1].min()
    height = gpos[:, 1].max() - ymin
    scale = HEIGHT / height
    gpos = (gpos - np.array([0.0, ymin, 0.0])) * scale
    # Normals: the same axis permutation (a proper rotation).
    n_b = np.stack([nor[:, 0], -nor[:, 2], nor[:, 1]], 1)
    gnor = to_game(n_b).astype(np.float32)
    # The permutation (x, y, z) -> (y, z, x) is a rotation, so winding is preserved.
    joint_world = {n: (to_game(jb[n]) - np.array([0.0, ymin, 0.0])) * scale for n in names}

    blob = Blob()
    pos_view = blob.add(gpos.astype(np.float32).tobytes(), 34962)
    nor_view = blob.add(gnor.tobytes(), 34962)
    uv_view = blob.add(uv.tobytes(), 34962)
    j_view = blob.add(J.astype(np.uint16).tobytes(), 34962)
    w_view = blob.add(W.astype(np.float32).tobytes(), 34962)
    i_view = blob.add(idx.tobytes(), 34963)

    # Base color image only.
    mat = js["materials"][0]
    tex_index = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"]
    img = js["images"][js["textures"][tex_index]["source"]]
    iv = js["bufferViews"][img["bufferView"]]
    raw = binary[iv.get("byteOffset", 0) : iv.get("byteOffset", 0) + iv["byteLength"]]
    img_view = blob.add(bytes(raw))

    ibm = np.zeros((len(names), 16), np.float32)
    for k, n in enumerate(names):
        m = np.eye(4, dtype=np.float32)
        m[:3, 3] = -joint_world[n]
        ibm[k] = m.T.reshape(-1)  # glTF is column-major
    ibm_view = blob.add(ibm.tobytes())

    accessors = [
        {"bufferView": pos_view, "componentType": 5126, "count": len(gpos), "type": "VEC3",
         "min": gpos.min(0).tolist(), "max": gpos.max(0).tolist()},
        {"bufferView": nor_view, "componentType": 5126, "count": len(gpos), "type": "VEC3"},
        {"bufferView": uv_view, "componentType": 5126, "count": len(gpos), "type": "VEC2"},
        {"bufferView": j_view, "componentType": 5123, "count": len(gpos), "type": "VEC4"},
        {"bufferView": w_view, "componentType": 5126, "count": len(gpos), "type": "VEC4"},
        {"bufferView": i_view, "componentType": 5125, "count": len(idx), "type": "SCALAR"},
        {"bufferView": ibm_view, "componentType": 5126, "count": len(names), "type": "MAT4"},
    ]

    # Nodes: 0 root, 1 mesh, then one per joint.
    nodes = [{"name": "Root", "children": []}, {"name": display, "mesh": 0, "skin": 0}]
    first = len(nodes)
    node_of = {n: first + i for i, n in enumerate(names)}
    for n, p in zip(names, parents):
        node = {"name": n}
        local = joint_world[n] - (joint_world[p] if p else 0.0)
        node["translation"] = [float(x) for x in local]
        nodes.append(node)
    for n, p in zip(names, parents):
        parent_node = nodes[node_of[p]] if p else nodes[0]
        parent_node.setdefault("children", []).append(node_of[n])
    nodes[0]["children"].append(1)

    gltf = {
        "asset": {"version": "2.0", "generator": "astral-clash rig_glb.py"},
        "extensionsUsed": ["VRMC_vrm"],
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": nodes,
        "meshes": [{"name": display, "primitives": [{
            "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2, "JOINTS_0": 3, "WEIGHTS_0": 4},
            "indices": 5, "material": 0}]}],
        "skins": [{"joints": [node_of[n] for n in names], "inverseBindMatrices": 6,
                   "skeleton": node_of["hips"]}],
        "materials": [{
            "name": display,
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0,
                                      "roughnessFactor": 1.0},
            "doubleSided": bool(mat.get("doubleSided", False)),
        }],
        "textures": [{"source": 0, "sampler": 0}],
        "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}],
        "images": [{"mimeType": img["mimeType"], "bufferView": img_view}],
        "accessors": accessors,
        "bufferViews": blob.views,
        "buffers": [{"byteLength": len(blob.data)}],
        "extensions": {"VRMC_vrm": {
            "specVersion": "1.0",
            "meta": {
                "name": display, "version": "1.0", "authors": ["Astral Clash"],
                "licenseUrl": "https://vrm.dev/licenses/1.0/", "avatarPermission": "everyone",
                "commercialUsage": "personalNonProfit", "creditNotation": "unnecessary",
                "allowRedistribution": "prohibited", "modification": "prohibited",
            },
            "humanoid": {"humanBones": {n: {"node": node_of[n]} for n in names}},
        }},
    }

    text = json.dumps(gltf, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    binary_out = bytes(blob.data) + b"\0" * (-len(blob.data) % 4)
    total = 12 + 8 + len(text) + 8 + len(binary_out)
    with open(dst, "wb") as f:
        f.write(b"glTF" + struct.pack("<II", 2, total))
        f.write(struct.pack("<I", len(text)) + b"JSON" + text)
        f.write(struct.pack("<I", len(binary_out)) + b"BIN\0" + binary_out)
    print("wrote", dst, f"{total / 1e6:.2f} MB", "scale", scale)


if __name__ == "__main__":
    main()
