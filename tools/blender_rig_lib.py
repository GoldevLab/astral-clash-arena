import bpy, numpy as np, json, mathutils

BONES = [
    # name, parent
    ("hips", None), ("spine", "hips"), ("chest", "spine"), ("upperChest", "chest"),
    ("neck", "upperChest"), ("head", "neck"),
    ("leftShoulder", "upperChest"), ("leftUpperArm", "leftShoulder"),
    ("leftLowerArm", "leftUpperArm"), ("leftHand", "leftLowerArm"),
    ("rightShoulder", "upperChest"), ("rightUpperArm", "rightShoulder"),
    ("rightLowerArm", "rightUpperArm"), ("rightHand", "rightLowerArm"),
    ("leftUpperLeg", "hips"), ("leftLowerLeg", "leftUpperLeg"),
    ("leftFoot", "leftLowerLeg"), ("leftToes", "leftFoot"),
    ("rightUpperLeg", "hips"), ("rightLowerLeg", "rightUpperLeg"),
    ("rightFoot", "rightLowerLeg"), ("rightToes", "rightFoot"),
]


def joint_table(j):
    """j: dict of landmark values -> {bone: head position (Blender coords)}."""
    t = {}
    cx = j.get("cx", 0.0)
    t["hips"] = (cx, 0, j["hips"])
    t["spine"] = (cx, 0, j["spine"])
    t["chest"] = (cx, 0, j["chest"])
    t["upperChest"] = (cx, 0, j["upperChest"])
    t["neck"] = (cx, 0, j["neck"])
    t["head"] = (cx, 0, j["head"])
    for side, s in (("left", 1), ("right", -1)):
        t[side + "Shoulder"] = (cx, s * j["shoulder_y"], j["arm_z"])
        t[side + "UpperArm"] = (cx, s * j["uarm_y"], j["arm_z"])
        t[side + "LowerArm"] = (cx, s * j["elbow_y"], j["arm_z"])
        t[side + "Hand"] = (cx, s * j["wrist_y"], j["arm_z"])
        t[side + "UpperLeg"] = (cx, s * j["hip_y"], j["hip_z"])
        t[side + "LowerLeg"] = (cx, s * j["knee_y"], j["knee_z"])
        t[side + "Foot"] = (cx + j.get("ankle_dx", 0.0), s * j["ankle_y"], j["ankle_z"])
        t[side + "Toes"] = (cx + j["toe_x"], s * j["toe_y"], j["toe_z"])
    return t


def build(obj, j, hand_len=0.07, toe_len=0.05, head_top=None):
    t = joint_table(j)
    for o in list(bpy.context.scene.objects):
        if o.type == "ARMATURE":
            bpy.data.objects.remove(o, do_unlink=True)
    arm_data = bpy.data.armatures.new("Rig")
    arm = bpy.data.objects.new("Rig", arm_data)
    bpy.context.scene.collection.objects.link(arm)
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    children = {}
    for n, p in BONES:
        children.setdefault(p, []).append(n)
    eb = {}
    for n, p in BONES:
        b = arm_data.edit_bones.new(n)
        b.head = mathutils.Vector(t[n])
        kids = children.get(n, [])
        if n in ("hips",):
            tail = t["spine"]
        elif kids:
            # follow the main child (not the shoulders for upperChest)
            main = {"upperChest": "neck", "chest": "upperChest"}.get(n, kids[0])
            tail = t[main] if main in t else t[kids[0]]
        else:
            tail = None
        if tail is None:
            if n == "head":
                top = head_top if head_top is not None else t["head"][2] + 0.15
                tail = (t["head"][0], 0, top)
            elif n.endswith("Hand"):
                s = 1 if n.startswith("left") else -1
                tail = (t[n][0], t[n][1] + s * hand_len, t[n][2])
            elif n.endswith("Toes"):
                tail = (t[n][0] + toe_len, t[n][1], t[n][2])
            else:
                tail = (t[n][0], t[n][1], t[n][2] + 0.05)
        b.tail = mathutils.Vector(tail)
        eb[n] = b
    for n, p in BONES:
        if p:
            eb[n].parent = eb[p]
            # keep chains visually connected where heads coincide with parent tails
    bpy.ops.object.mode_set(mode="OBJECT")
    return arm, t


def weigh(obj, arm):
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    arm.select_set(True)
    bpy.context.view_layer.objects.active = arm
    for g in list(obj.vertex_groups):
        obj.vertex_groups.remove(g)
    for m in list(obj.modifiers):
        obj.modifiers.remove(m)
    bpy.ops.object.parent_set(type="ARMATURE_AUTO")
    n = len(obj.data.vertices)
    zero = 0
    for v in obj.data.vertices:
        if not v.groups:
            zero += 1
    return n, zero


def export_weights(obj, arm, path, t):
    names = [n for n, _ in BONES]
    idx = {n: i for i, n in enumerate(names)}
    vg = {g.index: g.name for g in obj.vertex_groups}
    nv = len(obj.data.vertices)
    J = np.zeros((nv, 4), np.uint16)
    W = np.zeros((nv, 4), np.float32)
    for v in obj.data.vertices:
        gs = sorted(((g.weight, idx[vg[g.group]]) for g in v.groups if vg[g.group] in idx), reverse=True)[:4]
        tot = sum(w for w, _ in gs)
        if tot <= 1e-6:
            continue
        for k, (w, bi) in enumerate(gs):
            J[v.index, k] = bi
            W[v.index, k] = w / tot
    np.savez(path, J=J, W=W)
    json.dump({"names": names, "parents": [p for _, p in BONES], "pos": {n: list(map(float, t[n])) for n in names}},
              open(path.replace(".npz", ".json"), "w"))


def seg_dist(P, a, b):
    ab = b - a
    L2 = float(ab @ ab) + 1e-12
    tt = np.clip(((P - a) @ ab) / L2, 0.0, 1.0)
    C = a + tt[:, None] * ab
    return np.linalg.norm(P - C, axis=1)


def own_weights(obj, arm, tau=0.018, smooth_iters=6, side_eps=0.012, head_boost=None):
    """Distance-to-bone-segment weights with left/right constraints and Laplacian smoothing."""
    me = obj.data
    P = np.array([v.co[:] for v in me.vertices], dtype=np.float64)
    names = [n for n, _ in BONES]
    D = np.zeros((len(P), len(names)))
    for i, n in enumerate(names):
        b = arm.data.bones[n]
        a = np.array(b.head_local[:]); c = np.array(b.tail_local[:])
        d = seg_dist(P, a, c)
        if n.startswith("left") and n not in ("leftToes",):
            d = np.where(P[:, 1] < -side_eps, d + 1.0, d)
        if n.startswith("right"):
            d = np.where(P[:, 1] > side_eps, d + 1.0, d)
        if n.startswith("left") and n == "leftToes":
            d = np.where(P[:, 1] < -side_eps, d + 1.0, d)
        D[:, i] = d
    Dm = D - D.min(1, keepdims=True)
    W = np.exp(-Dm / tau)
    W /= W.sum(1, keepdims=True)
    # Laplacian smoothing over mesh edges
    edges = np.array([e.vertices[:] for e in me.edges])
    n = len(P)
    for _ in range(smooth_iters):
        S = np.zeros_like(W); C = np.zeros(n)
        np.add.at(S, edges[:, 0], W[edges[:, 1]]); np.add.at(S, edges[:, 1], W[edges[:, 0]])
        np.add.at(C, edges[:, 0], 1); np.add.at(C, edges[:, 1], 1)
        C = np.maximum(C, 1)
        W = 0.5 * W + 0.5 * S / C[:, None]
    # keep top 4
    keep = np.argsort(-W, axis=1)[:, :4]
    W2 = np.zeros_like(W)
    rows = np.arange(n)[:, None]
    W2[rows, keep] = W[rows, keep]
    W2 /= W2.sum(1, keepdims=True)
    return W2


def apply_groups(obj, arm, W):
    names = [n for n, _ in BONES]
    for g in list(obj.vertex_groups):
        obj.vertex_groups.remove(g)
    vgs = [obj.vertex_groups.new(name=n) for n in names]
    for m in list(obj.modifiers):
        obj.modifiers.remove(m)
    for vi in range(W.shape[0]):
        for bi in np.nonzero(W[vi] > 1e-4)[0]:
            vgs[bi].add([vi], float(W[vi, bi]), "REPLACE")
    mod = obj.modifiers.new("Armature", "ARMATURE")
    mod.object = arm
    obj.parent = arm


def save_weights(W, path, t):
    names = [n for n, _ in BONES]
    nv = W.shape[0]
    J = np.zeros((nv, 4), np.uint16); Wt = np.zeros((nv, 4), np.float32)
    keep = np.argsort(-W, axis=1)[:, :4]
    for k in range(4):
        J[:, k] = keep[:, k]
        Wt[:, k] = W[np.arange(nv), keep[:, k]]
    Wt /= np.maximum(Wt.sum(1, keepdims=True), 1e-9)
    np.savez(path, J=J, W=Wt)
    json.dump({"names": names, "parents": [p for _, p in BONES], "pos": {n: list(map(float, t[n])) for n in names}},
              open(path.replace(".npz", ".json"), "w"))
