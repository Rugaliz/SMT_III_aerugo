//! 3D scene objects built from the game's assets: object hierarchies, meshes, materials, animation clips and
//! skinning. Nothing here talks to the GPU.

pub mod animator;
pub mod clip;
pub mod generated;
pub mod math;
pub mod mesh;
pub mod model;
pub mod particles;

pub use animator::Animator;
pub use math::{Mat4, Quat, Vec3};
pub use mesh::Mesh;
pub use model::{Material, Model, ModelInstance, Surface};
