#!/usr/bin/env python3
"""Turn a rigged humanoid GLB (e.g. a Tripo `vrm`/`mixamo` biped rig) into a VRM 1.0 avatar.

The game reads the skeleton, the humanoid bone map and the base color texture, so this script:
  * maps the rig's bone names to VRM humanoid bones and writes `VRMC_vrm`,
  * keeps only the base color texture (the game ignores the rest) to keep the file small,
  * leaves the geometry untouched (decode meshopt / dequantize beforehand with gltf-transform).

Usage: glb_to_vrm.py in.glb out.vrm "Display Name" [--print-bones]
"""

import json
import re
import struct
import sys

VRM_BONES = [
    "hips", "spine", "chest", "upperChest", "neck", "head",
    "leftShoulder", "leftUpperArm", "leftLowerArm", "leftHand",
    "rightShoulder", "rightUpperArm", "rightLowerArm", "rightHand",
    "leftUpperLeg", "leftLowerLeg", "leftFoot", "leftToes",
    "rightUpperLeg", "rightLowerLeg", "rightFoot", "rightToes",
    "leftEye", "rightEye", "jaw",
]


def norm(name: str) -> str:
    n = name.split(":")[-1]
    n = re.sub(r"^(j_bip_[a-z]_|j_adj_[a-z]_|bip01_?|bip_|cc_base_|def[-_.])", "", n, flags=re.I)
    return re.sub(r"[^a-z0-9]", "", n.lower())


def side_of(name: str):
    raw = name.lower()
    n = norm(name)
    if re.search(r"(^|[^a-z])(l|left)([^a-z]|$)", raw) or n.startswith("left") or n.endswith("left"):
        return "left"
    if re.search(r"(^|[^a-z])(r|right)([^a-z]|$)", raw) or n.startswith("right") or n.endswith("right"):
        return "right"
    if re.search(r"_l$|\.l$", raw) or n.endswith("l") and n[:-1] in LIMB_WORDS:
        return "left"
    if re.search(r"_r$|\.r$", raw) or n.endswith("r") and n[:-1] in LIMB_WORDS:
        return "right"
    return None


LIMB_WORDS = {
    "shoulder", "clavicle", "upperarm", "arm", "lowerarm", "forearm", "hand", "thigh", "upperleg",
    "upleg", "leg", "lowerleg", "calf", "shin", "foot", "toes", "toe", "toebase", "eye",
}

# Normalized core name (side removed) -> VRM bone suffix (without the side).
SIDELESS = {
    "hips": "hips", "pelvis": "hips", "root": None,
    "spine": "spine", "spine0": "spine", "spine1": "chest", "spine01": "spine", "spine02": "chest",
    "chest": "chest", "upperchest": "upperChest", "spine2": "upperChest", "spine03": "upperChest",
    "neck": "neck", "neck1": "neck", "head": "head", "jaw": "jaw",
}
SIDED = {
    "shoulder": "Shoulder", "clavicle": "Shoulder",
    "upperarm": "UpperArm", "arm": "UpperArm", "armupper": "UpperArm",
    "lowerarm": "LowerArm", "forearm": "LowerArm", "armlower": "LowerArm",
    "hand": "Hand", "wrist": "Hand",
    "upperleg": "UpperLeg", "thigh": "UpperLeg", "upleg": "UpperLeg", "legupper": "UpperLeg",
    "lowerleg": "LowerLeg", "calf": "LowerLeg", "shin": "LowerLeg", "leg": "LowerLeg",
    "leglower": "LowerLeg",
    "foot": "Foot", "ankle": "Foot",
    "toes": "Toes", "toe": "Toes", "toebase": "Toes",
    "eye": "Eye",
}


def classify(name: str):
    n = norm(name)
    side = side_of(name)
    core = n
    if side:
        core = re.sub(r"^(left|right)|(left|right)$", "", core)
        if core == n and n.endswith(("l", "r")) and n[:-1] in LIMB_WORDS:
            core = n[:-1]
    core = core.strip()
    if core in SIDED and side:
        return side + SIDED[core]
    if core in SIDELESS and SIDELESS[core]:
        return SIDELESS[core]
    return None


def read_glb(path):
    data = open(path, "rb").read()
    assert data[:4] == b"glTF"
    jlen, _ = struct.unpack("<II", data[12:20])
    js = json.loads(data[20 : 20 + jlen])
    off = 20 + jlen
    blen, _ = struct.unpack("<II", data[off : off + 8])
    return js, data[off + 8 : off + 8 + blen]


def write_glb(path, js, binary):
    text = json.dumps(js, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    binary += b"\0" * (-len(binary) % 4)
    total = 12 + 8 + len(text) + 8 + len(binary)
    with open(path, "wb") as f:
        f.write(b"glTF" + struct.pack("<II", 2, total))
        f.write(struct.pack("<I", len(text)) + b"JSON" + text)
        f.write(struct.pack("<I", len(binary)) + b"BIN\0" + binary)


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    src, dst, display = args[0], args[1], args[2]
    js, binary = read_glb(src)
    nodes = js["nodes"]
    joints = set()
    for skin in js.get("skins", []):
        joints.update(skin["joints"])
    if "--print-bones" in sys.argv:
        for i, n in enumerate(nodes):
            print(i, n.get("name"), "J" if i in joints else "", classify(n.get("name", "")))
        return

    bones = {}
    for i, n in enumerate(nodes):
        if i not in joints:
            continue
        key = classify(n.get("name", ""))
        if key and key not in bones:
            bones[key] = i
    missing = [b for b in ("hips", "spine", "head", "leftUpperArm", "leftLowerArm", "leftHand",
                           "rightUpperArm", "rightLowerArm", "rightHand", "leftUpperLeg",
                           "leftLowerLeg", "leftFoot", "rightUpperLeg", "rightLowerLeg",
                           "rightFoot") if b not in bones]
    if missing:
        sys.exit(f"missing required bones: {missing}")
    print("mapped:", {k: nodes[v].get("name") for k, v in bones.items()})

    # Keep only the base color texture.
    for mat in js.get("materials", []):
        pbr = mat.setdefault("pbrMetallicRoughness", {})
        pbr.pop("metallicRoughnessTexture", None)
        pbr["metallicFactor"] = 0.0
        pbr["roughnessFactor"] = 1.0
        mat.pop("normalTexture", None)
        mat.pop("occlusionTexture", None)
        mat.pop("emissiveTexture", None)
        mat.setdefault("doubleSided", False)

    js.setdefault("extensionsUsed", [])
    if "VRMC_vrm" not in js["extensionsUsed"]:
        js["extensionsUsed"].append("VRMC_vrm")
    js.setdefault("extensions", {})["VRMC_vrm"] = {
        "specVersion": "1.0",
        "meta": {
            "name": display,
            "version": "1.0",
            "authors": ["Astral Clash"],
            "licenseUrl": "https://vrm.dev/licenses/1.0/",
            "avatarPermission": "everyone",
            "commercialUsage": "personalNonProfit",
            "creditNotation": "unnecessary",
            "allowRedistribution": "prohibited",
            "modification": "prohibited",
        },
        "humanoid": {"humanBones": {k: {"node": v} for k, v in bones.items()}},
    }
    write_glb(dst, js, binary)
    print("wrote", dst)


if __name__ == "__main__":
    main()
