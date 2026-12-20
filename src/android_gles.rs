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
//!
//! Bevy's volumetric fog shader (`volumetric_fog.wesl`) additionally reads the
//! scene depth with `textureLoad(depth_texture, ...)`, which naga's GLSL
//! backend rejects for depth textures (`textureLoad from depth textures is
//! not supported in GLSL`), so the volumetric lighting pipeline fails to
//! compile. The fog shader is patched to recover the scene depth with a
//! geometric binary search through the main depth buffer's comparison sampler
//! (`textureSampleCompareLevel` on a 2-D depth texture lowers to
//! `textureLod(sampler2DShadow, ..., 0.0)`, core GLSL ES 3.00). The same
//! patch skips the point/spot-light raymarch because StudLume only uses
//! directional lighting and the extra full-screen loop is costly on phones.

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

/// Asset path of Bevy's embedded volumetric fog shader.
#[cfg(target_os = "android")]
pub const VOLUMETRIC_FOG_PATH: &str = "embedded://bevy_pbr/volumetric_fog/volumetric_fog.wesl";

/// Marker proving the volumetric fog shader already carries the GLES patch.
const VOLUMETRIC_FOG_PATCH_MARKER: &str = "fn sample_view_depth_gles";

const VOLUMETRIC_FOG_VIEW_BINDINGS_IMPORT: &str = "\
import package::render::mesh_view_bindings::{
    globals, lights, view, clustered_lights,
    atmosphere, atmosphere_transmittance_texture, atmosphere_transmittance_sampler
};";

const VOLUMETRIC_FOG_VIEW_BINDINGS_IMPORT_PATCHED: &str = "\
import package::render::mesh_view_bindings::{
    globals, lights, view, clustered_lights,
    atmosphere, atmosphere_transmittance_texture, atmosphere_transmittance_sampler,
    directional_shadow_textures_comparison_sampler
};";

const VOLUMETRIC_FOG_TRANSFORM_IMPORT: &str = "\
import package::render::view_transformations::{
    direction_view_to_world,
    frag_coord_to_ndc,
    position_ndc_to_view,
    position_view_to_world
};";

const VOLUMETRIC_FOG_TRANSFORM_IMPORT_PATCHED: &str = "\
import package::render::view_transformations::{
    direction_view_to_world,
    frag_coord_to_ndc,
    frag_coord_to_uv,
    position_ndc_to_view,
    position_view_to_world
};";

/// Depth `textureLoad` at the top of `fragment` that naga's GLSL backend rejects.
const VOLUMETRIC_FOG_DEPTH_LOAD: &str = "\
    let frag_coord = position;
    let ndc_end_depth_from_buffer = textureLoad(depth_texture, vec2<i32>(frag_coord.xy), 0);
    let view_end_depth_from_buffer = -position_ndc_to_view(
        frag_coord_to_ndc(vec4(position.xy, ndc_end_depth_from_buffer, 1.0))).z;";

const VOLUMETRIC_FOG_DEPTH_LOAD_PATCHED: &str = "let frag_coord = position;";

const VOLUMETRIC_FOG_RAY_SETUP: &str = "\
    // We assume world and view have the same scale here.
    let start_depth_view = -start_pos_view.z;
    let end_depth_view = min(-(Ro_view + Rd_view * t_exit).z, view_end_depth_from_buffer);";

const VOLUMETRIC_FOG_RAY_SETUP_PATCHED: &str = "\
    // We assume world and view have the same scale here.
    let start_depth_view = -start_pos_view.z;
    let ray_exit_depth_view = -(Ro_view + Rd_view * t_exit).z;
    let view_end_depth_from_buffer = sample_view_depth_gles(
        frag_coord_to_uv(frag_coord.xy),
        max(ray_exit_depth_view, start_depth_view),
    );
    let end_depth_view = min(ray_exit_depth_view, view_end_depth_from_buffer);";

const VOLUMETRIC_FOG_PHASE_DOC: &str =
    "/// The common Henyey-Greenstein asymmetric phase function [1] [2].";

/// Point/spot-light raymarch loop; the directional loop above keeps its steps.
const VOLUMETRIC_FOG_POINT_LOOP: &str = "\
    // Point lights and Spot lights
    let is_orthographic = view.clip_from_view[3].w == 1.0;

    // Reset `background_alpha` for a new raymarch.
    background_alpha = 1.0;

    // Start raymarching.
    for (var step = 0u; step < step_count; step += 1u) {";

const VOLUMETRIC_FOG_POINT_LOOP_PATCHED: &str = "\
    // Point lights and Spot lights
    let is_orthographic = view.clip_from_view[3].w == 1.0;
    // StudLume has no point or spot lights; skip this second raymarch on GLES.
    let point_step_count = 0u;

    // Reset `background_alpha` for a new raymarch.
    background_alpha = 1.0;

    // Start raymarching.
    for (var step = 0u; step < point_step_count; step += 1u) {";

const VOLUMETRIC_FOG_DEPTH_HELPER: &str = "\
/// Android GLES cannot `textureLoad` a depth texture in naga's GLSL backend,
/// so recover the opaque scene depth with a geometric binary search through
/// the reversed-Z depth buffer's comparison sampler. The returned view-space
/// distance never overshoots the surface, so fog is never traced through walls.
fn sample_view_depth_gles(uv: vec2<f32>, z_far: f32) -> f32 {
    @if(MULTISAMPLED) {
        return z_far;
    } @else {
        let z_near = max(-position_ndc_to_view(vec3<f32>(0.0, 0.0, 1.0)).z, 1e-4);
        var lo = z_near;
        var hi = max(z_far, z_near * 1.0001);
        for (var i = 0u; i < 8u; i += 1u) {
            let mid = sqrt(lo * hi);
            let clip = view.clip_from_view * vec4<f32>(0.0, 0.0, -mid, 1.0);
            let ndc_z = clamp(clip.z / clip.w, 0.0, 1.0);
            let visible = textureSampleCompareLevel(
                depth_texture,
                directional_shadow_textures_comparison_sampler,
                uv,
                ndc_z,
            );
            if (visible > 0.5) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        return lo;
    }
}

";

/// Rewrite `volumetric_fog.wesl` so it has no depth `textureLoad`, recovers
/// scene depth through the comparison sampler instead, and skips the unused
/// point/spot-light raymarch loop.
///
/// Returns `None` when the source is already patched or no longer contains
/// every expected anchor exactly once, leaving an unexpected engine shader
/// untouched instead of corrupting it.
pub fn patch_volumetric_fog_source(source: &str) -> Option<String> {
    if source.contains(VOLUMETRIC_FOG_PATCH_MARKER) {
        return None;
    }
    let anchors = [
        VOLUMETRIC_FOG_VIEW_BINDINGS_IMPORT,
        VOLUMETRIC_FOG_TRANSFORM_IMPORT,
        VOLUMETRIC_FOG_DEPTH_LOAD,
        VOLUMETRIC_FOG_RAY_SETUP,
        VOLUMETRIC_FOG_POINT_LOOP,
        VOLUMETRIC_FOG_PHASE_DOC,
    ];
    if anchors
        .iter()
        .any(|anchor| source.matches(anchor).count() != 1)
    {
        return None;
    }
    let helper = format!("{VOLUMETRIC_FOG_DEPTH_HELPER}{VOLUMETRIC_FOG_PHASE_DOC}");
    Some(
        source
            .replacen(
                VOLUMETRIC_FOG_VIEW_BINDINGS_IMPORT,
                VOLUMETRIC_FOG_VIEW_BINDINGS_IMPORT_PATCHED,
                1,
            )
            .replacen(
                VOLUMETRIC_FOG_TRANSFORM_IMPORT,
                VOLUMETRIC_FOG_TRANSFORM_IMPORT_PATCHED,
                1,
            )
            .replacen(
                VOLUMETRIC_FOG_DEPTH_LOAD,
                VOLUMETRIC_FOG_DEPTH_LOAD_PATCHED,
                1,
            )
            .replacen(
                VOLUMETRIC_FOG_RAY_SETUP,
                VOLUMETRIC_FOG_RAY_SETUP_PATCHED,
                1,
            )
            .replacen(
                VOLUMETRIC_FOG_POINT_LOOP,
                VOLUMETRIC_FOG_POINT_LOOP_PATCHED,
                1,
            )
            .replacen(VOLUMETRIC_FOG_PHASE_DOC, &helper, 1),
    )
}

#[cfg(target_os = "android")]
mod plugin {
    use std::sync::atomic::{AtomicU8, Ordering};

    use bevy::{
        camera::Hdr,
        pbr::{
            CORE_3D_SHADOW_MAP_FORMAT, ExtractedDirectionalLight, ExtractedPointLight,
            ViewShadowBindings, prepare_lights,
        },
        prelude::*,
        render::{
            Render, RenderApp, RenderStartup, RenderSystems,
            render_resource::{
                Extent3d, Texture, TextureAspect, TextureDescriptor, TextureDimension,
                TextureFormat, TextureUsages, TextureView, TextureViewDescriptor,
                TextureViewDimension,
            },
            renderer::{RenderAdapter, RenderDevice},
        },
        shader::{Shader, Source},
    };

    use crate::camera::MainCamera;

    use super::{
        SHADOW_SAMPLING_PATH, VOLUMETRIC_FOG_PATH, patch_shadow_sampling_source,
        patch_volumetric_fog_source,
    };

    /// `0` until the renderer reports back, then `1` (unsupported) or `2`
    /// (supported). HDR unlocks the tonemapping/color-grading pass and bloom.
    static HDR_SUPPORT: AtomicU8 = AtomicU8::new(0);

    #[derive(Resource)]
    struct ShadowSamplingShader(Handle<Shader>);

    #[derive(Resource)]
    struct VolumetricFogShader(Handle<Shader>);

    /// Placeholder shadow maps whose GLES texture targets match Bevy's
    /// cube-array and 2D-array bind-group layout entries. When no light casts
    /// shadows the engine's fallback textures are never sampled; the default
    /// one-layer/6-layer textures are classified by wgpu-hal as `D2`/`Cube`
    /// and log a binding heuristic error every frame when bound to the array
    /// layout. With shadow-casting lights the real shadow maps are kept.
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
            let asset_server = app.world().resource::<AssetServer>();
            let shadow_sampling = asset_server.load::<Shader>(SHADOW_SAMPLING_PATH);
            let volumetric_fog = asset_server.load::<Shader>(VOLUMETRIC_FOG_PATH);
            app.insert_resource(ShadowSamplingShader(shadow_sampling))
                .insert_resource(VolumetricFogShader(volumetric_fog))
                .add_systems(
                    Update,
                    (
                        patch_shadow_sampling_shader,
                        patch_volumetric_fog_shader,
                        apply_hdr_when_supported,
                    ),
                );

            if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
                render_app
                    .add_systems(RenderStartup, (init_shadow_fallbacks, detect_hdr_support))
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
        directional_lights: Query<&ExtractedDirectionalLight>,
        point_lights: Query<&ExtractedPointLight>,
        mut views: Query<&mut ViewShadowBindings>,
    ) {
        let point_shadows = point_lights.iter().any(|light| light.shadow_maps_enabled);
        let directional_shadows = directional_lights
            .iter()
            .any(|light| light.shadow_maps_enabled);
        for mut bindings in &mut views {
            // Keep the real shadow map wherever shadows are actually cast.
            if !point_shadows {
                bindings.point_light_depth_texture = fallbacks.point_texture.clone();
                bindings.point_light_depth_texture_view = fallbacks.point_view.clone();
            }
            if !directional_shadows {
                bindings.directional_light_depth_texture = fallbacks.directional_texture.clone();
                bindings.directional_light_depth_texture_view = fallbacks.directional_view.clone();
            }
        }
    }

    /// Probe the GLES adapter for a half-float render target once the render
    /// device exists. Mali-class GPUs support it; older drivers do not.
    fn detect_hdr_support(adapter: Res<RenderAdapter>) {
        let features = adapter.get_texture_format_features(TextureFormat::Rgba16Float);
        let supported = features
            .allowed_usages
            .contains(TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING);
        HDR_SUPPORT.store(if supported { 2 } else { 1 }, Ordering::Relaxed);
        crate::log_milestone(&format!("RENDER hdr_supported={supported}"));
    }

    /// Switch the main camera to an HDR target once the adapter is known to
    /// support one, so the engine tonemapping/color-grading pass and bloom
    /// become available on Android without risking an unsupported format.
    fn apply_hdr_when_supported(
        mut commands: Commands,
        cameras: Query<Entity, With<MainCamera>>,
        mut applied: Local<bool>,
    ) {
        if *applied {
            return;
        }
        match HDR_SUPPORT.load(Ordering::Relaxed) {
            0 => {}
            1 => *applied = true,
            _ => {
                let mut any = false;
                for entity in &cameras {
                    commands.entity(entity).insert(Hdr);
                    any = true;
                }
                if any {
                    *applied = true;
                    crate::log_milestone("RENDER hdr enabled");
                }
            }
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

    fn patch_volumetric_fog_shader(
        handle: Res<VolumetricFogShader>,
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
                Source::Wesl(source) => patch_volumetric_fog_source(source),
                Source::Wgsl(_) | Source::SpirV(_) => None,
            }
        };
        if let Some(source) = patch {
            if let Some(mut shader) = shaders.get_mut(&handle.0) {
                shader.source = Source::Wesl(source.into());
                crate::log_milestone("RENDER volumetric_fog patched for GLES");
            }
            *done = true;
        } else if shaders.get(&handle.0).is_some() {
            // Loaded but already patched or an unexpected engine source:
            // leave it untouched and stop polling.
            *done = true;
            crate::log_milestone("RENDER volumetric_fog patch skipped");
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

    fn synthetic_volumetric_fog_source() -> String {
        format!(
            "{VOLUMETRIC_FOG_VIEW_BINDINGS_IMPORT}\n\
             {VOLUMETRIC_FOG_TRANSFORM_IMPORT}\n\
             @group(1) @binding(1) var depth_texture: texture_depth_2d;\n\
             {VOLUMETRIC_FOG_PHASE_DOC}\n\
             fn henyey_greenstein(neg_LdotV: f32) -> f32 {{ return neg_LdotV; }}\n\
             @fragment\n\
             fn fragment(position: vec4<f32>) -> @location(0) vec4<f32> {{\n\
             {VOLUMETRIC_FOG_DEPTH_LOAD}\n\
             let start_pos_view = Ro_view + Rd_view * t_enter;\n\
             {VOLUMETRIC_FOG_RAY_SETUP}\n\
             if (ray_length_view == 0.0) {{ return vec4<f32>(0.0); }}\n\
             for (var step = 0u; step < step_count; step += 1u) {{\n\
             }}\n\
             {VOLUMETRIC_FOG_POINT_LOOP}\n\
             }}\n\
             return vec4<f32>(0.0);\n\
             }}\n"
        )
    }

    #[test]
    fn volumetric_fog_patch_replaces_depth_load_and_skips_point_loop() {
        let original = synthetic_volumetric_fog_source();
        let patched = patch_volumetric_fog_source(&original).expect("shader should be patched");

        // Scene depth now comes from the comparison sampler, not textureLoad.
        assert!(patched.contains(VOLUMETRIC_FOG_DEPTH_HELPER));
        assert!(patched.contains("textureSampleCompareLevel("));
        assert!(patched.contains("directional_shadow_textures_comparison_sampler"));
        assert!(patched.contains("frag_coord_to_uv,"));
        assert!(patched.contains("let point_step_count = 0u;"));
        assert!(patched.contains("step < point_step_count"));
        assert!(!patched.contains("textureLoad(depth_texture"));
        assert!(!patched.contains("let ndc_end_depth_from_buffer"));
        // The directional raymarch keeps its step count.
        assert_eq!(patched.matches("step < step_count").count(), 1);
        // The helper is defined once, before its first use.
        let helper_at = patched
            .find("fn sample_view_depth_gles")
            .expect("helper definition");
        let call_at = patched
            .find("let view_end_depth_from_buffer = sample_view_depth_gles(")
            .expect("helper call");
        assert!(helper_at < call_at);
        assert_eq!(patched.matches("fn sample_view_depth_gles").count(), 1);
    }

    #[test]
    fn volumetric_fog_patch_is_idempotent_and_requires_exact_blocks() {
        let original = synthetic_volumetric_fog_source();
        let patched = patch_volumetric_fog_source(&original).expect("shader should be patched");
        assert!(patch_volumetric_fog_source(&patched).is_none());
        assert!(patch_volumetric_fog_source("fn other() {}").is_none());
        // Missing any single anchor must leave the shader alone.
        let without_depth_load = original.replacen(VOLUMETRIC_FOG_DEPTH_LOAD, "", 1);
        assert!(patch_volumetric_fog_source(&without_depth_load).is_none());
        let without_ray_setup = original.replacen(VOLUMETRIC_FOG_RAY_SETUP, "", 1);
        assert!(patch_volumetric_fog_source(&without_ray_setup).is_none());
        let without_point_loop = original.replacen(VOLUMETRIC_FOG_POINT_LOOP, "", 1);
        assert!(patch_volumetric_fog_source(&without_point_loop).is_none());
        // Duplicate anchors are ambiguous and must also be rejected.
        let duplicated = format!("{original}\n{VOLUMETRIC_FOG_PHASE_DOC}");
        assert!(patch_volumetric_fog_source(&duplicated).is_none());
    }
}
