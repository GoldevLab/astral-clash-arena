//! The binary glTF container (`.glb`, which is also what `.vrm` and `.vrma` are)
//! and typed access to its buffers. Only what avatars need: no sparse accessors,
//! no external buffers.

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::Value;

const MAGIC: u32 = 0x4654_6C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;

pub struct Glb {
    pub json: Value,
    bin: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq)]
enum Component {
    I8,
    U8,
    I16,
    U16,
    U32,
    F32,
}

impl Component {
    fn from_gl(code: u64) -> Result<Self> {
        Ok(match code {
            5120 => Self::I8,
            5121 => Self::U8,
            5122 => Self::I16,
            5123 => Self::U16,
            5125 => Self::U32,
            5126 => Self::F32,
            other => bail!("unknown accessor component type {other}"),
        })
    }

    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
        }
    }
}

/// A typed window into the binary chunk.
struct Accessor<'a> {
    /// `None` when the accessor has no buffer view: glTF defines that as all zeros.
    data: Option<&'a [u8]>,
    stride: usize,
    count: usize,
    component: Component,
    width: usize,
    normalized: bool,
}

impl Glb {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= 12, "file is too short to be a GLB");
        ensure!(u32_at(bytes, 0) == MAGIC, "not a GLB file (bad magic)");
        let version = u32_at(bytes, 4);
        ensure!(version == 2, "GLB version {version} is not supported");
        let total = (u32_at(bytes, 8) as usize).min(bytes.len());

        let mut json = None;
        let mut bin = Vec::new();
        let mut offset = 12;
        while offset + 8 <= total {
            let length = u32_at(bytes, offset) as usize;
            let kind = u32_at(bytes, offset + 4);
            let start = offset + 8;
            let end = start
                .checked_add(length)
                .filter(|end| *end <= bytes.len())
                .ok_or_else(|| anyhow!("GLB chunk runs past the end of the file"))?;
            match kind {
                CHUNK_JSON => json = Some(serde_json::from_slice(&bytes[start..end])?),
                CHUNK_BIN if bin.is_empty() => bin = bytes[start..end].to_vec(),
                _ => {}
            }
            // Chunks are padded to 4 bytes.
            offset = end.div_ceil(4) * 4;
        }
        Ok(Self {
            json: json.ok_or_else(|| anyhow!("GLB has no JSON chunk"))?,
            bin,
        })
    }

    /// A top-level array such as `nodes` or `meshes`. Empty when absent.
    pub fn array(&self, key: &str) -> &[Value] {
        self.json[key].as_array().map_or(&[], Vec::as_slice)
    }

    /// Bytes of a buffer view, and its stride if it declares one.
    fn view(&self, index: usize) -> Result<(&[u8], Option<usize>)> {
        let view = self
            .array("bufferViews")
            .get(index)
            .ok_or_else(|| anyhow!("buffer view {index} does not exist"))?;
        ensure!(
            view["buffer"].as_u64().unwrap_or(0) == 0,
            "buffer view {index} uses an external buffer, which is not supported"
        );
        let offset = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = view["byteLength"].as_u64().unwrap_or(0) as usize;
        let bytes = offset
            .checked_add(length)
            .and_then(|end| self.bin.get(offset..end))
            .ok_or_else(|| anyhow!("buffer view {index} runs past the binary chunk"))?;
        Ok((bytes, view["byteStride"].as_u64().map(|s| s as usize)))
    }

    fn accessor(&self, index: usize) -> Result<Accessor<'_>> {
        let accessor = self
            .array("accessors")
            .get(index)
            .ok_or_else(|| anyhow!("accessor {index} does not exist"))?;
        ensure!(
            accessor.get("sparse").is_none(),
            "accessor {index} is sparse, which is not supported"
        );
        let component = Component::from_gl(accessor["componentType"].as_u64().unwrap_or(0))?;
        let width = match accessor["type"].as_str().unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            other => bail!("accessor {index} has unsupported type {other:?}"),
        };
        let count = accessor["count"].as_u64().unwrap_or(0) as usize;
        let element = component.size() * width;
        let (data, stride) = match accessor["bufferView"].as_u64() {
            None => (None, element),
            Some(view) => {
                let (bytes, stride) = self.view(view as usize)?;
                let offset = accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
                let stride = stride.filter(|s| *s > 0).unwrap_or(element);
                let needed = match count {
                    0 => 0,
                    _ => (count - 1) * stride + element,
                };
                let data = offset
                    .checked_add(needed)
                    .and_then(|end| bytes.get(offset..end))
                    .ok_or_else(|| anyhow!("accessor {index} runs past its buffer view"))?;
                (Some(data), stride)
            }
        };
        Ok(Accessor {
            data,
            stride,
            count,
            component,
            width,
            normalized: accessor["normalized"].as_bool().unwrap_or(false),
        })
    }

    /// Accessor contents as floats, `width` per element. Normalized integers are
    /// scaled to 0..1 (or -1..1), as glTF defines.
    pub fn floats(&self, index: usize, width: usize) -> Result<Vec<f32>> {
        let accessor = self.accessor(index)?;
        ensure!(
            accessor.width == width,
            "accessor {index} has {} components, expected {width}",
            accessor.width
        );
        let Some(data) = accessor.data else {
            return Ok(vec![0.0; accessor.count * width]);
        };
        let size = accessor.component.size();
        let mut out = Vec::with_capacity(accessor.count * width);
        for element in 0..accessor.count {
            for part in 0..width {
                let at = element * accessor.stride + part * size;
                let bytes = &data[at..at + size];
                let value = match accessor.component {
                    Component::F32 => f32::from_le_bytes(exact(bytes)),
                    Component::U8 if accessor.normalized => bytes[0] as f32 / 255.0,
                    Component::U8 => bytes[0] as f32,
                    Component::I8 if accessor.normalized => {
                        (bytes[0] as i8 as f32 / 127.0).max(-1.0)
                    }
                    Component::I8 => bytes[0] as i8 as f32,
                    Component::U16 => {
                        let v = u16::from_le_bytes(exact(bytes)) as f32;
                        if accessor.normalized {
                            v / 65535.0
                        } else {
                            v
                        }
                    }
                    Component::I16 => {
                        let v = i16::from_le_bytes(exact(bytes)) as f32;
                        if accessor.normalized {
                            (v / 32767.0).max(-1.0)
                        } else {
                            v
                        }
                    }
                    Component::U32 => u32::from_le_bytes(exact(bytes)) as f32,
                };
                out.push(value);
            }
        }
        Ok(out)
    }

    /// Accessor contents as unsigned integers (indices, joints), `width` per element.
    pub fn uints(&self, index: usize, width: usize) -> Result<Vec<u32>> {
        let accessor = self.accessor(index)?;
        ensure!(
            accessor.width == width,
            "accessor {index} has {} components, expected {width}",
            accessor.width
        );
        let Some(data) = accessor.data else {
            return Ok(vec![0; accessor.count * width]);
        };
        let size = accessor.component.size();
        let mut out = Vec::with_capacity(accessor.count * width);
        for element in 0..accessor.count {
            for part in 0..width {
                let at = element * accessor.stride + part * size;
                let bytes = &data[at..at + size];
                out.push(match accessor.component {
                    Component::U8 => bytes[0] as u32,
                    Component::U16 => u16::from_le_bytes(exact(bytes)) as u32,
                    Component::U32 => u32::from_le_bytes(exact(bytes)),
                    _ => bail!("accessor {index} is not an unsigned integer type"),
                });
            }
        }
        Ok(out)
    }

    /// The encoded file (PNG, JPEG) of an image stored in the binary chunk.
    pub fn image_bytes(&self, index: usize) -> Result<&[u8]> {
        let image = self
            .array("images")
            .get(index)
            .ok_or_else(|| anyhow!("image {index} does not exist"))?;
        let view = image["bufferView"]
            .as_u64()
            .with_context(|| format!("image {index} is not embedded in the file"))?;
        Ok(self.view(view as usize)?.0)
    }
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    // Callers only reach here after checking that `offset + 4` is inside `bytes`.
    u32::from_le_bytes(exact(&bytes[offset..offset + 4]))
}

/// `bytes` was just sliced to `N` bytes, so this cannot fail on a well-formed call.
fn exact<const N: usize>(bytes: &[u8]) -> [u8; N] {
    bytes
        .try_into()
        .expect("slice length was checked against N")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GLB with one buffer view holding three interleaved (u16, u16) pairs padded
    /// to a stride of 8, and one float.
    fn sample() -> Vec<u8> {
        let mut bin = Vec::new();
        for pair in [[1u16, 2], [3, 4], [5, 65535]] {
            bin.extend_from_slice(&pair[0].to_le_bytes());
            bin.extend_from_slice(&pair[1].to_le_bytes());
            bin.extend_from_slice(&[0xAA; 4]);
        }
        bin.extend_from_slice(&1.5f32.to_le_bytes());
        let json = serde_json::json!({
            "asset": {"version": "2.0"},
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 24, "byteStride": 8},
                {"buffer": 0, "byteOffset": 24, "byteLength": 4}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5123, "count": 3, "type": "VEC2"},
                {"bufferView": 0, "componentType": 5123, "count": 3, "type": "VEC2", "normalized": true},
                {"bufferView": 1, "componentType": 5126, "count": 1, "type": "SCALAR"},
                {"componentType": 5126, "count": 2, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 2, "type": "SCALAR"}
            ]
        })
        .to_string()
        .into_bytes();
        let mut json = json;
        json.resize(json.len().next_multiple_of(4), b' ');
        let total = 12 + 8 + json.len() + 8 + bin.len();
        let mut glb = Vec::new();
        glb.extend_from_slice(&MAGIC.to_le_bytes());
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        glb.extend_from_slice(&json);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        glb.extend_from_slice(&bin);
        glb
    }

    #[test]
    fn reads_strided_normalized_and_missing_data() {
        let glb = Glb::parse(&sample()).expect("parse");
        assert_eq!(glb.uints(0, 2).unwrap(), [1, 2, 3, 4, 5, 65535]);
        let normalized = glb.floats(1, 2).unwrap();
        assert_eq!(normalized[5], 1.0);
        assert!((normalized[0] - 1.0 / 65535.0).abs() < 1.0e-9);
        assert_eq!(glb.floats(2, 1).unwrap(), [1.5]);
        // No buffer view means zeros.
        assert_eq!(glb.floats(3, 3).unwrap(), [0.0; 6]);
    }

    #[test]
    fn refuses_what_does_not_fit() {
        let glb = Glb::parse(&sample()).expect("parse");
        // Two floats do not fit in a 4-byte view.
        assert!(glb.floats(4, 1).is_err());
        // Wrong width, wrong kind, wrong index.
        assert!(glb.floats(0, 3).is_err());
        assert!(glb.uints(2, 1).is_err());
        assert!(glb.floats(99, 1).is_err());
        assert!(Glb::parse(b"not a glb at all").is_err());
    }
}
