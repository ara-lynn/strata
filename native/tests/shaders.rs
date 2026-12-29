fn validate(source: String) {
    let module = naga::front::wgsl::parse_str(&source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
}
#[test]
fn water_shader_is_valid() {
    validate(format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}",
        include_str!("../src/body-common.wgsl"),
        include_str!("../src/engine/field-response.wgsl"),
        include_str!("../src/engine/flow-response.wgsl"),
        include_str!("../src/engine/first_match.wgsl"),
        include_str!("../src/engine/surface-wave.wgsl"),
        include_str!("../src/engine/thermal-phase.wgsl"),
        include_str!("../src/water.wgsl")
    ));
}
#[test]
fn render_shader_is_valid() {
    validate(format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        strata_native::catalog::get().shader_constants(),
        include_str!("../src/body-common.wgsl"),
        include_str!("../src/rock.wgsl"),
        include_str!("../src/cloud.wgsl"),
        include_str!("../src/background.wgsl"),
        include_str!("../src/render.wgsl")
    ));
}
#[test]
fn presentation_shader_is_valid() {
    validate(include_str!("../src/present.wgsl").into());
}
#[test]
fn gas_shader_is_valid() {
    validate(format!(
        "{}\n{}\n{}",
        include_str!("../src/engine/field-response.wgsl"),
        include_str!("../src/engine/flow-response.wgsl"),
        include_str!("../src/gas.wgsl")
    ));
}
#[test]
fn flow_shader_is_valid() {
    validate(include_str!("../src/engine/flow.wgsl").into());
}

#[test]
fn skylight_shader_is_valid() {
    validate(format!(
        "{}\n{}",
        strata_native::catalog::get().shader_constants(),
        include_str!("../src/skylight.wgsl")
    ));
}

#[test]
fn platform_relief_compute_shader_is_valid() {
    validate(include_str!("../src/surface.wgsl").into());
}

#[test]
fn editor_ui_shader_is_valid() {
    validate(include_str!("../src/editor_ui.wgsl").into());
}

#[test]
fn glow_blur_shader_is_valid() {
    validate(include_str!("../src/bloom.wgsl").into());
}

#[test]
fn radial_basis_shader_is_valid() {
    validate(include_str!("../src/engine/field.wgsl").into());
}

#[test]
fn exact_grid_activity_shader_is_valid() {
    validate(include_str!("../src/engine/gpu_activity.wgsl").into());
}

#[test]
fn gpu_particle_physics_shader_is_valid() {
    validate(include_str!("../src/engine/gpu_particles.wgsl").into());
}

#[test]
fn gpu_live_flight_shaders_are_valid() {
    validate(format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        include_str!("../src/engine/gpu_particles.wgsl"),
        include_str!("../src/engine/gpu_particle_settling.wgsl"),
        include_str!("../src/engine/gpu_particle_exclusion.wgsl"),
        include_str!("../src/engine/gpu_particle_ccd.wgsl"),
        include_str!("../src/engine/gpu_particle_islands.wgsl"),
        include_str!("../src/engine/gpu_particle_chains.wgsl"),
        include_str!("../src/engine/gpu_particle_clusters.wgsl"),
        include_str!("../src/engine/gpu_particle_pool.wgsl")
    ));
    validate(include_str!("../src/gpu_grain_collision.wgsl").into());
    validate(include_str!("../src/gpu_grain_pack.wgsl").into());
}

#[test]
fn gpu_cell_release_shader_is_valid() {
    validate(include_str!("../src/engine/gpu_cell_release.wgsl").into());
}
