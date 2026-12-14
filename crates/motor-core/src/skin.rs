//! A skinned, textured character as plain data. Loaders fill it, the renderer draws it.

use glam::{Mat4, Vec3};

use crate::anim::Skeleton;
use crate::human::HumanBone;

/// Vertex of a skinned mesh. `joints` index the avatar's palette, not skeleton nodes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkinVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    Opaque,
    /// Texels with alpha under the cutoff are holes.
    Mask(f32),
    /// Blended over what is behind. Drawn after everything opaque.
    Blend,
}

#[derive(Clone, Debug)]
pub struct SkinMaterial {
    pub name: String,
    /// Linear RGBA multiplied with the texture.
    pub base_color: [f32; 4],
    /// Linear tint of the side facing away from the light (the toon "shade" color).
    pub shade_color: [f32; 3],
    /// Index into [`Avatar::images`].
    pub texture: Option<usize>,
    pub alpha: AlphaMode,
    pub double_sided: bool,
    /// Draw order among blended materials, lowest first.
    pub order: i32,
    /// MToon shade shift (-1..1). Positive grows the lit area.
    pub shade_shift: f32,
    /// World-space outline extrusion from MToon `outlineWidthFactor` (0 = use renderer default).
    pub outline_width: f32,
    /// Linear RGB outline color from MToon (black when unset).
    pub outline_color: [f32; 3],
}

/// A run of triangles drawn with one material.
#[derive(Clone, Copy, Debug)]
pub struct SkinPart {
    pub first_index: u32,
    pub index_count: u32,
    pub material: usize,
}

/// 8-bit sRGB color with straight alpha, rows top to bottom.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Sphere collider attached to a skeleton node for hair/skirt spring physics.
#[derive(Clone, Copy, Debug)]
pub struct SpringCollider {
    pub node: usize,
    pub offset: Vec3,
    pub radius: f32,
}

/// VRM secondary animation chain (hair, skirt, ribbons).
#[derive(Clone, Debug)]
pub struct SpringGroup {
    pub stiffness: f32,
    pub gravity_power: f32,
    pub gravity_dir: Vec3,
    pub drag_force: f32,
    pub hit_radius: f32,
    pub bones: Vec<usize>,
    pub collider_groups: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Avatar {
    pub name: String,
    pub skeleton: Skeleton,
    /// Skeleton node of each humanoid bone the avatar has.
    pub humanoid: [Option<usize>; HumanBone::COUNT],
    /// VRM 0.x avatars look down -Z in their file; VRM 1.0 avatars look down +Z.
    pub faces_negative_z: bool,
    /// Skeleton node behind each palette entry.
    pub joints: Vec<usize>,
    /// Mesh space to joint space, one per palette entry.
    pub inverse_bind: Vec<Mat4>,
    pub vertices: Vec<SkinVertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<SkinPart>,
    pub materials: Vec<SkinMaterial>,
    pub images: Vec<Image>,
    /// Box around the mesh in its rest pose, in model space.
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub springs: Vec<SpringGroup>,
    pub collider_groups: Vec<Vec<SpringCollider>>,
    /// Per-vertex blink deltas, `position.xyz` then `normal.xyz`. Empty when the file has no blink.
    pub blink: Vec<[f32; 6]>,
    /// Per-vertex mouth deltas for the VRM `a` / `aa` expression. Empty when the file has no mouth.
    pub mouth: Vec<[f32; 6]>,
}

impl Avatar {
    /// Distance from the lowest to the highest vertex in the rest pose.
    pub fn height(&self) -> f32 {
        self.bounds_max.y - self.bounds_min.y
    }

    /// The matrices the skinning shader needs, from the world matrix of every node.
    pub fn palette(&self, world: &[Mat4], out: &mut Vec<Mat4>) {
        out.clear();
        out.extend(
            self.joints
                .iter()
                .zip(&self.inverse_bind)
                .map(|(node, inverse_bind)| world[*node] * *inverse_bind),
        );
    }
}

const _: () = assert!(std::mem::size_of::<SkinVertex>() == 56);
