//! The 3D scene: surfaces with their own render states into an HDR target, then depth of field, bloom, the
//! screen blurs and the final image.
//!
//! All vertices are in world space and written anew each frame (port design: scenes are small).

use std::cell::RefCell;
use std::collections::HashMap;

use aerugo_unity::{Texture2D, TextureFormat};
use anyhow::{Context, Result};
use ash::vk;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme};

use crate::{FRAMES_IN_FLIGHT, Gfx, TextureId, full_range, spirv};

/// A vertex in world space.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SceneVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    pub color: [f32; 4],
}

/// A surface's shader parameters (see `scene.glsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SurfaceParams {
    pub view_proj: [[f32; 4]; 4],
    pub view_z: [f32; 4],
    pub camera_pos: [f32; 4],
    pub light_vector: [f32; 4],
    pub light_color: [f32; 4],
    pub ambient: [f32; 4],
    pub ambient_light: [f32; 4],
    pub ex_light: [f32; 4],
    pub main_color: [f32; 4],
    pub fog_color: [f32; 4],
    pub fog: [f32; 4],
    pub main_st: [f32; 4],
    pub uv: [f32; 4],
    pub mode: [f32; 4],
    pub adjust: [f32; 4],
    pub alpha: [f32; 4],
    pub emission: [f32; 4],
    pub toon: [f32; 4],
    pub all: [f32; 4],
    pub ramp_color: [f32; 4],
    pub ramp_st: [f32; 4],
    pub ramp: [f32; 4],
    pub shadow_view_proj: [[f32; 4]; 4],
    pub shadow: [f32; 4],
    pub shadow_clip: [f32; 4],
    pub ripple: [f32; 4],
    pub second_view_proj: [[f32; 4]; 4],
    /// The second shadow's strength.
    pub second: [f32; 4],
    /// A place around which fog clears, and its radius (0: none).
    pub clear: [f32; 4],
}

/// How a surface is rasterized and blended. Blend factors and the operation use the assets' numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceState {
    /// 0 both sides, 1 only back faces, 2 only front faces.
    pub cull: i32,
    /// The surface is mirrored: its front faces wind the other way.
    pub mirrored: bool,
    pub src: i32,
    pub dst: i32,
    pub op: i32,
    pub depth_write: bool,
    /// Characters' shadows fall on it.
    pub shadowed: bool,
}

/// How a surface casts a shadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Caster {
    /// As dense as its image's alpha.
    pub see_through: bool,
    /// Only its front casts one.
    pub front_only: bool,
    /// From the second light.
    pub second: bool,
}

/// One surface.
#[derive(Clone, Debug)]
pub struct SurfaceDraw {
    /// Index of its vertices in [`SceneFrame::vertices`].
    pub base_vertex: u32,
    pub indices: Vec<u32>,
    pub params: SurfaceParams,
    pub state: SurfaceState,
    /// Main texture and toon ramps (white where missing).
    pub textures: [Option<TextureId>; 3],
    pub caster: Option<Caster>,
}

/// Depth of field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthOfField {
    pub focus_distance: f32,
    pub aperture: f32,
    /// Millimetres.
    pub focal_length: f32,
    /// Kernel size, 0..4 (only 1 is ported).
    pub kernel: u32,
}

/// Bloom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    pub intensity: f32,
    pub threshold: f32,
    pub soft_knee: f32,
    pub clamp: f32,
    pub diffusion: f32,
}

/// Screen blur parameters (see `blur.frag`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenBlur {
    pub blur_blend: i32,
    pub blur_rotation: f32,
    pub blur_scale: f32,
    pub blur_color: [f32; 4],
    pub blur_center: [f32; 2],
    pub multi_blend: i32,
    pub multi_rotation: f32,
    pub multi_scale: f32,
    pub multi_area: f32,
    pub multi_color: [f32; 4],
    pub multi_center: [f32; 2],
    pub distortion_blend: i32,
    pub distortion_time: f32,
    pub distortion: [f32; 2],
    pub distortion_color: [f32; 4],
    pub distortion_area: [f32; 2],
    pub distortion_center: [f32; 2],
    pub haze_rotation: f32,
    pub haze_alpha: f32,
    pub haze_color: [f32; 3],
    pub haze_size: f32,
    pub round_blend: i32,
    pub round_area: f32,
    pub round_color: [f32; 4],
    pub round_center: [f32; 2],
    pub filter_blend: i32,
    pub filter_color: [f32; 4],
    /// The image is held: under the blur the previous frames show instead of the screen.
    pub held: bool,
}

/// The held image takes in the field's filter as its target last held it (at this strength) and the fade's colour
/// (alpha 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoldFilter {
    pub sky: Option<SkyFilter>,
    pub filter_strength: f32,
    pub fade: [f32; 4],
}

impl ScreenBlur {
    /// Whether anything is on.
    pub fn active(&self) -> bool {
        [self.blur_blend, self.multi_blend, self.distortion_blend, self.filter_blend, self.round_blend]
            .iter()
            .any(|&b| b != 0)
    }
}

/// Ripples bending the image: up to five drops (centre x, y with y up, area, time), their strength and the wave
/// texture (see `ripple.frag`).
#[derive(Clone, Copy, Debug)]
pub struct RipplePass {
    pub drops: [[f32; 4]; 5],
    pub power: f32,
    pub wave: TextureId,
}

/// The additive sky filter: 8 rows (top to bottom) of 9 colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyFilter {
    /// Colour and alpha of the grid's nodes (9 to a row, rows top to bottom), and the alpha of each quad's lower
    /// left corner (8 to a row, rows from the second).
    pub rgb: [[u8; 3]; 72],
    pub alpha: [u8; 72],
    pub lower_left: [u8; 56],
    /// Blended over by alpha (else drawn as it is).
    pub blended: bool,
    /// What brightens the colors.
    pub brighten: f32,
    /// How many rows the screen height spans.
    pub rows_per_screen: f32,
    pub color_scale: f32,
    pub strength: f32,
}

/// Everything to draw of the scene in one frame.
#[derive(Clone, Debug, Default)]
pub struct SceneFrame {
    pub vertices: Vec<SceneVertex>,
    pub draws: Vec<SurfaceDraw>,
    /// Where shadows are cast from, if they are.
    pub shadow_view_proj: Option<[[f32; 4]; 4]>,
    pub second_view_proj: Option<[[f32; 4]; 4]>,
    /// Near and far plane of the projection.
    pub depth_range: [f32; 2],
    pub depth_of_field: Option<DepthOfField>,
    pub bloom: Option<Bloom>,
    pub blur: ScreenBlur,
    /// Before the blur, the previous frames become the image, taking in the field's filter and the fade.
    pub hold_filter: Option<HoldFilter>,
    pub sky_filter: Option<SkyFilter>,
    pub ripple: Option<RipplePass>,
    /// The distortion texture of the screen blur.
    pub distortion_texture: Option<TextureId>,
    pub brightness: f32,
    pub contrast: f32,
    /// Show the previous image again instead of drawing a new one.
    pub hold: bool,
    /// The image becomes the one the next frames' blurs look back at (once per game tick).
    pub accumulate: bool,
    /// Whether it fills the screen, or is laid over what is drawn before it.
    pub laid: Laid,
}

/// How the finished scene goes on the screen: alone under all else, or where the items have it, over what lies there
/// (its clear parts let that through) or added to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Laid {
    #[default]
    Alone,
    Over,
    Added,
}

/// How a texture is sampled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sampling {
    /// 0 repeat, 1 clamp, 2 mirror.
    pub wrap: [i32; 2],
    pub point: bool,
}

const HDR: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
const DEPTH: vk::Format = vk::Format::D32_SFLOAT;
const ONE: vk::SampleCountFlags = vk::SampleCountFlags::TYPE_1;
/// The characters' shadows.
const SHADOW: vk::Format = vk::Format::R8G8B8A8_UNORM;
const SHADOW_SIZE: u32 = 512;
const COC: vk::Format = vk::Format::R8_UNORM;
const ACCUMULATED: vk::Format = vk::Format::R8G8B8A8_UNORM;
/// The bloom pyramid has at most this many levels.
const MAX_BLOOM_LEVELS: usize = 16;
/// Post-pass parameter block: `vec4[48]`.
const POST_VEC4S: usize = 48;
const PARAM_BYTES: u64 = 768;
/// Descriptor sets of one pool.
const MAX_SETS: u32 = 512;

struct Target {
    image: vk::Image,
    view: vk::ImageView,
    alloc: Option<Allocation>,
    extent: vk::Extent2D,
}

struct Buffer {
    buf: vk::Buffer,
    alloc: Option<Allocation>,
    size: u64,
}

struct SceneFrameData {
    vertices: Option<Buffer>,
    indices: Option<Buffer>,
    uniforms: Option<Buffer>,
    set: vk::DescriptorSet,
    pools: RefCell<SetPools>,
}

/// Pools of descriptor sets of one frame: more are made as they run out.
#[derive(Default)]
struct SetPools {
    pools: Vec<vk::DescriptorPool>,
    /// The one sets are taken from.
    current: usize,
}

impl SetPools {
    fn add(&mut self, d: &ash::Device) -> Result<()> {
        let sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(MAX_SETS * 5)];
        let info = vk::DescriptorPoolCreateInfo::default().max_sets(MAX_SETS).pool_sizes(&sizes);
        // SAFETY: the device is valid; the pool is destroyed with the scene renderer.
        self.pools.push(unsafe { d.create_descriptor_pool(&info, None)? });
        Ok(())
    }

    fn take(&mut self, d: &ash::Device, layout: vk::DescriptorSetLayout) -> Result<vk::DescriptorSet> {
        let layouts = [layout];
        loop {
            if self.current == self.pools.len() {
                self.add(d)?;
            }
            let pool = self.pools[self.current];
            let info = vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&layouts);
            // SAFETY: the pool and the layout are valid and used by this thread only.
            match unsafe { d.allocate_descriptor_sets(&info) } {
                Ok(sets) => return Ok(sets[0]),
                Err(vk::Result::ERROR_OUT_OF_POOL_MEMORY) => self.current += 1,
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// All sets can be taken again.
    ///
    /// # Safety
    /// The frame that used them has finished.
    unsafe fn reset(&mut self, d: &ash::Device) -> Result<()> {
        for &pool in &self.pools {
            // SAFETY: as the caller promises.
            unsafe { d.reset_descriptor_pool(pool, vk::DescriptorPoolResetFlags::empty())? };
        }
        self.current = 0;
        Ok(())
    }
}

struct Targets {
    color: [Target; 2],
    depth: Target,
    /// The surfaces' color and depth with several samples per pixel, when anti-aliasing is on.
    multisampled: Option<[Target; 2]>,
    coc: Target,
    half: [Target; 2],
    down: Vec<Target>,
    up: Vec<Target>,
    accumulated: Target,
    /// Which color target holds the finished image.
    last: usize,
    /// The targets have an image to show.
    filled: bool,
}

pub(crate) struct SceneRenderer {
    ubo_layout: vk::DescriptorSetLayout,
    tex_layout: vk::DescriptorSetLayout,
    static_pool: vk::DescriptorPool,
    layout: vk::PipelineLayout,
    sampler: vk::Sampler,
    modules: HashMap<&'static str, vk::ShaderModule>,
    surface_pipelines: HashMap<SurfaceState, vk::Pipeline>,
    /// By shader, target format and how they are laid over it.
    post_pipelines: HashMap<(&'static str, vk::Format, Laid), vk::Pipeline>,
    frames: Vec<SceneFrameData>,
    ubo_stride: u64,
    targets: Option<Targets>,
    shadow: Option<Target>,
    shadow_pipelines: HashMap<(bool, bool), vk::Pipeline>,
    white: TextureId,
    /// A cube of what surrounds shiny surfaces.
    surroundings: TextureId,
}

/// Samplers made for scene textures.
pub(crate) type Samplers = HashMap<Sampling, vk::Sampler>;

fn blend_factor(f: i32) -> vk::BlendFactor {
    match f {
        0 => vk::BlendFactor::ZERO,
        2 => vk::BlendFactor::DST_COLOR,
        3 => vk::BlendFactor::SRC_COLOR,
        4 => vk::BlendFactor::ONE_MINUS_DST_COLOR,
        5 => vk::BlendFactor::SRC_ALPHA,
        6 => vk::BlendFactor::ONE_MINUS_SRC_COLOR,
        7 => vk::BlendFactor::DST_ALPHA,
        8 => vk::BlendFactor::ONE_MINUS_DST_ALPHA,
        9 => vk::BlendFactor::SRC_ALPHA_SATURATE,
        10 => vk::BlendFactor::ONE_MINUS_SRC_ALPHA,
        _ => vk::BlendFactor::ONE,
    }
}

fn blend_op(op: i32) -> vk::BlendOp {
    match op {
        1 => vk::BlendOp::SUBTRACT,
        2 => vk::BlendOp::REVERSE_SUBTRACT,
        _ => vk::BlendOp::ADD,
    }
}

/// sRGB decoding of one value.
fn gamma_to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else if v < 1.0 {
        ((v + 0.055) / 1.055).powf(2.4)
    } else {
        v.powf(2.2)
    }
}

/// The bloom pyramid's level count and sample scale on a screen of this size.
fn bloom_levels(w: u32, h: u32, diffusion: f32) -> (usize, f32) {
    let s = ((w / 2).max(h / 2).max(1) as f32).log2() + diffusion.min(10.0) - 10.0;
    ((s.floor() as i32).clamp(1, MAX_BLOOM_LEVELS as i32) as usize, 0.5 + s - s.floor())
}

/// What a post pass reads.
#[derive(Clone, Copy)]
enum Source {
    View(vk::ImageView),
    Texture(TextureId),
    None,
}

impl Gfx {
    pub(crate) fn create_scene_renderer(&mut self) -> Result<()> {
        let white = self.text.as_ref().context("text pipeline")?.white;
        let d = &self.device;
        // SAFETY: `self.device` is live; created objects are destroyed in `destroy_scene_renderer`.
        unsafe {
            let ubo = [vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .descriptor_count(1)
                .stage_flags(
                    vk::ShaderStageFlags::VERTEX
                        | vk::ShaderStageFlags::FRAGMENT
                        | if self.has_geometry_shaders {
                            vk::ShaderStageFlags::GEOMETRY
                        } else {
                            vk::ShaderStageFlags::empty()
                        },
                )];
            let ubo_layout = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&ubo),
                None,
            )?;
            let tex = [0u32, 1, 2, 3, 4].map(|b| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(b)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT)
            });
            let tex_layout = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&tex),
                None,
            )?;
            let layouts = [ubo_layout, tex_layout];
            let layout = d.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&layouts),
                None,
            )?;
            let sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .descriptor_count(FRAMES_IN_FLIGHT as u32)];
            let static_pool = d.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(FRAMES_IN_FLIGHT as u32).pool_sizes(&sizes),
                None,
            )?;
            let set_layouts = [ubo_layout; FRAMES_IN_FLIGHT];
            let sets = d.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(static_pool)
                    .set_layouts(&set_layouts),
            )?;
            let mut frames = Vec::new();
            for set in sets {
                let pools = RefCell::default();
                frames.push(SceneFrameData { vertices: None, indices: None, uniforms: None, set, pools });
            }
            let sampler = |filter: vk::Filter| {
                d.create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(filter)
                        .min_filter(filter)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                    None,
                )
            };
            let linear = sampler(vk::Filter::LINEAR)?;
            let mut modules = HashMap::new();
            macro_rules! module {
                ($name:literal) => {{
                    let code = spirv(include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv")))?;
                    let m =
                        d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
                    modules.insert($name, m);
                }};
            }
            module!("scene.vert");
            module!("scene.frag");
            if self.has_geometry_shaders {
                module!("scene.geom");
            }
            module!("shadow.vert");
            module!("shadow.frag");
            module!("post.vert");
            module!("copy.frag");
            module!("bloom_first.frag");
            module!("bloom_down.frag");
            module!("bloom_up.frag");
            module!("uber.frag");
            module!("dof_coc.frag");
            module!("dof_first.frag");
            module!("dof_bokeh.frag");
            module!("dof_last.frag");
            module!("dof_combine.frag");
            module!("blur.frag");
            module!("ripple.frag");
            module!("hold.frag");
            module!("present.frag");
            let align = self.min_ubo_align.max(16);
            self.scene = Some(SceneRenderer {
                ubo_layout,
                tex_layout,
                static_pool,
                layout,
                sampler: linear,
                modules,
                surface_pipelines: HashMap::new(),
                post_pipelines: HashMap::new(),
                frames,
                ubo_stride: PARAM_BYTES.div_ceil(align) * align,
                targets: None,
                shadow: None,
                shadow_pipelines: HashMap::new(),
                white,
                surroundings: white,
            });
        }
        // Until there are some: black.
        let black = Texture2D {
            name: "surroundings".into(),
            width: 1,
            height: 1,
            format: TextureFormat::Rgba32,
            mip_count: 1,
            wrap: [1; 2],
            point: false,
            data: [0, 0, 0, 255].repeat(6),
        };
        self.set_surroundings(&black)?;
        let extent = vk::Extent2D { width: SHADOW_SIZE, height: SHADOW_SIZE };
        let shadow = self.create_target(SHADOW, extent, "shadows")?;
        self.scene.as_mut().context("scene renderer")?.shadow = Some(shadow);
        Ok(())
    }

    /// Upload a texture with all its mip levels and its own sampling.
    pub fn upload_scene_texture(&mut self, tex: &Texture2D, sampling: Sampling) -> Result<TextureId> {
        let sampler = match self.samplers.get(&sampling) {
            Some(&s) => s,
            None => {
                let mode = |w: i32| match w {
                    1 => vk::SamplerAddressMode::CLAMP_TO_EDGE,
                    2 => vk::SamplerAddressMode::MIRRORED_REPEAT,
                    _ => vk::SamplerAddressMode::REPEAT,
                };
                let filter = if sampling.point { vk::Filter::NEAREST } else { vk::Filter::LINEAR };
                let aniso = !sampling.point && self.anisotropy > 1.0;
                // SAFETY: the device is live; samplers are destroyed in `Drop`.
                let s = unsafe {
                    self.device.create_sampler(
                        &vk::SamplerCreateInfo::default()
                            .mag_filter(filter)
                            .min_filter(filter)
                            // With anisotropic filtering, mip levels blend too.
                            .mipmap_mode(if aniso {
                                vk::SamplerMipmapMode::LINEAR
                            } else {
                                vk::SamplerMipmapMode::NEAREST
                            })
                            .anisotropy_enable(aniso)
                            .max_anisotropy(self.anisotropy)
                            .address_mode_u(mode(sampling.wrap[0]))
                            .address_mode_v(mode(sampling.wrap[1]))
                            .address_mode_w(vk::SamplerAddressMode::REPEAT)
                            .max_lod(vk::LOD_CLAMP_NONE),
                        None,
                    )?
                };
                self.samplers.insert(sampling, s);
                s
            }
        };
        self.upload_texture_with(tex, sampler, tex.mip_count)
    }

    fn create_target(
        &mut self,
        format: vk::Format,
        extent: vk::Extent2D,
        name: &'static str,
    ) -> Result<Target> {
        self.create_multisampled(format, extent, ONE, name)
    }

    fn create_multisampled(
        &mut self,
        format: vk::Format,
        extent: vk::Extent2D,
        samples: vk::SampleCountFlags,
        name: &'static str,
    ) -> Result<Target> {
        let depth = format == DEPTH;
        let (mut usage, aspect) = if depth {
            (vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT, vk::ImageAspectFlags::DEPTH)
        } else {
            (vk::ImageUsageFlags::COLOR_ATTACHMENT, vk::ImageAspectFlags::COLOR)
        };
        // Multisampled targets are only resolved, never read.
        usage |= if samples == ONE {
            vk::ImageUsageFlags::SAMPLED
        } else {
            vk::ImageUsageFlags::TRANSIENT_ATTACHMENT
        };
        let extent = vk::Extent2D { width: extent.width.max(1), height: extent.height.max(1) };
        let d = self.device.clone();
        // SAFETY: the device is live; targets are destroyed in `destroy_targets`.
        unsafe {
            let image = d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(samples)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(usage),
                None,
            )?;
            let alloc = self.allocator.allocate(&AllocationCreateDesc {
                name,
                requirements: d.get_image_memory_requirements(image),
                location: MemoryLocation::GpuOnly,
                linear: false,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })?;
            d.bind_image_memory(image, alloc.memory(), alloc.offset())?;
            let view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format)
                    .subresource_range(full_range(aspect)),
                None,
            )?;
            // Targets stay in the general layout (port design): passes only need memory barriers.
            self.one_shot(|cmd| {
                let b = [vk::ImageMemoryBarrier2::default()
                    .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .image(image)
                    .subresource_range(full_range(aspect))];
                d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
            })?;
            Ok(Target { image, view, alloc: Some(alloc), extent })
        }
    }

    fn destroy_target(&mut self, mut t: Target) {
        // SAFETY: callers make sure the device no longer uses the target.
        unsafe {
            self.device.destroy_image_view(t.view, None);
            self.device.destroy_image(t.image, None);
        }
        if let Some(a) = t.alloc.take() {
            let _ = self.allocator.free(a);
        }
    }

    fn destroy_targets(&mut self) {
        let Some(t) = self.scene.as_mut().and_then(|s| s.targets.take()) else { return };
        let Targets { color, depth, multisampled, coc, half, down, up, accumulated, .. } = t;
        let multisampled = multisampled.into_iter().flatten();
        let rest = [depth, coc, accumulated].into_iter().chain(multisampled);
        for x in color.into_iter().chain(rest).chain(half).chain(down).chain(up) {
            self.destroy_target(x);
        }
    }

    /// The number of samples changed: what was made for the old one goes.
    pub(crate) fn remake_scene(&mut self) -> Result<()> {
        // SAFETY: the device is live; waiting makes the old objects free to destroy.
        unsafe { self.device.device_wait_idle()? };
        self.destroy_targets();
        let Some(s) = &mut self.scene else { return Ok(()) };
        for (_, p) in s.surface_pipelines.drain() {
            // SAFETY: no frame using the pipeline is in flight.
            unsafe { self.device.destroy_pipeline(p, None) };
        }
        Ok(())
    }

    /// Make the targets for the current window size.
    fn ensure_targets(&mut self) -> Result<()> {
        let extent = self.scene_extent();
        let current = self.scene.as_ref().and_then(|s| s.targets.as_ref()).map(|t| t.color[0].extent);
        if current == Some(extent) {
            return Ok(());
        }
        // SAFETY: the device is live; waiting makes the old targets free to destroy.
        unsafe { self.device.device_wait_idle()? };
        self.destroy_targets();
        let half = vk::Extent2D { width: extent.width / 2, height: extent.height / 2 };
        let color = [
            self.create_target(HDR, extent, "scene color")?,
            self.create_target(HDR, extent, "scene color")?,
        ];
        let depth = self.create_target(DEPTH, extent, "scene depth")?;
        let samples = self.samples;
        let multisampled = if samples == ONE {
            None
        } else {
            Some([
                self.create_multisampled(HDR, extent, samples, "multisampled color")?,
                self.create_multisampled(DEPTH, extent, samples, "multisampled depth")?,
            ])
        };
        let coc = self.create_target(COC, extent, "circles of confusion")?;
        let halves =
            [self.create_target(HDR, half, "half scene")?, self.create_target(HDR, half, "half scene")?];
        let accumulated = self.create_target(ACCUMULATED, half, "accumulated frames")?;
        let (mut down, mut up) = (Vec::new(), Vec::new());
        let mut e = half;
        let (levels, _) = bloom_levels(extent.width, extent.height, 10.0);
        for _ in 0..levels {
            down.push(self.create_target(HDR, e, "bloom")?);
            up.push(self.create_target(HDR, e, "bloom")?);
            e = vk::Extent2D { width: (e.width / 2).max(1), height: (e.height / 2).max(1) };
        }
        let s = self.scene.as_mut().context("scene renderer")?;
        s.targets = Some(Targets {
            color,
            depth,
            multisampled,
            coc,
            half: halves,
            down,
            up,
            accumulated,
            last: 0,
            filled: false,
        });
        Ok(())
    }

    fn surface_pipeline(&mut self, state: SurfaceState) -> Result<vk::Pipeline> {
        let s = self.scene.as_ref().context("scene renderer")?;
        if let Some(&p) = s.surface_pipelines.get(&state) {
            return Ok(p);
        }
        let d = &self.device;
        // Surfaces that are not blended get the edges of their images anti-aliased too: their alpha is the part
        // of the pixel's samples they cover.
        let blended = state.src != 1 || state.dst != 0 || state.op != 0;
        let coverage = self.samples != ONE && !blended;
        let value = u32::from(coverage).to_ne_bytes();
        let entries = [vk::SpecializationMapEntry::default().size(value.len())];
        let constants = vk::SpecializationInfo::default().map_entries(&entries).data(&value);
        let mut stages = vec![
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(s.modules["scene.vert"])
                .name(c"main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(s.modules["scene.frag"])
                .specialization_info(&constants)
                .name(c"main"),
        ];
        if state.shadowed {
            stages.push(
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::GEOMETRY)
                    .module(*s.modules.get("scene.geom").context("no geometry shaders")?)
                    .name(c"main"),
            );
        }
        let bindings = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(size_of::<SceneVertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attr = |location: u32, format: vk::Format, offset: usize| {
            vk::VertexInputAttributeDescription::default()
                .location(location)
                .binding(0)
                .format(format)
                .offset(offset as u32)
        };
        let attrs = [
            attr(0, vk::Format::R32G32B32_SFLOAT, std::mem::offset_of!(SceneVertex, pos)),
            attr(1, vk::Format::R32G32B32_SFLOAT, std::mem::offset_of!(SceneVertex, normal)),
            attr(2, vk::Format::R32G32_SFLOAT, std::mem::offset_of!(SceneVertex, uv0)),
            attr(3, vk::Format::R32G32_SFLOAT, std::mem::offset_of!(SceneVertex, uv1)),
            attr(4, vk::Format::R32G32B32A32_SFLOAT, std::mem::offset_of!(SceneVertex, color)),
        ];
        let vin = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bindings)
            .vertex_attribute_descriptions(&attrs);
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        // Front faces wind clockwise on the screen.
        let front = if state.mirrored { vk::FrontFace::COUNTER_CLOCKWISE } else { vk::FrontFace::CLOCKWISE };
        let rs = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(match state.cull {
                0 => vk::CullModeFlags::NONE,
                1 => vk::CullModeFlags::FRONT,
                _ => vk::CullModeFlags::BACK,
            })
            .front_face(front)
            .line_width(1.0);
        let ms = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(self.samples)
            .alpha_to_coverage_enable(coverage);
        let ds = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(state.depth_write)
            .depth_compare_op(vk::CompareOp::LESS_OR_EQUAL);
        let blend = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(blended)
            .src_color_blend_factor(blend_factor(state.src))
            .dst_color_blend_factor(blend_factor(state.dst))
            .color_blend_op(blend_op(state.op))
            .src_alpha_blend_factor(blend_factor(state.src))
            .dst_alpha_blend_factor(blend_factor(state.dst))
            .alpha_blend_op(blend_op(state.op))
            .color_write_mask(
                vk::ColorComponentFlags::R | vk::ColorComponentFlags::G | vk::ColorComponentFlags::B,
            )];
        let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
        let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
        let formats = [HDR];
        let mut rendering = vk::PipelineRenderingCreateInfo::default()
            .color_attachment_formats(&formats)
            .depth_attachment_format(DEPTH);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vin)
            .input_assembly_state(&ia)
            .viewport_state(&vp)
            .rasterization_state(&rs)
            .multisample_state(&ms)
            .depth_stencil_state(&ds)
            .color_blend_state(&cb)
            .dynamic_state(&dynamic)
            .layout(s.layout)
            .push_next(&mut rendering);
        // SAFETY: every handle belongs to this device; pipelines are destroyed in `destroy_scene_renderer`.
        let p = unsafe {
            d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0]
        };
        self.scene.as_mut().context("scene renderer")?.surface_pipelines.insert(state, p);
        Ok(p)
    }

    fn shadow_pipeline(&mut self, mirrored: bool, front_only: bool) -> Result<vk::Pipeline> {
        let s = self.scene.as_ref().context("scene renderer")?;
        if let Some(&p) = s.shadow_pipelines.get(&(mirrored, front_only)) {
            return Ok(p);
        }
        let stage = |stage, name| {
            vk::PipelineShaderStageCreateInfo::default().stage(stage).module(s.modules[name]).name(c"main")
        };
        let stages = [
            stage(vk::ShaderStageFlags::VERTEX, "shadow.vert"),
            stage(vk::ShaderStageFlags::FRAGMENT, "shadow.frag"),
        ];
        let bindings = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(size_of::<SceneVertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attr = |location: u32, format: vk::Format, offset: usize| {
            vk::VertexInputAttributeDescription::default()
                .location(location)
                .binding(0)
                .format(format)
                .offset(offset as u32)
        };
        let attrs = [
            attr(0, vk::Format::R32G32B32_SFLOAT, std::mem::offset_of!(SceneVertex, pos)),
            attr(2, vk::Format::R32G32_SFLOAT, std::mem::offset_of!(SceneVertex, uv0)),
        ];
        let vin = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bindings)
            .vertex_attribute_descriptions(&attrs);
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(if front_only { vk::CullModeFlags::BACK } else { vk::CullModeFlags::NONE })
            .front_face(if mirrored { vk::FrontFace::COUNTER_CLOCKWISE } else { vk::FrontFace::CLOCKWISE })
            .line_width(1.0);
        let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(ONE);
        // The denser of what lies over another stays.
        let one = vk::BlendFactor::ONE;
        let blend = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .color_blend_op(vk::BlendOp::MAX)
            .alpha_blend_op(vk::BlendOp::MAX)
            .src_color_blend_factor(one)
            .dst_color_blend_factor(one)
            .src_alpha_blend_factor(one)
            .dst_alpha_blend_factor(one)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
        let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
        let formats = [SHADOW];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vin)
            .input_assembly_state(&ia)
            .viewport_state(&vp)
            .rasterization_state(&rs)
            .multisample_state(&ms)
            .color_blend_state(&cb)
            .dynamic_state(&dynamic)
            .layout(s.layout)
            .push_next(&mut rendering);
        let d = &self.device;
        // SAFETY: every handle belongs to this device; pipelines are destroyed in `destroy_scene_renderer`.
        let p = unsafe {
            d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0]
        };
        let s = self.scene.as_mut().context("scene renderer")?;
        s.shadow_pipelines.insert((mirrored, front_only), p);
        Ok(p)
    }

    fn post_pipeline(
        &mut self,
        shader: &'static str,
        format: vk::Format,
        laid: Laid,
    ) -> Result<vk::Pipeline> {
        let s = self.scene.as_ref().context("scene renderer")?;
        if let Some(&p) = s.post_pipelines.get(&(shader, format, laid)) {
            return Ok(p);
        }
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(s.modules["post.vert"])
                .name(c"main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(s.modules[shader])
                .name(c"main"),
        ];
        let vin = vk::PipelineVertexInputStateCreateInfo::default();
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .line_width(1.0);
        let ms = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let (src, dst) = match laid {
            Laid::Alone => (vk::BlendFactor::ONE, vk::BlendFactor::ZERO),
            Laid::Over => (vk::BlendFactor::ONE, vk::BlendFactor::ONE_MINUS_SRC_ALPHA),
            Laid::Added => (vk::BlendFactor::SRC_ALPHA, vk::BlendFactor::ONE),
        };
        let blend = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(laid != Laid::Alone)
            .src_color_blend_factor(src)
            .dst_color_blend_factor(dst)
            .src_alpha_blend_factor(src)
            .dst_alpha_blend_factor(dst)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
        let dyn_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dyn_states);
        let formats = [format];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vin)
            .input_assembly_state(&ia)
            .viewport_state(&vp)
            .rasterization_state(&rs)
            .multisample_state(&ms)
            .color_blend_state(&cb)
            .dynamic_state(&dynamic)
            .layout(s.layout)
            .push_next(&mut rendering);
        // SAFETY: every handle belongs to this device; pipelines are destroyed in `destroy_scene_renderer`.
        let p = unsafe {
            self.device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
                .map_err(|(_, e)| e)?[0]
        };
        self.scene.as_mut().context("scene renderer")?.post_pipelines.insert((shader, format, laid), p);
        Ok(p)
    }

    /// A host-visible buffer of this frame, grown as needed, holding `size` bytes. Kinds: vertices, indices,
    /// uniforms.
    fn ensure_scene_buffer(&mut self, kind: usize, size: u64) -> Result<()> {
        let frame = self.frame;
        let s = self.scene.as_ref().context("scene renderer")?;
        let f = &s.frames[frame];
        let cur = [&f.vertices, &f.indices, &f.uniforms][kind];
        if cur.as_ref().is_some_and(|b| b.size >= size) {
            return Ok(());
        }
        let size = size.next_power_of_two().max(65536);
        let usage = [
            vk::BufferUsageFlags::VERTEX_BUFFER,
            vk::BufferUsageFlags::INDEX_BUFFER,
            vk::BufferUsageFlags::UNIFORM_BUFFER,
        ][kind];
        let d = self.device.clone();
        // SAFETY: the frame's fence has signalled, so its old buffer is no longer in use.
        unsafe {
            let buf = d.create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage), None)?;
            let alloc = self.allocator.allocate(&AllocationCreateDesc {
                name: "scene data",
                requirements: d.get_buffer_memory_requirements(buf),
                location: MemoryLocation::CpuToGpu,
                linear: true,
                allocation_scheme: AllocationScheme::GpuAllocatorManaged,
            })?;
            d.bind_buffer_memory(buf, alloc.memory(), alloc.offset())?;
            let s = self.scene.as_mut().context("scene renderer")?;
            let f = &mut s.frames[frame];
            let slot = match kind {
                0 => &mut f.vertices,
                1 => &mut f.indices,
                _ => &mut f.uniforms,
            };
            let old = slot.replace(Buffer { buf, alloc: Some(alloc), size });
            if kind == 2 {
                let info = [vk::DescriptorBufferInfo::default().buffer(buf).offset(0).range(PARAM_BYTES)];
                let write = [vk::WriteDescriptorSet::default()
                    .dst_set(f.set)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                    .buffer_info(&info)];
                d.update_descriptor_sets(&write, &[]);
            }
            if let Some(mut old) = old {
                d.destroy_buffer(old.buf, None);
                if let Some(a) = old.alloc.take() {
                    self.allocator.free(a)?;
                }
            }
        }
        Ok(())
    }

    fn write_scene_buffer(&mut self, kind: usize, at: usize, bytes: &[u8]) -> Result<()> {
        let frame = self.frame;
        let f = &mut self.scene.as_mut().context("scene renderer")?.frames[frame];
        let b = match kind {
            0 => &mut f.vertices,
            1 => &mut f.indices,
            _ => &mut f.uniforms,
        };
        let dst = b.as_mut().and_then(|b| b.alloc.as_mut()).context("scene buffer")?;
        let dst = dst.mapped_slice_mut().context("scene buffer not mapped")?;
        dst[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    /// What shiny surfaces mirror: a cube's six faces, one after another with their levels.
    pub fn set_surroundings(&mut self, faces: &Texture2D) -> Result<()> {
        let sampler = self.scene.as_ref().context("scene renderer")?.sampler;
        let id = self.upload_layers(faces, sampler, faces.mip_count, 6)?;
        self.scene.as_mut().context("scene renderer")?.surroundings = id;
        Ok(())
    }

    fn texture_set(&self, sources: [Source; 3]) -> Result<vk::DescriptorSet> {
        let s = self.scene.as_ref().context("scene renderer")?;
        let image = |src: Source| match src {
            Source::View(view) => vk::DescriptorImageInfo::default()
                .sampler(s.sampler)
                .image_view(view)
                .image_layout(vk::ImageLayout::GENERAL),
            Source::Texture(_) | Source::None => {
                let id = if let Source::Texture(t) = src { t } else { s.white };
                let t = &self.textures[id.0];
                vk::DescriptorImageInfo::default()
                    .sampler(t.sampler)
                    .image_view(t.view)
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            }
        };
        let shadow = s.shadow.as_ref().map_or(Source::None, |t| Source::View(t.view));
        let [a, b, c] = sources;
        let infos = [a, b, c, shadow, Source::Texture(s.surroundings)].map(|s| [image(s)]);
        // SAFETY: the set comes from this frame's pool, reset after its fence signalled.
        unsafe {
            let set = s.frames[self.frame].pools.borrow_mut().take(&self.device, s.tex_layout)?;
            let writes: Vec<_> = infos
                .iter()
                .enumerate()
                .map(|(i, info)| {
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(i as u32)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(info)
                })
                .collect();
            self.device.update_descriptor_sets(&writes, &[]);
            Ok(set)
        }
    }

    /// Prepare this frame's scene data. Call after the frame's fence has signalled and before recording.
    /// Returns the pass list for [`record_scene`](Self::record_scene).
    pub(crate) fn prepare_scene(&mut self, scene: &SceneFrame) -> Result<PreparedScene> {
        self.ensure_targets()?;
        let frame = self.frame;
        let stride = self.scene.as_ref().context("scene renderer")?.ubo_stride;
        // SAFETY: the frame's fence has signalled: its descriptor sets are no longer in use.
        unsafe {
            let f = &self.scene.as_ref().context("scene renderer")?.frames[frame];
            f.pools.borrow_mut().reset(&self.device)?;
        }
        let mut out = PreparedScene::default();
        // Surfaces (none when the previous image is shown again).
        let draws: &[SurfaceDraw] = if scene.hold { &[] } else { &scene.draws };
        let index_count: usize = draws.iter().map(|d| d.indices.len()).sum();
        self.ensure_scene_buffer(0, size_of_val(scene.vertices.as_slice()).max(1) as u64)?;
        self.ensure_scene_buffer(1, (index_count * 4).max(1) as u64)?;
        let post_slots = 16 + 2 * MAX_BLOOM_LEVELS as u64;
        self.ensure_scene_buffer(2, stride * (draws.len() as u64 + post_slots + 4))?;
        self.write_scene_buffer(0, 0, bytemuck::cast_slice(&scene.vertices))?;
        let mut first = 0usize;
        for (i, d) in draws.iter().enumerate() {
            self.write_scene_buffer(1, first * 4, bytemuck::cast_slice(&d.indices))?;
            let at = i * stride as usize;
            self.write_scene_buffer(2, at, bytemuck::bytes_of(&d.params))?;
            let tex = |t: Option<TextureId>| t.map_or(Source::None, Source::Texture);
            let set = self.texture_set([tex(d.textures[0]), tex(d.textures[1]), tex(d.textures[2])])?;
            out.surfaces.push(PreparedSurface {
                pipeline: self.surface_pipeline(d.state)?,
                set,
                ubo: at as u32,
                first_index: first as u32,
                count: d.indices.len() as u32,
                base_vertex: d.base_vertex as i32,
            });
            let lights = [scene.shadow_view_proj, scene.second_view_proj];
            if let Some(c) = d.caster.filter(|c| lights[usize::from(c.second)].is_some()) {
                out.casters.push(PreparedSurface {
                    pipeline: self.shadow_pipeline(d.state.mirrored, c.front_only)?,
                    set,
                    ubo: ((draws.len() + 2 * usize::from(c.second) + usize::from(c.see_through))
                        * stride as usize) as u32,
                    first_index: first as u32,
                    count: d.indices.len() as u32,
                    base_vertex: d.base_vertex as i32,
                });
            }
            first += d.indices.len();
        }
        for (n, m) in [scene.shadow_view_proj, scene.second_view_proj].into_iter().enumerate() {
            let Some(m) = m else { continue };
            for (i, see_through) in [0.0f32, 1.0].into_iter().enumerate() {
                let at = (draws.len() + 2 * n + i) * stride as usize;
                self.write_scene_buffer(2, at, bytemuck::bytes_of(&m))?;
                self.write_scene_buffer(
                    2,
                    at + size_of_val(&m),
                    bytemuck::bytes_of(&[see_through, n as f32, 0.0, 0.0]),
                )?;
            }
        }
        let mut slot = draws.len() as u64 + 4;
        self.prepare_post(scene, &mut out, &mut slot, stride)?;
        Ok(out)
    }

    /// The post passes of this frame.
    fn prepare_post(
        &mut self,
        scene: &SceneFrame,
        out: &mut PreparedScene,
        slot: &mut u64,
        stride: u64,
    ) -> Result<()> {
        let extent = self.scene_extent();
        let (w, h) = (extent.width as f32, extent.height as f32);
        let targets = |g: &Self| -> Result<TargetViews> {
            let t = g.scene.as_ref().and_then(|s| s.targets.as_ref()).context("scene targets")?;
            Ok(TargetViews {
                color: [t.color[0].view, t.color[1].view],
                depth: t.depth.view,
                coc: t.coc.view,
                half: [t.half[0].view, t.half[1].view],
                half_extent: t.half[0].extent,
                accumulated: t.accumulated.view,
                accumulated_extent: t.accumulated.extent,
                down: t.down.iter().map(|x| (x.view, x.extent)).collect(),
                up: t.up.iter().map(|x| (x.view, x.extent)).collect(),
                last: t.last,
                filled: t.filled,
            })
        };
        let t = targets(self)?;
        let mut add = |g: &mut Self,
                       shader: &'static str,
                       target: (vk::ImageView, vk::Extent2D, vk::Format),
                       sources: [Source; 3],
                       params: &[[f32; 4]]|
         -> Result<()> {
            let pass = g.post_pass(shader, target, sources, params, slot, stride)?;
            out.passes.push(pass);
            Ok(())
        };
        let mut cur = t.last;
        if !scene.hold {
            cur = 0;
            let texel = |e: vk::Extent2D| [1.0 / e.width as f32, 1.0 / e.height as f32];
            let full = texel(extent);
            if let Some(dof) = scene.depth_of_field {
                let f = dof.focal_length / 1000.0;
                let s1 = dof.focus_distance.max(f);
                let coeff = f * f / ((s1 - f) * dof.aperture * (h / 1080.0) * 0.024 * 2.0);
                let max_coc = ((dof.kernel as f32 * 4.0 + 6.0) / h).min(0.05);
                let half = texel(t.half_extent);
                let he = t.half_extent;
                let range = [scene.depth_range[0], scene.depth_range[1], 0.0, 0.0];
                add(
                    self,
                    "dof_coc.frag",
                    (t.coc, extent, COC),
                    [Source::View(t.depth), Source::None, Source::None],
                    &[[s1, coeff, 1.0 / max_coc, 0.0], range],
                )?;
                let p = [full[0], full[1], max_coc, 0.0];
                add(
                    self,
                    "dof_first.frag",
                    (t.half[0], he, HDR),
                    [Source::View(t.color[cur]), Source::View(t.coc), Source::None],
                    &[p],
                )?;
                add(
                    self,
                    "dof_bokeh.frag",
                    (t.half[1], he, HDR),
                    [Source::View(t.half[0]), Source::None, Source::None],
                    &[[half[0], half[1], max_coc, h / w]],
                )?;
                add(
                    self,
                    "dof_last.frag",
                    (t.half[0], he, HDR),
                    [Source::View(t.half[1]), Source::None, Source::None],
                    &[[half[0], half[1], 0.0, 0.0]],
                )?;
                add(
                    self,
                    "dof_combine.frag",
                    (t.color[1 - cur], extent, HDR),
                    [Source::View(t.color[cur]), Source::View(t.coc), Source::View(t.half[0])],
                    &[p],
                )?;
                cur = 1 - cur;
            }
            if let Some(b) = scene.bloom {
                let (levels, scale) = bloom_levels(extent.width, extent.height, b.diffusion);
                let levels = levels.min(t.down.len());
                let threshold = gamma_to_linear(b.threshold);
                let knee = threshold * b.soft_knee + 1e-5;
                let mut src = (t.color[cur], extent);
                for (i, &(view, e)) in t.down.iter().enumerate().take(levels) {
                    let s = texel(src.1);
                    let p = [
                        [s[0], s[1], 0.0, 0.0],
                        [threshold, threshold - knee, knee * 2.0, 0.25 / knee],
                        [gamma_to_linear(b.clamp), 0.0, 0.0, 0.0],
                    ];
                    let shader = if i == 0 { "bloom_first.frag" } else { "bloom_down.frag" };
                    add(self, shader, (view, e, HDR), [Source::View(src.0), Source::None, Source::None], &p)?;
                    src = (view, e);
                }
                for i in (0..levels.saturating_sub(1)).rev() {
                    let s = texel(src.1);
                    let (view, e) = t.up[i];
                    add(
                        self,
                        "bloom_up.frag",
                        (view, e, HDR),
                        [Source::View(src.0), Source::View(t.down[i].0), Source::None],
                        &[[s[0], s[1], scale, 0.0]],
                    )?;
                    src = (view, e);
                }
                let s = texel(src.1);
                add(
                    self,
                    "uber.frag",
                    (t.color[1 - cur], extent, HDR),
                    [Source::View(t.color[cur]), Source::View(src.0), Source::None],
                    &[[s[0], s[1], scale, (b.intensity / 10.0).exp2() - 1.0]],
                )?;
                cur = 1 - cur;
            }
            if let Some(r) = scene.ripple {
                // The original's ripple: 1.25 waves per unit of time, a dim grey reflection added.
                const WAVE_SPEED: f32 = 1.25;
                const REFLECTION: f32 = 0.01;
                let aspect = w / h;
                let mut p = vec![[aspect, 1.0, 1.0 / WAVE_SPEED, 0.0], [1.0, 1.0 / aspect, r.power, 0.0]];
                p.extend(r.drops);
                p.push([REFLECTION, REFLECTION, REFLECTION, 1.0]);
                add(
                    self,
                    "ripple.frag",
                    (t.color[1 - cur], extent, HDR),
                    [Source::View(t.color[cur]), Source::Texture(r.wave), Source::None],
                    &p,
                )?;
                cur = 1 - cur;
            }
            let accumulate = |from: usize| {
                let target = (t.accumulated, t.accumulated_extent, ACCUMULATED);
                (target, [Source::View(t.color[from]), Source::None, Source::None])
            };
            if !t.filled {
                let (target, sources) = accumulate(cur);
                add(self, "copy.frag", target, sources, &[])?;
            }
            if let Some(h) = scene.hold_filter {
                let mut p = [[0.0f32; 4]; 34];
                if let Some(f) = &h.sky {
                    sky_params(&mut p, f);
                    p[33][0] = h.filter_strength;
                }
                p[32] = h.fade;
                add(
                    self,
                    "hold.frag",
                    (t.color[1 - cur], extent, HDR),
                    [Source::View(t.accumulated), Source::None, Source::None],
                    &p,
                )?;
                cur = 1 - cur;
                let (target, sources) = accumulate(cur);
                add(self, "copy.frag", target, sources, &[])?;
            }
            if scene.blur.active() {
                let dist = scene.distortion_texture.map_or(Source::None, Source::Texture);
                add(
                    self,
                    "blur.frag",
                    (t.color[1 - cur], extent, HDR),
                    [Source::View(t.color[cur]), Source::View(t.accumulated), dist],
                    &blur_params(&scene.blur),
                )?;
                cur = 1 - cur;
            }
            // Without a blur too, so that the next one starts from the frame before it.
            if scene.accumulate && !(scene.hold && !scene.blur.active()) {
                let (target, sources) = accumulate(cur);
                add(self, "copy.frag", target, sources, &[])?;
            }
        }
        let filled = t.filled || !scene.hold;
        // The finished image, drawn inside the swapchain's pass.
        if filled {
            let mut p = [[0.0f32; 4]; 32];
            p[0] = [1.0, 1.0, 1.0, scene.brightness];
            p[1][0] = scene.contrast;
            if let Some(f) = &scene.sky_filter {
                sky_params(&mut p, f);
                p[1][0] = scene.contrast;
            }
            let format = self.sc.format;
            let view = t.color[cur];
            let mut pass = self.post_pass(
                "present.frag",
                (vk::ImageView::null(), self.sc.extent, format),
                [Source::View(view), Source::None, Source::None],
                &p,
                slot,
                stride,
            )?;
            if scene.laid != Laid::Alone {
                pass.pipeline = self.post_pipeline("present.frag", format, scene.laid)?;
                out.in_items = true;
            }
            out.present = Some(pass);
        }
        if let Some(t) = self.scene.as_mut().and_then(|s| s.targets.as_mut()) {
            t.last = cur;
            t.filled = filled;
        }
        Ok(())
    }

    fn post_pass(
        &mut self,
        shader: &'static str,
        target: (vk::ImageView, vk::Extent2D, vk::Format),
        sources: [Source; 3],
        params: &[[f32; 4]],
        slot: &mut u64,
        stride: u64,
    ) -> Result<PostPass> {
        debug_assert!(params.len() <= POST_VEC4S);
        let at = *slot * stride;
        *slot += 1;
        self.write_scene_buffer(2, at as usize, bytemuck::cast_slice(params))?;
        Ok(PostPass {
            pipeline: self.post_pipeline(shader, target.2, Laid::Alone)?,
            set: self.texture_set(sources)?,
            ubo: at as u32,
            view: target.0,
            extent: target.1,
        })
    }

    /// Record the scene's own passes (everything before the swapchain's).
    pub(crate) fn record_scene(&self, cmd: vk::CommandBuffer, p: &PreparedScene) {
        let Some(s) = &self.scene else { return };
        let Some(t) = &s.targets else { return };
        let d = &self.device;
        if !p.surfaces.is_empty() || !p.passes.is_empty() {
            if let Some(shadow) = s.shadow.as_ref().filter(|_| !p.casters.is_empty()) {
                self.record_shadow(cmd, shadow, &p.casters);
            }
            self.target_barrier(cmd);
            let mut color = vk::RenderingAttachmentInfo::default()
                .image_view(t.color[0].view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE);
            let mut depth = vk::RenderingAttachmentInfo::default()
                .image_view(t.depth.view)
                .image_layout(vk::ImageLayout::GENERAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 },
                });
            if let Some([c, z]) = &t.multisampled {
                let into =
                    |a: vk::RenderingAttachmentInfo<'static>, from: &Target, mode: vk::ResolveModeFlags| {
                        a.resolve_image_view(a.image_view)
                            .resolve_image_layout(vk::ImageLayout::GENERAL)
                            .resolve_mode(mode)
                            .image_view(from.view)
                            .store_op(vk::AttachmentStoreOp::DONT_CARE)
                    };
                color = into(color, c, vk::ResolveModeFlags::AVERAGE);
                // Depths are not averaged: an edge is at one depth or the other.
                depth = into(depth, z, vk::ResolveModeFlags::SAMPLE_ZERO);
            }
            let color = [color];
            let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: t.color[0].extent };
            // SAFETY: recording into the frame's command buffer; every handle belongs to this device.
            unsafe {
                d.cmd_begin_rendering(
                    cmd,
                    &vk::RenderingInfo::default()
                        .render_area(area)
                        .layer_count(1)
                        .color_attachments(&color)
                        .depth_attachment(&depth),
                );
                self.flipped_viewport(cmd, t.color[0].extent);
                self.draw_surfaces(cmd, &p.surfaces);
                d.cmd_end_rendering(cmd);
            }
            for pass in &p.passes {
                self.target_barrier(cmd);
                let color = [vk::RenderingAttachmentInfo::default()
                    .image_view(pass.view)
                    .image_layout(vk::ImageLayout::GENERAL)
                    .load_op(vk::AttachmentLoadOp::DONT_CARE)
                    .store_op(vk::AttachmentStoreOp::STORE)];
                let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: pass.extent };
                // SAFETY: recording into the frame's command buffer; every handle belongs to this device.
                unsafe {
                    d.cmd_begin_rendering(
                        cmd,
                        &vk::RenderingInfo::default()
                            .render_area(area)
                            .layer_count(1)
                            .color_attachments(&color),
                    );
                    self.draw_post(cmd, pass);
                    d.cmd_end_rendering(cmd);
                }
            }
        }
        self.target_barrier(cmd);
    }

    /// Draw surfaces into the current rendering.
    fn draw_surfaces(&self, cmd: vk::CommandBuffer, surfaces: &[PreparedSurface]) {
        let Some(s) = &self.scene else { return };
        let f = &s.frames[self.frame];
        let (Some(v), Some(i)) = (&f.vertices, &f.indices) else { return };
        let d = &self.device;
        // SAFETY: recording inside a rendering whose formats the pipelines were made for.
        unsafe {
            d.cmd_bind_vertex_buffers(cmd, 0, &[v.buf], &[0]);
            d.cmd_bind_index_buffer(cmd, i.buf, 0, vk::IndexType::UINT32);
            let mut bound = vk::Pipeline::null();
            for x in surfaces {
                if x.pipeline != bound {
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, x.pipeline);
                    bound = x.pipeline;
                }
                let sets = [f.set, x.set];
                d.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    s.layout,
                    0,
                    &sets,
                    &[x.ubo],
                );
                d.cmd_draw_indexed(cmd, x.count, 1, x.first_index, x.base_vertex, 0);
            }
        }
    }

    /// Record the shadows' own pass.
    fn record_shadow(&self, cmd: vk::CommandBuffer, shadow: &Target, casters: &[PreparedSurface]) {
        self.target_barrier(cmd);
        let color = [vk::RenderingAttachmentInfo::default()
            .image_view(shadow.view)
            .image_layout(vk::ImageLayout::GENERAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)];
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: shadow.extent };
        // SAFETY: recording into the frame's command buffer; every handle belongs to this device.
        unsafe {
            self.device.cmd_begin_rendering(
                cmd,
                &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&color),
            );
            self.flipped_viewport(cmd, shadow.extent);
            self.draw_surfaces(cmd, casters);
            self.device.cmd_end_rendering(cmd);
        }
    }

    /// Draw a full-screen pass into the current rendering.
    pub(crate) fn draw_post(&self, cmd: vk::CommandBuffer, pass: &PostPass) {
        self.draw_post_at(cmd, pass, [0.0; 2]);
    }

    /// Likewise, moved right and down by `shift` pixels.
    pub(crate) fn draw_post_at(&self, cmd: vk::CommandBuffer, pass: &PostPass, shift: [f32; 2]) {
        let Some(s) = &self.scene else { return };
        self.flipped_viewport_at(cmd, pass.extent, shift);
        // SAFETY: recording inside a rendering whose format the pipeline was made for.
        unsafe {
            self.device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pass.pipeline);
            self.device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                s.layout,
                0,
                &[s.frames[self.frame].set, pass.set],
                &[pass.ubo],
            );
            self.device.cmd_draw(cmd, 3, 1, 0, 0);
        }
    }

    /// Viewport with y up.
    fn flipped_viewport(&self, cmd: vk::CommandBuffer, e: vk::Extent2D) {
        self.flipped_viewport_at(cmd, e, [0.0; 2]);
    }

    fn flipped_viewport_at(&self, cmd: vk::CommandBuffer, e: vk::Extent2D, [x, y]: [f32; 2]) {
        let vp = vk::Viewport {
            x,
            y: e.height as f32 + y,
            width: e.width as f32,
            height: -(e.height as f32),
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: e };
        // SAFETY: recording into the frame's command buffer.
        unsafe {
            self.device.cmd_set_viewport(cmd, 0, &[vp]);
            self.device.cmd_set_scissor(cmd, 0, &[area]);
        }
    }

    /// Everything written to the targets is visible to what follows.
    fn target_barrier(&self, cmd: vk::CommandBuffer) {
        let b = [vk::MemoryBarrier2::default()
            .src_stage_mask(
                vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS
                    | vk::PipelineStageFlags2::FRAGMENT_SHADER,
            )
            .src_access_mask(
                vk::AccessFlags2::COLOR_ATTACHMENT_WRITE | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )
            .dst_stage_mask(
                vk::PipelineStageFlags2::FRAGMENT_SHADER
                    | vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags2::EARLY_FRAGMENT_TESTS,
            )
            .dst_access_mask(
                vk::AccessFlags2::SHADER_SAMPLED_READ
                    | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags2::COLOR_ATTACHMENT_READ
                    | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_READ
                    | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )];
        // SAFETY: recording outside a rendering.
        unsafe {
            self.device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b));
        }
    }

    pub(crate) fn destroy_scene_renderer(&mut self) {
        self.destroy_targets();
        if let Some(t) = self.scene.as_mut().and_then(|s| s.shadow.take()) {
            self.destroy_target(t);
        }
        let Some(mut s) = self.scene.take() else { return };
        // SAFETY: the device is idle (called from `Drop`).
        unsafe {
            let d = &self.device;
            for f in &mut s.frames {
                for b in [f.vertices.take(), f.indices.take(), f.uniforms.take()].into_iter().flatten() {
                    let mut b = b;
                    d.destroy_buffer(b.buf, None);
                    if let Some(a) = b.alloc.take() {
                        let _ = self.allocator.free(a);
                    }
                }
                for pool in std::mem::take(&mut f.pools.get_mut().pools) {
                    d.destroy_descriptor_pool(pool, None);
                }
            }
            let pipelines = s.surface_pipelines.values().chain(s.post_pipelines.values());
            for p in pipelines.chain(s.shadow_pipelines.values()) {
                d.destroy_pipeline(*p, None);
            }
            for m in s.modules.values() {
                d.destroy_shader_module(*m, None);
            }
            d.destroy_sampler(s.sampler, None);
            d.destroy_pipeline_layout(s.layout, None);
            d.destroy_descriptor_pool(s.static_pool, None);
            d.destroy_descriptor_set_layout(s.ubo_layout, None);
            d.destroy_descriptor_set_layout(s.tex_layout, None);
        }
    }
}

struct TargetViews {
    color: [vk::ImageView; 2],
    depth: vk::ImageView,
    coc: vk::ImageView,
    half: [vk::ImageView; 2],
    half_extent: vk::Extent2D,
    accumulated: vk::ImageView,
    accumulated_extent: vk::Extent2D,
    down: Vec<(vk::ImageView, vk::Extent2D)>,
    up: Vec<(vk::ImageView, vk::Extent2D)>,
    last: usize,
    filled: bool,
}

#[derive(Clone, Copy)]
struct PreparedSurface {
    pipeline: vk::Pipeline,
    set: vk::DescriptorSet,
    ubo: u32,
    first_index: u32,
    count: u32,
    base_vertex: i32,
}

pub(crate) struct PostPass {
    pipeline: vk::Pipeline,
    set: vk::DescriptorSet,
    ubo: u32,
    view: vk::ImageView,
    extent: vk::Extent2D,
}

/// A frame's scene, ready to record.
#[derive(Default)]
pub(crate) struct PreparedScene {
    surfaces: Vec<PreparedSurface>,
    casters: Vec<PreparedSurface>,
    passes: Vec<PostPass>,
    pub(crate) present: Option<PostPass>,
    /// It is drawn where the items have it, not under them.
    pub(crate) in_items: bool,
}

/// The sky filter's grid as `sky_grid.glsl` reads it (p1 from y on, p2..p31).
fn sky_params(p: &mut [[f32; 4]], f: &SkyFilter) {
    p[1] = [p[1][0], f.strength, f.rows_per_screen, f.color_scale];
    for (i, c) in f.rgb.iter().enumerate() {
        let packed = u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]);
        p[2 + i / 4][i % 4] = packed as f32;
    }
    p[20] = [f.brighten, if f.blended { 1.0 } else { 0.0 }, 0.0, 0.0];
    // Bytes three to a number.
    let mut pack = |at: usize, bytes: &[u8]| {
        for (j, b) in bytes.chunks(3).enumerate() {
            let v = b.iter().rev().fold(0u32, |v, &x| v << 8 | u32::from(x));
            p[at + j / 4][j % 4] = v as f32;
        }
    };
    pack(21, &f.alpha);
    pack(27, &f.lower_left);
}

fn blur_params(b: &ScreenBlur) -> [[f32; 4]; 18] {
    let mut p = [[0.0; 4]; 18];
    p[17] = [if b.held { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0];
    p[0] = [b.blur_blend as f32, b.blur_rotation, b.blur_scale, 0.0];
    p[1] = b.blur_color;
    p[2] = [b.blur_center[0], b.blur_center[1], 0.0, 0.0];
    p[3] = [b.multi_blend as f32, b.multi_rotation, b.multi_scale, b.multi_area];
    p[4] = b.multi_color;
    p[5] = [b.multi_center[0], b.multi_center[1], 0.0, 0.0];
    p[6] = [b.distortion_blend as f32, b.distortion_time, b.distortion[0], b.distortion[1]];
    p[7] = b.distortion_color;
    p[8] = [b.distortion_area[0], b.distortion_area[1], b.distortion_center[0], b.distortion_center[1]];
    p[9] = [b.haze_rotation, b.haze_alpha, 0.0, 0.0];
    p[10] = [b.haze_color[0], b.haze_color[1], b.haze_color[2], b.haze_size];
    p[11] = [b.filter_blend as f32, 0.0, 0.0, 0.0];
    p[12] = b.filter_color;
    p[13] = [b.round_blend as f32, b.round_area, 0.0, 0.0];
    p[14] = b.round_color;
    p[15] = [b.round_center[0], b.round_center[1], 0.0, 0.0];
    p[16] = [1.0; 4];
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_parameters_fit_the_block() {
        assert!(size_of::<SurfaceParams>() as u64 <= PARAM_BYTES);
        assert_eq!(size_of::<SurfaceParams>() % 16, 0);
        assert_eq!(POST_VEC4S * 16, PARAM_BYTES as usize);
    }

    #[test]
    fn bloom_levels_follow_the_screen_size() {
        // log2(960) + 7 - 10 = 6.9
        let (n, s) = bloom_levels(1920, 1080, 7.0);
        assert_eq!(n, 6);
        assert!((s - 1.4069).abs() < 1e-3);
    }
}
