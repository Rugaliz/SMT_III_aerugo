//! Meshes: vertex channels, sub-meshes, bones and blend shapes.

use aerugo_unity::{Archive, ObjRef, ReadOpts};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use crate::math::{Mat4, Vec3};

/// Vertex channel numbers.
const POSITION: usize = 0;
const NORMAL: usize = 1;
const COLOR: usize = 3;
const UV0: usize = 4;
const UV1: usize = 5;
const BONE_WEIGHTS: usize = 12;
const BONE_INDICES: usize = 13;
/// Each vertex stream starts at a multiple of this.
const STREAM_ALIGN: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    /// White where the mesh has no colors.
    pub color: [f32; 4],
}

/// Up to four bones of a vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Influence {
    pub weights: [f32; 4],
    pub bones: [u32; 4],
}

/// A range of the index list drawn with one material (triangles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubMesh {
    pub first_index: u32,
    pub index_count: u32,
    pub base_vertex: i32,
}

/// A blend shape's position offsets (vertex, offset) at full weight.
#[derive(Clone, Debug, PartialEq)]
pub struct BlendShape {
    pub name: String,
    pub full_weight: f32,
    pub offsets: Vec<(u32, Vec3)>,
}

#[derive(Clone, Debug)]
pub struct Mesh {
    pub name: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub sub_meshes: Vec<SubMesh>,
    /// Empty for meshes without bones.
    pub influences: Vec<Influence>,
    pub bind_poses: Vec<Mat4>,
    pub blend_shapes: Vec<BlendShape>,
}

/// Component size of a vertex format.
fn format_size(format: u64) -> Result<usize> {
    Ok(match format {
        0 | 10 | 11 => 4,
        1 | 4 | 5 | 8 | 9 => 2,
        2 | 3 | 6 | 7 => 1,
        f => bail!("unsupported vertex format {f}"),
    })
}

fn half(v: u16) -> f32 {
    let (sign, exp, man) = (v >> 15, (v >> 10) & 0x1F, v & 0x3FF);
    let s = if sign == 1 { -1.0 } else { 1.0 };
    match exp {
        0 => s * f32::from(man) * 2f32.powi(-24),
        31 => f32::NAN,
        e => s * (1.0 + f32::from(man) / 1024.0) * 2f32.powi(i32::from(e) - 15),
    }
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    /// Byte offset of the channel of vertex 0, and the vertex stride.
    base: usize,
    stride: usize,
    format: u64,
    dimension: usize,
}

impl Channel {
    fn component(&self, data: &[u8], vertex: usize, i: usize) -> Result<f32> {
        let size = format_size(self.format)?;
        let o = self.base + vertex * self.stride + i * size;
        let b = data.get(o..o + size).context("vertex data out of range")?;
        Ok(match self.format {
            0 => f32::from_le_bytes(b.try_into()?),
            1 => half(u16::from_le_bytes(b.try_into()?)),
            2 => f32::from(b[0]) / 255.0,
            3 => (f32::from(b[0] as i8) / 127.0).max(-1.0),
            4 => f32::from(u16::from_le_bytes(b.try_into()?)) / 65535.0,
            5 => (f32::from(i16::from_le_bytes(b.try_into()?)) / 32767.0).max(-1.0),
            f => bail!("vertex format {f} read as a float"),
        })
    }

    fn integer(&self, data: &[u8], vertex: usize, i: usize) -> Result<u32> {
        let size = format_size(self.format)?;
        let o = self.base + vertex * self.stride + i * size;
        let b = data.get(o..o + size).context("vertex data out of range")?;
        Ok(match size {
            1 => u32::from(b[0]),
            2 => u32::from(u16::from_le_bytes(b.try_into()?)),
            _ => u32::from_le_bytes(b.try_into()?),
        })
    }

    fn floats<const N: usize>(&self, data: &[u8], vertex: usize, default: [f32; N]) -> Result<[f32; N]> {
        let mut out = default;
        for (i, v) in out.iter_mut().enumerate().take(self.dimension) {
            *v = self.component(data, vertex, i)?;
        }
        Ok(out)
    }
}

fn int(v: &Value, k: &str) -> Result<u64> {
    v[k].as_u64().with_context(|| format!("mesh field {k}"))
}

fn vec3(v: &Value) -> Result<Vec3> {
    let g = |k: &str| v[k].as_f64().map(|x| x as f32).with_context(|| format!("vector field {k}"));
    Ok([g("x")?, g("y")?, g("z")?])
}

/// Bytes of a blob field.
fn blob<'a>(raw: &'a [u8], v: &Value) -> Result<&'a [u8]> {
    let off = v["$off"].as_u64().context("blob offset")? as usize;
    let len = v["$bytes"].as_u64().context("blob size")? as usize;
    raw.get(off..off + len).context("blob out of range")
}

impl Mesh {
    pub fn load(ar: &Archive, r: ObjRef) -> Result<Mesh> {
        let opts = ReadOpts { max_array: usize::MAX, max_bytes: 0, max_string: usize::MAX };
        let (class, v, raw) = ar.read(r, opts)?;
        ensure!(class == "Mesh", "object is a {class}, not a mesh");
        // The vertices may be in a file of their own.
        let s = &v["m_StreamData"];
        let streamed = match s["size"].as_u64() {
            Some(size) if size > 0 => {
                let path = s["path"].as_str().context("stream path")?;
                Some(ar.stream(path, s["offset"].as_u64().unwrap_or(0), size)?)
            }
            _ => None,
        };
        Self::parse(&v, &raw, streamed.as_deref()).with_context(|| format!("mesh {}", v["m_Name"]))
    }

    fn parse(v: &Value, raw: &[u8], streamed: Option<&[u8]>) -> Result<Mesh> {
        ensure!(int(v, "m_MeshCompression")? == 0, "compressed meshes are not supported");
        let vd = &v["m_VertexData"];
        let count = int(vd, "m_VertexCount")? as usize;
        let data = match streamed {
            Some(d) => d,
            None => blob(raw, &vd["m_DataSize"])?,
        };
        let channels = Self::channels(vd, count)?;
        let get = |i: usize| channels.get(i).copied().flatten();
        let position = get(POSITION).context("no positions")?;
        let mut vertices = Vec::with_capacity(count);
        for i in 0..count {
            let opt = |c: Option<Channel>, d: [f32; 4]| match c {
                Some(c) => c.floats(data, i, d),
                None => Ok(d),
            };
            let n = opt(get(NORMAL), [0.0; 4])?;
            let uv0 = opt(get(UV0), [0.0; 4])?;
            let uv1 = opt(get(UV1), [0.0; 4])?;
            vertices.push(Vertex {
                position: position.floats(data, i, [0.0; 3])?,
                normal: [n[0], n[1], n[2]],
                uv0: [uv0[0], uv0[1]],
                uv1: [uv1[0], uv1[1]],
                color: opt(get(COLOR), [1.0; 4])?,
            });
        }
        let influences = match get(BONE_INDICES) {
            Some(b) => influences(data, count, get(BONE_WEIGHTS), b)?,
            None => Vec::new(),
        };
        let index_bytes = blob(raw, &v["m_IndexBuffer"])?;
        let wide = int(v, "m_IndexFormat")? != 0;
        let indices: Vec<u32> = if wide {
            index_bytes.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
        } else {
            index_bytes.chunks_exact(2).map(|b| u32::from(u16::from_le_bytes([b[0], b[1]]))).collect()
        };
        let index_size = if wide { 4 } else { 2 };
        let mut sub_meshes = Vec::new();
        for s in v["m_SubMeshes"].as_array().context("sub-meshes")? {
            ensure!(int(s, "topology")? == 0, "only triangle lists are supported");
            sub_meshes.push(SubMesh {
                first_index: (int(s, "firstByte")? / index_size) as u32,
                index_count: int(s, "indexCount")? as u32,
                base_vertex: int(s, "baseVertex")? as i32,
            });
        }
        let mut bind_poses = Vec::new();
        for m in v["m_BindPose"].as_array().into_iter().flatten() {
            let mut rows = [[0.0; 4]; 4];
            for (r, row) in rows.iter_mut().enumerate() {
                for (c, x) in row.iter_mut().enumerate() {
                    *x = m[format!("e{r}{c}")].as_f64().context("bind pose")? as f32;
                }
            }
            bind_poses.push(Mat4::from_rows(rows));
        }
        Ok(Mesh {
            name: v["m_Name"].as_str().unwrap_or("").to_string(),
            vertices,
            indices,
            sub_meshes,
            influences,
            bind_poses,
            blend_shapes: Self::blend_shapes(&v["m_Shapes"])?,
        })
    }

    /// The vertex channels: streams follow each other, each aligned.
    fn channels(vd: &Value, count: usize) -> Result<Vec<Option<Channel>>> {
        let list = vd["m_Channels"].as_array().context("vertex channels")?;
        let mut raw = Vec::new();
        for c in list {
            let dim = int(c, "dimension")? as usize & 0xF;
            raw.push((int(c, "stream")? as usize, int(c, "offset")? as usize, int(c, "format")?, dim));
        }
        let streams = raw.iter().filter(|c| c.3 > 0).map(|c| c.0 + 1).max().unwrap_or(0);
        let mut strides = vec![0; streams];
        for &(s, o, f, d) in raw.iter().filter(|c| c.3 > 0) {
            strides[s] = strides[s].max(o + format_size(f)? * d);
        }
        let mut starts = Vec::new();
        let mut at = 0usize;
        for s in &strides {
            let start = at.next_multiple_of(STREAM_ALIGN);
            starts.push(start);
            at = start + s * count;
        }
        Ok(raw
            .into_iter()
            .map(|(s, offset, format, dimension)| {
                (dimension > 0).then(|| Channel {
                    base: starts[s] + offset,
                    stride: strides[s],
                    format,
                    dimension,
                })
            })
            .collect())
    }

    fn blend_shapes(v: &Value) -> Result<Vec<BlendShape>> {
        let empty = Vec::new();
        let list = |k: &str| v[k].as_array().unwrap_or(&empty);
        let (vertices, shapes, weights) = (list("vertices"), list("shapes"), list("fullWeights"));
        let mut out = Vec::new();
        for c in list("channels") {
            let frame = int(c, "frameIndex")? as usize;
            ensure!(int(c, "frameCount")? == 1, "blend shapes with several frames are not supported");
            let s = shapes.get(frame).context("blend shape frame")?;
            let (first, n) = (int(s, "firstVertex")? as usize, int(s, "vertexCount")? as usize);
            let mut offsets = Vec::with_capacity(n);
            for bv in vertices.get(first..first + n).context("blend shape vertices")? {
                offsets.push((int(bv, "index")? as u32, vec3(&bv["vertex"])?));
            }
            out.push(BlendShape {
                name: c["name"].as_str().context("blend shape name")?.to_string(),
                full_weight: weights.get(frame).and_then(Value::as_f64).context("blend shape weight")? as f32,
                offsets,
            });
        }
        Ok(out)
    }

    /// Vertex positions and normals in the given bone pose (bone world matrices times the result's parent
    /// inverse are the caller's business), with blend shape weights (0..full weight). Blend shapes move
    /// positions only.
    pub fn skin(&self, bones: &[Mat4], shape_weights: &[f32], out: &mut Vec<(Vec3, Vec3)>) {
        out.clear();
        out.extend(self.vertices.iter().map(|v| (v.position, v.normal)));
        for (shape, &w) in self.blend_shapes.iter().zip(shape_weights) {
            if w == 0.0 || shape.full_weight == 0.0 {
                continue;
            }
            let k = w / shape.full_weight;
            for &(i, d) in &shape.offsets {
                if let Some((p, _)) = out.get_mut(i as usize) {
                    for a in 0..3 {
                        p[a] += d[a] * k;
                    }
                }
            }
        }
        if self.influences.is_empty() {
            return;
        }
        let palette: Vec<Mat4> = bones.iter().zip(&self.bind_poses).map(|(b, p)| b.mul(p)).collect();
        for ((p, n), inf) in out.iter_mut().zip(&self.influences) {
            let (mut sp, mut sn) = ([0.0; 3], [0.0; 3]);
            for (w, b) in inf.weights.iter().zip(inf.bones) {
                if *w == 0.0 {
                    continue;
                }
                let Some(m) = palette.get(b as usize) else { continue };
                let (tp, tn) = (m.point(*p), m.vector(*n));
                for a in 0..3 {
                    sp[a] += tp[a] * w;
                    sn[a] += tn[a] * w;
                }
            }
            (*p, *n) = (sp, sn);
        }
    }
}

/// Which bones each vertex follows. Vertices that follow one bone each come without weights.
fn influences(data: &[u8], count: usize, weights: Option<Channel>, bones: Channel) -> Result<Vec<Influence>> {
    let one = |i| {
        let mut of = [0; 4];
        for (k, bone) in of.iter_mut().enumerate().take(bones.dimension) {
            *bone = bones.integer(data, i, k)?;
        }
        let weights = weights.map_or(Ok([1.0, 0.0, 0.0, 0.0]), |w| w.floats(data, i, [0.0; 4]))?;
        Ok(Influence { weights, bones: of })
    };
    (0..count).map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_floats() {
        assert_eq!(half(0x3C00), 1.0);
        assert_eq!(half(0xC000), -2.0);
        assert_eq!(half(0x3800), 0.5);
        assert_eq!(half(0), 0.0);
    }

    #[test]
    fn streams_are_aligned() {
        let ch = |s: u64, o: u64, f: u64, d: u64| serde_json::json!({"stream": s, "offset": o, "format": f, "dimension": d});
        let vd = serde_json::json!({"m_Channels": [ch(0, 0, 0, 3), ch(0, 12, 0, 3), ch(1, 0, 0, 2)]});
        let c = Mesh::channels(&vd, 5).unwrap();
        let uv = c[2].unwrap();
        // Stream 0 is 5 * 24 = 120 bytes; stream 1 starts at 128.
        assert_eq!((uv.base, uv.stride), (128, 8));
        assert_eq!(c[1].unwrap().base, 12);
    }

    #[test]
    fn vertices_of_one_bone_follow_it_wholly() {
        let vd =
            serde_json::json!({"m_Channels": [{"stream": 0, "offset": 0, "format": 10, "dimension": 1}]});
        let bones = Mesh::channels(&vd, 2).unwrap()[0].unwrap();
        let data = [3u32, 1].map(u32::to_le_bytes).concat();
        let i = influences(&data, 2, None, bones).unwrap();
        assert_eq!(
            i.iter().map(|i| (i.bones[0], i.weights)).collect::<Vec<_>>(),
            [(3, [1.0, 0.0, 0.0, 0.0]), (1, [1.0, 0.0, 0.0, 0.0])]
        );
    }

    #[test]
    fn skinning_blends_bones_and_shapes_move_positions() {
        let v = Vertex {
            position: [1.0, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            uv0: [0.0; 2],
            uv1: [0.0; 2],
            color: [1.0; 4],
        };
        let mesh = Mesh {
            name: String::new(),
            vertices: vec![v],
            indices: vec![],
            sub_meshes: vec![],
            influences: vec![Influence { weights: [0.5, 0.5, 0.0, 0.0], bones: [0, 1, 0, 0] }],
            bind_poses: vec![Mat4::IDENTITY; 2],
            blend_shapes: vec![BlendShape {
                name: "s".into(),
                full_weight: 100.0,
                offsets: vec![(0, [0.0, 2.0, 0.0])],
            }],
        };
        let up = Mat4::trs([0.0, 4.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
        let mut out = Vec::new();
        mesh.skin(&[Mat4::IDENTITY, up], &[50.0], &mut out);
        assert_eq!(out[0].0, [1.0, 3.0, 0.0]);
        assert_eq!(out[0].1, [0.0, 1.0, 0.0]);
    }
}
