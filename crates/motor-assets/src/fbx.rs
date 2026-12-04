//! Reader for binary FBX files: the node tree only, no interpretation.
//!
//! A file is a header, then nested records. Each record has a name, a list of typed
//! properties and child records. Versions from 7500 on use 64-bit offsets.

use anyhow::{anyhow, bail, ensure, Result};

const MAGIC: &[u8] = b"Kaydara FBX Binary  \0";
/// The magic, two unknown bytes, and the version.
const HEADER_SIZE: usize = 27;

#[derive(Clone, Debug, PartialEq)]
pub enum Property {
    Bool(bool),
    I16(i16),
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    String(String),
    Raw(Vec<u8>),
    Bools(Vec<bool>),
    I32s(Vec<i32>),
    I64s(Vec<i64>),
    F32s(Vec<f32>),
    F64s(Vec<f64>),
}

impl Property {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::I16(v) => Some(*v as i64),
            Self::I32(v) => Some(*v as i64),
            Self::I64(v) => Some(*v),
            _ => None,
        }
    }

    /// Any scalar number.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::F32(v) => Some(*v as f64),
            Self::F64(v) => Some(*v),
            Self::Bool(v) => Some(*v as u8 as f64),
            other => other.as_i64().map(|v| v as f64),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub properties: Vec<Property>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// A `P` entry of this node's `Properties70` list: its values, after the name,
    /// two type strings and the flags.
    pub fn property70(&self, name: &str) -> Option<&[Property]> {
        self.child("Properties70")?
            .children_named("P")
            .find(|p| p.properties.first().and_then(Property::as_str) == Some(name))
            .and_then(|p| p.properties.get(4..))
    }
}

pub struct Document {
    pub version: u32,
    /// The top-level records, as children of an unnamed node.
    pub root: Node,
}

pub fn parse(bytes: &[u8]) -> Result<Document> {
    ensure!(
        bytes.len() >= HEADER_SIZE && bytes.starts_with(MAGIC),
        "not a binary FBX file (ASCII FBX is not supported)"
    );
    // The length check above guarantees these four bytes exist.
    let version = u32::from_le_bytes(exact(&bytes[23..27]));
    ensure!(
        (7000..8000).contains(&version),
        "FBX version {version} is not supported"
    );
    let mut reader = Reader {
        bytes,
        at: HEADER_SIZE,
        wide: version >= 7500,
    };
    let mut root = Node::default();
    // The top level ends with an empty record, followed by a footer we do not need.
    while let Some(node) = reader.node(0)? {
        root.children.push(node);
    }
    Ok(Document { version, root })
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// 64-bit record headers.
    wide: bool,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| anyhow!("FBX data ends in the middle of a record"))?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        // `take` returns exactly `N` bytes or an error.
        Ok(exact(self.take(N)?))
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// A record header field: 32 or 64 bits depending on the file version.
    fn offset(&mut self) -> Result<usize> {
        if self.wide {
            Ok(u64::from_le_bytes(self.array()?) as usize)
        } else {
            Ok(self.u32()? as usize)
        }
    }

    /// The next record, or `None` at the empty record that closes a list.
    fn node(&mut self, depth: usize) -> Result<Option<Node>> {
        ensure!(depth < 64, "FBX records are nested too deep");
        let end = self.offset()?;
        let property_count = self.offset()?;
        let _property_bytes = self.offset()?;
        let name_length = self.u8()? as usize;
        if end == 0 {
            return Ok(None);
        }
        ensure!(
            end >= self.at && end <= self.bytes.len(),
            "FBX record has an end offset outside the file"
        );
        let name = String::from_utf8_lossy(self.take(name_length)?).into_owned();
        let mut properties = Vec::with_capacity(property_count.min(1024));
        for _ in 0..property_count {
            properties.push(self.property()?);
        }
        let mut children = Vec::new();
        while self.at < end {
            match self.node(depth + 1)? {
                Some(child) => children.push(child),
                None => break,
            }
        }
        self.at = end;
        Ok(Some(Node {
            name,
            properties,
            children,
        }))
    }

    fn property(&mut self) -> Result<Property> {
        let kind = self.u8()?;
        Ok(match kind {
            b'C' => Property::Bool(self.u8()? != 0),
            b'Y' => Property::I16(i16::from_le_bytes(self.array()?)),
            b'I' => Property::I32(i32::from_le_bytes(self.array()?)),
            b'L' => Property::I64(i64::from_le_bytes(self.array()?)),
            b'F' => Property::F32(f32::from_le_bytes(self.array()?)),
            b'D' => Property::F64(f64::from_le_bytes(self.array()?)),
            b'S' => {
                let length = self.u32()? as usize;
                Property::String(String::from_utf8_lossy(self.take(length)?).into_owned())
            }
            b'R' => {
                let length = self.u32()? as usize;
                Property::Raw(self.take(length)?.to_vec())
            }
            b'b' => Property::Bools(self.elements(1)?.iter().map(|b| *b != 0).collect()),
            b'i' => Property::I32s(numbers(&self.elements(4)?, i32::from_le_bytes)),
            b'l' => Property::I64s(numbers(&self.elements(8)?, i64::from_le_bytes)),
            b'f' => Property::F32s(numbers(&self.elements(4)?, f32::from_le_bytes)),
            b'd' => Property::F64s(numbers(&self.elements(8)?, f64::from_le_bytes)),
            other => bail!("unknown FBX property type {:?}", other as char),
        })
    }

    /// The bytes of an array property, inflated if the file stored them compressed.
    fn elements(&mut self, element_size: usize) -> Result<Vec<u8>> {
        let count = self.u32()? as usize;
        let encoding = self.u32()?;
        let stored = self.u32()? as usize;
        let data = self.take(stored)?;
        let expected = count
            .checked_mul(element_size)
            .ok_or_else(|| anyhow!("FBX array is too large"))?;
        let bytes = match encoding {
            0 => data.to_vec(),
            1 => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, expected)
                .map_err(|error| anyhow!("cannot inflate FBX array: {error:?}"))?,
            other => bail!("unknown FBX array encoding {other}"),
        };
        ensure!(
            bytes.len() == expected,
            "FBX array holds {} bytes, expected {expected}",
            bytes.len()
        );
        Ok(bytes)
    }
}

/// `bytes` was just sliced to `N` bytes, so this cannot fail.
fn exact<const N: usize>(bytes: &[u8]) -> [u8; N] {
    bytes
        .try_into()
        .expect("slice length was checked against N")
}

fn numbers<T, const N: usize>(bytes: &[u8], decode: fn([u8; N]) -> T) -> Vec<T> {
    bytes
        .chunks_exact(N)
        .map(|chunk| decode(exact(chunk)))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds binary FBX records, for tests.
    pub(crate) struct Writer {
        pub bytes: Vec<u8>,
        wide: bool,
    }

    impl Writer {
        pub fn new(version: u32) -> Self {
            let mut bytes = MAGIC.to_vec();
            bytes.extend_from_slice(&[0x1A, 0x00]);
            bytes.extend_from_slice(&version.to_le_bytes());
            Self {
                bytes,
                wide: version >= 7500,
            }
        }

        fn header_field(&mut self, value: usize) {
            if self.wide {
                self.bytes.extend_from_slice(&(value as u64).to_le_bytes());
            } else {
                self.bytes.extend_from_slice(&(value as u32).to_le_bytes());
            }
        }

        /// Writes one record. `properties` are already encoded; `children` writes the
        /// nested records.
        pub fn node(
            &mut self,
            name: &str,
            properties: &[Vec<u8>],
            children: impl FnOnce(&mut Writer),
        ) {
            let start = self.bytes.len();
            let field = if self.wide { 8 } else { 4 };
            self.bytes.resize(start + field, 0); // end offset, patched below
            self.header_field(properties.len());
            self.header_field(properties.iter().map(Vec::len).sum());
            self.bytes.push(name.len() as u8);
            self.bytes.extend_from_slice(name.as_bytes());
            for property in properties {
                self.bytes.extend_from_slice(property);
            }
            let before = self.bytes.len();
            children(self);
            if self.bytes.len() != before {
                self.end_list();
            }
            let end = self.bytes.len();
            if self.wide {
                self.bytes[start..start + 8].copy_from_slice(&(end as u64).to_le_bytes());
            } else {
                self.bytes[start..start + 4].copy_from_slice(&(end as u32).to_le_bytes());
            }
        }

        /// The empty record that closes a list of records.
        pub fn end_list(&mut self) {
            let size = if self.wide { 25 } else { 13 };
            self.bytes.resize(self.bytes.len() + size, 0);
        }
    }

    pub(crate) fn p_i64(value: i64) -> Vec<u8> {
        let mut out = vec![b'L'];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    pub(crate) fn p_f64(value: f64) -> Vec<u8> {
        let mut out = vec![b'D'];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    pub(crate) fn p_str(value: &str) -> Vec<u8> {
        let mut out = vec![b'S'];
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
        out
    }

    /// An array property. `compress` stores it deflated, as real files do.
    pub(crate) fn p_array(kind: u8, element_size: usize, raw: &[u8], compress: bool) -> Vec<u8> {
        let stored = if compress {
            miniz_oxide::deflate::compress_to_vec_zlib(raw, 6)
        } else {
            raw.to_vec()
        };
        let mut out = vec![kind];
        out.extend_from_slice(&((raw.len() / element_size) as u32).to_le_bytes());
        out.extend_from_slice(&(compress as u32).to_le_bytes());
        out.extend_from_slice(&(stored.len() as u32).to_le_bytes());
        out.extend_from_slice(&stored);
        out
    }

    pub(crate) fn p_i64s(values: &[i64], compress: bool) -> Vec<u8> {
        let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        p_array(b'l', 8, &raw, compress)
    }

    pub(crate) fn p_f32s(values: &[f32], compress: bool) -> Vec<u8> {
        let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        p_array(b'f', 4, &raw, compress)
    }

    #[test]
    fn reads_nested_records_in_both_header_sizes() {
        for version in [7400, 7700] {
            let mut writer = Writer::new(version);
            writer.node("Objects", &[], |w| {
                w.node("Model", &[p_i64(42), p_str("Hips\0\u{1}Model")], |w| {
                    w.node("Properties70", &[], |w| {
                        w.node(
                            "P",
                            &[
                                p_str("PreRotation"),
                                p_str("Vector3D"),
                                p_str("Vector"),
                                p_str(""),
                                p_f64(-90.0),
                                p_f64(0.0),
                                p_f64(1.5),
                            ],
                            |_| {},
                        );
                    });
                });
                w.node("AnimationCurve", &[p_i64(7)], |w| {
                    w.node("KeyTime", &[p_i64s(&[0, 100, 200], true)], |_| {});
                    w.node("KeyValueFloat", &[p_f32s(&[1.0, 2.0, 3.0], false)], |_| {});
                });
            });
            writer.end_list();
            writer.bytes.extend_from_slice(&[0xFE; 40]); // footer noise

            let document = parse(&writer.bytes).expect("parse");
            assert_eq!(document.version, version);
            let objects = document.root.child("Objects").expect("Objects");
            let model = objects.child("Model").expect("Model");
            assert_eq!(model.properties[0].as_i64(), Some(42));
            let pre = model.property70("PreRotation").expect("PreRotation");
            assert_eq!(pre[0].as_f64(), Some(-90.0));
            assert_eq!(pre[2].as_f64(), Some(1.5));
            assert!(model.property70("PostRotation").is_none());
            let curve = objects.child("AnimationCurve").expect("curve");
            assert_eq!(
                curve.child("KeyTime").unwrap().properties[0],
                Property::I64s(vec![0, 100, 200])
            );
            assert_eq!(
                curve.child("KeyValueFloat").unwrap().properties[0],
                Property::F32s(vec![1.0, 2.0, 3.0])
            );
        }
    }

    #[test]
    fn refuses_text_files_and_cut_files() {
        assert!(parse(b"; FBX 7.4.0 project file").is_err());
        let mut writer = Writer::new(7700);
        writer.node("Objects", &[p_i64s(&[1, 2, 3, 4], true)], |_| {});
        writer.end_list();
        let cut = &writer.bytes[..writer.bytes.len() - 30];
        assert!(parse(cut).is_err());
    }
}
