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
        pbr::{CORE_3D_SHADOW_MAP_FORMAT, ViewShadowBindings, prepare_lights},
        prelude::*,
        render::{
            Render, RenderApp, RenderStartup, RenderSystems,
            render_resource::{
                Extent3d, Texture, TextureAspect, TextureDescriptor, TextureDimension,
                TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
            },
            renderer::RenderDevice,
        },
        shader::{Shader, Source},
    };

    use super::{SHADOW_SAMPLING_PATH, patch_shadow_sampling_source};

    #[derive(Resource)]
    struct ShadowSamplingShader(Handle<Shader>);

    /// Placeholder shadow maps whose GLES texture targets match Bevy's
    /// cube-array and 2D-array bind-group layout entries. Real-time shadows
    /// stay disabled on Android, so the engine's fallback textures are never
    /// sampled; the default one-layer/6-layer textures are classified by
    /// wgpu-hal as `D2`/`Cube` and log a binding heuristic error every frame
    /// when bound to the array layout.
    #[derive(Resource)]
    struct AndroidShadowFallbacks {
        point_texture: Texture,
        point_view: TextureView,
        directional_texture: Texture,
        directional_view: TextureView,
    }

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

            if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
                render_app
                    .add_systems(RenderStartup, init_shadow_fallbacks)
                    .add_systems(
                        Render,
                        replace_shadow_view_bindings
                            .in_set(RenderSystems::CreateViews)
                            .after(prepare_lights),
                    );
            }
        }
    }

    fn shadow_fallback_texture(
        device: &RenderDevice,
        label: &'static str,
        layers: u32,
        view_label: &'static str,
        dimension: TextureViewDimension,
    ) -> (Texture, TextureView) {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: CORE_3D_SHADOW_MAP_FORMAT,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor {
            label: Some(view_label),
            format: None,
            dimension: Some(dimension),
            usage: None,
            aspect: TextureAspect::DepthOnly,
            base_mip_level: 0,
            mip_level_count: None,
            base_array_layer: 0,
            array_layer_count: None,
        });
        (texture, view)
    }

    fn init_shadow_fallbacks(mut commands: Commands, device: Res<RenderDevice>) {
        // 12 layers (a multiple of 6 greater than 6) makes wgpu-hal's GLES
        // backend create a GL_TEXTURE_CUBE_MAP_ARRAY target; 2 non-cube
        // layers makes it create GL_TEXTURE_2D_ARRAY.
        let (point_texture, point_view) = shadow_fallback_texture(
            &device,
            "android_point_shadow_fallback",
            12,
            "android_point_shadow_fallback_view",
            TextureViewDimension::CubeArray,
        );
        let (directional_texture, directional_view) = shadow_fallback_texture(
            &device,
            "android_directional_shadow_fallback",
            2,
            "android_directional_shadow_fallback_view",
            TextureViewDimension::D2Array,
        );
        commands.insert_resource(AndroidShadowFallbacks {
            point_texture,
            point_view,
            directional_texture,
            directional_view,
        });
    }

    fn replace_shadow_view_bindings(
        fallbacks: Res<AndroidShadowFallbacks>,
        mut views: Query<&mut ViewShadowBindings>,
    ) {
        for mut bindings in &mut views {
            bindings.point_light_depth_texture = fallbacks.point_texture.clone();
            bindings.point_light_depth_texture_view = fallbacks.point_view.clone();
            bindings.directional_light_depth_texture = fallbacks.directional_texture.clone();
            bindings.directional_light_depth_texture_view = fallbacks.directional_view.clone();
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
