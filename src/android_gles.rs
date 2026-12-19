//! Android GLES compatibility workarounds.
//!
//! Bevy 0.20.1's embedded `shadow_sampling.wesl` samples the cube-array point
//! shadow map with `textureSampleCompareLevel`. Naga's GLSL ES backend lowers
//! that to `textureLod(samplerCubeArrayShadow, ...)` and requires
//! `GL_EXT_texture_shadow_lod`. Mali-G57 MC3 (GLES 3.2) does not expose that
//! extension, so the PBR opaque pipeline fails shader compilation and Bevy
//! exits with a rendering error.
//!
//! Shadow maps have a single mip level (`mip_level_count: 1` in Bevy's light
//! preparation), so the implicit-LOD `textureSampleCompare` also samples
//! LOD 0. Naga lowers it to plain `texture(samplerCubeArrayShadow, ...)`,
//! which is core GLES 3.2 and needs no extension. The embedded shader asset
//! is patched in memory as soon as it loads, before the first PBR mesh
//! pipeline is compiled; the resulting asset `Modified` event makes the
//! render pipeline cache use the updated source. Desktop keeps the engine's
//! original shader.

/// Asset path of Bevy's embedded shadow-sampling shader library.
#[cfg(target_os = "android")]
pub const SHADOW_SAMPLING_PATH: &str = "embedded://bevy_pbr/render/shadow_sampling.wesl";

/// The cube-array comparison call in `sample_shadow_cubemap_hardware` that
/// needs `GL_EXT_texture_shadow_lod` on GLES.
const CUBE_ARRAY_COMPARE_LEVEL: &str = "\
    return textureSampleCompareLevel(
        view_bindings::point_shadow_textures,
        view_bindings::point_shadow_textures_comparison_sampler,
        light_local,
        i32(light_id),
        depth
    );";

/// Replacement using implicit LOD (LOD 0 on the single-mip shadow map).
const CUBE_ARRAY_COMPARE: &str = "\
    return textureSampleCompare(
        view_bindings::point_shadow_textures,
        view_bindings::point_shadow_textures_comparison_sampler,
        light_local,
        i32(light_id),
        depth
    );";

/// Rewrite `shadow_sampling.wesl` so the cube-array point-shadow path uses
/// `textureSampleCompare` (LOD 0) instead of `textureSampleCompareLevel`.
///
/// Returns `None` when the source is already patched or no longer contains
/// the expected call verbatim, so an engine shader change is left alone
/// instead of being corrupted.
pub fn patch_shadow_sampling_source(source: &str) -> Option<String> {
    if source.contains(CUBE_ARRAY_COMPARE) {
        return None;
    }
    if source.matches(CUBE_ARRAY_COMPARE_LEVEL).count() != 1 {
        return None;
    }
    Some(source.replacen(CUBE_ARRAY_COMPARE_LEVEL, CUBE_ARRAY_COMPARE, 1))
}

#[cfg(target_os = "android")]
mod plugin {
    use bevy::{
        prelude::*,
        shader::{Shader, Source},
    };

    use super::{SHADOW_SAMPLING_PATH, patch_shadow_sampling_source};

    #[derive(Resource)]
    struct ShadowSamplingShader(Handle<Shader>);

    /// Applies the Android GLES `shadow_sampling.wesl` compatibility patch.
    pub(crate) struct AndroidGlesPlugin;

    impl Plugin for AndroidGlesPlugin {
        fn build(&self, app: &mut App) {
            let handle = app
                .world()
                .resource::<AssetServer>()
                .load::<Shader>(SHADOW_SAMPLING_PATH);
            app.insert_resource(ShadowSamplingShader(handle))
                .add_systems(Update, patch_shadow_sampling_shader);
        }
    }

    fn patch_shadow_sampling_shader(
        handle: Res<ShadowSamplingShader>,
        mut shaders: ResMut<Assets<Shader>>,
        mut done: Local<bool>,
    ) {
        if *done {
            return;
        }
        let patch = {
            let Some(shader) = shaders.get(&handle.0) else {
                return;
            };
            match &shader.source {
                Source::Wesl(source) => patch_shadow_sampling_source(source),
                Source::Wgsl(_) | Source::SpirV(_) => None,
            }
        };
        if let Some(source) = patch {
            if let Some(mut shader) = shaders.get_mut(&handle.0) {
                shader.source = Source::Wesl(source.into());
                crate::log_milestone("RENDER shadow_sampling patched for GLES");
            }
            *done = true;
        } else if shaders.get(&handle.0).is_some() {
            // Loaded but already patched or an unexpected engine source:
            // leave it untouched and stop polling.
            *done = true;
            crate::log_milestone("RENDER shadow_sampling patch skipped");
        }
    }
}

#[cfg(target_os = "android")]
pub(crate) use plugin::AndroidGlesPlugin;

#[cfg(test)]
mod tests {
    use super::*;

    const DIRECTIONAL_COMPARE_LEVEL: &str = "\
    return textureSampleCompareLevel(
        view_bindings::directional_shadow_textures,
        view_bindings::directional_shadow_textures_comparison_sampler,
        light_local,
        array_index,
        depth
    );";

    #[test]
    fn patches_only_cube_array_compare_level() {
        let original = format!(
            "fn sample_shadow_map_hardware() {{\n{DIRECTIONAL_COMPARE_LEVEL}\n}}\n\
             fn sample_shadow_cubemap_hardware() {{\n{CUBE_ARRAY_COMPARE_LEVEL}\n}}\n"
        );
        let patched = patch_shadow_sampling_source(&original).expect("shader should be patched");
        assert!(patched.contains(CUBE_ARRAY_COMPARE));
        assert!(!patched.contains(CUBE_ARRAY_COMPARE_LEVEL));
        assert!(patched.contains(DIRECTIONAL_COMPARE_LEVEL));
    }

    #[test]
    fn patch_is_idempotent_and_requires_exact_block() {
        let original = format!("prefix\n{CUBE_ARRAY_COMPARE_LEVEL}\nsuffix");
        let patched = patch_shadow_sampling_source(&original).expect("shader should be patched");
        assert!(patch_shadow_sampling_source(&patched).is_none());
        assert!(patch_shadow_sampling_source("fn other() {}").is_none());
        assert!(patch_shadow_sampling_source("textureSampleCompareLevel(").is_none());
    }
}
