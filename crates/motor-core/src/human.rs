//! The humanoid skeleton every VRM avatar shares. Animations are stored per `HumanBone`,
//! so one clip drives any avatar.

/// VRM 1.0 humanoid bones. Parents come before children.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum HumanBone {
    Hips,
    Spine,
    Chest,
    UpperChest,
    Neck,
    Head,
    LeftEye,
    RightEye,
    Jaw,
    LeftUpperLeg,
    LeftLowerLeg,
    LeftFoot,
    LeftToes,
    RightUpperLeg,
    RightLowerLeg,
    RightFoot,
    RightToes,
    LeftShoulder,
    LeftUpperArm,
    LeftLowerArm,
    LeftHand,
    RightShoulder,
    RightUpperArm,
    RightLowerArm,
    RightHand,
    LeftThumbMetacarpal,
    LeftThumbProximal,
    LeftThumbDistal,
    LeftIndexProximal,
    LeftIndexIntermediate,
    LeftIndexDistal,
    LeftMiddleProximal,
    LeftMiddleIntermediate,
    LeftMiddleDistal,
    LeftRingProximal,
    LeftRingIntermediate,
    LeftRingDistal,
    LeftLittleProximal,
    LeftLittleIntermediate,
    LeftLittleDistal,
    RightThumbMetacarpal,
    RightThumbProximal,
    RightThumbDistal,
    RightIndexProximal,
    RightIndexIntermediate,
    RightIndexDistal,
    RightMiddleProximal,
    RightMiddleIntermediate,
    RightMiddleDistal,
    RightRingProximal,
    RightRingIntermediate,
    RightRingDistal,
    RightLittleProximal,
    RightLittleIntermediate,
    RightLittleDistal,
}

use HumanBone::*;

/// Name in VRM 1.0 files, and the bone it hangs from. Indexed by `HumanBone as usize`.
const TABLE: [(HumanBone, &str, Option<HumanBone>); HumanBone::COUNT] = [
    (Hips, "hips", None),
    (Spine, "spine", Some(Hips)),
    (Chest, "chest", Some(Spine)),
    (UpperChest, "upperChest", Some(Chest)),
    (Neck, "neck", Some(UpperChest)),
    (Head, "head", Some(Neck)),
    (LeftEye, "leftEye", Some(Head)),
    (RightEye, "rightEye", Some(Head)),
    (Jaw, "jaw", Some(Head)),
    (LeftUpperLeg, "leftUpperLeg", Some(Hips)),
    (LeftLowerLeg, "leftLowerLeg", Some(LeftUpperLeg)),
    (LeftFoot, "leftFoot", Some(LeftLowerLeg)),
    (LeftToes, "leftToes", Some(LeftFoot)),
    (RightUpperLeg, "rightUpperLeg", Some(Hips)),
    (RightLowerLeg, "rightLowerLeg", Some(RightUpperLeg)),
    (RightFoot, "rightFoot", Some(RightLowerLeg)),
    (RightToes, "rightToes", Some(RightFoot)),
    (LeftShoulder, "leftShoulder", Some(UpperChest)),
    (LeftUpperArm, "leftUpperArm", Some(LeftShoulder)),
    (LeftLowerArm, "leftLowerArm", Some(LeftUpperArm)),
    (LeftHand, "leftHand", Some(LeftLowerArm)),
    (RightShoulder, "rightShoulder", Some(UpperChest)),
    (RightUpperArm, "rightUpperArm", Some(RightShoulder)),
    (RightLowerArm, "rightLowerArm", Some(RightUpperArm)),
    (RightHand, "rightHand", Some(RightLowerArm)),
    (LeftThumbMetacarpal, "leftThumbMetacarpal", Some(LeftHand)),
    (
        LeftThumbProximal,
        "leftThumbProximal",
        Some(LeftThumbMetacarpal),
    ),
    (LeftThumbDistal, "leftThumbDistal", Some(LeftThumbProximal)),
    (LeftIndexProximal, "leftIndexProximal", Some(LeftHand)),
    (
        LeftIndexIntermediate,
        "leftIndexIntermediate",
        Some(LeftIndexProximal),
    ),
    (
        LeftIndexDistal,
        "leftIndexDistal",
        Some(LeftIndexIntermediate),
    ),
    (LeftMiddleProximal, "leftMiddleProximal", Some(LeftHand)),
    (
        LeftMiddleIntermediate,
        "leftMiddleIntermediate",
        Some(LeftMiddleProximal),
    ),
    (
        LeftMiddleDistal,
        "leftMiddleDistal",
        Some(LeftMiddleIntermediate),
    ),
    (LeftRingProximal, "leftRingProximal", Some(LeftHand)),
    (
        LeftRingIntermediate,
        "leftRingIntermediate",
        Some(LeftRingProximal),
    ),
    (LeftRingDistal, "leftRingDistal", Some(LeftRingIntermediate)),
    (LeftLittleProximal, "leftLittleProximal", Some(LeftHand)),
    (
        LeftLittleIntermediate,
        "leftLittleIntermediate",
        Some(LeftLittleProximal),
    ),
    (
        LeftLittleDistal,
        "leftLittleDistal",
        Some(LeftLittleIntermediate),
    ),
    (
        RightThumbMetacarpal,
        "rightThumbMetacarpal",
        Some(RightHand),
    ),
    (
        RightThumbProximal,
        "rightThumbProximal",
        Some(RightThumbMetacarpal),
    ),
    (
        RightThumbDistal,
        "rightThumbDistal",
        Some(RightThumbProximal),
    ),
    (RightIndexProximal, "rightIndexProximal", Some(RightHand)),
    (
        RightIndexIntermediate,
        "rightIndexIntermediate",
        Some(RightIndexProximal),
    ),
    (
        RightIndexDistal,
        "rightIndexDistal",
        Some(RightIndexIntermediate),
    ),
    (RightMiddleProximal, "rightMiddleProximal", Some(RightHand)),
    (
        RightMiddleIntermediate,
        "rightMiddleIntermediate",
        Some(RightMiddleProximal),
    ),
    (
        RightMiddleDistal,
        "rightMiddleDistal",
        Some(RightMiddleIntermediate),
    ),
    (RightRingProximal, "rightRingProximal", Some(RightHand)),
    (
        RightRingIntermediate,
        "rightRingIntermediate",
        Some(RightRingProximal),
    ),
    (
        RightRingDistal,
        "rightRingDistal",
        Some(RightRingIntermediate),
    ),
    (RightLittleProximal, "rightLittleProximal", Some(RightHand)),
    (
        RightLittleIntermediate,
        "rightLittleIntermediate",
        Some(RightLittleProximal),
    ),
    (
        RightLittleDistal,
        "rightLittleDistal",
        Some(RightLittleIntermediate),
    ),
];

impl HumanBone {
    pub const COUNT: usize = 55;

    /// Every bone, parents before children.
    pub fn all() -> impl Iterator<Item = HumanBone> {
        TABLE.iter().map(|entry| entry.0)
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// The name used in VRM 1.0 and `.vrma` files.
    pub fn name(self) -> &'static str {
        TABLE[self.index()].1
    }

    /// The bone this one hangs from in the humanoid. `None` for the hips.
    pub fn parent(self) -> Option<HumanBone> {
        TABLE[self.index()].2
    }

    pub fn from_name(name: &str) -> Option<HumanBone> {
        TABLE.iter().find(|entry| entry.1 == name).map(|e| e.0)
    }

    /// VRM 0.x names the three thumb bones one step further out than VRM 1.0 does.
    pub fn from_vrm0_name(name: &str) -> Option<HumanBone> {
        match name {
            "leftThumbProximal" => Some(LeftThumbMetacarpal),
            "leftThumbIntermediate" => Some(LeftThumbProximal),
            "rightThumbProximal" => Some(RightThumbMetacarpal),
            "rightThumbIntermediate" => Some(RightThumbProximal),
            other => Self::from_name(other),
        }
    }

    /// Bone names of a Mixamo rig, without the `mixamorig:` prefix.
    pub fn from_mixamo_name(name: &str) -> Option<HumanBone> {
        let (side, rest) = if let Some(rest) = name.strip_prefix("Left") {
            (Some(false), rest)
        } else if let Some(rest) = name.strip_prefix("Right") {
            (Some(true), rest)
        } else {
            (None, name)
        };
        let Some(right) = side else {
            return match rest {
                "Hips" => Some(Hips),
                "Spine" => Some(Spine),
                "Spine1" => Some(Chest),
                "Spine2" => Some(UpperChest),
                "Neck" => Some(Neck),
                "Head" => Some(Head),
                _ => None,
            };
        };
        let left = match rest {
            "UpLeg" => LeftUpperLeg,
            "Leg" => LeftLowerLeg,
            "Foot" => LeftFoot,
            "ToeBase" => LeftToes,
            "Shoulder" => LeftShoulder,
            "Arm" => LeftUpperArm,
            "ForeArm" => LeftLowerArm,
            "Hand" => LeftHand,
            "HandThumb1" => LeftThumbMetacarpal,
            "HandThumb2" => LeftThumbProximal,
            "HandThumb3" => LeftThumbDistal,
            "HandIndex1" => LeftIndexProximal,
            "HandIndex2" => LeftIndexIntermediate,
            "HandIndex3" => LeftIndexDistal,
            "HandMiddle1" => LeftMiddleProximal,
            "HandMiddle2" => LeftMiddleIntermediate,
            "HandMiddle3" => LeftMiddleDistal,
            "HandRing1" => LeftRingProximal,
            "HandRing2" => LeftRingIntermediate,
            "HandRing3" => LeftRingDistal,
            "HandPinky1" => LeftLittleProximal,
            "HandPinky2" => LeftLittleIntermediate,
            "HandPinky3" => LeftLittleDistal,
            _ => return None,
        };
        Some(if right { left.mirrored() } else { left })
    }

    /// The same bone on the other side of the body. Bones on the middle return themselves.
    pub fn mirrored(self) -> HumanBone {
        let name = self.name();
        let other = if let Some(rest) = name.strip_prefix("left") {
            format!("right{rest}")
        } else if let Some(rest) = name.strip_prefix("right") {
            format!("left{rest}")
        } else {
            return self;
        };
        Self::from_name(&other).expect("every sided bone has a twin")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_matches_the_enum_and_lists_parents_first() {
        for (index, (bone, name, parent)) in TABLE.iter().enumerate() {
            assert_eq!(bone.index(), index, "{name} is out of order");
            assert_eq!(HumanBone::from_name(name), Some(*bone));
            if let Some(parent) = parent {
                assert!(parent.index() < index, "{name} comes before its parent");
            }
        }
        assert_eq!(HumanBone::all().count(), HumanBone::COUNT);
    }

    #[test]
    fn names_from_other_rigs_map_to_the_same_bones() {
        assert_eq!(HumanBone::from_mixamo_name("Spine2"), Some(UpperChest));
        assert_eq!(
            HumanBone::from_mixamo_name("LeftForeArm"),
            Some(LeftLowerArm)
        );
        assert_eq!(
            HumanBone::from_mixamo_name("RightHandPinky3"),
            Some(RightLittleDistal)
        );
        assert_eq!(HumanBone::from_mixamo_name("HeadTop_End"), None);
        // VRM 0.x "proximal" thumb is the 1.0 metacarpal.
        assert_eq!(
            HumanBone::from_vrm0_name("leftThumbProximal"),
            Some(LeftThumbMetacarpal)
        );
        assert_eq!(
            HumanBone::from_vrm0_name("leftThumbDistal"),
            Some(LeftThumbDistal)
        );
        assert_eq!(LeftFoot.mirrored(), RightFoot);
        assert_eq!(Head.mirrored(), Head);
    }
}
