//! VRM avatars (0.x and 1.0) into [`Avatar`]: skeleton, humanoid bones, skinned mesh,
//! toon materials (shade, outline width/color, shade shift) and base color textures,
//! plus spring bones.
//!
//! Blend shapes are read for the blink expression and the open-mouth `a` expression.
//! Other expressions and every texture other than the base color are still skipped.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, bail, ensure, Context, Result};
use glam::{Mat4, Quat, Vec3};
use motor_core::{
    AlphaMode, Avatar, HumanBone, Image, Skeleton, SkinMaterial, SkinPart, SkinVertex,
    SpringCollider, SpringGroup, Transform,
};
use serde_json::Value;

use crate::gltf::Glb;

pub fn load_vrm(path: &Path) -> Result<Avatar> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    let fallback_name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    parse_vrm(&bytes, &fallback_name).with_context(|| format!("cannot load {}", path.display()))
}

pub fn parse_vrm(bytes: &[u8], fallback_name: &str) -> Result<Avatar> {
    let glb = Glb::parse(bytes)?;
    let vrm0 = &glb.json["extensions"]["VRM"];
    let vrm1 = &glb.json["extensions"]["VRMC_vrm"];
    ensure!(
        vrm0.is_object() || vrm1.is_object(),
        "the file is glTF but has no VRM extension"
    );
    let is_vrm0 = vrm0.is_object();

    let skeleton = read_skeleton(&glb)?;
    let humanoid = if is_vrm0 {
        read_humanoid_vrm0(vrm0, skeleton.len())?
    } else {
        read_humanoid_vrm1(vrm1, skeleton.len())?
    };
    ensure!(
        humanoid[HumanBone::Hips.index()].is_some(),
        "the avatar's humanoid has no hips"
    );

    let mut geometry = Geometry::default();
    let rest_world = skeleton.rest_world();
    for (node_index, node) in glb.array("nodes").iter().enumerate() {
        if let Some(mesh) = node["mesh"].as_u64() {
            let skin = node["skin"].as_u64().map(|skin| skin as usize);
            geometry
                .add_mesh(&glb, mesh as usize, skin, node_index, &rest_world)
                .with_context(|| format!("mesh {mesh}"))?;
        }
    }
    ensure!(!geometry.indices.is_empty(), "the avatar has no triangles");

    let (materials, images) = read_materials(&glb, is_vrm0, &mut geometry.parts)?;
    let blink = read_expression(&glb, is_vrm0, &geometry, "blink")?;
    let mouth = read_expression(&glb, is_vrm0, &geometry, "a")?;
    let (springs, collider_groups) = if is_vrm0 {
        read_springs_vrm0(vrm0, skeleton.len())
    } else {
        read_springs_vrm1(&glb.json["extensions"]["VRMC_springBone"], skeleton.len())
    };

    let name = if is_vrm0 {
        vrm0["meta"]["title"].as_str()
    } else {
        vrm1["meta"]["name"].as_str()
    }
    .filter(|name| !name.trim().is_empty())
    .unwrap_or(fallback_name)
    .to_owned();

    Ok(Avatar {
        name,
        skeleton,
        humanoid,
        faces_negative_z: is_vrm0,
        joints: geometry.joints,
        inverse_bind: geometry.inverse_bind,
        vertices: geometry.vertices,
        indices: geometry.indices,
        parts: geometry.parts,
        materials,
        images,
        bounds_min: geometry.bounds_min,
        bounds_max: geometry.bounds_max,
        springs,
        collider_groups,
        blink,
        mouth,
    })
}

fn read_skeleton(glb: &Glb) -> Result<Skeleton> {
    let nodes = glb.array("nodes");
    let mut parents = vec![None; nodes.len()];
    let mut names = Vec::with_capacity(nodes.len());
    let mut rest = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        names.push(node["name"].as_str().unwrap_or("").to_owned());
        rest.push(node_transform(node));
        for child in node["children"].as_array().into_iter().flatten() {
            let child = child.as_u64().unwrap_or(u64::MAX) as usize;
            ensure!(child < nodes.len(), "node {index} has a child out of range");
            ensure!(parents[child].is_none(), "node {child} has two parents");
            parents[child] = Some(index);
        }
    }
    Skeleton::new(names, parents, rest).map_err(|error| anyhow!(error))
}

fn node_transform(node: &Value) -> Transform {
    if let Some(matrix) = floats::<16>(&node["matrix"]) {
        return Transform::from_matrix(Mat4::from_cols_array(&matrix));
    }
    let mut transform = Transform::IDENTITY;
    if let Some(t) = floats::<3>(&node["translation"]) {
        transform.translation = Vec3::from_array(t);
    }
    if let Some(r) = floats::<4>(&node["rotation"]) {
        transform.rotation = Quat::from_array(r).normalize();
    }
    if let Some(s) = floats::<3>(&node["scale"]) {
        transform.scale = Vec3::from_array(s);
    }
    transform
}

/// A JSON array of exactly `N` numbers.
fn floats<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let array = value.as_array()?;
    if array.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(array) {
        *slot = item.as_f64()? as f32;
    }
    Some(out)
}

type Humanoid = [Option<usize>; HumanBone::COUNT];

fn read_humanoid_vrm0(vrm: &Value, node_count: usize) -> Result<Humanoid> {
    let mut humanoid = [None; HumanBone::COUNT];
    for entry in vrm["humanoid"]["humanBones"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let (Some(name), Some(node)) = (entry["bone"].as_str(), entry["node"].as_u64()) else {
            continue;
        };
        if let Some(bone) = HumanBone::from_vrm0_name(name) {
            ensure!(
                (node as usize) < node_count,
                "bone {name} points outside the nodes"
            );
            humanoid[bone.index()] = Some(node as usize);
        }
    }
    Ok(humanoid)
}

fn read_humanoid_vrm1(vrm: &Value, node_count: usize) -> Result<Humanoid> {
    let mut humanoid = [None; HumanBone::COUNT];
    for (name, entry) in vrm["humanoid"]["humanBones"]
        .as_object()
        .into_iter()
        .flatten()
    {
        let (Some(bone), Some(node)) = (HumanBone::from_name(name), entry["node"].as_u64()) else {
            continue;
        };
        ensure!(
            (node as usize) < node_count,
            "bone {name} points outside the nodes"
        );
        humanoid[bone.index()] = Some(node as usize);
    }
    Ok(humanoid)
}

#[derive(Default)]
struct Geometry {
    vertices: Vec<SkinVertex>,
    indices: Vec<u32>,
    /// `material` holds the glTF material index until `read_materials` remaps it.
    parts: Vec<SkinPart>,
    joints: Vec<usize>,
    inverse_bind: Vec<Mat4>,
    /// Where each skin's joints start in the palette, and how many it has.
    skin_range: HashMap<usize, (usize, usize)>,
    /// Vertex blocks already added: primitives of a VRM mesh share their vertices.
    blocks: HashMap<VertexKey, u32>,
    /// glTF mesh, primitive, first vertex, and vertex count of each drawn primitive.
    spans: Vec<(usize, usize, u32, u32)>,
    bounds_min: Vec3,
    bounds_max: Vec3,
}

#[derive(PartialEq, Eq, Hash)]
struct VertexKey {
    attributes: [Option<u64>; 5],
    palette_base: usize,
    palette_size: usize,
}

impl Geometry {
    fn add_mesh(
        &mut self,
        glb: &Glb,
        mesh_index: usize,
        skin: Option<usize>,
        node: usize,
        rest_world: &[Mat4],
    ) -> Result<()> {
        let mesh = glb
            .array("meshes")
            .get(mesh_index)
            .ok_or_else(|| anyhow!("does not exist"))?;
        // A mesh without a skin rides on its node: one palette entry, full weight.
        let ((palette_base, palette_size), to_model) = match skin {
            Some(skin) => (self.palette_for_skin(glb, skin)?, Mat4::IDENTITY),
            None => {
                self.joints.push(node);
                self.inverse_bind.push(Mat4::IDENTITY);
                ((self.joints.len() - 1, 1), rest_world[node])
            }
        };
        ensure!(
            self.joints.len() <= u16::MAX as usize,
            "the avatar has more than {} skin joints",
            u16::MAX
        );

        for (primitive_index, primitive) in mesh["primitives"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                continue; // Points and lines.
            }
            let attribute = |name: &str| primitive["attributes"][name].as_u64();
            let key = VertexKey {
                attributes: [
                    attribute("POSITION"),
                    attribute("NORMAL"),
                    attribute("TEXCOORD_0"),
                    attribute("JOINTS_0"),
                    attribute("WEIGHTS_0"),
                ],
                palette_base,
                palette_size,
            };
            let position = key.attributes[0].ok_or_else(|| anyhow!("primitive has no POSITION"))?;
            let base = match self.blocks.get(&key) {
                Some(base) => *base,
                None => {
                    let base = self.vertices.len() as u32;
                    self.add_vertices(glb, &key, position as usize, skin.is_some(), to_model)?;
                    self.blocks.insert(key, base);
                    base
                }
            };
            let vertex_count = self.vertices.len() as u32 - base;
            self.spans
                .push((mesh_index, primitive_index, base, vertex_count));

            let first_index = self.indices.len() as u32;
            match primitive["indices"].as_u64() {
                Some(accessor) => {
                    let indices = glb.uints(accessor as usize, 1)?;
                    self.indices.reserve(indices.len());
                    for index in indices {
                        ensure!(
                            index < vertex_count,
                            "index {index} of {vertex_count} vertices"
                        );
                        self.indices.push(base + index);
                    }
                }
                None => self.indices.extend(base..base + vertex_count),
            }
            let index_count = self.indices.len() as u32 - first_index;
            if index_count >= 3 {
                self.parts.push(SkinPart {
                    first_index,
                    index_count: index_count - index_count % 3,
                    material: primitive["material"]
                        .as_u64()
                        .map_or(usize::MAX, |m| m as usize),
                });
            }
        }
        Ok(())
    }

    /// Palette range `(first entry, count)` of a skin, adding it on first use.
    fn palette_for_skin(&mut self, glb: &Glb, skin_index: usize) -> Result<(usize, usize)> {
        if let Some(range) = self.skin_range.get(&skin_index) {
            return Ok(*range);
        }
        let skin = glb
            .array("skins")
            .get(skin_index)
            .ok_or_else(|| anyhow!("skin {skin_index} does not exist"))?;
        let node_count = glb.array("nodes").len();
        let mut joints = Vec::new();
        for joint in skin["joints"].as_array().into_iter().flatten() {
            let joint = joint.as_u64().unwrap_or(u64::MAX) as usize;
            ensure!(
                joint < node_count,
                "skin {skin_index} has a joint out of range"
            );
            joints.push(joint);
        }
        ensure!(!joints.is_empty(), "skin {skin_index} has no joints");
        let inverse_bind: Vec<Mat4> = match skin["inverseBindMatrices"].as_u64() {
            Some(accessor) => glb
                .floats(accessor as usize, 16)?
                .chunks_exact(16)
                .map(Mat4::from_cols_slice)
                .collect(),
            None => vec![Mat4::IDENTITY; joints.len()],
        };
        ensure!(
            inverse_bind.len() == joints.len(),
            "skin {skin_index} has {} joints and {} bind matrices",
            joints.len(),
            inverse_bind.len()
        );

        // VRM files repeat the same skin once per mesh. Share the palette entries.
        let count = joints.len();
        let existing = (0..self.joints.len().saturating_sub(count - 1)).find(|start| {
            self.joints[*start..*start + count] == joints[..]
                && self.inverse_bind[*start..*start + count] == inverse_bind[..]
        });
        let base = existing.unwrap_or_else(|| {
            let base = self.joints.len();
            self.joints.extend_from_slice(&joints);
            self.inverse_bind.extend_from_slice(&inverse_bind);
            base
        });
        self.skin_range.insert(skin_index, (base, count));
        Ok((base, count))
    }

    fn add_vertices(
        &mut self,
        glb: &Glb,
        key: &VertexKey,
        position: usize,
        skinned: bool,
        to_model: Mat4,
    ) -> Result<()> {
        let positions = glb.floats(position, 3)?;
        let count = positions.len() / 3;
        let optional = |slot: usize, width: usize| -> Result<Option<Vec<f32>>> {
            match key.attributes[slot] {
                Some(accessor) => {
                    let values = glb.floats(accessor as usize, width)?;
                    ensure!(values.len() == count * width, "attribute lengths differ");
                    Ok(Some(values))
                }
                None => Ok(None),
            }
        };
        let normals = optional(1, 3)?;
        let uvs = optional(2, 2)?;
        let weights = if skinned { optional(4, 4)? } else { None };
        let joints = match key.attributes[3].filter(|_| skinned) {
            Some(accessor) => {
                let joints = glb.uints(accessor as usize, 4)?;
                ensure!(joints.len() == count * 4, "attribute lengths differ");
                Some(joints)
            }
            None => None,
        };
        let palette_size = key.palette_size;

        if self.vertices.is_empty() {
            self.bounds_min = Vec3::splat(f32::MAX);
            self.bounds_max = Vec3::splat(f32::MIN);
        }
        self.vertices.reserve(count);
        for v in 0..count {
            let position = Vec3::from_slice(&positions[v * 3..]);
            let model_position = to_model.transform_point3(position);
            self.bounds_min = self.bounds_min.min(model_position);
            self.bounds_max = self.bounds_max.max(model_position);

            let mut vertex = SkinVertex {
                position: position.to_array(),
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
                joints: [key.palette_base as u16; 4],
                weights: [1.0, 0.0, 0.0, 0.0],
            };
            if let Some(normals) = &normals {
                let normal = Vec3::from_slice(&normals[v * 3..]).normalize_or_zero();
                if normal != Vec3::ZERO {
                    vertex.normal = normal.to_array();
                }
            }
            if let Some(uvs) = &uvs {
                vertex.uv = [uvs[v * 2], uvs[v * 2 + 1]];
            }
            if let (Some(joints), Some(weights)) = (&joints, &weights) {
                let mut total = 0.0;
                for slot in 0..4 {
                    let weight = weights[v * 4 + slot].max(0.0);
                    let joint = joints[v * 4 + slot] as usize;
                    // A joint index only matters where it carries weight.
                    ensure!(
                        weight == 0.0 || joint < palette_size,
                        "vertex {v} uses joint {joint} of {palette_size}"
                    );
                    vertex.joints[slot] = (key.palette_base + joint.min(palette_size - 1)) as u16;
                    vertex.weights[slot] = weight;
                    total += weight;
                }
                if total > 1.0e-6 {
                    vertex.weights.iter_mut().for_each(|w| *w /= total);
                } else {
                    vertex.weights = [1.0, 0.0, 0.0, 0.0];
                }
            }
            self.vertices.push(vertex);
        }
        Ok(())
    }
}

/// Morph deltas for one VRM preset, one entry per avatar vertex. A missing preset stays empty.
/// VRM 0 names the open mouth `a`. VRM 1 names it `aa`.
fn read_expression(
    glb: &Glb,
    is_vrm0: bool,
    geometry: &Geometry,
    preset: &str,
) -> Result<Vec<[f32; 6]>> {
    let mut binds = Vec::new();
    if is_vrm0 {
        let groups = glb.json["extensions"]["VRM"]["blendShapeMaster"]["blendShapeGroups"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for group in groups {
            let name = group["presetName"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase();
            if name != preset {
                continue;
            }
            for bind in group["binds"].as_array().into_iter().flatten() {
                let mesh = bind["mesh"].as_u64().unwrap_or(u64::MAX) as usize;
                let index = bind["index"].as_u64().unwrap_or(u64::MAX) as usize;
                let weight = bind["weight"].as_f64().unwrap_or(100.0) as f32 / 100.0;
                binds.push((mesh, index, weight));
            }
        }
    } else {
        let key = if preset == "a" { "aa" } else { preset };
        let expression = &glb.json["extensions"]["VRMC_vrm"]["expressions"]["preset"][key];
        for bind in expression["morphTargetBinds"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let node = bind["node"].as_u64().unwrap_or(u64::MAX) as usize;
            let mesh = glb
                .array("nodes")
                .get(node)
                .and_then(|node| node["mesh"].as_u64())
                .unwrap_or(u64::MAX) as usize;
            let index = bind["index"].as_u64().unwrap_or(u64::MAX) as usize;
            let weight = bind["weight"].as_f64().unwrap_or(1.0) as f32;
            binds.push((mesh, index, weight));
        }
    }
    if binds.is_empty() {
        return Ok(Vec::new());
    }

    let mut blink = vec![[0.0; 6]; geometry.vertices.len()];
    let mut touched = false;
    for (mesh, index, weight) in binds {
        if weight == 0.0 {
            continue;
        }
        let Some(model) = glb.array("meshes").get(mesh) else {
            continue;
        };
        let Some(primitives) = model["primitives"].as_array() else {
            continue;
        };
        for (primitive_index, primitive) in primitives.iter().enumerate() {
            let Some(target) = primitive["targets"]
                .as_array()
                .and_then(|targets| targets.get(index))
            else {
                continue;
            };
            let Some(span) = geometry.spans.iter().find(|(span_mesh, span_prim, _, _)| {
                *span_mesh == mesh && *span_prim == primitive_index
            }) else {
                continue;
            };
            let count = span.3 as usize;
            if let Some(accessor) = target["POSITION"].as_u64() {
                let values = glb.floats(accessor as usize, 3)?;
                ensure!(
                    values.len() == count * 3,
                    "blink positions do not match the face vertices"
                );
                for vertex in 0..count {
                    let slot = &mut blink[span.2 as usize + vertex];
                    slot[0] = values[vertex * 3] * weight;
                    slot[1] = values[vertex * 3 + 1] * weight;
                    slot[2] = values[vertex * 3 + 2] * weight;
                    touched = true;
                }
            }
            if let Some(accessor) = target["NORMAL"].as_u64() {
                let values = glb.floats(accessor as usize, 3)?;
                ensure!(
                    values.len() == count * 3,
                    "blink normals do not match the face vertices"
                );
                for vertex in 0..count {
                    let slot = &mut blink[span.2 as usize + vertex];
                    slot[3] = values[vertex * 3] * weight;
                    slot[4] = values[vertex * 3 + 1] * weight;
                    slot[5] = values[vertex * 3 + 2] * weight;
                }
            }
        }
    }
    if touched {
        Ok(blink)
    } else {
        Ok(Vec::new())
    }
}

/// Builds the materials the parts use and decodes the textures those need.
/// Rewrites each part's `material` from a glTF index to an index into the result.
fn read_materials(
    glb: &Glb,
    is_vrm0: bool,
    parts: &mut [SkinPart],
) -> Result<(Vec<SkinMaterial>, Vec<Image>)> {
    let sources = glb.array("materials");
    let vrm0_properties = glb.json["extensions"]["VRM"]["materialProperties"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);

    let mut materials = Vec::new();
    let mut remap: HashMap<usize, usize> = HashMap::new();
    // glTF image index → slot in the decoded list.
    let mut image_slots: HashMap<usize, usize> = HashMap::new();
    for part in parts.iter_mut() {
        let source_index = part.material;
        if let Some(index) = remap.get(&source_index) {
            part.material = *index;
            continue;
        }
        let mut material = SkinMaterial {
            name: String::new(),
            base_color: [1.0; 4],
            shade_color: [0.75; 3],
            texture: None,
            alpha: AlphaMode::Opaque,
            double_sided: false,
            order: 0,
            shade_shift: 0.0,
            outline_width: 0.0,
            outline_color: [0.02, 0.02, 0.04],
        };
        if let Some(source) = sources.get(source_index) {
            material.name = source["name"].as_str().unwrap_or("").to_owned();
            let pbr = &source["pbrMetallicRoughness"];
            if let Some(color) = floats::<4>(&pbr["baseColorFactor"]) {
                material.base_color = color;
            }
            material.double_sided = source["doubleSided"].as_bool().unwrap_or(false);
            material.alpha = match source["alphaMode"].as_str().unwrap_or("OPAQUE") {
                "MASK" => AlphaMode::Mask(source["alphaCutoff"].as_f64().unwrap_or(0.5) as f32),
                "BLEND" => AlphaMode::Blend,
                _ => AlphaMode::Opaque,
            };
            if let Some(texture) = pbr["baseColorTexture"]["index"].as_u64() {
                let image = glb
                    .array("textures")
                    .get(texture as usize)
                    .and_then(|texture| texture["source"].as_u64());
                if let Some(image) = image {
                    let next = image_slots.len();
                    material.texture = Some(*image_slots.entry(image as usize).or_insert(next));
                }
            }
            if is_vrm0 {
                if let Some(properties) = vrm0_properties.get(source_index) {
                    // Unity stores these colors gamma-encoded.
                    if let Some(shade) = floats::<4>(&properties["vectorProperties"]["_ShadeColor"])
                    {
                        material.shade_color = [shade[0], shade[1], shade[2]].map(srgb_to_linear);
                    }
                    if let Some(outline) =
                        floats::<4>(&properties["vectorProperties"]["_OutlineColor"])
                    {
                        material.outline_color =
                            [outline[0], outline[1], outline[2]].map(srgb_to_linear);
                    }
                    if let Some(width) = properties["floatProperties"]["_OutlineWidth"]
                        .as_f64()
                        .map(|v| v as f32)
                    {
                        // Unity outline width is roughly world cm; keep a usable game scale.
                        material.outline_width = (width * 0.01).clamp(0.0, 0.05);
                    }
                    if let Some(shift) = properties["floatProperties"]["_ShadeShift"]
                        .as_f64()
                        .map(|v| v as f32)
                    {
                        material.shade_shift = shift.clamp(-1.0, 1.0);
                    }
                    material.order = properties["renderQueue"].as_i64().unwrap_or(0) as i32;
                }
            } else {
                let mtoon = &source["extensions"]["VRMC_materials_mtoon"];
                if let Some(shade) = floats::<3>(&mtoon["shadeColorFactor"]) {
                    material.shade_color = shade;
                }
                if let Some(outline) = floats::<3>(&mtoon["outlineColorFactor"]) {
                    material.outline_color = outline;
                }
                if let Some(width) = mtoon["outlineWidthFactor"].as_f64().map(|v| v as f32) {
                    material.outline_width = width.clamp(0.0, 0.05);
                }
                if let Some(shift) = mtoon["shadingShiftFactor"].as_f64().map(|v| v as f32) {
                    material.shade_shift = shift.clamp(-1.0, 1.0);
                }
                material.order = mtoon["renderQueueOffsetNumber"].as_i64().unwrap_or(0) as i32;
            }
        }
        remap.insert(source_index, materials.len());
        part.material = materials.len();
        materials.push(material);
    }

    // Decoding PNGs is most of the load time; spread it over the cores on native.
    let mut wanted: Vec<(usize, usize)> = image_slots.into_iter().collect();
    wanted.sort_by_key(|(_, slot)| *slot);
    #[cfg(target_arch = "wasm32")]
    let images = wanted
        .iter()
        .map(|&(image, _)| decode_image(glb, image))
        .collect::<Result<Vec<_>>>()?;
    #[cfg(not(target_arch = "wasm32"))]
    let images = {
        let mut decoded: Vec<Option<Result<Image>>> = wanted.iter().map(|_| None).collect();
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        let chunk = wanted.len().div_ceil(workers).max(1);
        std::thread::scope(|scope| {
            for (jobs, results) in wanted.chunks(chunk).zip(decoded.chunks_mut(chunk)) {
                scope.spawn(move || {
                    for ((image, _), result) in jobs.iter().zip(results) {
                        *result = Some(decode_image(glb, *image));
                    }
                });
            }
        });
        decoded
            .into_iter()
            .map(|result| result.unwrap_or_else(|| Err(anyhow!("image decode job missing"))))
            .collect::<Result<Vec<_>>>()?
    };
    Ok((materials, images))
}

fn read_springs_vrm0(
    vrm0: &Value,
    node_count: usize,
) -> (Vec<SpringGroup>, Vec<Vec<SpringCollider>>) {
    let sec = &vrm0["secondaryAnimation"];
    let mut collider_groups = Vec::new();
    for cg in sec["colliderGroups"].as_array().into_iter().flatten() {
        let Some(node) = cg["node"].as_u64().map(|n| n as usize) else {
            collider_groups.push(Vec::new());
            continue;
        };
        if node >= node_count {
            collider_groups.push(Vec::new());
            continue;
        }
        let mut list = Vec::new();
        for col in cg["colliders"].as_array().into_iter().flatten() {
            let off = &col["offset"];
            let offset = Vec3::new(
                off["x"].as_f64().unwrap_or(0.0) as f32,
                off["y"].as_f64().unwrap_or(0.0) as f32,
                off["z"].as_f64().unwrap_or(0.0) as f32,
            );
            let radius = col["radius"].as_f64().unwrap_or(0.0) as f32;
            list.push(SpringCollider {
                node,
                offset,
                radius,
            });
        }
        collider_groups.push(list);
    }

    let mut springs = Vec::new();
    for bg in sec["boneGroups"].as_array().into_iter().flatten() {
        let bones: Vec<usize> = bg["bones"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().map(|n| n as usize))
            .filter(|&n| n < node_count)
            .collect();
        if bones.is_empty() {
            continue;
        }
        let g = &bg["gravityDir"];
        let gravity_dir = Vec3::new(
            g["x"].as_f64().unwrap_or(0.0) as f32,
            g["y"].as_f64().unwrap_or(-1.0) as f32,
            g["z"].as_f64().unwrap_or(0.0) as f32,
        )
        .normalize_or(Vec3::NEG_Y);
        let cgs: Vec<usize> = bg["colliderGroups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().map(|n| n as usize))
            .filter(|&n| n < collider_groups.len())
            .collect();
        springs.push(SpringGroup {
            stiffness: bg["stiffiness"]
                .as_f64()
                .or_else(|| bg["stiffness"].as_f64())
                .unwrap_or(0.5) as f32,
            gravity_power: bg["gravityPower"].as_f64().unwrap_or(0.0) as f32,
            gravity_dir,
            drag_force: bg["dragForce"].as_f64().unwrap_or(0.3) as f32,
            hit_radius: bg["hitRadius"].as_f64().unwrap_or(0.02) as f32,
            bones,
            collider_groups: cgs,
        });
    }
    (springs, collider_groups)
}

fn read_springs_vrm1(
    vrm1: &Value,
    node_count: usize,
) -> (Vec<SpringGroup>, Vec<Vec<SpringCollider>>) {
    if !vrm1.is_object() {
        return (Vec::new(), Vec::new());
    }
    let cols: Vec<Option<SpringCollider>> = vrm1["colliders"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let node = c["node"].as_u64()? as usize;
            if node >= node_count {
                return None;
            }
            let shape = &c["shape"]["sphere"];
            let off = floats::<3>(&shape["offset"]).unwrap_or([0.0; 3]);
            let radius = shape["radius"].as_f64().unwrap_or(0.0) as f32;
            Some(SpringCollider {
                node,
                offset: Vec3::from_array(off),
                radius,
            })
        })
        .collect();
    let collider_groups: Vec<Vec<SpringCollider>> = vrm1["colliderGroups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|cg| {
            cg["colliders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| {
                    v.as_u64()
                        .and_then(|i| cols.get(i as usize).copied().flatten())
                })
                .collect()
        })
        .collect();

    let mut springs = Vec::new();
    for sp in vrm1["springs"].as_array().into_iter().flatten() {
        let mut joints = sp["joints"].as_array().into_iter().flatten();
        let Some(first) = joints.next() else {
            continue;
        };
        let Some(root_node) = first["node"].as_u64().map(|n| n as usize) else {
            continue;
        };
        if root_node >= node_count {
            continue;
        }
        let g = floats::<3>(&first["gravityDir"]).unwrap_or([0.0, -1.0, 0.0]);
        let cgs = sp["colliderGroups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().map(|i| i as usize))
            .filter(|&i| i < collider_groups.len())
            .collect();
        springs.push(SpringGroup {
            stiffness: first["stiffness"].as_f64().unwrap_or(0.6) as f32,
            gravity_power: first["gravityPower"].as_f64().unwrap_or(0.0) as f32,
            gravity_dir: Vec3::from_array(g).normalize_or(Vec3::NEG_Y),
            drag_force: first["dragForce"].as_f64().unwrap_or(0.3) as f32,
            hit_radius: first["hitRadius"].as_f64().unwrap_or(0.02) as f32,
            bones: vec![root_node],
            collider_groups: cgs,
        });
    }
    (springs, collider_groups)
}

fn decode_image(glb: &Glb, index: usize) -> Result<Image> {
    let decoded = image::load_from_memory(glb.image_bytes(index)?)
        .with_context(|| format!("cannot decode image {index}"))?
        .into_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        bail!("image {index} is empty");
    }
    Ok(Image {
        width,
        height,
        rgba: decoded.into_raw(),
    })
}

fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}
