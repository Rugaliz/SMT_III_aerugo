//! Compile GLSL shaders to SPIR-V with glslc (shaderc).
use std::path::PathBuf;
use std::process::Command;

const SHADERS: [&str; 25] = [
    "sprite.vert",
    "sprite.frag",
    "video.frag",
    "text.vert",
    "text.frag",
    "scene.vert",
    "scene.geom",
    "scene.frag",
    "shadow.vert",
    "shadow.frag",
    "post.vert",
    "copy.frag",
    "bloom_first.frag",
    "bloom_down.frag",
    "bloom_up.frag",
    "uber.frag",
    "dof_coc.frag",
    "dof_first.frag",
    "dof_bokeh.frag",
    "dof_last.frag",
    "dof_combine.frag",
    "blur.frag",
    "ripple.frag",
    "hold.frag",
    "present.frag",
];

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=shaders/scene.glsl");
    println!("cargo:rerun-if-changed=shaders/post.glsl");
    println!("cargo:rerun-if-changed=shaders/sky_grid.glsl");
    for name in SHADERS {
        let src = format!("shaders/{name}");
        println!("cargo:rerun-if-changed={src}");
        let status = Command::new("glslc")
            .args(["--target-env=vulkan1.3", "-O", &src, "-o"])
            .arg(out.join(format!("{name}.spv")))
            .status()
            .expect("failed to run glslc (install shaderc)");
        assert!(status.success(), "glslc failed on {src}");
    }
}
